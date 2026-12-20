#![windows_subsystem = "windows"]

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const VERSION: &str = env!("CARGO_PKG_VERSION");
// Where "Feedback" opens (the user's own browser, only when they click it).
// Point this at your own issue tracker / form if you move the project.
const FEEDBACK_URL: &str = "https://github.com/kimaro-sadori/my-todo-widget/issues/new";
// What "Share app link" copies to the clipboard (nothing is sent anywhere). Same repository as FEEDBACK_URL.
// If your download page is a different link, change it here.
const SHARE_URL: &str = "https://github.com/kimaro-sadori/my-todo-widget/releases/latest";

// Background presets (first = original white).
const BG_PRESETS: [[u8; 3]; 8] = [
    [255, 255, 255], [255, 247, 230], [226, 247, 238], [224, 238, 255],
    [238, 232, 255], [255, 232, 240], [38, 42, 56], [24, 24, 28],
];

/// Text/line colours that stay readable on light or dark backgrounds.
#[derive(Clone, Copy)]
struct Pal { ink: Color32, muted: Color32, line: Color32, field: Color32, ring: Color32, faint: Color32, dark: bool }
fn make_pal(dark: bool) -> Pal {
    if dark {
        Pal { ink: Color32::from_rgb(236, 238, 244), muted: Color32::from_rgb(160, 166, 182), line: Color32::from_rgb(76, 80, 96),
              field: Color32::from_rgb(48, 52, 66), ring: Color32::from_rgb(120, 126, 146), faint: Color32::from_rgb(98, 104, 122), dark }
    } else {
        Pal { ink: Color32::from_rgb(28, 30, 38), muted: Color32::from_rgb(150, 155, 168), line: Color32::from_rgb(226, 229, 236),
              field: Color32::from_rgb(244, 246, 250), ring: Color32::from_rgb(190, 196, 210), faint: Color32::from_rgb(200, 204, 214), dark }
    }
}
fn lum(c: [u8; 3]) -> f32 { (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0 }
fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let t = s.trim().trim_start_matches('#');
    if t.len() != 6 || !t.is_ascii() { return None; }
    let v = u32::from_str_radix(t, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}
const W: f32 = 270.0; // fixed width, height follows the tasks

// Accent colours everyone can pick from Settings.
const PALETTE: [Color32; 6] = [
    Color32::from_rgb(70, 110, 255),  // Ocean
    Color32::from_rgb(139, 92, 246),  // Violet
    Color32::from_rgb(236, 84, 150),  // Rose
    Color32::from_rgb(16, 185, 160),  // Mint
    Color32::from_rgb(255, 122, 69),  // Sunset
    Color32::from_rgb(71, 77, 94),    // Graphite
];

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
fn tint(c: Color32) -> Color32 { mix(c, Color32::WHITE, 0.88) }
fn safe_clamp(v: f32, min: f32, max: f32) -> f32 { if max < min { min } else { v.clamp(min, max) } }

// ---------------- config ----------------
#[derive(Serialize, Deserialize, Clone)]
struct Sub {
    id: u64,
    text: String,
    #[serde(default)]
    done: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Task {
    id: u64,
    text: String,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    subs: Vec<Sub>, // old config files have no subtasks: they load fine
    #[serde(skip)]
    open: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Config {
    #[serde(default = "default_pos_x")]
    pos_x: f32,
    #[serde(default = "default_pos_y")]
    pos_y: f32,
    #[serde(default = "default_margin")]
    margin: f32,
    alpha: u8,
    shortcut: String,
    autostart: bool,
    accent: usize,
    bg_mode: u8, // 0 = original, 1 = colour, 2 = image
    bg_color: [u8; 3],
    tasks: Vec<Task>,
    next_id: u64,
    hidden: Vec<u64>, // ids of tasks / subtasks whose text is hidden (visual privacy only)
}

fn default_pos_x() -> f32 { -1.0 }
fn default_pos_y() -> f32 { 12.0 }
fn default_margin() -> f32 { 12.0 }

impl Default for Config {
    fn default() -> Self {
        Self { pos_x: default_pos_x(), pos_y: default_pos_y(), margin: default_margin(), alpha: 235, shortcut: "Ctrl+Shift+T".into(), autostart: true, accent: 0, bg_mode: 0, bg_color: [255, 255, 255], tasks: vec![], next_id: 1, hidden: vec![] }
    }
}

fn data_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("my-todo-widget")
}
/// A path for display / copying without the Windows user name:
/// C:\Users\<name>\AppData\Roaming\x -> %APPDATA%\x  (the real path is still what the app uses).
fn private_path(p: &std::path::Path) -> String {
    for (base, var) in [(dirs::config_dir(), "%APPDATA%"), (dirs::home_dir(), "%USERPROFILE%")] {
        if let Some(b) = base {
            if let Ok(rest) = p.strip_prefix(&b) {
                let rest = rest.display().to_string();
                return if rest.is_empty() { var.to_string() } else { format!("{var}{}{rest}", std::path::MAIN_SEPARATOR) };
            }
        }
    }
    p.display().to_string()
}
fn config_path() -> PathBuf { data_dir().join("config.json") }
fn bg_path() -> PathBuf { data_dir().join("background.jpg") }
fn load_config() -> Config {
    let p = config_path();
    if let Ok(s) = std::fs::read_to_string(&p) {
        match serde_json::from_str::<Config>(&s) {
            Ok(c) => return c,
            // unreadable file: keep a copy so tasks are never silently lost
            Err(_) => { let _ = std::fs::copy(&p, p.with_extension("json.bak")); }
        }
    }
    Config::default()
}
fn save_config(c: &Config) {
    let p = config_path();
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(s) = serde_json::to_string_pretty(c) {
        // write to a temp file first so a crash can never leave a half-written list
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

// ---------------- single instance ----------------
// Only one copy runs. Launching the exe again does not start a second copy: it tells
// the running one to show itself (so a double-click always shows the widget).
static SHOW_EV: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
mod single {
    use core::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attr: *const c_void, owner: i32, name: *const u16) -> isize;
        fn CreateEventW(attr: *const c_void, manual: i32, initial: i32, name: *const u16) -> isize;
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> isize;
        fn SetEvent(h: isize) -> i32;
        fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        fn GetLastError() -> u32;
    }
    fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
    const MUTEX: &str = "Local\\my-todo-widget-single-instance";
    const EVENT: &str = "Local\\my-todo-widget-show";

    /// true => another copy is running; it has been asked to show itself.
    pub fn already_running() -> bool {
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, w(MUTEX).as_ptr());
            if h != 0 && GetLastError() == 183 {
                // ERROR_ALREADY_EXISTS; 0x0002 = EVENT_MODIFY_STATE
                let ev = OpenEventW(0x0002, 0, w(EVENT).as_ptr());
                if ev != 0 { SetEvent(ev); }
                return true;
            }
            false
        }
    }
    pub fn create_show_event() -> isize {
        unsafe { CreateEventW(std::ptr::null(), 0, 0, w(EVENT).as_ptr()) }
    }
    /// Blocks until another launch asks this copy to show itself.
    pub fn wait_show(h: isize) -> bool {
        h != 0 && unsafe { WaitForSingleObject(h, 0xFFFF_FFFF) == 0 }
    }
}
#[cfg(not(windows))]
mod single {
    pub fn already_running() -> bool { false }
    pub fn create_show_event() -> isize { 0 }
    pub fn wait_show(_h: isize) -> bool { false }
}

// ---------------- global shortcut ----------------
// ONE key combination (modifiers + one key, e.g. Ctrl+Shift+R) registered with Windows through
// RegisterHotKey. There is no keyboard hook and no polling: Windows itself notifies us when exactly
// that combination is pressed, so no other key is ever seen, delayed or swallowed and typing in
// Notepad, Chrome, etc. is never affected.
// The combination is recorded from the key events the widget's own window receives while its
// shortcut box is in "recording" mode.

const NAMES: &[(u8, &str)] = &[
    (0x20, "Space"),
    (0x0D, "Enter"), (0x09, "Tab"), (0x08, "Backspace"), (0x25, "Left"), (0x26, "Up"),
    (0x27, "Right"), (0x28, "Down"), (0xBA, "Semicolon"), (0xBB, "Equals"), (0xBC, "Comma"),
    (0xBD, "Minus"), (0xBE, "Period"), (0xBF, "Slash"), (0xC0, "Backtick"), (0xDB, "LBracket"),
    (0xDC, "Backslash"), (0xDD, "RBracket"), (0xDE, "Quote"),
    (0x1B, "Esc"), (0x2E, "Delete"), (0x2D, "Insert"), (0x24, "Home"), (0x23, "End"), (0x21, "PageUp"), (0x22, "PageDown"),
];

fn vk_name(vk: u8) -> String {
    if let Some((_, n)) = NAMES.iter().find(|(k, _)| *k == vk) {
        n.to_string()
    } else if (0x41..=0x5A).contains(&vk) || (0x30..=0x39).contains(&vk) {
        (vk as char).to_string()
    } else if (0x70..=0x7B).contains(&vk) {
        format!("F{}", vk - 0x6F)
    } else {
        format!("Key{}", vk)
    }
}

fn vk_from_name(n: &str) -> Option<u8> {
    let l = n.trim().to_lowercase();
    if let Some((k, _)) = NAMES.iter().find(|(_, nm)| nm.to_lowercase() == l) {
        return Some(*k);
    }
    if l.len() == 1 {
        let c = l.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() { return Some(c as u8); }
    }
    if let Some(num) = l.strip_prefix('f').and_then(|x| x.parse::<u8>().ok()) {
        if (1..=12).contains(&num) { return Some(0x6F + num); }
    }
    l.strip_prefix("key").and_then(|x| x.parse::<u8>().ok())
}

/// Shift / Ctrl / Alt / Win virtual-key codes: never valid as the "main" key of a combination.
fn is_modifier_vk(vk: u8) -> bool { matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) }

/// The key combination that shows / hides the widget.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Combo { ctrl: bool, shift: bool, alt: bool, vk: u8 }

// RegisterHotKey modifier flags
const MOD_ALT: u32 = 0x1;
const MOD_CONTROL: u32 = 0x2;
const MOD_SHIFT: u32 = 0x4;

impl Combo {
    fn mods(&self) -> u32 {
        (if self.alt { MOD_ALT } else { 0 }) | (if self.ctrl { MOD_CONTROL } else { 0 }) | (if self.shift { MOD_SHIFT } else { 0 })
    }
    /// "Ctrl+Shift+R" (this is the text stored in config.json)
    fn fmt(&self) -> String {
        let mut p: Vec<String> = vec![];
        if self.ctrl { p.push("Ctrl".into()); }
        if self.shift { p.push("Shift".into()); }
        if self.alt { p.push("Alt".into()); }
        p.push(vk_name(self.vk));
        p.join("+")
    }
    fn parse(s: &str) -> Option<Combo> {
        let (mut ctrl, mut shift, mut alt) = (false, false, false);
        let mut key: Option<u8> = None;
        for t in s.split('+') {
            let t = t.trim();
            if t.is_empty() { continue; }
            match t.to_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "shift" => shift = true,
                "alt" => alt = true,
                _ => {
                    if key.is_some() { return None; } // two normal keys (an old "tap, tap" sequence) is not supported
                    key = Some(vk_from_name(t)?);
                }
            }
        }
        let vk = key?;
        if is_modifier_vk(vk) { return None; }
        Some(Combo { ctrl, shift, alt, vk })
    }
}

/// The combination stored in the config, or None if it is missing / from an older version
/// (sequences, Win key, bare keys...) / no longer allowed. The caller then uses the default.
fn combo_from_config(s: &str) -> Option<Combo> {
    Combo::parse(s).filter(|c| validate_combo(c).is_ok())
}

/// Rejects combinations that would interfere with typing or that Windows / most apps already use.
fn validate_combo(c: &Combo) -> Result<(), String> {
    let name = c.fmt();
    if !c.ctrl && !c.alt {
        return Err("Include Ctrl or Alt, for example Ctrl+Shift+R. A shortcut without them would also fire while you type.".into());
    }
    let reserved: [(bool, bool, bool, u8, &str); 8] = [
        (false, false, true, 0x09, "Alt+Tab switches windows"),
        (false, false, true, 0x73, "Alt+F4 closes windows"),
        (false, false, true, 0x1B, "Alt+Esc switches windows"),
        (true, false, false, 0x1B, "Ctrl+Esc opens the Start menu"),
        (true, true, false, 0x1B, "Ctrl+Shift+Esc opens Task Manager"),
        (true, false, true, 0x2E, "Ctrl+Alt+Del is handled by Windows"),
        (true, false, false, 0x20, "Ctrl+Space is used by input methods"),
        (false, false, true, 0x20, "Alt+Space opens the window menu"),
    ];
    for (ctrl, shift, alt, vk, why) in reserved {
        if (c.ctrl, c.shift, c.alt, c.vk) == (ctrl, shift, alt, vk) {
            return Err(format!("{name} is taken: {why}. Pick another."));
        }
    }
    if c.ctrl && !c.shift && !c.alt && b"CVXZYASPFNOW".contains(&c.vk) {
        return Err(format!("{name} is used by almost every app (copy, paste, undo, save...). Pick another."));
    }
    Ok(())
}

