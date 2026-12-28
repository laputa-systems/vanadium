
// Adapted from Ladybird's dom/document.rs, html/running_scripts.rs and html/devtools_object_table.rs
// and webdriver/bidi.rs.
// Copyright (c) 2018-2025, Andreas Kling <andreas@ladybird.org>
// Copyright (c) 2021-2023, Linus Groh <linusg@serenityos.org>
// Copyright (c) 2021-2025, Luke Wilde <luke@ladybird.org>
// Copyright (c) 2021-2026, Sam Atkins <sam@ladybird.org>
// Copyright (c) 2024, Matthew Olsson <mattco@serenityos.org>
// Copyright (c) 2025, Jelle Raaijmakers <jelle@ladybird.org>
// Copyright (c) 2025, Simon Farre <simon.farre.cx@gmail.com>
// Copyright (c) 2026-present, the Ladybird developers.
// SPDX-License-Identifier: BSD-2-Clause
// See LICENSE.ladybird.

/// cbindgen:ignore
mod host_navigation {
    use super::run_a_classic_script;
    use crate::bindings::world::on_main_thread;
    use core::cell::RefCell;
    use core::ffi::c_void;
    use core::mem::ManuallyDrop;
    use core::ptr::{self, NonNull};
    use libjs_rust::api::{CellRoot, Object, Promise, PromiseState, PropertyKey, Value, Vm};
    use libjs_rust::gc::class::GcCell;
    use libweb_rust::dom::bindings;
    use libweb_rust::dom::node::NodeCell;
    use libweb_rust::dom::node_core::DocumentReadyState;

    /// # Safety
    /// The caller passes the active, initial blank document on its main thread before parsing.
    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_begin_loading(document: &NodeCell) {
        bindings::set_document_readiness(on_main_thread(Vm::of_this_thread()), document, DocumentReadyState::Loading);
    }

