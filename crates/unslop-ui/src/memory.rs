//! Self-process working-set trimming (zero external process access).

/// Hint the OS to reclaim unused resident pages from *this* process only.
#[cfg(windows)]
pub fn trim_working_set() {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn SetProcessWorkingSetSizeEx(
            process: Handle,
            min_size: usize,
            max_size: usize,
            flags: u32,
        ) -> i32;
    }
    // SAFETY: GetCurrentProcess returns the pseudo-handle for this process only.
    // Passing usize::MAX for both bounds asks Windows to trim the working set.
    unsafe {
        let _ = SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}