/// egui key -> Windows virtual-key code (letters, digits, F1-F12, and the common named / punctuation keys).
fn key_to_vk(k: egui::Key) -> Option<u8> {
    use egui::Key as K;
    const MAP: &[(egui::Key, u8)] = &[
        (K::A, b'A'), (K::B, b'B'), (K::C, b'C'), (K::D, b'D'), (K::E, b'E'), (K::F, b'F'), (K::G, b'G'),
        (K::H, b'H'), (K::I, b'I'), (K::J, b'J'), (K::K, b'K'), (K::L, b'L'), (K::M, b'M'), (K::N, b'N'),
        (K::O, b'O'), (K::P, b'P'), (K::Q, b'Q'), (K::R, b'R'), (K::S, b'S'), (K::T, b'T'), (K::U, b'U'),
        (K::V, b'V'), (K::W, b'W'), (K::X, b'X'), (K::Y, b'Y'), (K::Z, b'Z'),
        (K::Num0, b'0'), (K::Num1, b'1'), (K::Num2, b'2'), (K::Num3, b'3'), (K::Num4, b'4'),
        (K::Num5, b'5'), (K::Num6, b'6'), (K::Num7, b'7'), (K::Num8, b'8'), (K::Num9, b'9'),
        (K::F1, 0x70), (K::F2, 0x71), (K::F3, 0x72), (K::F4, 0x73), (K::F5, 0x74), (K::F6, 0x75),
        (K::F7, 0x76), (K::F8, 0x77), (K::F9, 0x78), (K::F10, 0x79), (K::F11, 0x7A), (K::F12, 0x7B),
        (K::Space, 0x20), (K::Enter, 0x0D), (K::Tab, 0x09), (K::Backspace, 0x08),
        (K::ArrowLeft, 0x25), (K::ArrowUp, 0x26), (K::ArrowRight, 0x27), (K::ArrowDown, 0x28),
        (K::Home, 0x24), (K::End, 0x23), (K::PageUp, 0x21), (K::PageDown, 0x22),
        (K::Insert, 0x2D), (K::Delete, 0x2E), (K::Escape, 0x1B),
        (K::Semicolon, 0xBA), (K::Equals, 0xBB), (K::Comma, 0xBC), (K::Minus, 0xBD), (K::Period, 0xBE),
        (K::Slash, 0xBF), (K::Backtick, 0xC0), (K::OpenBracket, 0xDB), (K::Backslash, 0xDC),
        (K::CloseBracket, 0xDD), (K::Quote, 0xDE),
    ];
    MAP.iter().find(|(key, _)| *key == k).map(|(_, vk)| *vk)
}

/// Flags shared with the background threads (the hotkey thread and the "second launch" thread).
#[derive(Default)]
struct Shared {
    toggle: bool, // the registered combination was pressed
    show: bool,   // the exe was started a second time: show the widget
}

/// RegisterHotKey lives on its own thread: WM_HOTKEY is delivered to the thread that registered it,
/// and that thread sleeps in GetMessage (0 % CPU) until Windows reports our combination.
#[cfg(windows)]
mod hotkey {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    #[repr(C)]
    struct Msg { hwnd: isize, message: u32, wparam: usize, lparam: isize, time: u32, pt_x: i32, pt_y: i32 }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: isize, id: i32, mods: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: isize, id: i32) -> i32;
        fn GetMessageW(m: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
        fn PeekMessageW(m: *mut Msg, hwnd: isize, min: u32, max: u32, remove: u32) -> i32;
        fn PostThreadMessageW(tid: u32, msg: u32, w: usize, l: isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn GetLastError() -> u32;
    }

    const HOTKEY_ID: i32 = 0x4D54;
    const MOD_NOREPEAT: u32 = 0x4000; // holding the keys down fires once, not repeatedly
    const WM_HOTKEY: u32 = 0x0312;
    const CMD_SET: u32 = 0x8001;   // WM_APP + 1: wparam = modifiers, lparam = virtual key
    const CMD_CLEAR: u32 = 0x8002; // WM_APP + 2
    const CMD_QUIT: u32 = 0x8003;  // WM_APP + 3
    const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

    pub struct Hotkey { tid: u32, replies: Receiver<Result<(), u32>> }

    impl Hotkey {
        pub fn start(shared: Arc<Mutex<Shared>>, ctx: egui::Context) -> Option<Hotkey> {
            let (ready_tx, ready_rx) = channel::<u32>();
            let (reply_tx, replies) = channel::<Result<(), u32>>();
            std::thread::spawn(move || unsafe {
                let mut m: Msg = std::mem::zeroed();
                PeekMessageW(&mut m, 0, 0, 0, 0); // makes sure this thread has a message queue
                let _ = ready_tx.send(GetCurrentThreadId());
                let mut registered = false;
                while GetMessageW(&mut m, 0, 0, 0) > 0 {
                    match m.message {
                        WM_HOTKEY if m.wparam == HOTKEY_ID as usize => {
                            if let Ok(mut s) = shared.lock() { s.toggle = true; }
                            ctx.request_repaint();
                        }
                        CMD_SET => {
                            if registered { UnregisterHotKey(0, HOTKEY_ID); }
                            registered = RegisterHotKey(0, HOTKEY_ID, m.wparam as u32 | MOD_NOREPEAT, m.lparam as u32) != 0;
                            let _ = reply_tx.send(if registered { Ok(()) } else { Err(GetLastError()) });
                        }
                        CMD_CLEAR => {
                            if registered { UnregisterHotKey(0, HOTKEY_ID); registered = false; }
                            let _ = reply_tx.send(Ok(()));
                        }
                        CMD_QUIT => break,
                        _ => {}
                    }
                }
                if registered { UnregisterHotKey(0, HOTKEY_ID); }
            });
            let tid = ready_rx.recv_timeout(Duration::from_secs(2)).ok()?;
            Some(Hotkey { tid, replies })
        }

        fn call(&self, msg: u32, w: usize, l: isize) -> Result<(), String> {
            while self.replies.try_recv().is_ok() {} // drop anything stale
            if unsafe { PostThreadMessageW(self.tid, msg, w, l) } == 0 {
                return Err("The shortcut service is not running.".into());
            }
            match self.replies.recv_timeout(Duration::from_secs(2)) {
                Ok(Ok(())) => Ok(()),
                Ok(Err(ERROR_HOTKEY_ALREADY_REGISTERED)) => Err("already used by another program".into()),
                Ok(Err(code)) => Err(format!("Windows refused it (error {code})")),
                Err(_) => Err("no answer from Windows".into()),
            }
        }

        /// Registers `c` globally (replacing the previous registration).
        pub fn set(&self, c: &Combo) -> Result<(), String> {
            self.call(CMD_SET, c.mods() as usize, c.vk as isize)
        }
        /// Releases the registration (used while a new combination is being recorded).
        pub fn clear(&self) { let _ = self.call(CMD_CLEAR, 0, 0); }
    }

    impl Drop for Hotkey {
        fn drop(&mut self) { unsafe { PostThreadMessageW(self.tid, CMD_QUIT, 0, 0); } }
    }
}
#[cfg(not(windows))]
mod hotkey {
    use super::*;
    pub struct Hotkey;
    impl Hotkey {
        pub fn start(_s: Arc<Mutex<Shared>>, _c: egui::Context) -> Option<Hotkey> { Some(Hotkey) }
        pub fn set(&self, _c: &Combo) -> Result<(), String> { Ok(()) }
        pub fn clear(&self) {}
    }
}

// ---------------- autostart ----------------
#[cfg(windows)]
fn set_autostart(on: bool) {
    use std::os::windows::process::CommandExt;
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut c = std::process::Command::new("reg");
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let val = format!("\"{}\" --hidden", exe.display());
            c.arg("add").arg(key).arg("/v").arg("my-todo-widget").arg("/t").arg("REG_SZ")
                .arg("/d").arg(val.as_str()).arg("/f");
        } else {
            return;
        }
    } else {
        c.arg("delete").arg(key).arg("/v").arg("my-todo-widget").arg("/f");
    }
    c.creation_flags(0x08000000);
    let _ = c.output();
}
#[cfg(not(windows))]
fn set_autostart(_on: bool) {}

// ---------------- small Windows helpers ----------------
#[cfg(windows)]
fn spawn_hidden(mut c: std::process::Command) -> Option<std::process::Child> {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x08000000); // CREATE_NO_WINDOW
    c.spawn().ok()
}
#[cfg(not(windows))]
fn spawn_hidden(mut c: std::process::Command) -> Option<std::process::Child> { c.spawn().ok() }

fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler").arg(url);
        spawn_hidden(c);
    }
    #[cfg(not(windows))]
    { let _ = url; }
}
fn open_folder(p: &std::path::Path) {
    #[cfg(windows)]
    { let _ = std::fs::create_dir_all(p); let _ = std::process::Command::new("explorer").arg(p).spawn(); }
    #[cfg(not(windows))]
    { let _ = p; }
}

/// Native "open file" dialog through the PowerShell that ships with Windows (no extra dependency).
fn pick_image_async(out: Arc<Mutex<Option<PathBuf>>>, busy: Arc<AtomicBool>, ctx: egui::Context) {
    busy.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; \
                $f=New-Object System.Windows.Forms.Form; $f.TopMost=$true; \
                $d=New-Object System.Windows.Forms.OpenFileDialog; $d.Title='Choose a background image'; \
                $d.Filter='Images|*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp|All files|*.*'; \
                if($d.ShowDialog($f) -eq 'OK'){[Console]::Out.Write($d.FileName)}";
            let mut c = std::process::Command::new("powershell");
            c.args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", script]);
            c.stdout(std::process::Stdio::piped());
            if let Some(child) = spawn_hidden(c) {
                if let Ok(o) = child.wait_with_output() {
                    let t = String::from_utf8_lossy(&o.stdout).trim_matches(|ch: char| ch == '\u{feff}' || ch.is_whitespace()).to_string();
                    if !t.is_empty() { *out.lock().unwrap() = Some(PathBuf::from(t)); }
                }
            }
        }
        #[cfg(not(windows))]
        { let _ = &out; }
        busy.store(false, Ordering::SeqCst);
        ctx.request_repaint();
    });
}

/// Shrinks the chosen picture and stores it next to the settings (a few hundred KB at most).
fn import_bg(src: &std::path::Path) -> Result<(), String> {
    let img = image::open(src).map_err(|_| "Unsupported or damaged image".to_string())?;
    let rgb = img.thumbnail(720, 1000).to_rgb8();
    let dir = data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("background.tmp.jpg");
    rgb.save_with_format(&tmp, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, bg_path()).map_err(|e| e.to_string())
}

fn load_bg(ctx: &egui::Context) -> Option<(egui::TextureHandle, f32, bool)> {
    let img = image::open(bg_path()).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 { return None; }
    let (mut sum, mut n) = (0f64, 0f64);
    for (i, p) in img.pixels().enumerate() {
        if i % 7 == 0 { sum += 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64; n += 1.0; }
    }
    let dark = sum / n.max(1.0) / 255.0 < 0.5;
    let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some((ctx.load_texture("bg", ci, egui::TextureOptions::LINEAR), w as f32 / h as f32, dark))
}

fn installed_uninstaller() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join("unins000.exe");
    p.exists().then_some(p)
}

/// Portable copy: remove the startup entry and (optionally) only the files this app created.
fn portable_cleanup(delete_data: bool) {
    set_autostart(false);
    if delete_data {
        let d = data_dir();
        for f in ["config.json", "config.json.bak", "config.json.tmp", "background.jpg", "background.tmp.jpg"] {
            let _ = std::fs::remove_file(d.join(f));
        }
        let _ = std::fs::remove_dir(&d); // only succeeds when empty: unrelated files are never touched
    }
}

