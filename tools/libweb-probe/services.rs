
/// cbindgen:ignore
pub(crate) mod host {
    use super::{Exception, StorageType, Utf16String, WebIdlResult};
    use core::cell::Cell;
    use core::ffi::c_void;
    use core::ptr;

    #[repr(u32)]
    #[derive(Clone, Copy)]
    pub(crate) enum Operation {
        ReadCookie,
        WriteCookie,
        Length,
        Key,
        Get,
        Set,
        Remove,
        Clear,
        ExtensionGet,
        ExtensionSet,
        QueryActiveTab,
        OpenExtensionOptions,
        LockExclusive,
        LockShared,
        TryExclusive,
        TryShared,
        LockSteal,
        LockAbort,
        LockRelease,
        LockRetire,
        LockQuery,
    }

    #[repr(C)]
    struct Request {
        operation: Operation,
        index: u32,
        key: *const u16,
        key_length: usize,
        value: *const u16,
        value_length: usize,
        session_storage: u32,
    }

    type Text = unsafe extern "C" fn(*mut c_void, *const u16, usize) -> bool;
    type Send = unsafe extern "C" fn(&Request, *mut c_void, Text) -> i32;

    #[derive(Clone, Copy)]
    pub(crate) struct Client {
        send: Send,
        area: StorageType,
    }

    thread_local! {
        static CLIENT: Cell<Option<Send>> = const { Cell::new(None) };
    }