    /// # Safety
    /// Borrow the initial document on its main thread before parsing and a
    /// readable span of the given length for this call. The browser has
    /// applied the request's referrer policy.
    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_set_document_referrer(document: &NodeCell, data: *const u8, length: usize) -> bool {
        // SAFETY: The caller supplies the readable referrer for this call.
        let Ok(text) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(data, length) }) else { return false; };
        bindings::set_document_referrer(on_main_thread(Vm::of_this_thread()), document, ak::Utf16String::from_utf8(text));
        true
    }

    /// # Safety
    /// On the page thread borrow a connected document or element, a readable
    /// UTF-16 span and a distinct output slot. The span must be aligned and
    /// non-null even when empty. Only compare the returned pointer for identity
    /// before any reentry into the page.
    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_query_selector(
        scope: &NodeCell,
        data: *const u16,
        length: usize,
        result: &mut *const NodeCell,
    ) -> bool {
        // SAFETY: the facade lends the aligned, readable selector for this call.
        let selector = ak::Utf16String::from_utf16(unsafe { core::slice::from_raw_parts(data, length) });
        let cx = on_main_thread(Vm::of_this_thread());
        let Ok(node) = bindings::query_selector(cx, scope, &selector) else { return false };
        *result = node.map_or(ptr::null(), |node| ptr::from_ref(node.cell()));
        true
    }

    type EmitRect = unsafe extern "C" fn(*mut c_void, f64, f64, f64, f64) -> bool;

    /// # Safety
    /// Lend a live element on the main thread and a synchronous sink for
    /// this call. The sink must not reenter the page or retain the context.
    // SAFETY: the probe declares the matching ABI and owns this symbol.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_element_rects(element: &NodeCell, context: *mut c_void, emit: EmitRect) -> bool {
        let cx = on_main_thread(Vm::of_this_thread());
        let rects = libweb_rust::dom::cssom_view::element_client_rects(cx, element);
        rects.into_iter().all(|rect| {
            let x = rect.x.to_double();
            let y = rect.y.to_double();
            let width = rect.width.to_double();
            let height = rect.height.to_double();
            // SAFETY: the caller keeps the sink live. All four coordinates are copied.
            unsafe { emit(context, x, y, width, height) }
        })
    }

    /// # Safety
    /// Borrow a live text node of the stated UTF-16 length and a synchronous
    /// non-reentrant sink on the document thread for this call.
    // SAFETY: the probe declares the matching ABI and owns this symbol.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_text_rects(node: &NodeCell, length: u32, context: *mut c_void, emit: EmitRect) -> bool {
        let vm = Vm::of_this_thread();
        let range = crate::dom::range::Range::create(vm, on_main_thread(vm), (node, 0), (node, length));
        let cell = crate::dom::abstract_range::cell_of_range(&range);
        let rects = libweb_rust::dom::cssom_view::range_get_client_rects(on_main_thread(vm), cell);
        rects.into_iter().all(|rect| {
            // SAFETY: the host's sink receives only copies, after the layout read.
            unsafe { emit(context, rect.x, rect.y, rect.width, rect.height) }
        })
    }

    #[repr(u32)]
    enum Kind {
        Undefined,
        Null,
        False,
        True,
        Number,
        String,
        Object,
    }

    #[repr(C)]
    struct Field {
        kind: Kind,
        number: f64,
        text: *const u16,
        length: usize,
    }

    type Emit = unsafe extern "C" fn(*mut c_void, *const u16, usize, &Field) -> bool;

    struct ResultSink {
        context: *mut c_void,
        emit: Emit,
    }

    impl ResultSink {
        fn send(&self, name: Option<&[u16]>, kind: Kind, number: f64, text: &[u16]) -> bool {
            let (key, size) = name.map_or((ptr::null(), 0), |key| (key.as_ptr(), key.len()));
            let field = Field { kind, number, text: text.as_ptr(), length: text.len() };
            // SAFETY: The caller supplies a valid non-null function and owns the
            // context. Both borrowed spans live for the synchronous callback.
            unsafe { (self.emit)(self.context, key, size, &field) }
        }

        fn primitive(&self, name: Option<&[u16]>, value: Value) -> bool {
            if value.is_undefined() && name.is_none() {
                self.send(name, Kind::Undefined, 0., &[])
            } else if value.is_null() {
                self.send(name, Kind::Null, 0., &[])
            } else if value.is_boolean() {
                self.send(name, if value.as_bool() { Kind::True } else { Kind::False }, 0., &[])
            } else if value.is_number() {
                self.send(name, Kind::Number, value.as_f64(), &[])
            } else if value.is_string() {
                let string = value.as_string().utf16_string();
                string.length_in_code_units() <= 4 << 20 && self.send(name, Kind::String, 0., &string.to_utf16())
            } else {
                false
            }
        }

        fn inspect(&self, vm: &Vm, value: Value) -> bool {
            if !value.is_object() {
                return self.primitive(None, value);
            }
            let object = value.as_object();
            if !ptr::eq(object.class(), Object::CLASS) || !self.send(None, Kind::Object, 0., &[]) {
                return false;
            }
            let Ok(keys) = object.internal_own_property_keys(vm) else { return false };
            if keys.values().len() >= 16_384 {
                return false;
            }
            for key in keys.values().iter().copied() {
                if !key.is_string() {
                    continue;
                }
                let name = key.as_string().utf16_string();
                if name.length_in_code_units() > 1 << 19 {
                    return false;
                }
                let Ok(Some(property)) = object.internal_get_own_property(vm, &PropertyKey::from(&name)) else {
                    return false;
                };
                if property.enumerable != Some(true) {
                    continue;
                }
                let Some(member) = property.value else { return false };
                if !self.primitive(Some(&name.to_utf16()), member) {
                    return false;
                }
            }
            true
        }
    }

    #[repr(i32)]
    enum Status {
        Complete = 0,
        Invalid = 1,
        Unsupported = 2,
        Pending = 3,
        Threw = 4,
        Rejected = 5,
        Limit = 6,
    }

    impl ResultSink {
        fn finish(&self, vm: &Vm, value: Value) -> Status {
            if self.inspect(vm, value) { Status::Complete } else { Status::Unsupported }
        }

        fn settled(&self, vm: &Vm, promise: &Promise) -> Status {
            match promise.state() {
                PromiseState::Pending => Status::Pending,
                PromiseState::Fulfilled => self.finish(vm, promise.result()),
                PromiseState::Rejected => {
                    if self.primitive(None, promise.result()) { Status::Rejected } else { Status::Threw }
                }
            }
        }
    }

    struct Awaited {
        id: u64,
        promise: CellRoot<Promise>,
    }

    thread_local! {
        // Cell roots must be released during page close, before the thread's heap is destroyed.
        static AWAITED: ManuallyDrop<RefCell<Vec<Awaited>>> = const { ManuallyDrop::new(RefCell::new(Vec::new())) };
    }

    /// # Safety
    /// On the main thread pass a live ClassicScript and a valid non-null emit function.
    /// The callback borrows its inputs for the duration of each call, owns no engine
    /// cells and must not reenter the VM.
    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_read_script(script: NonNull<c_void>, id: u64, context: *mut c_void, emit: Emit) -> Status {
        if id != 0 {
            let ready = AWAITED.with(|slots| {
                let slots = slots.borrow();
                slots.len() < 16 && !slots.iter().any(|slot| slot.id == id)
            });
            if !ready { return Status::Limit; }
        }
        let vm = Vm::of_this_thread();
        let Ok(value) = run_a_classic_script(vm, script, false, None) else { return Status::Threw };
        let sink = ResultSink { context, emit };
        if id != 0 && value.is_object() && let Some(promise) = value.as_object().downcast::<Promise>() {
            let root = CellRoot::new(promise);
            root.cell().mark_handled(vm);
            let status = sink.settled(vm, &root.cell());
            if matches!(status, Status::Pending) {
                AWAITED.with(|slots| slots.borrow_mut().push(Awaited { id, promise: root }));
            }
            return status;
        }
        sink.finish(vm, value)
    }

    /// # Safety
    /// Use the same live VM and non-reentrant callback contract as lb_read_script.
    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_read_awaited(id: u64, context: *mut c_void, emit: Emit) -> Status {
        let entry = AWAITED.with(|slots| {
            let mut slots = slots.borrow_mut();
            let index = slots.iter().position(|slot| slot.id == id).ok_or(Status::Invalid)?;
            if slots[index].promise.cell().state() == PromiseState::Pending {
                return Err(Status::Pending);
            }
            Ok(slots.swap_remove(index))
        });
        match entry {
            Ok(entry) => (ResultSink { context, emit }).settled(Vm::of_this_thread(), &entry.promise.cell()),
            Err(status) => status,
        }
    }

    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    extern "C" fn lb_release_awaited(id: u64) -> bool {
        AWAITED.with(|slots| {
            let mut slots = slots.borrow_mut();
            if id == 0 {
                *slots = Vec::new();
                return true;
            }
            let Some(index) = slots.iter().position(|slot| slot.id == id) else { return false };
            slots.swap_remove(index);
            true
        })
    }
}
