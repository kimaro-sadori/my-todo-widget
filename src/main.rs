#![windows_subsystem = "windows"]

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod list;
mod model;
mod win;
use list::Draw;
use model::{Node, Timer};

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
const DEF_W: f32 = 270.0; // default width (Settings: 240..520), height follows the tasks
const MIN_W: f32 = 240.0;
const MAX_W: f32 = 520.0;
const SCHEMA: u32 = 3;
const SLIDE_S: f32 = 0.18;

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
    tasks: Vec<Node>,
    schema_version: u32,
    width: f32,
    slide: bool,
    compat: bool,           // opaque window, no transparency
    timer_marks_done: bool,
    timer_sound: bool,
    next_id: u64,
    hidden: Vec<u64>, // ids of tasks / subtasks whose text is hidden (visual privacy only)
}

fn default_pos_x() -> f32 { -1.0 }
fn default_pos_y() -> f32 { 12.0 }
fn default_margin() -> f32 { 12.0 }

impl Default for Config {
    fn default() -> Self {
        Self { pos_x: default_pos_x(), pos_y: default_pos_y(), margin: default_margin(), alpha: 235, shortcut: "Ctrl+Shift+T".into(), autostart: true, accent: 0, bg_mode: 0, bg_color: [255, 255, 255], tasks: vec![], schema_version: SCHEMA, width: DEF_W, slide: true, compat: false, timer_marks_done: false, timer_sound: true, next_id: 1, hidden: vec![] }
    }
}