// ---------------- painted widgets ----------------
fn round_check(ui: &mut egui::Ui, accent: Color32, done_t: f32, pal: Pal, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.12);
    let c = rect.center();
    let r = size * 0.4;
    let k = size / 20.0;
    let p = ui.painter();
    if done_t < 1.0 {
        if hv > 0.0 { p.circle_filled(c, r, mix(if pal.dark { Color32::from_rgb(40, 44, 58) } else { Color32::WHITE }, tint_for(accent, pal), hv)); }
        p.circle_stroke(c, r, Stroke::new(1.5_f32, mix(pal.ring, accent, hv)));
    }
    if done_t > 0.0 {
        p.circle_filled(c, r * done_t, accent);
        if done_t > 0.4 {
            let a = (((done_t - 0.4) / 0.6) * 255.0) as u8;
            let s = Stroke::new(1.8_f32 * k, Color32::from_rgba_unmultiplied(255, 255, 255, a));
            p.line_segment([c + Vec2::new(-3.5, 0.0) * k, c + Vec2::new(-1.0, 2.8) * k], s);
            p.line_segment([c + Vec2::new(-1.0, 2.8) * k, c + Vec2::new(3.8, -2.8) * k], s);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn tint_for(accent: Color32, pal: Pal) -> Color32 {
    if pal.dark { mix(accent, Color32::BLACK, 0.65) } else { tint(accent) }
}

fn x_button(ui: &mut egui::Ui, pal: Pal, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.12);
    let col = mix(pal.faint, Color32::from_rgb(226, 80, 80), hv);
    let c = rect.center();
    let d = size * 0.22;
    let s = Stroke::new(1.5_f32, col);
    ui.painter().line_segment([c + Vec2::new(-d, -d), c + Vec2::new(d, d)], s);
    ui.painter().line_segment([c + Vec2::new(-d, d), c + Vec2::new(d, -d)], s);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Subtle chevron (down = collapsed, up = expanded) with a tiny "done/total" when subtasks exist.
fn arrow_button(ui: &mut egui::Ui, accent: Color32, pal: Pal, open_t: f32, counts: Option<(usize, usize)>) -> egui::Response {
    let w = if counts.is_some() { 32.0 } else { 18.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::click());
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.12);
    let col = mix(pal.muted, accent, hv.max(open_t * 0.6));
    let p = ui.painter();
    let c = Pos2::new(rect.right() - 9.0, rect.center().y);
    let th = std::f32::consts::PI * open_t;
    let (sn, cs) = th.sin_cos();
    let rot = |v: Vec2| Vec2::new(v.x * cs - v.y * sn, v.x * sn + v.y * cs);
    let a = c + rot(Vec2::new(-4.0, -2.0));
    let b = c + rot(Vec2::new(0.0, 2.0));
    let d = c + rot(Vec2::new(4.0, -2.0));
    let st = Stroke::new(1.5_f32, col);
    p.line_segment([a, b], st);
    p.line_segment([b, d], st);
    if let Some((done, total)) = counts {
        p.text(Pos2::new(rect.left() + 2.0, rect.center().y), egui::Align2::LEFT_CENTER,
               format!("{done}/{total}"), egui::FontId::proportional(10.0), col);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Small "+" shown only while the task row is hovered (tasks that have no subtasks yet).
fn plus_button(ui: &mut egui::Ui, accent: Color32, pal: Pal, hv_t: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::click());
    if hv_t > 0.02 {
        let own = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.12);
        let col = mix(pal.muted, accent, own).gamma_multiply(hv_t);
        let c = rect.center();
        let st = Stroke::new(1.5_f32, col);
        ui.painter().line_segment([c + Vec2::new(-4.0, 0.0), c + Vec2::new(4.0, 0.0)], st);
        ui.painter().line_segment([c + Vec2::new(0.0, -4.0), c + Vec2::new(0.0, 4.0)], st);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn gear_at(ui: &mut egui::Ui, rect: Rect, active: bool, accent: Color32, pal: Pal) -> egui::Response {
    let resp = ui.interact(rect, ui.id().with("gear"), Sense::click());
    let col = if active || resp.hovered() { accent } else { pal.muted };
    let c = rect.center();
    let p = ui.painter();
    for (dy, kx) in [(-4.5f32, -2.5f32), (0.0, 3.0), (4.5, -1.0)] {
        p.line_segment([c + Vec2::new(-6.0, dy), c + Vec2::new(6.0, dy)], Stroke::new(1.3_f32, col));
        p.circle_filled(c + Vec2::new(kx, dy), 2.1, col);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Faint "+ label" line with a small circled plus (aligned with the check circles).
fn plus_link(ui: &mut egui::Ui, label: &str, size: f32, accent: Color32, pal: Pal) -> egui::Response {
    let font = egui::FontId::proportional(size);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), pal.muted);
    let icon = 20.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(icon + 8.0 + galley.size().x, 20.0), Sense::click());
    // hidden until the mouse is over this row (its space is always reserved, so nothing moves)
    let strip = Rect::from_min_max(rect.min, Pos2::new(ui.max_rect().right().max(rect.right()), rect.max.y));
    let vis = ui.ctx().animate_bool_with_time(resp.id.with("vis"), ui.rect_contains_pointer(strip), 0.12);
    if vis < 0.01 { return resp; }
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.12);
    let col = mix(pal.muted, accent, hv).gamma_multiply(vis);
    let c = Pos2::new(rect.left() + icon / 2.0, rect.center().y);
    let p = ui.painter();
    p.circle_stroke(c, 7.0, Stroke::new(1.3_f32, col));
    p.line_segment([c + Vec2::new(-3.0, 0.0), c + Vec2::new(3.0, 0.0)], Stroke::new(1.3_f32, col));
    p.line_segment([c + Vec2::new(0.0, -3.0), c + Vec2::new(0.0, 3.0)], Stroke::new(1.3_f32, col));
    p.text(Pos2::new(rect.left() + icon + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, label, font, col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Fixed scrollbar in the card's LEFT margin. egui's own bar slides sideways while it fades in / out
/// (for example when subtasks expand), so that one is hidden and this one is drawn instead:
/// it never changes position. Returns the new scroll offset while the bar is being dragged.
fn left_bar<R>(ui: &mut egui::Ui, out: &egui::scroll_area::ScrollAreaOutput<R>, id: &str, edge: f32, accent: Color32, pal: Pal) -> Option<f32> {
    let view = out.inner_rect;
    let over = out.content_size.y - view.height();
    if over <= 1.0 { return None; }
    let track = Rect::from_min_max(Pos2::new(view.left() - edge - 6.0, view.top() + 1.0), Pos2::new(view.left() - edge, view.bottom() - 1.0));
    let tid = ui.id().with(id);
    let resp = ui.interact(track, tid, Sense::drag());
    let hv = ui.ctx().animate_bool_with_time(tid.with("hv"), resp.hovered() || resp.dragged(), 0.1);
    let th = (view.height() / out.content_size.y * track.height()).clamp(24.0_f32.min(track.height()), track.height());
    let room = track.height() - th;
    let top = track.top() + (out.state.offset.y / over).clamp(0.0, 1.0) * room;
    let w = 2.0 + 4.0 * hv;
    ui.painter().rect_filled(Rect::from_min_size(Pos2::new(track.left(), top), Vec2::new(w, th)), w / 2.0,
        mix(pal.faint, accent, hv).gamma_multiply(0.6 + 0.4 * hv));
    if resp.dragged() && room > 0.5 {
        Some((out.state.offset.y + resp.drag_delta().y * over / room).clamp(0.0, over))
    } else { None }
}

/// Small eye: `open` 1 = wide open, 0 = closed (a lid arc with lashes).
fn eye_icon(p: &egui::Painter, c: Pos2, open: f32, col: Color32) {
    let open = open.clamp(0.0, 1.0);
    let st = Stroke::new(1.3_f32, col);
    let (hw, hh, sag) = (6.5_f32, 4.5 * open, 2.2 * (1.0 - open));
    let curve = |sign: f32| -> Vec<Pos2> {
        (0..=12).map(|k| {
            let t = k as f32 / 12.0;
            let bell = 1.0 - (2.0 * t - 1.0).powi(2);
            Pos2::new(c.x - hw + 2.0 * hw * t, c.y - 1.0 + sag * bell + sign * hh * bell)
        }).collect()
    };
    p.add(egui::Shape::line(curve(-1.0), st));
    if open > 0.05 { p.add(egui::Shape::line(curve(1.0), st)); }
    if open > 0.4 { p.circle_filled(Pos2::new(c.x, c.y - 1.0), 1.9 * open, col); }
    if open < 0.6 { // lashes on the closed lid
        let a = (1.0 - open).clamp(0.0, 1.0);
        for dx in [-3.5_f32, 0.0, 3.5] {
            let bell = 1.0 - (dx / hw).powi(2);
            let y = c.y - 1.0 + sag * bell;
            p.line_segment([Pos2::new(c.x + dx, y), Pos2::new(c.x + dx * 1.15, y + 2.4 * a)], st);
        }
    }
}

/// Drag handle just left of a row: two small vertical arrows (↑ ↓), shown only while the row is hovered.
fn drag_handle(ui: &mut egui::Ui, id: egui::Id, center: Pos2, row_hv: f32, active: bool, accent: Color32, pal: Pal) -> egui::Response {
    let resp = ui.interact(Rect::from_center_size(center, Vec2::new(9.0, 22.0)), id, Sense::drag());
    let on = resp.hovered() || active;
    let h = ui.ctx().animate_bool_with_time(id.with("hv"), on, 0.1);
    let vis = ui.ctx().animate_value_with_time(id.with("vis"), if on { 1.0 } else { row_hv.clamp(0.0, 1.0) }, 0.1);
    if vis > 0.02 {
        let st = Stroke::new(1.2_f32, mix(pal.muted, accent, h).gamma_multiply(vis));
        for s in [-1.0_f32, 1.0] { // s = -1: the up arrow (left), s = +1: the down arrow (right)
            let x = center + Vec2::new(-s * 2.5, 0.0);
            ui.painter().line_segment([x + Vec2::new(0.0, -3.0), x + Vec2::new(0.0, 3.0)], st);
            ui.painter().line_segment([x + Vec2::new(-1.8, s * 1.2), x + Vec2::new(0.0, s * 3.0)], st);
            ui.painter().line_segment([x + Vec2::new(1.8, s * 1.2), x + Vec2::new(0.0, s * 3.0)], st);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::ResizeVertical)
}

/// The row being dragged, following the mouse vertically.
fn paint_ghost(ctx: &egui::Context, text: &str, rect: Rect, accent: Color32, pal: Pal) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag_ghost")));
    p.rect(rect, 8.0, if pal.dark { Color32::from_rgb(48, 52, 66) } else { Color32::WHITE }, Stroke::new(1.0_f32, accent));
    let mut job = egui::text::LayoutJob::simple(text.to_string(), egui::FontId::proportional(13.0), pal.ink, (rect.width() - 16.0).max(10.0));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    p.galley(Pos2::new(rect.left() + 8.0, rect.center().y - g.size().y / 2.0), g, pal.ink);
}

/// Moves one element inside a list (used for drag-and-drop ordering).
fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from < v.len() && to < v.len() && from != to {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Which list element is being dragged by its handle.
#[derive(Clone, Copy, PartialEq)]
enum Drag { Task(u64), Sub(u64, u64) }

#[derive(PartialEq, Clone, Copy)]
enum Ev { None, Enter, Esc, Blur }

/// Compact input + Add button. Enter confirms, Esc cancels.
fn input_row(ui: &mut egui::Ui, buf: &mut String, id: &str, hint: &str, focus: &mut bool) -> Ev {
    let mut ev = Ev::None;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(buf)
                .id(egui::Id::new(id))
                .hint_text(hint)
                .desired_width((ui.available_width() - 54.0).max(40.0)),
        );
        if *focus { r.request_focus(); *focus = false; }
        let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if (r.has_focus() || r.lost_focus()) && esc { ev = Ev::Esc; }
        else if r.lost_focus() && enter { ev = Ev::Enter; }
        else if ui.button("Add").clicked() { ev = Ev::Enter; }
        else if r.lost_focus() && buf.trim().is_empty() { ev = Ev::Blur; }
    });
    ev
}

/// Inline editor used to rename a task / subtask. Enter or click-away saves, Esc cancels.
fn edit_field(ui: &mut egui::Ui, buf: &mut String, id: egui::Id, width: f32, focus: &mut bool) -> Ev {
    let r = ui.add(egui::TextEdit::singleline(buf).id(id).desired_width(width));
    if *focus { r.request_focus(); *focus = false; }
    let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
    if (r.has_focus() || r.lost_focus()) && esc { Ev::Esc }
    else if r.lost_focus() && enter { Ev::Enter }
    else if r.lost_focus() { Ev::Blur }
    else { Ev::None }
}

fn apply_theme(ctx: &egui::Context, accent: Color32, dark: bool) {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = accent;
    v.widgets.inactive.rounding = 8.0.into();
    v.widgets.hovered.rounding = 8.0.into();
    v.widgets.active.rounding = 8.0.into();
    ctx.set_visuals(v);
}

fn rounded_poly(rect: Rect, r: f32) -> Vec<Pos2> {
    let mut pts = vec![];
    let n = 8;
    let corners = [
        (rect.right() - r, rect.top() + r, -90.0f32),
        (rect.right() - r, rect.bottom() - r, 0.0),
        (rect.left() + r, rect.bottom() - r, 90.0),
        (rect.left() + r, rect.top() + r, 180.0),
    ];
    for (cx, cy, start) in corners {
        for i in 0..=n {
            let a = (start + 90.0 * i as f32 / n as f32).to_radians();
            pts.push(Pos2::new(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts
}

/// Picture clipped to the rounded card ("cover" crop) plus a veil so text stays readable.
fn bg_image_shape(rect: Rect, tex: egui::TextureId, aspect: f32, alpha: u8, veil: Color32) -> egui::Shape {
    let pts = rounded_poly(rect, 14.0);
    let ra = rect.width() / rect.height().max(1.0);
    let (u0, u1, v0, v1) = if aspect > ra {
        let w = ra / aspect;
        ((1.0 - w) / 2.0, (1.0 + w) / 2.0, 0.0, 1.0)
    } else {
        let h = aspect / ra;
        (0.0, 1.0, (1.0 - h) / 2.0, (1.0 + h) / 2.0)
    };
    let uv = |p: Pos2| Pos2::new(
        u0 + (p.x - rect.left()) / rect.width() * (u1 - u0),
        v0 + (p.y - rect.top()) / rect.height().max(1.0) * (v1 - v0),
    );
    let col = Color32::from_white_alpha(alpha);
    let mut mesh = egui::epaint::Mesh::with_texture(tex);
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.center(), uv: uv(rect.center()), color: col });
    for p in &pts { mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv: uv(*p), color: col }); }
    let n = pts.len() as u32;
    for i in 0..n { mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]); }
    let veil_a = Color32::from_rgba_unmultiplied(veil.r(), veil.g(), veil.b(), (veil.a() as f32 * alpha as f32 / 255.0) as u8);
    egui::Shape::Vec(vec![egui::Shape::mesh(mesh), egui::Shape::convex_polygon(pts, veil_a, Stroke::NONE)])
}