    /// # Safety
    /// On the initial thread supply either a null pointer or a callback
    /// that stays callable until process exit.
    /// It can call the text sink at most once synchronously, with valid, borrowed UTF-16 units.
    /// The callback cannot reenter the VM or keep borrowed data.
    // SAFETY: The experimental binding is the sole provider of this symbol.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn lb_install_services(send: Option<Send>) -> bool {
        let Some(send) = send else { return false };
        if CLIENT.get().is_some() {
            return false;
        }
        CLIENT.set(Some(send));
        true
    }

    pub(crate) fn client() -> Option<Client> {
        for_storage(StorageType::Local)
    }

    pub(crate) fn for_storage(area: StorageType) -> Option<Client> {
        CLIENT.get().map(|send| Client { send, area })
    }

    pub(crate) fn for_wrapper(wrapper: libjs_rust::api::Gc<libjs_rust::api::Object>) -> Option<Client> {
        let send = CLIENT.get()?;
        let storage = crate::bindings::interface::implementation_if_wrapper::<super::Storage>(wrapper)?;
        Some(Client { send, area: storage.storage_type })
    }

    unsafe extern "C" fn receive(context: *mut c_void, text: *const u16, len: usize) -> bool {
        // SAFETY: send lends this exclusive slot while it waits for a synchronous reply.
        let slot = unsafe { &mut *context.cast::<Option<Utf16String>>() };
        if slot.is_some() || text.is_null() || len > 5 << 20 {
            return false;
        }
        // SAFETY: the host lends the span for the duration of this callback.
        *slot = Some(Utf16String::from_utf16(unsafe { core::slice::from_raw_parts(text, len) }));
        true
    }

    impl Client {
        fn invoke(
            self,
            operation: Operation,
            index: u32,
            key: Option<&Utf16String>,
            value: Option<&Utf16String>,
        ) -> (i32, Option<Utf16String>) {
            let key = key.map(Utf16String::to_utf16).unwrap_or_default();
            let value = value.map(Utf16String::to_utf16).unwrap_or_default();
            let request = Request {
                operation, index,
                key: key.as_ptr(), key_length: key.len(),
                value: value.as_ptr(), value_length: value.len(),
                session_storage: u32::from(self.area == StorageType::Session),
            };
            let mut text: Option<Utf16String> = None;
            // SAFETY: the valid registered callback borrows the spans and output slot synchronously.
            let result = unsafe { (self.send)(&request, ptr::from_mut(&mut text).cast(), receive) };
            (result, text)
        }

        pub(crate) fn web_lock(self, operation: Operation, number: u32, name: Option<&Utf16String>, label: Option<&Utf16String>) -> Option<bool> {
            match self.invoke(operation, number, name, label) {
                (0, None) => Some(true),
                (-1, None) if matches!(operation, Operation::TryExclusive | Operation::TryShared | Operation::LockAbort) => Some(false),
                _ => None,
            }
        }

        pub(crate) fn lock_snapshot(self) -> Option<Utf16String> {
            self.send(Operation::LockQuery, 0, None, None).ok()?.1
        }

        fn send(
            self,
            operation: Operation,
            index: u32,
            key: Option<&Utf16String>,
            value: Option<&Utf16String>,
        ) -> WebIdlResult<(u32, Option<Utf16String>)> {
            let (result, text) = self.invoke(operation, index, key, value);
            let length = matches!(operation, Operation::Length);
            let optional = matches!(operation, Operation::Key | Operation::Get | Operation::ExtensionGet);
            let needs_text = optional || matches!(operation, Operation::ReadCookie | Operation::QueryActiveTab | Operation::LockQuery);
            match result {
                0..=16_384 if length && text.is_none() => Ok((result as u32, None)),
                0 if !length && text.is_some() == needs_text => Ok((0, text)),
                -1 if optional && text.is_none() => Ok((0, None)),
                -2 => Err(Exception::security_error("Storage access denied")),
                -3 => Err(Exception::Dom("QuotaExceededError", Utf16String::from_utf8("Storage quota exceeded"))),
                -4 => Err(Exception::range_error("Storage operation too large")),
                _ => Err(Exception::Dom("InvalidStateError", Utf16String::from_utf8("Storage reply failed"))),
            }
        }

        pub(crate) fn cookie(self) -> WebIdlResult<Utf16String> {
            self.send(Operation::ReadCookie, 0, None, None)?.1.ok_or_else(|| Exception::type_error("Missing cookie"))
        }

        pub(crate) fn write_cookie(self, line: &Utf16String) -> WebIdlResult<()> {
            self.send(Operation::WriteCookie, 0, None, Some(line)).map(|_| ())
        }

        pub(crate) fn length(self) -> WebIdlResult<u32> {
            Ok(self.send(Operation::Length, 0, None, None)?.0)
        }

        pub(super) fn key(self, index: u32) -> WebIdlResult<Option<Utf16String>> {
            Ok(self.send(Operation::Key, index, None, None)?.1)
        }

        pub(crate) fn get(self, name: &Utf16String) -> WebIdlResult<Option<Utf16String>> {
            Ok(self.send(Operation::Get, 0, Some(name), None)?.1)
        }

        pub(crate) fn query_active_tab(self) -> WebIdlResult<Utf16String> {
            self.send(Operation::QueryActiveTab, 0, None, None)?.1.ok_or_else(|| Exception::type_error("Missing tab list"))
        }

        pub(crate) fn open_extension_options(self) -> WebIdlResult<()> {
            self.send(Operation::OpenExtensionOptions, 0, None, None).map(|_| ())
        }

        pub(crate) fn extension_get(self, key: &Utf16String) -> WebIdlResult<Option<Utf16String>> {
            Ok(self.send(Operation::ExtensionGet, 0, Some(key), None)?.1)
        }

        pub(crate) fn extension_set(self, json: &Utf16String) -> WebIdlResult<()> {
            self.send(Operation::ExtensionSet, 0, None, Some(json)).map(|_| ())
        }

        pub(super) fn set(self, name: &Utf16String, value: &Utf16String) -> WebIdlResult<()> {
            self.send(Operation::Set, 0, Some(name), Some(value)).map(|_| ())
        }

        pub(super) fn remove(self, name: &Utf16String) -> WebIdlResult<()> {
            self.send(Operation::Remove, 0, Some(name), None).map(|_| ())
        }

        pub(super) fn clear(self) -> WebIdlResult<()> {
            self.send(Operation::Clear, 0, None, None).map(|_| ())
        }

        pub(crate) fn keys(self) -> WebIdlResult<Vec<Utf16String>> {
            let mut keys = Vec::new();
            for index in 0..self.length()? {
                if let Some(key) = self.key(index)? {
                    keys.push(key);
                }
            }
            Ok(keys)
        }
    }
}