fn data_dir() -> PathBuf {
    // tests must never touch the real task list
    let base = if cfg!(test) {
        std::env::temp_dir().join(format!("mtw-test-{}", std::process::id()))
    } else {
        dirs::config_dir().unwrap_or_else(|| PathBuf::from("."))
    };
    base.join("my-todo-widget")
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
/// Parses a config of any version and makes it consistent.
fn parse_config(s: &str) -> Option<Config> {
    let mut de = serde_json::Deserializer::from_str(s.trim_start_matches('\u{feff}'));
    de.disable_recursion_limit(); // deep subtask trees (the UI caps the depth)
    let mut c = Config::deserialize(&mut de).ok()?;
    de.end().ok()?;
    c.schema_version = SCHEMA;
    c.width = if c.width.is_finite() { c.width.clamp(MIN_W, MAX_W) } else { DEF_W };
    model::sync(&mut c.tasks);
    Some(c)
}
fn read_retry(p: &std::path::Path) -> Option<String> {
    for _ in 0..5 {
        match std::fs::read_to_string(p) {
            Ok(s) => return Some(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => std::thread::sleep(Duration::from_millis(100)), // briefly locked (antivirus, sync)
        }
    }
    None
}
/// Returns the config and, if something was wrong, a short notice for the user.
fn load_from(p: &std::path::Path) -> (Config, Option<String>) {
    let bak = p.with_extension("json.bak");
    if let Some(c) = read_retry(p).and_then(|s| parse_config(&s)) { return (c, None); }
    let had_main = p.exists();
    if had_main {
        let _ = std::fs::copy(p, p.with_extension("json.corrupt")); // never lose the original
    }
    if let Some(c) = read_retry(&bak).and_then(|s| parse_config(&s)) {
        let _ = std::fs::remove_file(p); // so the next save cannot rotate a bad file over the good backup
        return (c, Some("Your list was restored from the backup.".into()));
    }
    let note = had_main.then(|| "The task file was unreadable. A copy was kept as config.json.corrupt.".to_string());
    (Config::default(), note)
}
fn save_to(p: &std::path::Path, c: &Config) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = p.parent() { std::fs::create_dir_all(parent)?; }
    let s = serde_json::to_string_pretty(c)?;
    // temp file, flush, then rename: a crash can never leave a half-written list
    let tmp = p.with_extension("json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(s.as_bytes())?;
    f.sync_all()?;
    drop(f);
    if p.exists() { let _ = std::fs::copy(p, p.with_extension("json.bak")); }
    std::fs::rename(&tmp, p)
}
fn save_config(c: &Config) {
    let _ = save_to(&config_path(), c);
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
    due: bool,    // a countdown ended
    hk_ok: bool,  // a delayed shortcut registration succeeded
}

/// Raises a flag and shows the window. A hidden window is not repainted, so showing cannot be left to the UI.
fn wake(shared: &Arc<Mutex<Shared>>, ctx: &egui::Context, set: impl FnOnce(&mut Shared)) {
    if let Ok(mut s) = shared.lock() {
        set(&mut s);
        win::show_async();
    }
    ctx.request_repaint();
}

/// Sleeps until the earliest countdown ends. Without a countdown it sleeps indefinitely.
#[derive(Clone, Default)]
struct Alarm(Arc<(Mutex<Option<u64>>, std::sync::Condvar)>);
impl Alarm {
    fn start(shared: Arc<Mutex<Shared>>, ctx: egui::Context) -> Alarm {
        let a = Alarm::default();
        let b = a.clone();
        std::thread::spawn(move || {
            let (m, cv) = &*b.0;
            let mut g = m.lock().unwrap();
            loop {
                let next = *g;
                match next {
                    None => g = cv.wait(g).unwrap(),
                    Some(at) => {
                        let now = model::now_ms();
                        if now >= at {
                            *g = None;
                            drop(g);
                            wake(&shared, &ctx, |s| s.due = true);
                            g = m.lock().unwrap();
                        } else {
                            // capped at 15 s so that time spent asleep or a clock change is noticed
                            g = cv.wait_timeout(g, Duration::from_millis((at - now).min(15_000))).unwrap().0;
                        }
                    }
                }
            }
        });
        a
    }
    fn set(&self, at: Option<u64>) {
        let (m, cv) = &*self.0;
        let mut g = m.lock().unwrap();
        if *g != at { *g = at; cv.notify_one(); }
    }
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
        fn SetTimer(hwnd: isize, id: usize, ms: u32, f: isize) -> usize;
        fn KillTimer(hwnd: isize, id: usize) -> i32;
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
                let (mut want_mods, mut want_vk) = (0u32, 0u32);
                let (mut retry, mut tries) = (0usize, 0u32); // Windows timer id while another program holds the keys
                while GetMessageW(&mut m, 0, 0, 0) > 0 {
                    match m.message {
                        WM_HOTKEY if m.wparam == HOTKEY_ID as usize => wake(&shared, &ctx, |s| s.toggle = true),
                        CMD_SET => {
                            if retry != 0 { KillTimer(0, retry); retry = 0; }
                            if registered { UnregisterHotKey(0, HOTKEY_ID); }
                            want_mods = m.wparam as u32 | MOD_NOREPEAT;
                            want_vk = m.lparam as u32;
                            registered = RegisterHotKey(0, HOTKEY_ID, want_mods, want_vk) != 0;
                            let err = if registered { 0 } else { GetLastError() };
                            let _ = reply_tx.send(if registered { Ok(()) } else { Err(err) });
                            if !registered { tries = 0; retry = SetTimer(0, 0, 500, 0); }
                        }
                        0x0113 if retry != 0 && m.wparam == retry => { // WM_TIMER
                            tries += 1;
                            registered = RegisterHotKey(0, HOTKEY_ID, want_mods, want_vk) != 0;
                            if registered || tries >= 60 {
                                KillTimer(0, retry);
                                retry = 0;
                                if registered {
                                    if let Ok(mut s) = shared.lock() { s.hk_ok = true; }
                                    ctx.request_repaint();
                                }
                            } else if tries == 20 {
                                KillTimer(0, retry);
                                retry = SetTimer(0, 0, 5000, 0); // half a second for 10 s, then every 5 s
                            }
                        }
                        CMD_CLEAR => {
                            if retry != 0 { KillTimer(0, retry); retry = 0; }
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

use win::set_autostart;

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
        for f in ["config.json", "config.json.bak", "config.json.tmp", "config.json.corrupt", "background.jpg", "background.tmp.jpg"] {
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
    now_t: f64,                  // egui time of the current frame
    // layout / startup
    chrome_h: f32,               // card height that is not the task list (margins...), measured
    frames: u32,
    stable: u32,                 // consecutive frames with the window already at its wanted size
    ready: bool,                 // first correctly sized frame reached: nothing is drawn before this
    card_h: f32,                 // height of the visible card (animated); the window may be taller while subtasks animate
    settle_until: f64,           // keep repainting until then (after a window resize)
    sent_h: f32,                 // last window size requested (avoids repeating the same resize command)
    sent_w: f32,
    sent_n: u32,                 // frames since it was requested
    sa_want: f32,                // task list height wanted on the previous frame (the list is sized by this, not by the window)
    sa_want_cfg: bool,           // show_settings state that sa_want was measured in
    release_drag: bool,          // Windows swallows the button release after a window move
    set_prev: bool,              // the settings panel was open on the previous frame
    share_until: f64,            // "Download link copied!" is shown until this time
    measured: bool,              // the card has been laid out at least once (even if it starts hidden)
    add_prev: bool,              // the "new task" input was open on the previous frame
    snap_until: f64,             // until this time the list keeps the input row in view
    last_n: usize,               // number of tasks on the previous frame
    last_mon_y: f32,
    // timers
    alarm: Alarm,
    timer_edit: Option<u64>,
    timer_buf: String,
    timer_down: bool,
    timer_hm: bool,
    timer_error: Option<&'static str>,
    pulse_until: f64,
    // show / hide
    slide_p: f32,                // 0 = hidden, 1 = fully shown
    sliding: bool,               // the window is away from its saved position
    clip_last: (i32, i32, i32, win::Area),
    width_edit: f32,
    notice: Option<String>,
    // scrollbars (drawn by left_bar) and drag & drop
    task_bar_off: Option<f32>,
    set_bar_off: Option<f32>,
    drag: Option<u64>,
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
    editing: Option<u64>,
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
        model::sync(&mut cfg.tasks);
        cfg.width = cfg.width.clamp(MIN_W, MAX_W);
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
                    wake(&sh, &cx, |s| s.show = true);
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
        let alarm = Alarm::start(shared.clone(), egui_ctx.clone());
        let width_edit = cfg.width;
        Self {
            release_drag: false, alarm, timer_edit: None, timer_buf: "25:00".into(), timer_down: true, timer_hm: false, timer_error: None, pulse_until: 0.0,
            slide_p: if start_hidden { 0.0 } else { 1.0 }, sliding: false, clip_last: (-1, -1, -1, win::Area::default()), width_edit, notice: None,
            cfg, shared, new_task: String::new(), show_settings: false, recording: false, rec_error: None,
            visible: !start_hidden, applied_visible: None, needs_save,
            hotkey, combo, hk_error, now_t: 0.0,
            chrome_h: 20.0, frames: 0, stable: 0, ready: false, card_h: 120.0, settle_until: 0.0, sent_h: 0.0, sent_w: 0.0, sent_n: 0, sa_want: 0.0, sa_want_cfg: false, share_until: 0.0, set_prev: false, measured: false, add_prev: false, snap_until: 0.0, last_n: 0, last_mon_y: 0.0,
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
        self.cfg.tasks.push(Node { id, text: t, ..Default::default() });
        self.new_task.clear();
        self.needs_save = true;
    }

    fn add_sub(&mut self, tid: u64) {
        let t = self.sub_buf.trim().to_string();
        if t.is_empty() { return; }
        let id = self.next_id();
        if let Some(task) = model::find_mut(&mut self.cfg.tasks, tid) {
            task.subs.push(Node { id, text: t, ..Default::default() });
            self.needs_save = true;
        }
        model::sync(&mut self.cfg.tasks); // a new open subtask reopens every ancestor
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
        if let Some(id) = self.editing.take() {
            let t = self.edit_buf.trim().to_string();
            if save && !t.is_empty() {
                if let Some(n) = model::find_mut(&mut self.cfg.tasks, id) {
                    n.text = t;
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
        fn walk(v: &[Node], h: &mut std::collections::hash_map::DefaultHasher) {
            for n in v {
                (n.id, n.done, n.open, n.subs.len(), n.text.len()).hash(h);
                n.timer.map(|t| (t.down, t.finished, t.started_ms)).hash(h);
                walk(&n.subs, h);
            }
        }
        walk(&self.cfg.tasks, &mut h);
        (self.timer_edit, self.timer_down, self.timer_error, self.notice.is_some(), self.cfg.width.to_bits(), self.cfg.compat).hash(&mut h);
        self.cfg.hidden.len().hash(&mut h);
        (self.show_settings, self.show_about, self.uninstall_step, self.adding_task, self.add_dismissed, self.adding_sub, self.editing).hash(&mut h);
        (self.visible, self.recording, self.drag.is_some(), self.cfg.bg_mode, self.cfg.accent, self.cfg.alpha, self.cfg.margin.to_bits(), self.cfg.bg_color).hash(&mut h);
        h.finish()
    }
}

impl eframe::App for TodoApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.cfg.compat {
            let c = if self.cfg.bg_mode == 1 { self.cfg.bg_color } else { [255, 255, 255] };
            return [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0];
        }
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // without this egui still believes the button is held: stuck highlights, lost clicks, no second drag
        if std::mem::take(&mut self.release_drag) {
            let pos = ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
            raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        }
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

        // events from the global shortcut, a second launch and the countdown thread
        let (toggled, show_now, due, hk_ok) = {
            let mut s = self.shared.lock().unwrap();
            let r = (s.toggle, s.show, s.due, s.hk_ok);
            s.toggle = false;
            s.show = false;
            s.due = false;
            s.hk_ok = false;
            r
        };
        if show_now { self.visible = true; }
        if toggled && !self.recording { self.visible = !self.visible; }
        if hk_ok { self.hk_error = None; }

        // countdowns that ended (also while the PC was off or asleep)
        let now_ms = model::now_ms();
        let mut fired = vec![];
        model::fire_due(&mut self.cfg.tasks, now_ms, &mut fired);
        if !fired.is_empty() {
            for id in &fired {
                model::reveal(&mut self.cfg.tasks, *id);
                if self.cfg.timer_marks_done {
                    if let Some(n) = model::find_mut(&mut self.cfg.tasks, *id) { model::set_all(n, true); }
                }
            }
            model::sync(&mut self.cfg.tasks);
            self.visible = true; // shown without taking keyboard focus
            self.pulse_until = now + 10.0;
            self.needs_save = true;
            if self.cfg.timer_sound { win::beep(); }
        } else if due {
            ctx.request_repaint();
        }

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
                            self.shortcut_saved = true;
                        }
                        Some(Err(why)) => self.rec_error = Some(format!("{} is {}. Try another.", c.fmt(), why)),
                        None => self.rec_error = Some("The shortcut service could not start.".into()),
                    },
                },
            }
        }
        let have_window = win::find_window();
        if self.applied_visible != Some(self.visible) {
            if !self.visible {
                self.show_settings = false;
                self.timer_edit = None;
                if self.recording { self.set_recording(false); }
            }
            self.applied_visible = Some(self.visible);
        }
        // slide / fade progress; reversing mid-way is fine when the shortcut is pressed repeatedly
        let goal = if self.visible { 1.0 } else { 0.0 };
        if self.slide_p != goal {
            if !self.cfg.slide || !win::animations_enabled() {
                self.slide_p = goal;
            } else {
                let dt = ctx.input(|i| i.stable_dt).min(1.0 / 30.0);
                let step = dt / SLIDE_S;
                self.slide_p = if goal > self.slide_p { (self.slide_p + step).min(goal) } else { (self.slide_p - step).max(goal) };
            }
            ctx.request_repaint();
        }
        let eased = 1.0 - (1.0 - self.slide_p).powi(3); // ease-out
        let fade_vis = eased;
        let fade = if self.ready { eased } else { 0.0 }; // not shown until correctly sized
        let width = self.cfg.width;
        // usable desktop (without the taskbar) in egui points
        let ppp = ctx.pixels_per_point().max(0.1);
        let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(Vec2::new(1280.0, 800.0));
        let home = if self.cfg.pos_x == -1.0 { win::rect() } else {
            let (x, y) = ((self.cfg.pos_x * ppp) as i32, (self.cfg.pos_y * ppp) as i32);
            Some(win::Area { l: x, t: y, r: x + (width * ppp) as i32, b: y + 40 })
        };
        let work = home.and_then(win::work_area)
            .map(|a| Rect::from_min_max(Pos2::new(a.l as f32 / ppp, a.t as f32 / ppp), Pos2::new(a.r as f32 / ppp, a.b as f32 / ppp)))
            .unwrap_or_else(|| Rect::from_min_size(Pos2::ZERO, screen));

        // settings close the instant the mouse leaves the widget
        // (kept open only while recording a shortcut, typing in a focused field, or choosing a picture)
        let hovered = self.visible && ctx.input(|i| i.pointer.hover_pos()).is_some();
        let typing = ctx.wants_keyboard_input() && ctx.input(|i| i.focused);
        if self.show_settings && !hovered && !self.recording && !typing && !picking {
            self.show_settings = false;
        }
        if !self.show_settings { self.uninstall_step = 0; self.set_prev = false; }

        // actions collected while drawing, applied afterwards
        let mut draw = Draw { acts: vec![], hover: None, edit_ev: Ev::None, sub_ev: Ev::None, accent, pal, now_ms };
        let mut add_ev = Ev::None;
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

                let use_img = self.cfg.bg_mode == 2 && self.bg_tex.is_some();
                let base = if self.cfg.bg_mode == 1 {
                    Color32::from_rgb(self.cfg.bg_color[0], self.cfg.bg_color[1], self.cfg.bg_color[2])
                } else { Color32::WHITE };
                let alpha = if self.cfg.compat { 255 } else { self.cfg.alpha };
                let card = if use_img {
                    Color32::TRANSPARENT
                } else {
                    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha)
                };
                let mut sa_h = 0.0_f32; // visible height of the task list as drawn this frame
                let mut view_h = 0.0_f32; // height the task list WANTS (independent of the current window size)
                let img_slot = ui.painter().add(egui::Shape::Noop);
                // laid out in a very tall area: the card's size never depends on the current window size
                let mut tall = ui.new_child(egui::UiBuilder::new().id_salt("card")
                    .max_rect(Rect::from_min_size(panel.min, Vec2::new(width, 100_000.0))));
                let fr = egui::Frame::none()
                    .fill(card)
                    .stroke(Stroke::new(1.0_f32, pal.line))
                    .rounding(14.0)
                    .inner_margin(egui::Margin { left: 14.0, right: 14.0, top: 10.0, bottom: 10.0 })
                    .show(&mut tall, |ui| {
                        ui.set_min_width(ui.available_width());
                        // drag from anywhere on the card: registered inside it and before its contents,
                        // so it is above the backgrounds and below every button
                        let card_rect = Rect::from_min_size(panel.min, Vec2::new(width, self.card_h));
                        if ui.interact(card_rect, egui::Id::new("card_drag"), Sense::drag()).drag_started_by(egui::PointerButton::Primary) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                            self.release_drag = true;
                            ctx.request_repaint();
                        }
                        let mon_y = work.height();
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
                                    ui.label(egui::RichText::new("Width").size(12.0).color(pal.muted));
                                    let wr = ui.add(egui::Slider::new(&mut self.width_edit, MIN_W..=MAX_W).step_by(10.0).suffix(" px"));
                                    // applied on release, so the slider does not move under the pointer
                                    if wr.drag_stopped() || (wr.changed() && !wr.dragged()) {
                                        self.cfg.width = self.width_edit;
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

                                    if ui.checkbox(&mut self.cfg.slide, "Slide animation").changed() { self.needs_save = true; }
                                    if ui.checkbox(&mut self.cfg.compat, "Compatibility mode (no transparency)").changed() { self.needs_save = true; }
                                    if !self.cfg.compat && win::remote_session() {
                                        ui.label(egui::RichText::new("Remote desktop detected: compatibility mode is recommended.").size(11.0).color(accent));
                                    }
                                    if ui.checkbox(&mut self.cfg.timer_sound, "Sound when a countdown ends").changed() { self.needs_save = true; }
                                    if ui.checkbox(&mut self.cfg.timer_marks_done, "Mark task done when countdown ends").changed() { self.needs_save = true; }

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

                        if let Some(note) = self.notice.clone() {
                            let r = ui.add(egui::Label::new(egui::RichText::new(format!("{note}  (click to dismiss)")).size(11.0).color(accent)).sense(Sense::click()));
                            if r.clicked() { self.notice = None; }
                        }

                        // ---- tasks (start right at the top) ----
                        // as tall as the work area allows; beyond that it scrolls
                        let cap = if self.show_settings { 140.0 } else { (mon_y - 2.0 * self.cfg.margin - self.chrome_h).max(120.0) };
                        // the "new task" input row sits below the tasks: it only counts towards the height while it is open
                        let show_input = self.adding_task || (self.cfg.tasks.is_empty() && !self.add_dismissed);
                        let add_t = ctx.animate_bool_with_time(egui::Id::new("add_t"), show_input, 0.16);
                        let n_tasks = self.cfg.tasks.len();
                        let reset_top = self.add_prev && !show_input; // finished / cancelled adding: back to the top
                        if show_input && (!self.add_prev || n_tasks != self.last_n) { self.snap_until = now + 0.45; }
                        self.add_prev = show_input;
                        self.last_n = n_tasks;
                        let mut tasks_h = 0.0_f32; // height of the task rows only (set while drawing them)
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
                                if self.drag.is_some() {
                                    ctx.request_repaint();
                                    if let Some(py) = ctx.input(|i| i.pointer.interact_pos()).map(|p| p.y) {
                                        let clip = ui.clip_rect(); // scroll while dragging near the top / bottom edge
                                        if py < clip.top() + 18.0 { ui.scroll_with_delta(Vec2::new(0.0, 10.0)); }
                                        else if py > clip.bottom() - 18.0 { ui.scroll_with_delta(Vec2::new(0.0, -10.0)); }
                                    }
                                }
                                // the tree is taken out while drawing, so drawing can borrow the rest of the app
                                let tree = std::mem::take(&mut self.cfg.tasks);
                                let last_ease = self.draw_list(ui, ctx, &tree, 0, &mut draw);
                                self.cfg.tasks = tree;
                                if self.drag.is_some() { ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical); }
                                { // rows only, without the gap that follows the last row
                                    let sp = ui.spacing().item_spacing.y;
                                    tasks_h = (ui.cursor().top() - top0 - 2.0 * sp - sp * last_ease).max(0.0);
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
                        if (self.sa_want - view_h).abs() > 0.5 { ctx.request_repaint(); }
                        self.sa_want = view_h;
                        self.sa_want_cfg = self.show_settings;
                        // the scrollbar only exists when the content really exceeds the screen
                        self.task_bar_off = if target > cap + 1.0 { left_bar(ui, &out, "task_bar", 7.0, accent, pal) } else { None };
                        // peeked at the hidden "Add task" row with the wheel and left the widget: back to the top
                        if target <= cap + 1.0 && !show_input && !hovered && out.state.offset.y > 0.5 {
                            self.task_bar_off = Some(0.0);
                            ctx.request_repaint();
                        }
                    });
                let chrome = (fr.response.rect.height() - sa_h).max(0.0);
                // exactly what was painted this frame, so the clip never cuts a half-updated card
                self.card_h = fr.response.rect.height();
                self.want_h = self.card_h;
                if !self.show_settings && sa_h > 0.0 { self.chrome_h = chrome; }
                self.measured = true;
                if use_img {
                    if let Some(t) = &self.bg_tex {
                        let a = (alpha as f32 * fade) as u8;
                        let veil = if pal.dark { Color32::from_rgba_unmultiplied(0, 0, 0, 105) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 120) };
                        ui.painter().set(img_slot, bg_image_shape(fr.response.rect, t.id(), self.bg_aspect, a, veil));
                    }
                }

                // settings icon: top-right corner, only while hovering
                if hovered || self.show_settings {
                    let r = Rect::from_min_size(Pos2::new(panel.left() + width - 28.0, panel.top() + 6.0), Vec2::splat(22.0));
                    if gear_at(ui, r, self.show_settings, accent, pal).clicked() {
                        self.show_settings = !self.show_settings;
                        if !self.show_settings && self.recording {
                            self.set_recording(false);
                        }
                    }
                }
            });

        // ---- apply what happened in the UI ----
        if draw.hover != self.hover_row { self.hover_row = draw.hover; ctx.request_repaint(); }
        for act in draw.acts.drain(..) { self.apply(act, now_ms); }
        match draw.edit_ev {
            Ev::Enter | Ev::Blur => self.finish_edit(true),
            Ev::Esc => self.finish_edit(false),
            Ev::None => {}
        }
        match add_ev {
            Ev::Enter => { self.add_task(); self.adding_task = true; self.focus_add = true; }
            Ev::Esc | Ev::Blur => { self.adding_task = false; self.add_dismissed = true; self.new_task.clear(); }
            Ev::None => {}
        }
        match draw.sub_ev {
            Ev::Enter => { if let Some(tid) = self.adding_sub { self.add_sub(tid); self.focus_sub = true; } }
            Ev::Esc | Ev::Blur => {
                if let Some(tid) = self.adding_sub {
                    if let Some(t) = model::find_mut(&mut self.cfg.tasks, tid) { if t.subs.is_empty() { t.open = false; } }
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

        // ---- size, position, slide and clipping ----
        let inner = ctx.input(|i| i.viewport().inner_rect);
        if let Some(inner) = inner {
            let m = self.cfg.margin;
            let need = self.want_h.clamp(36.0, (work.height() - 2.0 * m).max(120.0));
            // The window keeps one height and is clipped (painting and clicks) to the card, so it is
            // not resized while content animates: that resize is what showed stretched, half-drawn frames.
            let tall = if have_window { work.height().max(need) } else { need };
            if (inner.height() - tall).abs() > 1.0 || (inner.width() - width).abs() > 1.0 {
                self.sent_n = self.sent_n.saturating_add(1);
                let changed = (self.sent_h - tall).abs() > 0.5 || (self.sent_w - width).abs() > 0.5;
                if changed || self.sent_n == 13 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(width, tall)));
                    self.sent_h = tall;
                    self.sent_w = width;
                    if changed { self.sent_n = 0; }
                    self.settle_until = now + 0.4;
                }
                if self.sent_n < 30 { ctx.request_repaint(); } // never spin if Windows refuses a size
                self.stable = 0;
            } else {
                self.sent_n = 0;
                self.stable = self.stable.saturating_add(1);
            }
            if !self.ready && self.stable >= 2 && self.expected.is_some() { self.ready = true; }

            let lo = work.min + Vec2::splat(m);
            let max_x = work.right() - width - m;
            let max_y = work.bottom() - need - m;
            let fit = |p: Pos2| Pos2::new(safe_clamp(p.x, lo.x, max_x), safe_clamp(p.y, lo.y, max_y));
            if self.expected.is_none() {
                let x = if self.cfg.pos_x == -1.0 { max_x } else { self.cfg.pos_x };
                let y = if self.cfg.pos_x == -1.0 { work.top() + self.cfg.pos_y.max(m) } else { self.cfg.pos_y };
                let target = fit(Pos2::new(x, y));
                self.cfg.pos_x = target.x;
                self.cfg.pos_y = target.y;
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(target));
                self.expected = Some(target);
                self.last_pos = target;
                self.grace = now + 0.6;
            } else if self.slide_p >= 1.0 && now > self.grace {
                let cur = inner.min;
                let held = win::button_down();
                if held && self.pos_dirty { ctx.request_repaint_after(Duration::from_millis(100)); } // only during a move
                if (cur - self.last_pos).length() > 0.5 {
                    self.still = 0;
                    self.cfg.pos_x = cur.x;
                    self.cfg.pos_y = cur.y;
                    self.pos_dirty = true;
                    ctx.request_repaint();
                } else if self.still < 5 {
                    self.still += 1;
                    ctx.request_repaint();
                }
                let clamped = fit(cur);
                if (clamped - cur).length() > 1.0 && !held {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(clamped));
                    self.cfg.pos_x = clamped.x;
                    self.cfg.pos_y = clamped.y;
                    self.pos_dirty = true;
                }
                self.last_pos = cur;
                if self.pos_dirty && self.still >= 5 && !held {
                    self.pos_dirty = false;
                    self.needs_save = true;
                }
            }

            if have_window { self.place_window(ppp, work, need, eased); }
        }

        // drag & drop: released (or cancelled) -> apply the new order
        if let Some(id) = self.drag {
            let released = !ctx.input(|i| i.pointer.any_down());
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) || !self.visible {
                self.drag = None;
                self.drop_to = None;
            } else if released {
                if let Some(to) = self.drop_to.take() {
                    if model::move_sibling(&mut self.cfg.tasks, id, to) { self.needs_save = true; }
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
        self.alarm.set(model::next_deadline(&self.cfg.tasks));
        // Event driven: while idle nothing repaints. A visible running timer asks for its next second.
        if self.visible && model::any_running(&self.cfg.tasks) {
            ctx.request_repaint_after(Duration::from_millis(1000 - model::now_ms() % 1000 + 5));
        }
        if self.recording { ctx.request_repaint_after(Duration::from_millis(150)); }
    }

    /// Slides towards the nearest screen edge, clips to the card and really hides the window at the end.
    fn place_window(&mut self, ppp: f32, work: Rect, card_h: f32, eased: f32) {
        let Some(now_rect) = win::rect() else { return };
        let px = |v: f32| (v * ppp).round() as i32;
        let (w, h) = (px(self.cfg.width), px(card_h));
        let area = win::Area { l: px(work.left()), t: px(work.top()), r: px(work.right()), b: px(work.bottom()) };
        let home = (px(self.cfg.pos_x), px(self.cfg.pos_y));
        let mut at = (now_rect.l, now_rect.t);
        if self.slide_p < 1.0 {
            self.sliding = true;
            // (gap to the edge, direction)
            let edges = [
                (home.0 - area.l, (-1, 0)), (area.r - home.0 - w, (1, 0)),
                (home.1 - area.t, (0, -1)), (area.b - home.1 - h, (0, 1)),
            ];
            let (gap, dir) = *edges.iter().min_by_key(|e| e.0).unwrap();
            let dist = ((gap + if dir.0 != 0 { w } else { h }) as f32 * (1.0 - eased)) as i32;
            at = (home.0 + dir.0 * dist, home.1 + dir.1 * dist);
            win::move_to(at.0, at.1);
            self.grace = self.now_t + 0.3;
            self.last_pos = Pos2::new(self.cfg.pos_x, self.cfg.pos_y);
        } else if self.sliding {
            self.sliding = false;
            at = home; // last frame of the slide-in
            win::move_to(at.0, at.1);
        }
        // never draw outside the card, and never onto a neighbouring monitor while sliding
        let limit = if self.slide_p < 1.0 {
            win::Area { l: area.l - at.0, t: area.t - at.1, r: area.r - at.0, b: area.b - at.1 }
        } else {
            win::Area { l: 0, t: 0, r: w + 1, b: h + 1 }
        };
        let shown = self.ready && self.slide_p > 0.0;
        let clip = if shown { (w, h, px(28.0), limit) } else { (0, 0, 0, limit) };
        if clip != self.clip_last {
            win::clip(clip.0, clip.1, clip.2, clip.3);
            self.clip_last = clip;
        }
        if !self.visible && self.slide_p <= 0.0 && self.ready {
            // hold the lock so a shortcut pressed right now cannot be lost
            if let Ok(s) = self.shared.lock() {
                if !(s.toggle || s.show || s.due) {
                    win::hide();
                    win::move_to(home.0, home.1); // hidden: put it back where it belongs
                }
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    if single::already_running() { return Ok(()); }
    SHOW_EV.store(single::create_show_event(), Ordering::Relaxed);
    let (cfg, notice) = load_from(&config_path());
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    set_autostart(cfg.autostart);

    let viewport = egui::ViewportBuilder::default()
        .with_title("my-todo-widget")
        .with_inner_size([cfg.width, 140.0])
        .with_decorations(false)
        .with_transparent(!cfg.compat)
        .with_always_on_top()
        .with_resizable(false)
        .with_taskbar(false);

    eframe::run_native(
        "my-todo-widget",
        eframe::NativeOptions { viewport, ..Default::default() },
        Box::new(move |cc| {
            let mut app = TodoApp::new(cc, cfg, start_hidden);
            app.notice = notice;
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests;