// ---------------- app ----------------
struct TodoApp {
    cfg: Config,
    shared: Arc<Mutex<Shared>>,
    new_task: String,
    show_settings: bool,
    recording: bool,
    rec_error: Option<String>,
    visible: bool,
    applied_visible: Option<bool>,
    needs_save: bool,
    // global shortcut (RegisterHotKey)
    hotkey: Option<hotkey::Hotkey>,
    combo: Combo,                // the saved combination (what config.json holds)
    hk_error: Option<String>,    // Windows refused to register `combo` (e.g. another program owns it)
    hk_retries: u32,
    hk_retry_at: f64,
    now_t: f64,                  // egui time of the current frame
    // layout / startup
    chrome_h: f32,               // card height that is not the task list (margins...), measured
    frames: u32,
    stable: u32,                 // consecutive frames with the window already at its wanted size
    ready: bool,                 // first correctly sized frame reached: nothing is drawn before this
    card_h: f32,                 // height of the visible card (animated); the window may be taller while subtasks animate
    win_prev: f32,               // window height wanted on the previous frame
    win_moved: f64,              // last time that wanted height changed
    settle_until: f64,           // keep repainting until then (after a window resize)
    sent_h: f32,                 // last window height requested (avoids repeating the same resize command)
    sent_n: u32,                 // frames since it was requested
    sa_want: f32,                // task list height wanted on the previous frame (the list is sized by this, not by the window)
    sa_want_cfg: bool,           // show_settings state that sa_want was measured in
    win_h: f32,                  // window height actually requested (the card plus a little spare room)
    unhov_since: f64,            // since when the pointer has been off the card (0 = it is on the card)
    set_prev: bool,              // the settings panel was open on the previous frame
    share_until: f64,            // "Download link copied!" is shown until this time
    hold_h: f32,                 // window height kept while subtasks collapse, so the window shrinks once at the end
    measured: bool,              // the card has been laid out at least once (even if it starts hidden)
    add_prev: bool,              // the "new task" input was open on the previous frame
    snap_until: f64,             // until this time the list keeps the input row in view
    last_n: usize,               // number of tasks on the previous frame
    last_mon_y: f32,
    // scrollbars (drawn by left_bar) and drag & drop
    task_bar_off: Option<f32>,
    set_bar_off: Option<f32>,
    drag: Option<Drag>,
    drop_to: Option<usize>,      // final index the dragged row would take if released now
    want_h: f32,
    expected: Option<Pos2>,
    last_pos: Pos2,
    still: u32,
    pos_dirty: bool,
    grace: f64,
    // quick add / edit
    adding_task: bool,
    add_dismissed: bool,
    focus_add: bool,
    adding_sub: Option<u64>,
    sub_buf: String,
    focus_sub: bool,
    editing: Option<(u64, Option<u64>)>,
    edit_buf: String,
    focus_edit: bool,
    // background
    bg_tex: Option<egui::TextureHandle>,
    bg_aspect: f32,
    bg_dark: bool,
    bg_error: Option<String>,
    hex_buf: String,
    pick: Arc<Mutex<Option<PathBuf>>>,
    picking: Arc<AtomicBool>,
    // settings extras
    show_about: bool,
    uninstall_step: u8,
    applied_theme: Option<(usize, bool)>,
    hover_row: Option<u64>,
    shortcut_saved: bool,
}

/// A task that has subtasks is done exactly when all of its subtasks are done.
/// (A task without subtasks keeps whatever state it has.)
fn sync_parent(t: &mut Task) {
    if !t.subs.is_empty() { t.done = t.subs.iter().all(|s| s.done); }
}

/// What the widget's own window saw while the shortcut box was recording.
enum Rec { Nothing, Cancel, Problem(String), Got(Combo) }

impl TodoApp {
    fn new(cc: &eframe::CreationContext<'_>, cfg: Config, start_hidden: bool) -> Self {
        Self::with_ctx(&cc.egui_ctx, cfg, start_hidden)
    }

    fn with_ctx(egui_ctx: &egui::Context, mut cfg: Config, start_hidden: bool) -> Self {
        // the saved shortcut; an unreadable / old-style one (tap sequences, bare keys...) falls back to the default
        let mut needs_save = false;
        let combo = combo_from_config(&cfg.shortcut).unwrap_or_else(|| {
            let d = Combo::parse("Ctrl+Shift+T").unwrap();
            cfg.shortcut = d.fmt();
            needs_save = true;
            d
        });
        cfg.accent = cfg.accent.min(PALETTE.len() - 1);
        for t in cfg.tasks.iter_mut() { // make older saved lists consistent
            let d = t.done;
            sync_parent(t);
            if t.done != d { needs_save = true; }
        }
        let shared = Arc::new(Mutex::new(Shared::default()));
        // register the saved combination with Windows (this runs at every start, including after a Windows restart)
        let hotkey = hotkey::Hotkey::start(shared.clone(), egui_ctx.clone());
        let hk_error = match &hotkey {
            Some(h) => h.set(&combo).err(),
            None => Some("The shortcut service could not start.".into()),
        };
        {
            // a second launch of the exe asks this copy to show itself
            let (sh, cx) = (shared.clone(), egui_ctx.clone());
            let ev = SHOW_EV.load(Ordering::Relaxed);
            std::thread::spawn(move || {
                while single::wait_show(ev) {
                    sh.lock().unwrap().show = true;
                    cx.request_repaint();
                }
            });
        }
        let (mut bg_tex, mut bg_aspect, mut bg_dark) = (None, 1.0, false);
        if cfg.bg_mode == 2 {
            match load_bg(egui_ctx) {
                Some((t, a, d)) => { bg_tex = Some(t); bg_aspect = a; bg_dark = d; }
                None => cfg.bg_mode = 0, // picture missing: fall back to the original look
            }
        }
        let hex_buf = format!("#{:02X}{:02X}{:02X}", cfg.bg_color[0], cfg.bg_color[1], cfg.bg_color[2]);
        Self {
            cfg, shared, new_task: String::new(), show_settings: false, recording: false, rec_error: None,
            visible: !start_hidden, applied_visible: None, needs_save,
            hotkey, combo, hk_error, hk_retries: 0, hk_retry_at: 0.0, now_t: 0.0,
            chrome_h: 20.0, frames: 0, stable: 0, ready: false, card_h: 120.0, win_prev: 0.0, win_moved: 0.0, settle_until: 0.0, sent_h: 0.0, sent_n: 0, sa_want: 0.0, sa_want_cfg: false, share_until: 0.0, win_h: 0.0, unhov_since: 0.0, set_prev: false, hold_h: 0.0, measured: false, add_prev: false, snap_until: 0.0, last_n: 0, last_mon_y: 0.0,
            task_bar_off: None, set_bar_off: None, drag: None, drop_to: None,
            want_h: 120.0, expected: None, last_pos: Pos2::ZERO, still: 0, pos_dirty: false, grace: 0.0,
            adding_task: false, add_dismissed: false, focus_add: false,
            adding_sub: None, sub_buf: String::new(), focus_sub: false,
            editing: None, edit_buf: String::new(), focus_edit: false,
            bg_tex, bg_aspect, bg_dark, bg_error: None, hex_buf,
            pick: Arc::new(Mutex::new(None)), picking: Arc::new(AtomicBool::new(false)),
            show_about: false, uninstall_step: 0, applied_theme: None, hover_row: None, shortcut_saved: false,
        }
    }

    fn is_dark(&self) -> bool {
        match self.cfg.bg_mode {
            1 => lum(self.cfg.bg_color) < 0.5,
            2 => self.bg_dark,
            _ => false,
        }
    }

    fn next_id(&mut self) -> u64 { let id = self.cfg.next_id; self.cfg.next_id += 1; id }

    fn add_task(&mut self) {
        let t = self.new_task.trim().to_string();
        if t.is_empty() { return; }
        let id = self.next_id();
        self.cfg.tasks.push(Task { id, text: t, done: false, subs: vec![], open: false });
        self.new_task.clear();
        self.needs_save = true;
    }

    fn add_sub(&mut self, tid: u64) {
        let t = self.sub_buf.trim().to_string();
        if t.is_empty() { return; }
        let id = self.next_id();
        if let Some(task) = self.cfg.tasks.iter_mut().find(|x| x.id == tid) {
            task.subs.push(Sub { id, text: t, done: false });
            sync_parent(task); // a new open subtask reopens the parent
            self.needs_save = true;
        }
        self.sub_buf.clear();
    }

    /// (Re)registers the saved combination with Windows. On failure the reason is kept in `hk_error`
    /// and registration is retried a few times in the background (e.g. a program that started
    /// earlier at logon and briefly owned the same keys).
    fn register_saved(&mut self) {
        self.hk_error = match &self.hotkey {
            Some(h) => h.set(&self.combo).err(),
            None => Some("The shortcut service could not start.".into()),
        };
        if self.hk_error.is_some() { self.hk_retry_at = self.now_t + 5.0; }
    }

    fn set_recording(&mut self, on: bool) {
        if on {
            // release the live shortcut so pressing the old combination again is recorded, not executed
            if let Some(h) = &self.hotkey { h.clear(); }
            self.shortcut_saved = false;
        } else if self.recording {
            self.register_saved(); // cancelled / closed: the saved shortcut is active again
        }
        self.recording = on;
        self.rec_error = None;
    }

    /// Reads the first key combination pressed in this window while recording.
    fn poll_recording(&self, ctx: &egui::Context) -> Rec {
        ctx.input(|i| {
            for ev in &i.events {
                let (key, m) = match ev {
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => (*key, *modifiers),
                    // egui turns Ctrl+C / X / V into these instead of key events
                    egui::Event::Copy => (egui::Key::C, i.modifiers),
                    egui::Event::Cut => (egui::Key::X, i.modifiers),
                    egui::Event::Paste(_) => (egui::Key::V, i.modifiers),
                    _ => continue,
                };
                if key == egui::Key::Escape && !(m.ctrl || m.alt || m.shift) { return Rec::Cancel; }
                return match key_to_vk(key) {
                    Some(vk) if !is_modifier_vk(vk) => Rec::Got(Combo { ctrl: m.ctrl, shift: m.shift, alt: m.alt, vk }),
                    _ => Rec::Problem("That key can't be used. Try a letter, number or F-key together with Ctrl or Alt.".into()),
                };
            }
            Rec::Nothing
        })
    }

    fn finish_edit(&mut self, save: bool) {
        if let Some((tid, sid)) = self.editing.take() {
            let t = self.edit_buf.trim().to_string();
            if save && !t.is_empty() {
                if let Some(task) = self.cfg.tasks.iter_mut().find(|x| x.id == tid) {
                    match sid {
                        None => task.text = t,
                        Some(sid) => if let Some(sub) = task.subs.iter_mut().find(|x| x.id == sid) { sub.text = t },
                    }
                    self.needs_save = true;
                }
            }
        }
    }

    fn pick_bg_color(&mut self, c: [u8; 3]) {
        self.cfg.bg_color = c;
        self.cfg.bg_mode = 1;
        self.hex_buf = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        self.bg_error = None;
        self.needs_save = true;
    }

    fn pick_bg_color_keep_text(&mut self, c: [u8; 3]) {
        self.cfg.bg_color = c;
        self.cfg.bg_mode = 1;
        self.bg_error = None;
        self.needs_save = true;
    }

    fn reset_bg(&mut self) {
        self.cfg.bg_mode = 0;
        self.cfg.bg_color = [255, 255, 255];
        self.hex_buf = "#FFFFFF".into();
        self.bg_tex = None;
        self.bg_error = None;
        let _ = std::fs::remove_file(bg_path());
        self.needs_save = true;
    }
}

impl TodoApp {
    /// Fingerprint of everything that changes the card's layout. If it differs between the start and the end of a frame,
    /// the state was changed AFTER the panel had been drawn (a click, add, delete, expand, Settings...), so the frame on
    /// screen is stale and the next one must be drawn immediately instead of waiting for the idle timer.
    fn layout_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for t in &self.cfg.tasks {
            (t.id, t.done, t.open, t.subs.len(), t.text.len()).hash(&mut h);
            for x in &t.subs { (x.id, x.done, x.text.len()).hash(&mut h); }
        }
        self.cfg.hidden.len().hash(&mut h);
        (self.show_settings, self.show_about, self.uninstall_step, self.adding_task, self.add_dismissed, self.adding_sub, self.editing).hash(&mut h);
        (self.visible, self.recording, self.drag.is_some(), self.cfg.bg_mode, self.cfg.accent, self.cfg.alpha, self.cfg.margin.to_bits(), self.cfg.bg_color).hash(&mut h);
        h.finish()
    }
}

impl eframe::App for TodoApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.step(ctx);
    }
}

