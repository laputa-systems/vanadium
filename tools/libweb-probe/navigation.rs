
// Adapted from Ladybird's dom/document.rs, html/running_scripts.rs and html/devtools_object_table.rs
// and webdriver/bidi.rs, html/chrome_object.rs and web_extensions/extension_api.rs.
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
    use super::{clean_up_after_running_script, prepare_to_run_script, run_a_classic_script};
    use crate::bindings::dom_node::DomNode;
    use crate::bindings::environment_settings_object::current_settings_object;
    use crate::bindings::world::on_main_thread;
    use core::cell::RefCell;
    use core::ffi::c_void;
    use core::mem::ManuallyDrop;
    use core::ptr::{self, NonNull};
    use libjs_rust::api::{
        Array, CellRoot, Gc, JSONObject, Map, MarkedVec, Object, Promise, PromiseState, PropertyKey, Root, Utf16View, Value, Vm, call,
    };
    use libjs_rust::gc::class::GcCell;
    use libweb_rust::dom::bindings;
    use libweb_rust::dom::node::NodeCell;
    use libweb_rust::dom::node_class::NodeClassId;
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
        RefObject,
        RefFunction,
        RefArray,
        RefNode,
        RefPromise,
        Array,
        End,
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
            let mut remaining = 16_384;
            self.visit(vm, None, value, &mut Vec::new(), &mut remaining)
        }

        fn visit(&self, vm: &Vm, name: Option<&[u16]>, value: Value, parents: &mut Vec<*const Object>, remaining: &mut usize) -> bool {
            if parents.len() >= 64 || *remaining == 0 { return false; }
            *remaining -= 1;
            if !value.is_object() {
                return self.primitive(name, value);
            }
            let object = value.as_object();
            let identity = ptr::from_ref(&*object);
            if parents.contains(&identity) { return false; }
            parents.push(identity);
            let accepted = self.members(vm, name, object, parents, remaining);
            parents.pop();
            accepted && (name.is_none() || self.send(Some(&[]), Kind::End, 0., &[]))
        }

        fn members(&self, vm: &Vm, field: Option<&[u16]>, object: Gc<Object>, parents: &mut Vec<*const Object>, remaining: &mut usize) -> bool {
            if let Some(array) = object.downcast::<Array>() {
                let length = array.indexed_array_like_size();
                if length as usize > *remaining || !self.send(field, Kind::Array, 0., &[]) {
                    return false;
                }
                for index in 0..length {
                    let Ok(Some(property)) = object.internal_get_own_property(vm, &PropertyKey::from(index)) else {
                        return false;
                    };
                    let Some(member) = property.value else { return false };
                    if !self.visit(vm, Some(&[]), member, parents, remaining) { return false; }
                }
                return true;
            }
            if !ptr::eq(object.class(), Object::CLASS) && !ptr::eq(object.class(), Map::CLASS) {
                return false;
            }
            if !self.send(field, Kind::Object, 0., &[]) {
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
                if !self.visit(vm, Some(&name.to_utf16()), member, parents, remaining) {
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

    #[repr(C)]
    struct Argument {
        object: u64,
        json: *const u16,
        length: usize,
    }

    #[repr(C)]
    struct Invocation {
        operation: u32,
        receiver: u64,
        arguments: *const Argument,
        count: usize,
    }

    enum Completion {
        Retain,
        Copy,
        Await,
    }

    struct Retained {
        id: u64,
        object: CellRoot<Object>,
    }

    thread_local! {
        // The document owns these roots and releases them before thread heap teardown.
        static OBJECTS: ManuallyDrop<RefCell<Vec<Retained>>> = const { ManuallyDrop::new(RefCell::new(Vec::new())) };
    }

    fn handle(id: u64) -> Result<Value, Status> {
        OBJECTS.with(|objects| {
            let slots = objects.borrow();
            let object = slots.iter().find(|entry| entry.id == id).ok_or(Status::Invalid)?;
            Ok(Value::from_object(object.object.cell()))
        })
    }

    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    extern "C" fn lb_drop_object(id: u64) -> bool {
        OBJECTS.with(|objects| {
            let mut slots = objects.borrow_mut();
            if id == 0 {
                *slots = Vec::new();
                return true;
            }
            let Some(index) = slots.iter().position(|entry| entry.id == id) else { return false };
            slots.swap_remove(index);
            true
        })
    }

    fn can_retain(id: u64) -> bool {
        OBJECTS.with(|slots| {
            let slots = slots.borrow();
            slots.len() < 256 && !slots.iter().any(|slot| slot.id == id)
        })
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_bind_node(node: &NodeCell, id: u64) -> Status {
        if id == 0 { return Status::Invalid; }
        if !can_retain(id) { return Status::Limit; }
        let realm = current_settings_object(Vm::of_this_thread()).realm();
        let object = CellRoot::new(crate::bindings::dom_node::wrap_node_in_realm(realm, node));
        OBJECTS.with(|slots| slots.borrow_mut().push(Retained { id, object }));
        Status::Complete
    }

    fn retain(sink: &ResultSink, id: u64, value: Value) -> Status {
        let root = CellRoot::new(value.as_object());
        let object = root.cell();
        let kind = if value.is_function() {
            Kind::RefFunction
        } else if object.downcast::<Array>().is_some() {
            Kind::RefArray
        } else if object.downcast::<Promise>().is_some() {
            Kind::RefPromise
        } else if DomNode::of_wrapper(&object, NodeClassId::Node).is_some() {
            Kind::RefNode
        } else {
            Kind::RefObject
        };
        if !sink.send(None, kind, 0., &[]) { return Status::Unsupported; }
        OBJECTS.with(|slots| slots.borrow_mut().push(Retained { id, object: root }));
        Status::Complete
    }

    fn query_active_tab(vm: &Vm, _: &()) -> libjs_rust::api::ThrowCompletionOr<Value> {
        use libjs_rust::api::{ErrorKind, PrimitiveString};
        if vm.argument_count() == 0 && let Some(client) = crate::html::storage::host::client()
            && let Ok(list) = client.query_active_tab()
        {
            return Ok(Value::from_string(PrimitiveString::create(vm, list)));
        }
        vm.throw_completion_with_utf16_message(ErrorKind::TypeError, ak::Utf16String::from_utf8("Active tab unavailable"))
    }

    fn open_extension_options(vm: &Vm, _: &()) -> libjs_rust::api::ThrowCompletionOr<Value> {
        use libjs_rust::api::ErrorKind;
        if vm.argument_count() == 0 && let Some(client) = crate::html::storage::host::client()
            && client.open_extension_options().is_ok()
        {
            return Ok(Value::UNDEFINED);
        }
        vm.throw_completion_with_utf16_message(ErrorKind::TypeError, ak::Utf16String::from_utf8("Options unavailable"))
    }

    fn extension_storage(vm: &Vm, _: &()) -> libjs_rust::api::ThrowCompletionOr<Value> {
        use ak::Utf16String;
        use libjs_rust::api::{ErrorKind, PrimitiveString};

        if let Some(client) = crate::html::storage::host::client() {
            match vm.argument_count() {
                1 if vm.argument(0).is_string() => {
                    let key = vm.argument(0).to_utf16_string(vm)?;
                    if let Ok(value) = client.extension_get(&key) {
                        return Ok(value.map_or(Value::UNDEFINED, |s| Value::from_string(PrimitiveString::create(vm, s))));
                    }
                }
                2 if vm.argument(0).is_null() && vm.argument(1).is_string() => {
                    let json = vm.argument(1).to_utf16_string(vm)?;
                    if client.extension_set(&json).is_ok() { return Ok(Value::UNDEFINED); }
                }
                _ => {}
            }
        }
        vm.throw_completion_with_utf16_message(ErrorKind::TypeError, Utf16String::from_utf8("Extension storage request failed"))
    }

    #[repr(u8)]
    enum TabCall {
        Function = 1,
        File = 2,
        AllFramesFile = 3,
        MainFile = 4,
        GetTitle = 5,
        SetTitle = 6,
        GetBadgeText = 7,
        SetBadgeText = 8,
        GetBadgeBackground = 9,
        SetBadgeBackground = 10,
        GetTab = 11,
    }

    enum ExtensionRoute {
        Message,
        Connect,
        Post,
        Disconnect,
        Broadcast,
        DocumentReply,
        Unanswered,
        Query,
        OpenPage,
        Activate(std::num::NonZeroU32),
        FocusWindow(std::num::NonZeroU32),
        OffscreenContexts,
        CreateOffscreen,
        CloseOffscreen,
        Download,
        Notify,
        AlarmGet,
        AlarmCreate,
        ContainsHost,
        RequestHost,
        RemoveHost,
        WriteClipboard,
        Tab(std::num::NonZeroU32, TabCall),
    }

    impl ExtensionRoute {
        fn parse(vm: &Vm, slot: i32, length: usize) -> Option<Self> {
            match vm.argument_count() {
                3 => Some(Self::Message),
                4 if vm.argument(3).is_int32() => match vm.argument(3).as_i32() {
                    1 => Some(Self::Connect),
                    2 if length != 0 => Some(Self::Post),
                    5 if slot == 0 && length != 0 => Some(Self::Broadcast),
                    6 if slot == 0 => Some(Self::DocumentReply),
                    4 if slot == 0 && length == 0 => Some(Self::Unanswered),
                    12 if slot == 0 && length == 0 => Some(Self::Query),
                    13 if slot == 0 && length != 0 => Some(Self::OpenPage),
                    16 if slot == 0 && length == 0 => Some(Self::OffscreenContexts),
                    17 if slot == 0 && length != 0 => Some(Self::CreateOffscreen),
                    18 if slot == 0 && length == 0 => Some(Self::CloseOffscreen),
                    19 if slot == 0 && length != 0 => Some(Self::Download),
                    20 if slot == 0 && length != 0 => Some(Self::Notify),
                    21 if slot != 0 && length != 0 => Some(Self::WriteClipboard),
                    22 if slot == 0 && length != 0 => Some(Self::AlarmGet),
                    23 if slot == 0 && length != 0 => Some(Self::AlarmCreate),
                    24 if slot == 0 && length != 0 => Some(Self::ContainsHost),
                    25 if slot == 0 && length != 0 => Some(Self::RequestHost),
                    26 if slot == 0 && length != 0 => Some(Self::RemoveHost),
                    3 if length == 0 => Some(Self::Disconnect),
                    _ => None,
                },
                5 if slot == 0 && vm.argument(3).is_int32() && vm.argument(4).is_int32() => {
                    let target = std::num::NonZeroU32::new(u32::try_from(vm.argument(3).as_i32()).ok()?)?;
                    let call = match vm.argument(4).as_i32() {
                        1 if length != 0 => TabCall::Function,
                        2 if length != 0 => TabCall::File,
                        3 if length != 0 => TabCall::AllFramesFile,
                        4 if length != 0 => TabCall::MainFile,
                        5 if length == 0 => TabCall::GetTitle,
                        6 => TabCall::SetTitle,
                        7 if length == 0 => TabCall::GetBadgeText,
                        8 => TabCall::SetBadgeText,
                        9 if length == 0 => TabCall::GetBadgeBackground,
                        10 if length == 8 => TabCall::SetBadgeBackground,
                        11 if length == 0 => TabCall::GetTab,
                        14 if length == 0 => return Some(Self::Activate(target)),
                        15 if length == 0 => return Some(Self::FocusWindow(target)),
                        _ => return None,
                    };
                    Some(Self::Tab(target, call))
                }
                _ => None,
            }
        }

        fn byte_limit(&self) -> usize {
            match self {
                Self::Tab(_, TabCall::Function) => 8192,
                Self::ContainsHost | Self::RequestHost | Self::RemoveHost => "https://".len() + 253 + "/*".len(),
                _ => 4096,
            }
        }

        fn fields(self) -> (u32, u8) {
            match self {
                Self::Message => (0, 0),
                Self::Connect => (0, 1),
                Self::Post => (0, 2),
                Self::Disconnect => (0, 3),
                Self::Broadcast => (0, 5),
                Self::DocumentReply => (0, 6),
                Self::Unanswered => (0, 4),
                Self::Query => (0, 12),
                Self::OpenPage => (0, 13),
                Self::Activate(tab) => (tab.get(), 14),
                Self::FocusWindow(window) => (window.get(), 15),
                Self::OffscreenContexts => (0, 16),
                Self::CreateOffscreen => (0, 17),
                Self::CloseOffscreen => (0, 18),
                Self::Download => (0, 19),
                Self::Notify => (0, 20),
                Self::WriteClipboard => (0, 21),
                Self::AlarmGet => (0, 22),
                Self::AlarmCreate => (0, 23),
                Self::ContainsHost => (0, 24),
                Self::RequestHost => (0, 25),
                Self::RemoveHost => (0, 26),
                Self::Tab(tab, call) => (tab.get(), call as u8),
            }
        }
    }

    struct Envelope {
        slot: u8,
        serial: u32,
        text: String,
        route: ExtensionRoute,
    }

    thread_local! {
        // The host drops these roots before tearing down the thread's heap.
        static RECEIVERS: ManuallyDrop<RefCell<Vec<(u8, CellRoot<Object>)>>> = const { ManuallyDrop::new(RefCell::new(Vec::new())) };
        static MESSAGES: RefCell<std::collections::VecDeque<Envelope>> = const { RefCell::new(std::collections::VecDeque::new()) };
    }

    fn post_extension(vm: &Vm, _: &()) -> libjs_rust::api::ThrowCompletionOr<Value> {
        use libjs_rust::api::ErrorKind;

        if vm.argument_count() >= 3 && vm.argument(0).is_int32()
            && vm.argument(1).is_number() && vm.argument(2).is_string()
        {
            let slot = vm.argument(0).as_i32();
            let serial = vm.argument(1).as_f64();
            let input = vm.argument(2).as_string();
            let length = input.length_in_utf16_code_units();
            if (0..=32).contains(&slot) && serial > 0. && serial == (serial as u32) as f64
                && let Some(route) = ExtensionRoute::parse(vm, slot, length) && length <= route.byte_limit()
            {
                let text = input.to_utf8();
                if text.len() <= route.byte_limit() && MESSAGES.with(|queue| {
                    let mut queue = queue.borrow_mut();
                    if queue.len() >= 16 { return false; }
                    queue.push_back(Envelope { slot: slot as u8, serial: serial as u32, text, route });
                    true
                }) {
                    return Ok(Value::UNDEFINED);
                }
            }
        }
        vm.throw_completion_with_utf16_message(ErrorKind::TypeError, ak::Utf16String::from_utf8("Invalid or over-budget extension message"))
    }

    // SAFETY: This overlay owns this symbol and probe.h declares the same ABI.
    #[unsafe(no_mangle)]
    extern "C" fn lb_clear_extension() {
        RECEIVERS.with(|slots| slots.borrow_mut().clear());
        MESSAGES.with(|queue| queue.borrow_mut().clear());
    }

    /// # Safety
    /// The host lends disjoint writable slot, serial, tab, kind and capacity-byte
    /// buffer outputs for this call. The buffer may be null at zero capacity.
    // SAFETY: This overlay owns this symbol and probe.h declares the same ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_take_extension(
        slot: *mut u8, serial: *mut u32, tab: *mut u32, kind: *mut u8, buffer: *mut u8, capacity: usize,
    ) -> usize {
        MESSAGES.with(|queue| {
            let mut queue = queue.borrow_mut();
            let Some(message) = queue.front() else { return 0 };
            let size = message.text.len();
            if size > capacity { return size; }
            let message = queue.pop_front().unwrap();
            // SAFETY: the host lends disjoint outputs and the message fits the checked span.
            unsafe {
                *slot = message.slot;
                *serial = message.serial;
                (*tab, *kind) = message.route.fields();
                if size != 0 {
                    ptr::copy_nonoverlapping(message.text.as_ptr(), buffer, size);
                }
            }
            size
        })
    }

    /// # Safety
    /// The caller enters the receiver's settings and lends a valid JSON span
    /// or a zero-length close notification until the callback returns.
    // SAFETY: This overlay owns this symbol and both dispatch sites declare the same ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_dispatch_extension(
        slot: u8, serial: u32, tab: u32, data: *const u8, length: usize, is_result: bool, kind: u8,
    ) -> bool {
        use libjs_rust::api::PrimitiveString;

        if tab > i32::MAX as u32 || (slot != 0 && tab != 0) || (is_result && (slot != 0 || tab != 0 || kind != 0)) { return false; }
        if serial == 0 || data.is_null() || length > 4096 { return false; }
        let operation = match kind {
            0 => None,
            1 if slot == 0 => Some("connect"),
            2 if length != 0 && tab == 0 => Some("post"),
            5 if length != 0 && tab == 0 && slot == 0 => Some("broadcast"),
            4 if length == 0 && tab == 0 => Some("unanswered"),
            3 if length == 0 && tab == 0 => Some("disconnect"),
            _ => return false,
        };
        // SAFETY: the host keeps this bounded slice readable for the call.
        let Ok(json) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(data, length) }) else { return false };
        deliver(slot, |vm| {
            let text = Value::from_string(PrimitiveString::create(vm, ak::Utf16String::from_utf8(json)));
            let sender = if tab == 0 { Value::UNDEFINED } else { Value::from_f64(tab as f64) };
            let operation = operation.map_or(Value::UNDEFINED, |op| {
                Value::from_string(PrimitiveString::create(vm, ak::Utf16String::from_utf8(op)))
            });
            [Value::from_f64(serial as f64), text, sender, Value::from_bool(is_result), operation]
        })
    }

    /// # Safety
    /// The active worker lends the event details until this synchronous turn returns.
    // SAFETY: service.cpp enters the worker context and declares this ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_dispatch_worker_event(tab: u32, data: *const u8, length: usize) -> bool {
        use libjs_rust::api::PrimitiveString;
        if tab > i32::MAX as u32 || data.is_null() || !(1..=4096).contains(&length) { return false; }
        // SAFETY: the caller supplies a readable span for this call.
        let Ok(details) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(data, length) }) else { return false };
        deliver(0, |vm| {
            let json = Root::new(vm, Value::from_string(PrimitiveString::create(vm, ak::Utf16String::from_utf8(details))));
            let (kind, sender) = if tab == 0 { ("alarm", Value::UNDEFINED) } else { ("sent", Value::from_f64(tab as f64)) };
            let event = Value::from_string(PrimitiveString::create(vm, ak::Utf16String::from_utf8(kind)));
            [Value::UNDEFINED, json.value(), sender, Value::from_bool(false), event]
        })
    }

    /// # Safety
    /// The activated worker lends both byte spans until this synchronous turn returns.
    // SAFETY: service.cpp enters the worker context and declares this ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_dispatch_external(
        serial: u32, tab: u32, url: *const u8, url_len: usize, json: *const u8, json_len: usize,
    ) -> bool {
        use libjs_rust::api::PrimitiveString;
        if serial == 0 || tab == 0 || tab > i32::MAX as u32 || url.is_null() || json.is_null()
            || !(1..=4096).contains(&url_len) || !(1..=4096).contains(&json_len)
        {
            return false;
        }
        // SAFETY: the non-null address and message are borrowed only for this call.
        let Ok(address) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(url, url_len) }) else { return false };
        // SAFETY: same lifetime and validated bounds for the second span.
        let Ok(message) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(json, json_len) }) else { return false };
        deliver(0, |vm| {
            let string = |s: &str| Value::from_string(PrimitiveString::create(vm, ak::Utf16String::from_utf8(s)));
            let text = Root::new(vm, string(message));
            let source = Root::new(vm, string(address));
            [Value::from_f64(serial as f64), text.value(), Value::from_f64(tab as f64), Value::from_bool(false),
                string("external"), source.value()]
        })
    }

    /// Dispatch a declared browser command in the activated extension worker.
    ///
    /// # Safety
    /// The caller must enter the worker's settings on its owning thread. For a
    /// non-null pointer and a length of 1..=64, the caller must keep the entire
    /// range readable, initialized and unmodified until this function returns.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_dispatch_command(tab: u32, window: u32, data: *const u8, length: usize) -> bool {
        use libjs_rust::api::PrimitiveString;

        if tab.min(window) == 0 || tab.max(window) > i32::MAX as u32 { return false; }
        if data.is_null() || !(1..=64).contains(&length) { return false; }
        // SAFETY: the caller lends the checked range for this call.
        let Ok(name) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(data, length) }) else { return false };
        if !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) { return false; }
        deliver(0, |vm| {
            let string = |s: &str| Value::from_string(PrimitiveString::create(vm, ak::Utf16String::from_utf8(s)));
            let command = Root::new(vm, string(name));
            [Value::UNDEFINED, command.value(), Value::from_f64(tab as f64), Value::from_bool(false),
                string("command"), Value::from_f64(window as f64)]
        })
    }

    // SAFETY: service.cpp enters the activated worker's settings on this thread.
    #[unsafe(no_mangle)]
    extern "C" fn lb_dispatch_tab(tab: u32, window: u32, event: u8) -> bool {
        use libjs_rust::api::PrimitiveString;

        if tab.min(window) == 0 || tab.max(window) > i32::MAX as u32 { return false; }
        let name = match event {
            1 => "loading",
            2 => "complete",
            3 => "removed",
            _ => return false,
        };
        deliver(0, |vm| {
            let status = Value::from_string(PrimitiveString::create(vm, ak::Utf16String::from_utf8(name)));
            [Value::UNDEFINED, Value::UNDEFINED, Value::from_f64(tab as f64), Value::from_bool(false),
                status, Value::from_f64(window as f64)]
        })
    }

    fn deliver<const N: usize>(slot: u8, args: impl FnOnce(&Vm) -> [Value; N]) -> bool {
        let Some(callback) = RECEIVERS.with(|slots| {
            slots.borrow().iter().find(|(world, _)| *world == slot).map(|(_, root)| Value::from_object(root.cell()))
        }) else { return false };
        let vm = Vm::of_this_thread();
        let settings = current_settings_object(vm);
        prepare_to_run_script(vm, &settings);
        let result = call(vm, callback, Value::UNDEFINED, &args(vm));
        clean_up_after_running_script(vm, &settings);
        result.is_ok()
    }

    /// # Safety
    /// The main thread lends a live ClassicScript with its execution context
    /// entered for the first host preload in this extension world.
    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_extension_script(script: NonNull<c_void>, slot: u8) -> bool {
        use libjs_rust::api::NativeFunction;

        let vm = Vm::of_this_thread();
        let settings = current_settings_object(vm);
        let Ok(install) = run_a_classic_script(vm, script, true, None) else { return false };
        if !install.is_function() { return slot != u8::MAX && install.is_undefined(); }
        let install = Root::new(vm, install);
        prepare_to_run_script(vm, &settings);
        fn bind<'a, F>(vm: &'a Vm, name: &str, length: i32, callback: F) -> Root<'a, Value>
        where F: Fn(&Vm, &()) -> libjs_rust::api::ThrowCompletionOr<Value> + 'static {
            let function = NativeFunction::create(
                vm, (), callback, length, &PropertyKey::from_utf8(name), Some(current_settings_object(vm).realm()), None, None,
            );
            Root::new(vm, Value::from_object(function))
        }
        let storage = bind(vm, "storage", 1, extension_storage);
        let query = bind(vm, "queryActiveTab", 0, query_active_tab);
        let options = bind(vm, "openOptionsPage", 0, open_extension_options);
        let post = bind(vm, "postMessage", 3, post_extension);
        let external = slot == u8::MAX;
        let slot = if external { 0 } else { slot };
        let args = if slot == 0 && !external {
            [storage.value(), query.value(), options.value(), post.value(), Value::from_i32(0)]
        } else {
            [Value::UNDEFINED, Value::UNDEFINED, Value::UNDEFINED, post.value(), Value::from_i32(slot.into())]
        };
        let result = match call(vm, install.value(), Value::UNDEFINED, &args) {
            Ok(value) if value.is_function() => RECEIVERS.with(|receivers| {
                let mut entries = receivers.borrow_mut();
                if entries.iter().any(|(world, _)| *world == slot) { return false; }
                entries.push((slot, CellRoot::new(value.as_object())));
                true
            }),
            Ok(value) => !external && value.is_undefined(),
            Err(_) => false,
        };
        clean_up_after_running_script(vm, &settings);
        result
    }

    /// # Safety
    /// The host lends the argument records and each aligned JSON span for this call.
    unsafe fn invoke(vm: &Vm, script: NonNull<c_void>, request: &Invocation) -> Result<Value, Status> {
        let settings = current_settings_object(vm);
        let receiver = if request.receiver == 0 {
            Value::from_object(settings.realm().global_environment().global_this_value())
        } else {
            handle(request.receiver)?
        };
        let receiver = Root::new(vm, receiver);
        let arguments = MarkedVec::new(vm);
        if request.count > 64 { return Err(Status::Limit); }
        let mut remaining = 1 << 19;
        if request.count != 0 {
            if request.arguments.is_null() { return Err(Status::Invalid); }
            // SAFETY: The invocation lends this many initialized argument records.
            let records = unsafe { core::slice::from_raw_parts(request.arguments, request.count) };
            for record in records {
                let argument = match (record.object, record.length) {
                    (0, 0) => Value::UNDEFINED,
                    (0, length) if length <= remaining && !record.json.is_null() => {
                        remaining -= length;
                        // SAFETY: The invocation lends the aligned code units through parsing.
                        let text = unsafe { core::slice::from_raw_parts(record.json, length) };
                        JSONObject::parse_json(vm, Utf16View::Utf16(text), None).map_err(|_| Status::Invalid)?
                    }
                    (id, 0) => handle(id)?,
                    _ => return Err(Status::Invalid),
                };
                arguments.push(argument);
            }
        }
        let function = run_a_classic_script(vm, script, true, None).map_err(|_| Status::Threw)?;
        if !function.is_function() { return Err(Status::Unsupported); }
        let function = Root::new(vm, function);
        prepare_to_run_script(vm, &settings);
        let result = call(vm, function.value(), receiver.value(), &arguments.values())
            .map(|value| Root::new(vm, value)).map_err(|_| Status::Threw);
        clean_up_after_running_script(vm, &settings);
        result.map(|root| root.value())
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
    /// cells and must not reenter the VM. The optional invocation lends
    /// initialized argument records and their aligned UTF-16 JSON spans.
    // SAFETY: This overlay owns this symbol and probe.cpp declares the same ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_read_script(
        script: NonNull<c_void>,
        id: u64,
        invocation: Option<&Invocation>,
        context: *mut c_void,
        emit: Emit,
    ) -> Status {
        let (completion, invocation) = match invocation {
            None if id == 0 => (Completion::Copy, None),
            None => (Completion::Await, None),
            Some(_) if id == 0 => return Status::Invalid,
            Some(input) => match input.operation {
                0 if input.receiver == 0 && input.count == 0 => (Completion::Retain, None),
                1 => (Completion::Retain, Some(input)),
                2 => (Completion::Copy, Some(input)),
                3 => (Completion::Await, Some(input)),
                _ => return Status::Invalid,
            },
        };
        if matches!(completion, Completion::Retain) && !can_retain(id) {
            return Status::Limit;
        }
        if matches!(completion, Completion::Await) {
            let ready = AWAITED.with(|slots| {
                let slots = slots.borrow();
                slots.len() < 16 && !slots.iter().any(|slot| slot.id == id)
            });
            if !ready { return Status::Limit; }
        }
        let vm = Vm::of_this_thread();
        let value = if let Some(request) = invocation {
            // SAFETY: The caller lends all argument buffers through this synchronous invocation.
            match unsafe { invoke(vm, script, request) } {
                Ok(value) => value,
                Err(status) => return status,
            }
        } else {
            let Ok(value) = run_a_classic_script(vm, script, false, None) else { return Status::Threw };
            value
        };
        let sink = ResultSink { context, emit };
        if matches!(completion, Completion::Retain) && value.is_object() {
            return retain(&sink, id, value);
        }
        if matches!(completion, Completion::Await) && value.is_object() && let Some(promise) = value.as_object().downcast::<Promise>() {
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
