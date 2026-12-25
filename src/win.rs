//! Small hand-written Win32 layer: show / hide, position, work area, rounded clipping, autostart, sound.
//! Without a window (tests, other systems) every call does nothing.

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Area { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }

#[cfg(windows)]
mod imp {
    use super::Area;
    use std::sync::atomic::{AtomicIsize, Ordering};

    static HWND: AtomicIsize = AtomicIsize::new(0);

    #[repr(C)]
    struct MonInfo { size: u32, monitor: Area, work: Area, flags: u32 }

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: unsafe extern "system" fn(isize, isize) -> i32, l: isize) -> i32;
        fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
        fn GetWindowTextW(h: isize, s: *mut u16, n: i32) -> i32;
        fn ShowWindow(h: isize, cmd: i32) -> i32;
        fn ShowWindowAsync(h: isize, cmd: i32) -> i32;
        fn SetWindowPos(h: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn GetWindowRect(h: isize, r: *mut Area) -> i32;
        fn MonitorFromRect(r: *const Area, flags: u32) -> isize;
        fn GetMonitorInfoW(m: isize, i: *mut MonInfo) -> i32;
        fn SetWindowRgn(h: isize, rgn: isize, redraw: i32) -> i32;
        fn SystemParametersInfoW(action: u32, p: u32, out: *mut i32, ini: u32) -> i32;
        fn GetSystemMetrics(i: i32) -> i32;
        fn MessageBeep(kind: u32) -> i32;
        fn GetAsyncKeyState(vk: i32) -> i16;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateRectRgn(l: i32, t: i32, r: i32, b: i32) -> isize;
        fn CreateRoundRectRgn(l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> isize;
        fn CombineRgn(dst: isize, a: isize, b: isize, mode: i32) -> i32;
        fn DeleteObject(o: isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcessId() -> u32;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn RegSetKeyValueW(key: isize, sub: *const u16, name: *const u16, kind: u32, data: *const u16, bytes: u32) -> i32;
        fn RegDeleteKeyValueW(key: isize, sub: *const u16, name: *const u16) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
    fn hwnd() -> isize { HWND.load(Ordering::SeqCst) }

    unsafe extern "system" fn pick(h: isize, title: isize) -> i32 {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == GetCurrentProcessId() {
            let mut buf = [0u16; 64];
            let n = GetWindowTextW(h, buf.as_mut_ptr(), 64).max(0) as usize;
            if String::from_utf16_lossy(&buf[..n]) == "my-todo-widget" && title == 0 {
                HWND.store(h, Ordering::SeqCst);
                return 0;
            }
        }
        1
    }
    pub fn find_window() -> bool {
        if hwnd() == 0 { unsafe { EnumWindows(pick, 0); } }
        hwnd() != 0
    }
    /// Safe to call from any thread; never takes keyboard focus and never blocks.
    pub fn show_async() { if hwnd() != 0 { unsafe { ShowWindowAsync(hwnd(), 8); } } } // SW_SHOWNA
    pub fn hide() { if hwnd() != 0 { unsafe { ShowWindow(hwnd(), 0); } } }
    pub fn rect() -> Option<Area> {
        let mut r = Area::default();
        if hwnd() != 0 && unsafe { GetWindowRect(hwnd(), &mut r) } != 0 { Some(r) } else { None }
    }
    pub fn move_to(x: i32, y: i32) {
        // NOSIZE | NOZORDER | NOACTIVATE
        if hwnd() != 0 { unsafe { SetWindowPos(hwnd(), 0, x, y, 0, 0, 0x0001 | 0x0004 | 0x0010); } }
    }
    /// Usable area (without the taskbar) of the monitor nearest to `r`.
    pub fn work_area(r: Area) -> Option<Area> {
        if hwnd() == 0 { return None; }
        let mut i = MonInfo { size: std::mem::size_of::<MonInfo>() as u32, monitor: Area::default(), work: Area::default(), flags: 0 };
        let ok = unsafe { GetMonitorInfoW(MonitorFromRect(&r, 2), &mut i) };
        if ok != 0 { Some(i.work) } else { None }
    }
    /// Clips the window to a rounded card of w x h pixels, further limited to `limit` (window coordinates).
    /// w or h of 0 makes the whole window invisible.
    pub fn clip(w: i32, h: i32, diameter: i32, limit: Area) {
        if hwnd() == 0 { return; }
        unsafe {
            let rgn = if w > 0 && h > 0 { CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter) } else { CreateRectRgn(0, 0, 0, 0) };
            let lim = CreateRectRgn(limit.l, limit.t, limit.r, limit.b);
            CombineRgn(rgn, rgn, lim, 1); // RGN_AND
            DeleteObject(lim);
            if SetWindowRgn(hwnd(), rgn, 1) == 0 { DeleteObject(rgn); } // on success Windows owns it
        }
    }
    pub fn animations_enabled() -> bool {
        let mut on = 1i32;
        unsafe { SystemParametersInfoW(0x1042, 0, &mut on, 0); } // SPI_GETCLIENTAREAANIMATION
        on != 0
    }
    pub fn remote_session() -> bool { unsafe { GetSystemMetrics(0x1000) != 0 } }
    pub fn beep() { unsafe { MessageBeep(0x40); } }
    /// Is the primary mouse button physically held? (Also true during a Windows window move.)
    pub fn button_down() -> bool {
        unsafe { GetAsyncKeyState(if GetSystemMetrics(23) != 0 { 2 } else { 1 }) < 0 }
    }
    pub fn set_autostart(on: bool) {
        let key = (0x8000_0001u32 as i32) as isize; // HKEY_CURRENT_USER
        let sub = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = wide("my-todo-widget");
        if on {
            if let Ok(exe) = std::env::current_exe() {
                let val = wide(&format!("\"{}\" --hidden", exe.display()));
                unsafe { RegSetKeyValueW(key, sub.as_ptr(), name.as_ptr(), 1, val.as_ptr(), (val.len() * 2) as u32); }
            }
        } else {
            unsafe { RegDeleteKeyValueW(key, sub.as_ptr(), name.as_ptr()); }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Area;
    pub fn find_window() -> bool { false }
    pub fn show_async() {}
    pub fn hide() {}
    pub fn rect() -> Option<Area> { None }
    pub fn move_to(_x: i32, _y: i32) {}
    pub fn work_area(_r: Area) -> Option<Area> { None }
    pub fn clip(_w: i32, _h: i32, _d: i32, _limit: Area) {}
    pub fn animations_enabled() -> bool { true }
    pub fn remote_session() -> bool { false }
    pub fn beep() {}
    pub fn button_down() -> bool { false }
    pub fn set_autostart(_on: bool) {}
}
pub use imp::*;