impl TodoApp {
    fn step(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let sig_start = self.layout_sig();
        self.now_t = now;
        let accent = PALETTE[self.cfg.accent.min(PALETTE.len() - 1)];
        let dark = self.is_dark();
        let pal = make_pal(dark);
        if self.applied_theme != Some((self.cfg.accent, dark)) {
            apply_theme(ctx, accent, dark);
            self.applied_theme = Some((self.cfg.accent, dark));
        }

        // a picture chosen in the file dialog
        if let Some(path) = self.pick.lock().unwrap().take() {
            match import_bg(&path) {
                Ok(()) => match load_bg(ctx) {
                    Some((t, a, d)) => {
                        self.bg_tex = Some(t);
                        self.bg_aspect = a;
                        self.bg_dark = d;
                        self.cfg.bg_mode = 2;
                        self.bg_error = None;
                        self.needs_save = true;
                    }
                    None => self.bg_error = Some("Could not load that image".into()),
                },
                Err(e) => self.bg_error = Some(e),
            }
        }
        let picking = self.picking.load(Ordering::SeqCst);

        // events from the global shortcut (Windows) and from a second launch of the exe
        let (toggled, show_now) = {
            let mut s = self.shared.lock().unwrap();
            let r = (s.toggle, s.show);
            s.toggle = false;
            s.show = false;
            r
        };
        if show_now { self.visible = true; }
        if toggled && !self.recording { self.visible = !self.visible; }

        // recording a new shortcut: the keys are read from this window only (nothing global is listening)
        if self.recording {
            match self.poll_recording(ctx) {
                Rec::Nothing => {}
                Rec::Cancel => self.set_recording(false), // Esc: the saved shortcut stays
                Rec::Problem(e) => self.rec_error = Some(e),
                Rec::Got(c) => match validate_combo(&c) {
                    Err(e) => self.rec_error = Some(e),
                    Ok(()) => match self.hotkey.as_ref().map(|h| h.set(&c)) {
                        Some(Ok(())) => {
                            // registered with Windows: save it right away so it survives restarts
                            self.combo = c;
                            self.cfg.shortcut = c.fmt();
                            save_config(&self.cfg);
                            self.recording = false;
                            self.rec_error = None;
                            self.hk_error = None;
                            self.hk_retries = 0;
                            self.shortcut_saved = true;
                        }
                        Some(Err(why)) => self.rec_error = Some(format!("{} is {}. Try another.", c.fmt(), why)),
                        None => self.rec_error = Some("The shortcut service could not start.".into()),
                    },
                },
            }
        }
        // the saved shortcut could not be registered (another program owns it): keep retrying for a while
        if self.hk_error.is_some() && !self.recording && self.hk_retries < 24 && now >= self.hk_retry_at {
            self.hk_retries += 1;
            self.register_saved();
        }

        // hidden = transparent + click-through (app keeps running); never grabs keyboard focus by itself
        if self.applied_visible != Some(self.visible) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(!self.visible));
            if !self.visible {
                self.show_settings = false;
                if self.recording { self.set_recording(false); }
            }
            self.applied_visible = Some(self.visible);
        }
        let fade = ctx.animate_bool_with_time(egui::Id::new("vis"), self.visible, 0.16);
        let fade_vis = fade;
        let fade = if self.ready { fade } else { 0.0 }; // laid out and measured, but not shown until correctly sized

        // settings close the instant the mouse leaves the widget
        // (kept open only while recording a shortcut, typing in a focused field, or choosing a picture)
        let hovered = self.visible && ctx.input(|i| i.pointer.hover_pos()).is_some();
        let typing = ctx.wants_keyboard_input() && ctx.input(|i| i.focused);
        if self.show_settings && !hovered && !self.recording && !typing && !picking {
            self.show_settings = false;
        }
        if !self.show_settings { self.uninstall_step = 0; self.set_prev = false; }

        // actions collected while drawing, applied afterwards
        let mut act_toggle: Option<usize> = None;
        let mut act_open: Option<usize> = None;
        let mut act_remove: Option<usize> = None;
        let mut act_add_sub: Option<usize> = None;
        let mut new_hover: Option<u64> = None;
        let mut act_sub_toggle: Option<(usize, usize)> = None;
        let mut act_sub_remove: Option<(usize, usize)> = None;
        let mut act_start_edit: Option<(u64, Option<u64>)> = None;
        let mut edit_ev = Ev::None;
        let mut sub_ev = Ev::None;
        let mut add_ev = Ev::None;
        let mut act_hide: Option<u64> = None; // task / subtask id whose text hide-state toggles
        let mut act_quit = false;
        let mut act_uninstall: Option<bool> = None; // Some(delete_data) for the portable copy
        let mut act_uninstall_installed = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                if fade_vis <= 0.001 && self.measured { return; }
                ui.set_opacity(fade);
                ui.style_mut().interaction.selectable_labels = false;
                let panel = ui.max_rect();

                // drag from anywhere on the card
                let bg = ui.interact(panel, ui.id().with("bg"), Sense::drag());
                if bg.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                let use_img = self.cfg.bg_mode == 2 && self.bg_tex.is_some();
                let base = if self.cfg.bg_mode == 1 {
                    Color32::from_rgb(self.cfg.bg_color[0], self.cfg.bg_color[1], self.cfg.bg_color[2])
                } else { Color32::WHITE };
                let card = if use_img {
                    Color32::TRANSPARENT
                } else {
                    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), self.cfg.alpha)
                };
                let mut sa_h = 0.0_f32; // visible height of the task list as drawn this frame
                let mut view_h_full = 0.0_f32; // height with the opening subtasks fully revealed
                let mut collapse_any = false;
                let mut view_h = 0.0_f32; // height the task list WANTS (independent of the current window size)
                let img_slot = ui.painter().add(egui::Shape::Noop);
                let fr = egui::Frame::none()
                    .fill(card)
                    .stroke(Stroke::new(1.0_f32, pal.line))
                    .rounding(14.0)
                    .inner_margin(egui::Margin { left: 14.0, right: 14.0, top: 10.0, bottom: 10.0 })
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let mon_y = ctx.input(|i| i.viewport().monitor_size).map_or(800.0, |m| m.y);
                        if (mon_y - self.last_mon_y).abs() > 0.5 { self.last_mon_y = mon_y; ctx.request_repaint(); }

                        // ---- settings ----
                        let opening_settings = self.show_settings && !self.set_prev; // first frame after it was opened
                        self.set_prev = self.show_settings;
                        if opening_settings { self.set_bar_off = None; }
                        if self.show_settings {
                            ui.add_space(24.0);
                            egui::Frame::none().fill(pal.field).rounding(10.0).inner_margin(10.0).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                let mut sa = egui::ScrollArea::vertical()
                                    .id_salt("settings_scroll")
                                    .max_height((mon_y * 0.7 - 40.0).max(220.0))
                                    .auto_shrink([false, true])
                                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
                                if opening_settings { sa = sa.vertical_scroll_offset(0.0); } // always start at "Transparency"
                                else if let Some(o) = self.set_bar_off { sa = sa.vertical_scroll_offset(o); }
                                let sout = sa.show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(egui::RichText::new("Transparency").size(12.0).color(pal.muted));
                                    let mut pct = self.cfg.alpha as f32 / 255.0 * 100.0;
                                    if ui.add(egui::Slider::new(&mut pct, 15.0..=100.0).suffix("%")).changed() {
                                        self.cfg.alpha = (pct * 2.55) as u8;
                                        self.needs_save = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new("Screen edge margin").size(12.0).color(pal.muted));
                                    if ui.add(egui::Slider::new(&mut self.cfg.margin, 0.0..=80.0).suffix(" px")).changed() {
                                        self.needs_save = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new("Task color").size(12.0).color(pal.muted));
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        for (i, col) in PALETTE.iter().enumerate() {
                                            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                                            let hv = ctx.animate_bool_with_time(resp.id.with("sw"), resp.hovered(), 0.1);
                                            let sel = i == self.cfg.accent;
                                            let r = if sel { 6.0 } else { 7.0 + hv * 1.5 };
                                            ui.painter().circle_filled(rect.center(), r, *col);
                                            if sel { ui.painter().circle_stroke(rect.center(), 9.0, Stroke::new(1.5_f32, *col)); }
                                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                                self.cfg.accent = i;
                                                self.needs_save = true;
                                            }
                                        }
                                    });

                                    // ---- background ----
                                    ui.add_space(6.0);
                                    ui.label(egui::RichText::new("Background").size(12.0).color(pal.muted));
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        for c in BG_PRESETS.iter() {
                                            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                                            let sel = self.cfg.bg_mode == 1 && self.cfg.bg_color == *c || (self.cfg.bg_mode == 0 && *c == [255, 255, 255]);
                                            ui.painter().circle_filled(rect.center(), 8.0, Color32::from_rgb(c[0], c[1], c[2]));
                                            ui.painter().circle_stroke(rect.center(), 8.0, Stroke::new(1.0_f32, pal.ring));
                                            if sel { ui.painter().circle_stroke(rect.center(), 10.0, Stroke::new(1.5_f32, accent)); }
                                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                                if *c == [255, 255, 255] { self.reset_bg(); } else { self.pick_bg_color(*c); }
                                            }
                                        }
                                    });
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let r = ui.add(egui::TextEdit::singleline(&mut self.hex_buf).hint_text("#RRGGBB").desired_width(68.0));
                                        if r.changed() {
                                            if let Some(c) = parse_hex(&self.hex_buf) { self.pick_bg_color_keep_text(c); }
                                        }
                                        if ui.add_enabled(!picking, egui::Button::new(if picking { "Choosing…" } else { "Image…" })).clicked() {
                                            pick_image_async(self.pick.clone(), self.picking.clone(), ctx.clone());
                                        }
                                        if ui.button("Reset").clicked() { self.reset_bg(); }
                                    });
                                    if let Some(e) = &self.bg_error {
                                        ui.label(egui::RichText::new(e).size(11.0).color(Color32::from_rgb(226, 80, 80)));
                                    }

                                    ui.add_space(6.0);
                                    ui.label(egui::RichText::new("Show / hide shortcut").size(12.0).color(pal.muted));
                                    let label = if self.recording {
                                        // live preview of the modifiers currently held in this window
                                        let m = ctx.input(|i| i.modifiers);
                                        let mut held: Vec<&str> = vec![];
                                        if m.ctrl { held.push("Ctrl"); }
                                        if m.shift { held.push("Shift"); }
                                        if m.alt { held.push("Alt"); }
                                        if held.is_empty() { "Press your shortcut…".to_string() } else { format!("{}+…", held.join("+")) }
                                    } else { self.cfg.shortcut.clone() };
                                    let btn = egui::Button::new(
                                        egui::RichText::new(label).size(13.0).color(if self.recording { accent } else { pal.ink }),
                                    )
                                    .fill(if pal.dark { Color32::from_rgb(36, 39, 50) } else { Color32::WHITE })
                                    .stroke(Stroke::new(1.0_f32, if self.recording { accent } else { pal.line }))
                                    .min_size(Vec2::new(ui.available_width(), 28.0));
                                    let btn_resp = ui.add(btn);
                                    if btn_resp.clicked() {
                                        let on = !self.recording;
                                        self.set_recording(on);
                                        // keep Enter / Space from re-pressing the focused button while keys are being recorded
                                        btn_resp.surrender_focus();
                                    }
                                    if let Some(e) = &self.rec_error {
                                        ui.label(egui::RichText::new(e).size(11.0).color(Color32::from_rgb(226, 80, 80)));
                                    } else if let (false, Some(e)) = (self.recording, &self.hk_error) {
                                        ui.label(egui::RichText::new(format!("{} is not active: {}. Pick another shortcut.", self.cfg.shortcut, e)).size(11.0).color(Color32::from_rgb(226, 80, 80)));
                                    } else {
                                        let (msg, col) = if self.recording {
                                            ("Press your keys now, e.g. Ctrl+Shift+R. Esc cancels.", pal.muted)
                                        } else if self.shortcut_saved {
                                            ("Saved. It works everywhere, right now.", accent)
                                        } else {
                                            ("Click the box, then press your shortcut.", pal.faint)
                                        };
                                        ui.label(egui::RichText::new(msg).size(11.0).color(col));
                                    }
                                    ui.add_space(4.0);
                                    if ui.checkbox(&mut self.cfg.autostart, "Start with Windows").changed() {
                                        set_autostart(self.cfg.autostart);
                                        self.needs_save = true;
                                    }

                                    // ---- about / feedback / quit / uninstall / share ----
                                    ui.add_space(6.0);
                                    ui.separator();
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if ui.selectable_label(self.show_about, "About").clicked() { self.show_about = !self.show_about; }
                                        if ui.button("Feedback").clicked() {
                                            open_url(&format!("{FEEDBACK_URL}?title=Feedback&body=My+Todo+Widget+v{VERSION}%0A%0A"));
                                        }
                                        if ui.button("Quit app").clicked() { act_quit = true; }
                                    });
                                    if self.uninstall_step == 0 {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if ui.button("Uninstall…").clicked() { self.uninstall_step = 1; }
                                            if ui.button("Share app link").on_hover_text("Copy the download link to share My Todo Widget").clicked() {
                                                ctx.copy_text(SHARE_URL.to_string());
                                                self.share_until = now + 2.5;
                                            }
                                            if now < self.share_until {
                                                ui.label(egui::RichText::new("Download link copied!").size(11.0).color(pal.muted));
                                                ctx.request_repaint_after(Duration::from_millis(((self.share_until - now).max(0.0) * 1000.0) as u64 + 30));
                                            }
                                        });
                                    } else if installed_uninstaller().is_some() {
                                        ui.label(egui::RichText::new("Uninstall My Todo Widget? The uninstaller will ask whether to keep your tasks and settings.").size(11.0).color(pal.ink));
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if ui.button("Uninstall").clicked() { act_uninstall_installed = true; }
                                            if ui.button("Cancel").clicked() { self.uninstall_step = 0; }
                                        });
                                    } else {
                                        ui.label(egui::RichText::new("Remove the startup entry and close the app. What about your tasks and settings?").size(11.0).color(pal.ink));
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if ui.button("Keep data").clicked() { act_uninstall = Some(false); }
                                            if ui.button("Delete data").clicked() { act_uninstall = Some(true); }
                                            if ui.button("Cancel").clicked() { self.uninstall_step = 0; }
                                        });
                                        ui.label(egui::RichText::new("Portable copy: afterwards just delete the .exe file.").size(11.0).color(pal.faint));
                                    }
                                    if self.show_about {
                                        ui.add_space(4.0);
                                        ui.label(egui::RichText::new(format!("My Todo Widget  v{VERSION}")).size(12.0).strong().color(pal.ink));
                                        ui.label(egui::RichText::new("A tiny always-on-top to-do list with subtasks. It works offline and never sends anything.").size(11.0).color(pal.muted));
                                        ui.add_space(2.0);
                                        ui.label(egui::RichText::new("Your tasks and settings are saved in:").size(11.0).color(pal.muted));
                                        let dir = data_dir();
                                        let shown = private_path(&dir); // %APPDATA%\my-todo-widget, never the user name
                                        ui.label(egui::RichText::new(shown.clone()).size(11.0).color(pal.ink));
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if ui.small_button("Open folder").clicked() { open_folder(&dir); }
                                            if ui.small_button("Copy path").clicked() { ctx.copy_text(shown.clone()); }
                                        });
                                        ui.label(egui::RichText::new("Backup: close the app, copy that folder (config.json and background.jpg). Restore: paste it back.").size(11.0).color(pal.muted));
                                    }
                                });
                                self.set_bar_off = left_bar(ui, &sout, "set_bar", 3.0, accent, pal);
                            });
                            ui.add_space(8.0);
                        }

                        // ---- tasks (start right at the top) ----
                        // as tall as the screen allows (minus margins and a taskbar allowance); beyond that it scrolls
                        let cap = if self.show_settings { 140.0 } else { (mon_y - 2.0 * self.cfg.margin - 60.0 - self.chrome_h).max(120.0) };
                        // the "new task" input row sits below the tasks: it only counts towards the height while it is open
                        let show_input = self.adding_task || (self.cfg.tasks.is_empty() && !self.add_dismissed);
                        let add_t = ctx.animate_bool_with_time(egui::Id::new("add_t"), show_input, 0.16);
                        let n_tasks = self.cfg.tasks.len();
                        let reset_top = self.add_prev && !show_input; // finished / cancelled adding: back to the top
                        if show_input && (!self.add_prev || n_tasks != self.last_n) { self.snap_until = now + 0.45; }
                        self.add_prev = show_input;
                        self.last_n = n_tasks;
                        let mut tasks_h = 0.0_f32; // height of the task rows only (set while drawing them)
                        let mut grow_h = 0.0_f32;  // height still to be revealed by opening subtasks
                        let mut collapsing = false;
                        // egui's own scrollbar is hidden: left_bar draws a fixed one in the card's left margin
                        let y_sa = ui.cursor().top();
                        // The list is sized by the height it wants (measured last frame), NOT by the window: the window
                        // is already at its final size while subtasks animate, and would otherwise reveal the hidden
                        // "Add task" row below the list during the animation and drop it again at the end.
                        let lim = if show_input { cap } else if self.sa_want >= 1.0 && self.sa_want_cfg == self.show_settings { cap.min(self.sa_want) } else { cap };
                        let mut sa = egui::ScrollArea::vertical()
                            .id_salt("task_list")
                            .max_height(lim)
                            .min_scrolled_height(0.0) // egui forces 64 px by default: with 1-2 tasks the card was taller than the window
                            .auto_shrink([false, true])
                            .drag_to_scroll(false)
                            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
                        if reset_top { sa = sa.vertical_scroll_offset(0.0); }
                        else if let Some(o) = self.task_bar_off { sa = sa.vertical_scroll_offset(o); }
                        let out = sa.show(ui, |ui| {
                                let top0 = ui.cursor().top();
                                let mut last_ease = 0.0_f32; // how far the last task's subtasks are revealed (0..1)
                                let ptr_y = ctx.input(|i| i.pointer.interact_pos()).map(|p| p.y);
                                if self.drag.is_some() {
                                    ctx.request_repaint();
                                    if let Some(py) = ptr_y { // scroll while dragging near the top / bottom edge
                                        let clip = ui.clip_rect();
                                        if py < clip.top() + 18.0 { ui.scroll_with_delta(Vec2::new(0.0, 10.0)); }
                                        else if py > clip.bottom() - 18.0 { ui.scroll_with_delta(Vec2::new(0.0, -10.0)); }
                                    }
                                }
                                let sub_drag_task = match self.drag { Some(Drag::Sub(t, _)) => Some(t), _ => None };
                                let mut blocks: Vec<Rect> = Vec::new();     // one per task (row + its subtasks)
                                let mut sub_blocks: Vec<Rect> = Vec::new(); // subtask rows of the task whose subtask is dragged
                                for i in 0..self.cfg.tasks.len() {
                                    let block_top = ui.cursor().top();
                                    let (tid, done, open, text, nsubs, ndone) = {
                                        let t = &self.cfg.tasks[i];
                                        (t.id, t.done, t.open, t.text.clone(), t.subs.len(), t.subs.iter().filter(|x| x.done).count())
                                    };
                                    let done_t = ctx.animate_bool_with_time(egui::Id::new(("done", tid)), done, 0.18);
                                    let open_t = ctx.animate_bool_with_time(egui::Id::new(("open", tid)), open, 0.16);
                                    last_ease = 0.0;
                                    let hid_t = ctx.animate_bool_with_time(egui::Id::new(("hid", tid)), self.cfg.hidden.contains(&tid), 0.15);
                                    let editing_this = self.editing == Some((tid, None));
                                    let row_hv = ctx.animate_bool_with_time(egui::Id::new(("rowhv", tid)), self.hover_row == Some(tid), 0.1);
                                    let dragging_this = self.drag == Some(Drag::Task(tid));
                                    let base_op = ui.opacity();
                                    if dragging_this { ui.set_opacity(base_op * 0.4); }
                                    let row = ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        // done tasks stay in the list; click the circle again to undo
                                        if round_check(ui, accent, done_t, pal, 20.0).clicked() { act_toggle = Some(i); }
                                        let reserve = 82.0 + if nsubs > 0 { 14.0 } else { 0.0 };
                                        let avail = (ui.available_width() - reserve).max(40.0);
                                        ui.scope(|ui| {
                                            ui.set_max_width(avail);
                                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                                            if editing_this {
                                                edit_ev = edit_field(ui, &mut self.edit_buf, egui::Id::new(("edit", tid)), avail, &mut self.focus_edit);
                                            } else {
                                                let col = mix(pal.ink, pal.faint, done_t);
                                                // hidden text keeps its exact size (just invisible), so the row never changes
                                                let mut txt = egui::RichText::new(&text).size(14.0).color(col.gamma_multiply(1.0 - hid_t));
                                                if done { txt = txt.strikethrough(); }
                                                let r = ui.add(egui::Label::new(txt));
                                                if hid_t > 0.01 { eye_icon(ui.painter(), Pos2::new(r.rect.left() + 9.0, r.rect.top() + 9.0), 1.0 - hid_t, pal.faint.gamma_multiply(hid_t)); }
                                                let hit = Rect::from_min_size(r.rect.min, Vec2::new(r.rect.width().max(24.0), r.rect.height().max(18.0)));
                                                let rc = ui.interact(hit, egui::Id::new(("txt", tid)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                                                if rc.double_clicked() { act_start_edit = Some((tid, None)); act_hide = Some(tid); } // 2nd click of a double click: undo the 1st click's toggle
                                                else if rc.clicked() { self.show_settings = false; act_hide = Some(tid); }
                                            }
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.add_space(14.0); // keeps the corner free for the settings icon
                                            if x_button(ui, pal, 18.0).clicked() { act_remove = Some(i); }
                                            if nsubs > 0 {
                                                if arrow_button(ui, accent, pal, open_t, Some((ndone, nsubs))).clicked() { act_open = Some(i); }
                                            } else if plus_button(ui, accent, pal, row_hv).clicked() {
                                                act_add_sub = Some(i); // first subtask: the arrow appears once it exists
                                            }
                                        });
                                    });
                                    // drag handle, left of the checkbox
                                    let hc = Pos2::new(row.response.rect.left() - 4.5, row.response.rect.center().y);
                                    let grip = drag_handle(ui, egui::Id::new(("grip", tid)), hc, row_hv, dragging_this, accent, pal);
                                    if grip.drag_started() { self.drag = Some(Drag::Task(tid)); self.drop_to = None; }
                                    if self.visible && ctx.input(|i| i.pointer.hover_pos()).map_or(false, |p| Rect::from_min_max(row.response.rect.min - Vec2::new(14.0, 2.0), row.response.rect.max + Vec2::new(0.0, 2.0)).contains(p)) {
                                        new_hover = Some(tid);
                                    }
                                    ui.add_space(3.0);

                                    if open || open_t > 0.001 {
                                        // subtasks: laid out in their own area, then revealed by height (clipped + faded)
                                        let animating = !open || open_t < 0.999;
                                        let w = ui.available_width();
                                        let start = ui.cursor().min;
                                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(start, Vec2::new(w, 10_000.0))).layout(egui::Layout::top_down(egui::Align::Min)));
                                        // the clip must be set before drawing, so the reveal uses the height measured on the previous frame
                                        let body_id = egui::Id::new(("subh", tid));
                                        let last_full: f32 = ctx.data(|d| d.get_temp(body_id)).unwrap_or(0.0);
                                        let eased = open_t * open_t * (3.0 - 2.0 * open_t);
                                        last_ease = eased;
                                        if animating { // the margin on the left keeps the drag handles visible
                                            child.set_clip_rect(Rect::from_min_max(Pos2::new(start.x - 14.0, start.y), Pos2::new(start.x + w, start.y + last_full * eased)).intersect(ui.clip_rect()));
                                        }
                                        let parent_op = ui.opacity();
                                        let mut body_op = parent_op;
                                        if animating { body_op = parent_op * open_t; }
                                        child.set_opacity(body_op);
                                        for j in 0..nsubs {
                                            let (sid, sdone, stext) = {
                                                let x = &self.cfg.tasks[i].subs[j];
                                                (x.id, x.done, x.text.clone())
                                            };
                                            let ui = &mut child;
                                            let sd_t = ctx.animate_bool_with_time(egui::Id::new(("sdone", sid)), sdone, 0.18);
                                            let shid_t = ctx.animate_bool_with_time(egui::Id::new(("shid", sid)), self.cfg.hidden.contains(&sid), 0.15);
                                            let editing_sub = self.editing == Some((tid, Some(sid)));
                                            let sdrag = self.drag == Some(Drag::Sub(tid, sid));
                                            if sdrag { ui.set_opacity(body_op * 0.4); }
                                            let srow = ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 8.0;
                                                ui.add_space(26.0);
                                                if round_check(ui, accent, sd_t, pal, 16.0).clicked() { act_sub_toggle = Some((i, j)); }
                                                let avail = (ui.available_width() - 56.0).max(40.0);
                                                ui.scope(|ui| {
                                                    ui.set_max_width(avail);
                                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                                                    if editing_sub {
                                                        edit_ev = edit_field(ui, &mut self.edit_buf, egui::Id::new(("sedit", sid)), avail, &mut self.focus_edit);
                                                    } else {
                                                        let col = mix(pal.ink, pal.faint, sd_t);
                                                        let mut txt = egui::RichText::new(&stext).size(13.0).color(col.gamma_multiply(1.0 - shid_t));
                                                        if sdone { txt = txt.strikethrough(); }
                                                        let r = ui.add(egui::Label::new(txt));
                                                        if shid_t > 0.01 { eye_icon(ui.painter(), Pos2::new(r.rect.left() + 9.0, r.rect.top() + 8.5), 1.0 - shid_t, pal.faint.gamma_multiply(shid_t)); }
                                                        let hit = Rect::from_min_size(r.rect.min, Vec2::new(r.rect.width().max(24.0), r.rect.height().max(16.0)));
                                                        let rc = ui.interact(hit, egui::Id::new(("stxt", sid)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                                                        if rc.double_clicked() { act_start_edit = Some((tid, Some(sid))); act_hide = Some(sid); }
                                                        else if rc.clicked() { act_hide = Some(sid); }
                                                    }
                                                });
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    ui.add_space(14.0);
                                                    if x_button(ui, pal, 16.0).clicked() { act_sub_remove = Some((i, j)); }
                                                });
                                            });
                                            let srect = srow.response.rect;
                                            let s_hv = if ctx.input(|i| i.pointer.hover_pos()).map_or(false, |p| self.visible && srect.expand2(Vec2::new(0.0, 1.0)).contains(p)) { 1.0 } else { 0.0 };
                                            let sgrip = drag_handle(ui, egui::Id::new(("sgrip", sid)), Pos2::new(srect.left() + 26.0 - 5.5, srect.center().y), s_hv, sdrag, accent, pal);
                                            if sgrip.drag_started() { self.drag = Some(Drag::Sub(tid, sid)); self.drop_to = None; }
                                            if sdrag { ui.set_opacity(body_op); }
                                            if sub_drag_task == Some(tid) { sub_blocks.push(srect.expand2(Vec2::new(0.0, 1.0))); }
                                            ui.add_space(2.0);
                                        }
                                        // add a subtask right here
                                        child.horizontal(|ui| {
                                            ui.add_space(26.0);
                                            if self.adding_sub == Some(tid) {
                                                sub_ev = input_row(ui, &mut self.sub_buf, "sub_add", "New subtask", &mut self.focus_sub);
                                            } else if plus_link(ui, "Add subtask", 12.0, accent, pal).clicked() {
                                                self.adding_sub = Some(tid);
                                                self.focus_sub = true;
                                            }
                                        });
                                        child.add_space(4.0);
                                        let full_h = child.min_rect().height();
                                        ctx.data_mut(|d| d.insert_temp(body_id, full_h));
                                        if open { grow_h += (full_h - if animating { last_full * eased } else { full_h }).max(0.0); } else { collapsing = true; }
                                        // the gap that follows the area fades in with it, so nothing snaps by 3 px at the start / end
                                        let gap = ui.spacing().item_spacing.y;
                                        ui.spacing_mut().item_spacing.y = gap * eased;
                                        ui.allocate_space(Vec2::new(w, if animating { last_full * eased } else { full_h }));
                                        ui.spacing_mut().item_spacing.y = gap;
                                        // that gap grows with the reveal too: count what is still to come, so the wanted window height is constant
                                        if open && animating && i + 1 < n_tasks { grow_h += gap * (1.0 - eased); }
                                    }
                                    if dragging_this { ui.set_opacity(base_op); }
                                    blocks.push(Rect::from_min_max(Pos2::new(row.response.rect.left(), block_top), Pos2::new(row.response.rect.left() + ui.available_width().max(row.response.rect.width()), ui.cursor().top())));
                                }
                                if self.drag.is_some() { ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical); }
                                { // rows only, without the gap that follows the last row
                                    let sp = ui.spacing().item_spacing.y;
                                    tasks_h = (ui.cursor().top() - top0 - 2.0 * sp - sp * last_ease).max(0.0);
                                }

                                // drop position + indicator while a task is dragged
                                if let Some(Drag::Task(did)) = self.drag {
                                    self.drop_to = None;
                                    let from = self.cfg.tasks.iter().position(|t| t.id == did);
                                    if let (Some(py), Some(from), false) = (ptr_y, from, blocks.is_empty()) {
                                        let ins = blocks.iter().filter(|b| b.center().y < py).count(); // slot 0..=n
                                        if ins != from && ins != from + 1 {
                                            let y = if ins < blocks.len() { blocks[ins].top() - 1.5 } else { blocks[blocks.len() - 1].bottom() };
                                            ui.painter().line_segment([Pos2::new(blocks[0].left(), y), Pos2::new(blocks[0].right(), y)], Stroke::new(2.0_f32, accent));
                                        }
                                        self.drop_to = Some(if ins > from { ins - 1 } else { ins });
                                        let r = Rect::from_center_size(Pos2::new(blocks[0].center().x, py), Vec2::new(blocks[0].width() - 8.0, 26.0));
                                        paint_ghost(ctx, &self.cfg.tasks[from].text, r, accent, pal);
                                    }
                                }
                                // ... and while a subtask is dragged (only inside its own parent)
                                if let Some(Drag::Sub(dt, ds)) = self.drag {
                                    self.drop_to = None;
                                    let found = self.cfg.tasks.iter().find(|t| t.id == dt).and_then(|t| t.subs.iter().position(|x| x.id == ds).map(|k| (k, t.subs.len())));
                                    if let (Some(py), Some((from, n))) = (ptr_y, found) {
                                        if sub_blocks.len() == n && n > 0 {
                                            let ins = sub_blocks.iter().filter(|b| b.center().y < py).count();
                                            let (x0, x1) = (sub_blocks[0].left() + 26.0, sub_blocks[0].right());
                                            if ins != from && ins != from + 1 {
                                                let y = if ins < n { sub_blocks[ins].top() - 1.0 } else { sub_blocks[n - 1].bottom() + 1.0 };
                                                ui.painter().line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(2.0_f32, accent));
                                            }
                                            self.drop_to = Some(if ins > from { ins - 1 } else { ins });
                                            let txt = self.cfg.tasks.iter().find(|t| t.id == dt).map_or(String::new(), |t| t.subs[from].text.clone());
                                            let r = Rect::from_center_size(Pos2::new((x0 + x1) / 2.0, py.clamp(sub_blocks[0].top(), sub_blocks[n - 1].bottom())), Vec2::new(x1 - x0 - 8.0, 24.0));
                                            paint_ghost(ctx, &txt, r, accent, pal);
                                        }
                                    }
                                }

                                // quick add, straight on the widget (no Settings needed)
                                ui.add_space(2.0);
                                if show_input {
                                    if self.cfg.tasks.is_empty() { ui.add_space(2.0); }
                                    add_ev = input_row(ui, &mut self.new_task, "task_add", "New task", &mut self.focus_add);
                                    if now < self.snap_until && self.sa_want >= cap - 1.0 { // (only when the list really fills the screen) keep the input in view while the window grows
                                        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                                        ctx.request_repaint();
                                    }
                                } else if !self.cfg.tasks.is_empty() && lim > tasks_h + 1.0 {
                                    // The list is shrinking (remove / collapse / input closed): the hidden "Add task" row is not drawn
                                    // this frame, so the card is exactly as tall as the rows and the row can never flash into view.
                                } else if plus_link(ui, "Add task", 13.0, accent, pal).clicked() {
                                    self.adding_task = true;
                                    self.focus_add = true;
                                    self.show_settings = false;
                                }
                            });
                        sa_h = (ui.min_rect().bottom() - y_sa).max(0.0); // what the list really took (egui's inner_rect can be taller)
                        // wanted height: the task rows (plus the input row while it is open), never more than the screen allows.
                        // Measured from the content, not from the window, so a small start window can never cap it.
                        let full = out.content_size.y;
                        let normal = if self.cfg.tasks.is_empty() { full } else { tasks_h.min(full) };
                        let target = normal + (full - normal).max(0.0) * add_t;
                        view_h = target.min(cap);
                        self.sa_want = view_h;
                        self.sa_want_cfg = self.show_settings;
                        // the window goes straight to the height with the input row open (the card still grows smoothly inside it),
                        // instead of following add_t pixel by pixel with a resize every frame
                        let target_full = normal + (full - normal).max(0.0) * if show_input { 1.0 } else { add_t };
                        view_h_full = (target_full + grow_h).min(cap);
                        collapse_any = collapsing;
                        // the scrollbar only exists when the content really exceeds the screen
                        self.task_bar_off = if target > cap + 1.0 { left_bar(ui, &out, "task_bar", 7.0, accent, pal) } else { None };
                        // peeked at the hidden "Add task" row with the wheel and left the widget: back to the top
                        if target <= cap + 1.0 && !show_input && !hovered && out.state.offset.y > 0.5 {
                            self.task_bar_off = Some(0.0);
                            ctx.request_repaint();
                        }
                    });
                let chrome = (fr.response.rect.height() - sa_h).max(0.0);
                self.card_h = chrome + view_h_full; // the height the card is heading to (stable while animating)
                // The window itself is resized once, not on every animation frame: it opens straight to the final
                // height and, when collapsing, stays until the card has finished shrinking (the rest is transparent).
                // The window only GROWS at once; it SHRINKS only after the content has been still for a moment. A resize in the
                // same frame in which the content changes makes Windows show a stretched / shifted copy of the old frame.
                let mut win = chrome + view_h_full;
                if (win - self.win_prev).abs() > 0.5 || collapse_any { self.win_moved = now; }
                self.win_prev = win;
                if win >= self.hold_h || now - self.win_moved >= 0.15 { self.hold_h = win; }
                else { ctx.request_repaint_after(Duration::from_millis(160)); }
                win = self.hold_h;
                self.want_h = win;
                if !self.show_settings && sa_h > 0.0 { self.chrome_h = chrome; }
                self.measured = true;
                if use_img {
                    if let Some(t) = &self.bg_tex {
                        let a = (self.cfg.alpha as f32 * fade) as u8;
                        let veil = if pal.dark { Color32::from_rgba_unmultiplied(0, 0, 0, 105) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 120) };
                        ui.painter().set(img_slot, bg_image_shape(fr.response.rect, t.id(), self.bg_aspect, a, veil));
                    }
                }

                // settings icon: top-right corner, only while hovering
                if hovered || self.show_settings {
                    let r = Rect::from_min_size(Pos2::new(panel.right() - 28.0, panel.top() + 6.0), Vec2::splat(22.0));
                    if gear_at(ui, r, self.show_settings, accent, pal).clicked() {
                        self.show_settings = !self.show_settings;
                        if !self.show_settings && self.recording {
                            self.set_recording(false);
                        }
                    }
                }
            });

        // ---- apply what happened in the UI ----
        if let Some(i) = act_toggle {
            if let Some(t) = self.cfg.tasks.get_mut(i) {
                if t.subs.is_empty() {
                    t.done = !t.done;
                } else {
                    // a parent's checkbox sets all of its subtasks (its own state always follows them)
                    let d = !t.done;
                    for x in t.subs.iter_mut() { x.done = d; }
                    sync_parent(t);
                }
                self.needs_save = true;
            }
        }
        if let Some(i) = act_open {
            if let Some(t) = self.cfg.tasks.get_mut(i) {
                t.open = !t.open;
                if t.open && t.subs.is_empty() {
                    self.adding_sub = Some(t.id); // nothing to show yet: go straight to typing
                    self.focus_sub = true;
                }
            }
        }
        if let Some(i) = act_add_sub {
            if let Some(t) = self.cfg.tasks.get_mut(i) { t.open = true; self.adding_sub = Some(t.id); self.focus_sub = true; }
        }
        if new_hover != self.hover_row { self.hover_row = new_hover; ctx.request_repaint(); }
        if let Some((i, j)) = act_sub_toggle {
            if let Some(t) = self.cfg.tasks.get_mut(i) {
                if let Some(x) = t.subs.get_mut(j) { x.done = !x.done; sync_parent(t); self.needs_save = true; }
            }
        }
        if let Some(id) = act_hide {
            if let Some(k) = self.cfg.hidden.iter().position(|x| *x == id) { self.cfg.hidden.remove(k); } else { self.cfg.hidden.push(id); }
            self.needs_save = true;
        }
        if let Some((i, j)) = act_sub_remove {
            if let Some(t) = self.cfg.tasks.get_mut(i) {
                if j < t.subs.len() {
                    let sid = t.subs[j].id;
                    t.subs.remove(j);
                    sync_parent(t);
                    self.cfg.hidden.retain(|x| *x != sid);
                    self.needs_save = true;
                }
            }
        }
        if let Some(i) = act_remove {
            if i < self.cfg.tasks.len() {
                let id = self.cfg.tasks[i].id;
                let gone: Vec<u64> = std::iter::once(id).chain(self.cfg.tasks[i].subs.iter().map(|x| x.id)).collect();
                self.cfg.hidden.retain(|x| !gone.contains(x));
                self.cfg.tasks.remove(i);
                if self.editing.map_or(false, |e| e.0 == id) { self.editing = None; }
                if self.adding_sub == Some(id) { self.adding_sub = None; }
                self.needs_save = true;
            }
        }
        if let Some((tid, sid)) = act_start_edit {
            let txt = self.cfg.tasks.iter().find(|t| t.id == tid).and_then(|t| match sid {
                None => Some(t.text.clone()),
                Some(sid) => t.subs.iter().find(|x| x.id == sid).map(|x| x.text.clone()),
            });
            if let Some(txt) = txt { self.edit_buf = txt; self.editing = Some((tid, sid)); self.focus_edit = true; }
        }
        match edit_ev {
            Ev::Enter | Ev::Blur => self.finish_edit(true),
            Ev::Esc => self.finish_edit(false),
            Ev::None => {}
        }
        match add_ev {
            Ev::Enter => { self.add_task(); self.adding_task = true; self.focus_add = true; }
            Ev::Esc | Ev::Blur => { self.adding_task = false; self.add_dismissed = true; self.new_task.clear(); }
            Ev::None => {}
        }
        match sub_ev {
            Ev::Enter => { if let Some(tid) = self.adding_sub { self.add_sub(tid); self.focus_sub = true; } }
            Ev::Esc | Ev::Blur => {
                if let Some(tid) = self.adding_sub {
                    if let Some(t) = self.cfg.tasks.iter_mut().find(|x| x.id == tid) { if t.subs.is_empty() { t.open = false; } }
                }
                self.adding_sub = None;
                self.sub_buf.clear();
            }
            Ev::None => {}
        }
        if self.adding_task && !self.cfg.tasks.is_empty() { self.add_dismissed = false; }

        if act_quit {
            save_config(&self.cfg);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if act_uninstall_installed {
            // the registered Windows uninstaller does the real work (shortcuts, startup entry, data question)
            save_config(&self.cfg);
            if let Some(u) = installed_uninstaller() { let _ = std::process::Command::new(u).spawn(); }
            std::process::exit(0);
        }
        if let Some(delete_data) = act_uninstall {
            portable_cleanup(delete_data);
            std::process::exit(0); // exit without saving, so deleted data is not recreated
        }

        // ---- freely position the widget; preserve its exact screen coordinates ----
        let mon = ctx.input(|i| i.viewport().monitor_size);
        let inner = ctx.input(|i| i.viewport().inner_rect);
        if let (Some(mon), Some(inner)) = (mon, inner) {
            // The window grows with some spare (transparent) room and shrinks only after the pointer has left the card:
            // adding / removing tasks while you work with the widget then never resizes the window, so nothing can jump.
            let max_h = (mon.y - 2.0 * self.cfg.margin).max(120.0);
            let need = self.want_h.clamp(36.0, max_h);
            let over_card = self.visible && ctx.input(|i| i.pointer.hover_pos()).map_or(false, |p| p.y <= self.card_h + 8.0);
            if over_card { self.unhov_since = 0.0; } else if self.unhov_since == 0.0 { self.unhov_since = now.max(0.001); }
            let away = self.unhov_since > 0.0 && now - self.unhov_since >= 0.4;
            if self.win_h < 1.0 || !self.ready { self.win_h = need; }
            else if need > self.win_h + 0.5 { self.win_h = (need + 90.0).min(max_h).max(need); }
            else if self.win_h > need + 0.5 && away { self.win_h = need; }
            else if self.win_h > need + 0.5 { ctx.request_repaint_after(Duration::from_millis(450)); }
            let h = self.win_h;
            if (inner.height() - h).abs() > 1.0 || (inner.width() - W).abs() > 1.0 {
                // send the size once per change; only repeat it if the window still has not followed after a while
                self.sent_n = self.sent_n.saturating_add(1);
                if (self.sent_h - h).abs() > 0.5 || self.sent_n > 12 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(W, h)));
                    self.sent_h = h;
                    self.sent_n = 0;
                    self.settle_until = now + 0.4;
                }
                ctx.request_repaint(); // measure again right after the window changed
                self.stable = 0;
            } else {
                self.stable = self.stable.saturating_add(1);
            }
            if !self.ready && self.stable >= 2 && self.expected.is_some() { self.ready = true; }
            let m = self.cfg.margin;
            let (max_x, max_y) = ((mon.x - W - m).max(0.0), (mon.y - self.card_h.clamp(36.0, h.max(36.0)) - m).max(0.0));
            if self.expected.is_none() {
                let x = if self.cfg.pos_x < 0.0 { mon.x - W - m } else { self.cfg.pos_x };
                let y = self.cfg.pos_y.max(m);
                let target = Pos2::new(safe_clamp(x, m, max_x), safe_clamp(y, m, max_y));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(target));
                self.expected = Some(target);
                self.last_pos = target;
                self.grace = now + 0.6;
            } else if now > self.grace {
                let cur = inner.min;
                if (cur - self.last_pos).length() > 0.5 {
                    self.still = 0;
                    self.cfg.pos_x = cur.x;
                    self.cfg.pos_y = cur.y;
                    self.pos_dirty = true;
                } else if self.still < 5 {
                    self.still += 1;
                }
                // Keep it within the usable monitor area, but do not snap it to corners.
                let clamped = Pos2::new(safe_clamp(cur.x, m, max_x), safe_clamp(cur.y, m, max_y));
                if (clamped - cur).length() > 1.0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(clamped));
                    self.cfg.pos_x = clamped.x;
                    self.cfg.pos_y = clamped.y;
                    self.pos_dirty = true;
                }
                self.last_pos = clamped;
                self.expected = Some(clamped);
                // save the position once the widget stops moving (not on every dragged pixel)
                if self.pos_dirty && self.still >= 5 {
                    self.pos_dirty = false;
                    self.needs_save = true;
                }
            }
        }

        // drag & drop: released (or cancelled) -> apply the new order
        if let Some(d) = self.drag {
            let released = !ctx.input(|i| i.pointer.any_down());
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) || !self.visible {
                self.drag = None;
                self.drop_to = None;
            } else if released {
                if let Some(to) = self.drop_to.take() {
                    match d {
                        Drag::Task(id) => {
                            if let Some(from) = self.cfg.tasks.iter().position(|t| t.id == id) { move_item(&mut self.cfg.tasks, from, to); self.needs_save = true; }
                        }
                        Drag::Sub(tid, sid) => {
                            if let Some(t) = self.cfg.tasks.iter_mut().find(|t| t.id == tid) {
                                if let Some(from) = t.subs.iter().position(|x| x.id == sid) { move_item(&mut t.subs, from, to); self.needs_save = true; }
                            }
                        }
                    }
                }
                self.drag = None;
            }
        }

        // the state changed after the panel was drawn: the frame on screen is stale. Redraw at once and keep redrawing
        // until the list height and the window size have settled (this was the intermittent glitch).
        if self.layout_sig() != sig_start {
            self.settle_until = self.settle_until.max(now + 0.4);
            ctx.request_repaint();
        }

        // after a window resize keep drawing for a moment, so the last frame is never a stale one that waits for the idle timer
        if now < self.settle_until { ctx.request_repaint(); }

        // layout settles within the first few frames; keep repainting until then (never relies on a click)
        self.frames = self.frames.saturating_add(1);
        if !self.ready && self.frames > 60 { self.ready = true; }
        if !self.ready || self.frames < 20 { ctx.request_repaint(); }

        if self.needs_save {
            save_config(&self.cfg);
            self.needs_save = false;
        }
        // Input events, animations and the keyboard hook wake the app by themselves, so the
        // timer below is only a slow safety net (and a quicker tick while recording a shortcut).
        let ms = if self.recording { 150 } else if self.visible { 600 } else { 2000 };
        ctx.request_repaint_after(Duration::from_millis(ms));
    }
}

