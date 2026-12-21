//! Window-only fallback for a stale LCU UX state. No process access or hooks.
#[cfg(windows)]
pub fn minimize_if_visible() {
    use std::ffi::{c_char, c_void};
    type Hwnd = *mut c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowA(class: *const c_char, title: *const c_char) -> Hwnd;
        fn IsWindowVisible(window: Hwnd) -> i32;
        fn IsIconic(window: Hwnd) -> i32;
        fn ShowWindowAsync(window: Hwnd, command: i32) -> i32;
    }
    const SW_SHOWMINNOACTIVE: i32 = 7;
    // SAFETY: Both strings are static and NUL-terminated. Use the opaque HWND
    // immediately, never dereference or cache it. Never match by title alone.
    unsafe {
        let hwnd = FindWindowA(c"RCLIENT".as_ptr(), c"League of Legends".as_ptr());
        if !hwnd.is_null() && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
            ShowWindowAsync(hwnd, SW_SHOWMINNOACTIVE);
        }
    }
}

#[cfg(not(windows))]
pub fn minimize_if_visible() {}
