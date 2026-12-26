use std::arch::asm;

#[derive(Clone, Copy)]
pub(crate) struct Bounds {
    low: usize,
    top: usize,
}

impl Bounds {
    pub fn has_space(self, reserve: usize) -> bool {
        let sp: usize;
        // SAFETY: read the current stack pointer without touching memory.
        unsafe {
            #[cfg(target_arch = "x86_64")]
            asm!("mov {}, rsp", out(reg) sp, options(nomem, nostack, preserves_flags));
            #[cfg(target_arch = "aarch64")]
            asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags));
        }
        self.has_space_at(sp, reserve)
    }

    fn has_space_at(self, sp: usize, reserve: usize) -> bool {
        sp <= self.top && sp.checked_sub(self.low).is_some_and(|room| room >= reserve)
    }
}

#[cfg(target_os = "linux")]
pub fn bounds() -> Bounds {
    use std::ffi::c_void;
    unsafe extern "C" {
        safe fn pthread_self() -> usize;
        unsafe fn pthread_getattr_np(thread: usize, attr: *mut c_void) -> i32;
        unsafe fn pthread_attr_getstack(attr: *const c_void, base: *mut *mut c_void, size: *mut usize) -> i32;
        unsafe fn pthread_attr_destroy(attr: *mut c_void) -> i32;
    }

    let mut attr = [0u128; 8];
    let attr = attr.as_mut_ptr().cast();
    // SAFETY: Linux x86-64 and arm64 glibc and musl pthread_attr_t fit in
    // 128 bytes aligned to 16. The query is for the current thread.
    assert_eq!(unsafe { pthread_getattr_np(pthread_self(), attr) }, 0);
    let mut base = std::ptr::null_mut();
    let mut size = 0;
    // SAFETY: attr is initialized, and both output slots are writable.
    let result = unsafe { pthread_attr_getstack(attr, &mut base, &mut size) };
    // SAFETY: the attributes are initialized and exclusively owned here.
    assert_eq!(unsafe { pthread_attr_destroy(attr) }, 0);
    assert_eq!(result, 0);
    Bounds { low: base.addr(), top: base.addr() + size }
}

#[cfg(target_os = "macos")]
pub fn bounds() -> Bounds {
    unsafe extern "C" {
        safe fn pthread_self() -> usize;
        unsafe fn pthread_get_stackaddr_np(thread: usize) -> usize;
        unsafe fn pthread_get_stacksize_np(thread: usize) -> usize;
    }
    let current = pthread_self();
    // SAFETY: the stack address is queried only for the current thread.
    let top = unsafe { pthread_get_stackaddr_np(current) };
    // SAFETY: the thread is still active and owns this native stack.
    let size = unsafe { pthread_get_stacksize_np(current) };
    Bounds { low: top - size, top }
}

#[inline(never)]
pub fn scan(bounds: Bounds, mut visit: impl FnMut(usize)) {
    let mut cursor: usize;
    #[cfg(target_arch = "x86_64")]
    {
        let mut saved = [0usize; 6];
        // SAFETY: snapshot SysV nonvolatile registers into the exact array.
        unsafe {
            asm!(
                "mov [{out}], rbx", "mov [{out}+8], rbp", "mov [{out}+16], r12",
                "mov [{out}+24], r13", "mov [{out}+32], r14", "mov [{out}+40], r15",
                "mov {sp}, rsp",
                out = in(reg) saved.as_mut_ptr(), sp = lateout(reg) cursor,
                options(nostack, preserves_flags)
            );
        }
        for word in saved { visit(word); }
    }
    #[cfg(target_arch = "aarch64")]
    {
        let mut saved = [0usize; 20];
        // SAFETY: snapshot AAPCS64 nonvolatile registers including FP lanes.
        unsafe {
            asm!(
                "stp x19, x20, [{out}]", "stp x21, x22, [{out}, #16]",
                "stp x23, x24, [{out}, #32]", "stp x25, x26, [{out}, #48]",
                "stp x27, x28, [{out}, #64]", "stp x29, x30, [{out}, #80]",
                "stp d8, d9, [{out}, #96]", "stp d10, d11, [{out}, #112]",
                "stp d12, d13, [{out}, #128]", "stp d14, d15, [{out}, #144]",
                "mov {sp}, sp",
                out = in(reg) saved.as_mut_ptr(), sp = lateout(reg) cursor,
                options(nostack, preserves_flags)
            );
        }
        for word in saved { visit(word); }
    }
    assert!(bounds.has_space_at(cursor, 0), "collection outside the original native stack");
    while cursor + size_of::<usize>() <= bounds.top {
        let word: usize;
        // SAFETY: between this frame and the pre-sandbox stack top on this
        // thread. Read padding as machine words, never as Rust references.
        unsafe {
            #[cfg(target_arch = "x86_64")]
            asm!("mov {}, [{}]", out(reg) word, in(reg) cursor, options(nostack, readonly, preserves_flags));
            #[cfg(target_arch = "aarch64")]
            asm!("ldr {}, [{}]", out(reg) word, in(reg) cursor, options(nostack, readonly, preserves_flags));
        }
        visit(word);
        cursor += size_of::<usize>();
    }
}

#[cfg(test)]
mod tests {
    use super::Bounds;

    #[test]
    fn native_stack_grows_toward_lower_addresses() {
        let bounds = Bounds { low: 1024, top: 8192 };
        assert!(bounds.has_space_at(4096, 3072));
        assert!(!bounds.has_space_at(4095, 3072));
        assert!(!bounds.has_space_at(1023, 0));
        assert!(!bounds.has_space_at(8193, 0));
        assert!(!bounds.has_space_at(4096, usize::MAX));
    }
}