fn main() -> eframe::Result<()> {
    if single::already_running() { return Ok(()); }
    SHOW_EV.store(single::create_show_event(), Ordering::Relaxed);
    let cfg = load_config();
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    set_autostart(cfg.autostart);

    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([W, 140.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_resizable(false)
        .with_taskbar(false);

    eframe::run_native(
        "my-todo-widget",
        eframe::NativeOptions { viewport, ..Default::default() },
        Box::new(move |cc| Ok(Box::new(TodoApp::new(cc, cfg, start_hidden)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_without_subtasks_still_loads() {
        let old = r#"{"pos_x":10.0,"alpha":200,"shortcut":"Ctrl+Shift+T","tasks":[{"id":1,"text":"hello","done":true}],"next_id":2}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert_eq!(c.tasks.len(), 1);
        assert!(c.tasks[0].done && c.tasks[0].subs.is_empty());
        assert_eq!(c.bg_mode, 0);
    }

    #[test]
    fn subtasks_survive_save_and_reload() {
        let mut c = Config::default();
        c.tasks.push(Task { id: 1, text: "parent".into(), done: false, open: true,
            subs: vec![Sub { id: 2, text: "child".into(), done: true }, Sub { id: 3, text: "child 2".into(), done: false }] });
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tasks[0].subs.len(), 2);
        assert!(back.tasks[0].subs[0].done);
        assert!(!back.tasks[0].open); // expanded state is not persisted: starts collapsed
    }

    fn combo(t: &str) -> Combo { Combo::parse(t).unwrap() }

    #[test]
    fn combo_parses_formats_and_maps_to_windows_flags() {
        let c = combo("Ctrl+Shift+R");
        assert_eq!((c.ctrl, c.shift, c.alt, c.vk), (true, true, false, b'R'));
        assert_eq!(c.fmt(), "Ctrl+Shift+R");
        assert_eq!(c.mods(), MOD_CONTROL | MOD_SHIFT);
        assert_eq!(combo("alt+ctrl+k").fmt(), "Ctrl+Alt+K");
        assert_eq!(combo("Ctrl+Alt+K").mods(), MOD_CONTROL | MOD_ALT);
        assert_eq!(combo("Ctrl+F9").vk, 0x78);
        // every combination round-trips through the text stored in config.json
        for t in ["Ctrl+Shift+T", "Ctrl+Alt+Comma", "Alt+Shift+F12", "Ctrl+Alt+Space", "Ctrl+Shift+5", "Alt+Backtick"] {
            assert_eq!(Combo::parse(&combo(t).fmt()), Some(combo(t)), "{t}");
        }
    }

    #[test]
    fn old_style_or_broken_shortcuts_are_not_accepted() {
        for t in ["Space·Space", "T·T·T", "Ctrl+A·Ctrl+B", "Win+Space+T", "Ctrl+Shift", "", "Ctrl+", "Ctrl+Nonsense", "Ctrl+T+R"] {
            assert!(combo_from_config(t).is_none(), "{t}");
        }
        assert!(combo_from_config("F8").is_none()); // a bare key would be taken away from every app
        assert!(combo_from_config("Ctrl+Shift+T").is_some());
    }

    #[test]
    fn shortcut_validation() {
        let v = |t: &str| validate_combo(&combo(t));
        assert!(v("Ctrl+Shift+R").is_ok());
        assert!(v("Ctrl+Shift+T").is_ok());
        assert!(v("Ctrl+Alt+K").is_ok());
        assert!(v("Alt+F9").is_ok());
        assert!(v("Ctrl+F8").is_ok());
        assert!(v("Shift+R").is_err());       // would fire while typing capitals
        assert!(v("T").is_err());             // would fire while typing
        assert!(v("F8").is_err());            // no modifier
        assert!(v("Ctrl+C").is_err());        // copy
        assert!(v("Ctrl+V").is_err());        // paste
        assert!(v("Alt+F4").is_err());        // reserved
        assert!(v("Alt+Tab").is_err());
        assert!(v("Ctrl+Alt+Delete").is_err());
        assert!(v("Ctrl+Shift+Esc").is_err());
    }

    #[test]
    fn egui_keys_map_to_windows_virtual_keys() {
        assert_eq!(key_to_vk(egui::Key::R), Some(b'R'));
        assert_eq!(key_to_vk(egui::Key::Num7), Some(b'7'));
        assert_eq!(key_to_vk(egui::Key::F1), Some(0x70));
        assert_eq!(key_to_vk(egui::Key::F12), Some(0x7B));
        assert_eq!(key_to_vk(egui::Key::Space), Some(0x20));
        assert_eq!(key_to_vk(egui::Key::Comma), Some(0xBC));
        assert_eq!(key_to_vk(egui::Key::F20), None);
        // every mapped key has a readable name and survives a save / load
        for k in egui::Key::ALL {
            if let Some(vk) = key_to_vk(*k) {
                assert!(!is_modifier_vk(vk));
                let c = Combo { ctrl: true, shift: false, alt: true, vk };
                assert_eq!(Combo::parse(&c.fmt()), Some(c), "{:?}", k);
            }
        }
    }

    #[test]
    fn saved_shortcut_survives_config_save_and_load() {
        let mut c = Config::default();
        c.shortcut = combo("Ctrl+Shift+R").fmt();
        let back: Config = serde_json::from_str(&serde_json::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(combo_from_config(&back.shortcut), Some(combo("Ctrl+Shift+R")));
        // a config written by the previous version with a tap sequence loads and falls back to the default
        let old = r#"{"shortcut":"Space·Space","tasks":[],"next_id":1}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert!(combo_from_config(&c.shortcut).is_none());
        assert_eq!(Config::default().shortcut, "Ctrl+Shift+T");
    }

    #[test]
    fn parent_follows_subtasks_and_persists() {
        let sub = |id, done| Sub { id, text: "s".into(), done };
        let mut t = Task { id: 1, text: "p".into(), done: false, open: false, subs: vec![sub(2, true), sub(3, true)] };
        sync_parent(&mut t);
        assert!(t.done);                           // all subtasks done -> parent done
        t.subs[1].done = false; sync_parent(&mut t);
        assert!(!t.done);                          // one reopened -> parent reopened
        t.subs[1].done = true; sync_parent(&mut t);
        assert!(t.done);
        t.subs.push(sub(4, false)); sync_parent(&mut t);
        assert!(!t.done);                          // new open subtask -> parent open
        t.subs.remove(2); sync_parent(&mut t);
        assert!(t.done);                           // deleting the open one -> parent done again
        // survives save + reload
        let mut c = Config::default();
        c.tasks.push(t);
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert!(back.tasks[0].done);
        // no subtasks: state is left alone
        let mut solo = Task { id: 9, text: "x".into(), done: true, open: false, subs: vec![] };
        sync_parent(&mut solo);
        assert!(solo.done);
        let mut last = Task { id: 8, text: "y".into(), done: false, open: false, subs: vec![sub(1, false)] };
        last.subs.remove(0); last.done = true; sync_parent(&mut last);
        assert!(last.done);                        // removing the last subtask keeps the current state
    }

    #[test]
    fn paths_are_shown_without_the_user_name() {
        let sep = std::path::MAIN_SEPARATOR;
        if let Some(cfgdir) = dirs::config_dir() {
            let shown = private_path(&cfgdir.join("my-todo-widget"));
            assert_eq!(shown, format!("%APPDATA%{sep}my-todo-widget"));
            assert_eq!(private_path(&cfgdir.join("my-todo-widget").join("config.json")), format!("%APPDATA%{sep}my-todo-widget{sep}config.json"));
        }
        if let Some(home) = dirs::home_dir() {
            let shown = private_path(&home.join("Documents"));
            assert!(shown.starts_with("%USERPROFILE%") || shown.starts_with("%APPDATA%"));
            assert!(!shown.contains(home.to_string_lossy().as_ref()));
        }
        // the real storage location is unchanged
        assert!(data_dir().ends_with("my-todo-widget"));
    }

    #[test]
    fn reordering_keeps_everything_and_persists() {
        let mut v = vec![1, 2, 3, 4];
        move_item(&mut v, 0, 2); assert_eq!(v, [2, 3, 1, 4]);
        move_item(&mut v, 3, 0); assert_eq!(v, [4, 2, 3, 1]);
        move_item(&mut v, 1, 1); assert_eq!(v, [4, 2, 3, 1]);   // no-op
        move_item(&mut v, 9, 0); move_item(&mut v, 0, 9); assert_eq!(v, [4, 2, 3, 1]); // out of range: ignored
        // a parent moves together with its subtasks; subtasks only reorder inside their parent
        let sub = |id| Sub { id, text: format!("s{id}"), done: false };
        let mut c = Config::default();
        c.tasks.push(Task { id: 1, text: "a".into(), done: false, open: false, subs: vec![sub(10), sub(11), sub(12)] });
        c.tasks.push(Task { id: 2, text: "b".into(), done: false, open: false, subs: vec![] });
        move_item(&mut c.tasks, 0, 1);
        move_item(&mut c.tasks[1].subs, 2, 0);
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.tasks.iter().map(|t| t.id).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(back.tasks[1].subs.iter().map(|x| x.id).collect::<Vec<_>>(), [12, 10, 11]);
        assert_eq!(back.tasks[0].subs.len(), 0);
    }

    #[test]
    fn hidden_state_is_saved_and_old_configs_load() {
        let mut c = Config::default();
        c.hidden = vec![3, 7];
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.hidden, vec![3, 7]);
        let old: Config = serde_json::from_str(r#"{"tasks":[{"id":1,"text":"keep me"}],"next_id":2}"#).unwrap();
        assert!(old.hidden.is_empty());
        assert_eq!(old.tasks[0].text, "keep me"); // hiding never touches the text itself
    }

    /// Runs the new drawing helpers headlessly for a few frames (with the mouse over everything).
    #[test]
    fn new_widgets_draw_without_panicking() {
        let ctx = egui::Context::default();
        let pal = make_pal(false);
        let accent = Color32::from_rgb(40, 120, 255);
        for frame in 0..6 {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(270.0, 400.0)));
            input.events.push(egui::Event::PointerMoved(Pos2::new(60.0, 40.0 + frame as f32 * 5.0)));
            let mut bar = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let out = egui::ScrollArea::vertical().id_salt("t").max_height(100.0).auto_shrink([false, true])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            for k in 0..12 {
                                ui.label(format!("row {k}"));
                                let c = Pos2::new(ui.min_rect().left() - 4.5, ui.cursor().top());
                                let _ = drag_handle(ui, egui::Id::new(("g", k)), c, 0.5, false, accent, pal);
                            }
                            let _ = plus_link(ui, "Add task", 13.0, accent, pal);
                            for o in [0.0, 0.3, 0.7, 1.0] { eye_icon(ui.painter(), Pos2::new(30.0, 30.0), o, pal.faint); }
                        });
                    bar = left_bar(ui, &out, "bar", 7.0, accent, pal);
                    paint_ghost(ctx, "a long long long long long long long long dragged task title", Rect::from_min_size(Pos2::new(10.0, 50.0), Vec2::new(200.0, 26.0)), accent, pal);
                });
            });
            assert!(bar.is_none()); // not dragging: the bar only reports while it is being dragged
        }
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex("#FF8000"), Some([255, 128, 0]));
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(parse_hex("#fff"), None);
    }
}

