#![windows_subsystem = "windows"]

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const INK: Color32 = Color32::from_rgb(28, 30, 38);
const MUTED: Color32 = Color32::from_rgb(150, 155, 168);
const LINE: Color32 = Color32::from_rgb(226, 229, 236);
const FIELD: Color32 = Color32::from_rgb(244, 246, 250);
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
struct Task {
    id: u64,
    text: String,
    #[serde(default)]
    done: bool,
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
    tasks: Vec<Task>,
    next_id: u64,
}

fn default_pos_x() -> f32 { -1.0 }
fn default_pos_y() -> f32 { 12.0 }
fn default_margin() -> f32 { 12.0 }

impl Default for Config {
    fn default() -> Self {
        Self { pos_x: default_pos_x(), pos_y: default_pos_y(), margin: default_margin(), alpha: 235, shortcut: "Ctrl+Shift+T".into(), autostart: true, accent: 0, tasks: vec![], next_id: 1 }
    }
}

fn config_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("my-todo-widget").join("config.json")
}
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
    pub fn show_requested(h: isize) -> bool {
        h != 0 && unsafe { WaitForSingleObject(h, 0) == 0 }
    }
}
#[cfg(not(windows))]
mod single {
    pub fn already_running() -> bool { false }
    pub fn create_show_event() -> isize { 0 }
    pub fn show_requested(_h: isize) -> bool { false }
}

// ---------------- keyboard shortcut engine ----------------
// A shortcut = list of steps. A step = keys held together (a chord).
// Ctrl+Shift+T = 1 step. Space·Space = 2 steps. T·T·T = 3 steps. Win+Space+T = 1 step.
type Step = Vec<u8>;

const NAMES: &[(u8, &str)] = &[
    (0x11, "Ctrl"), (0x10, "Shift"), (0x12, "Alt"), (0x5B, "Win"), (0x20, "Space"),
    (0x0D, "Enter"), (0x09, "Tab"), (0x08, "Backspace"), (0x25, "Left"), (0x26, "Up"),
    (0x27, "Right"), (0x28, "Down"), (0xBA, "Semicolon"), (0xBB, "Equals"), (0xBC, "Comma"),
    (0xBD, "Minus"), (0xBE, "Period"), (0xBF, "Slash"), (0xC0, "Backtick"), (0xDB, "LBracket"),
    (0xDC, "Backslash"), (0xDD, "RBracket"), (0xDE, "Quote"),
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
    if l == "super" { return Some(0x5B); }
    if l == "control" { return Some(0x11); }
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

fn rank(vk: u8) -> u8 {
    match vk { 0x11 => 0, 0x10 => 1, 0x12 => 2, 0x5B => 3, _ => 4 }
}

fn fmt_steps(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|s| {
            let mut v = s.clone();
            v.sort_by_key(|k| (rank(*k), *k));
            v.iter().map(|k| vk_name(*k)).collect::<Vec<_>>().join("+")
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn parse_steps(s: &str) -> Option<Vec<Step>> {
    let mut out = vec![];
    for part in s.split(['·', ',']) {
        let mut step: Step = vec![];
        for k in part.split('+') {
            if k.trim().is_empty() { continue; }
            step.push(vk_from_name(k)?);
        }
        if step.is_empty() { continue; }
        step.sort();
        step.dedup();
        out.push(step);
    }
    if out.is_empty() { None } else { Some(out) }
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(v: i32) -> i16;
}
#[cfg(windows)]
fn key_down(vk: u8) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}
#[cfg(not(windows))]
fn key_down(_vk: u8) -> bool {
    false
}

fn poll_down() -> Vec<u8> {
    let mut v: Vec<u8> = vec![];
    for vk in 8u8..=254 {
        if (0xA0..=0xA5).contains(&vk) { continue; } // left/right variants, generic ones are used
        if key_down(vk) {
            let k = if vk == 0x5C { 0x5B } else { vk };
            if !v.contains(&k) { v.push(k); }
        }
    }
    v.sort();
    v
}

#[derive(Default)]
struct Shared {
    target: Vec<Step>,
    recording: bool,
    toggle: bool,
    show: bool,
    recorded: Option<Vec<Step>>,
}

fn is_subset(a: &[u8], b: &[u8]) -> bool { a.iter().all(|k| b.contains(k)) }

fn spawn_poller(shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut prev: Vec<u8> = vec![];
        let mut rec: Vec<(Step, Instant)> = vec![];
        let mut was_rec = false;
        let mut last_activity = Instant::now();
        // matcher state: how many steps of the shortcut have been typed so far
        let mut progress: usize = 0;
        let mut progress_at = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(15));
            let now = Instant::now();
            if single::show_requested(SHOW_EV.load(std::sync::atomic::Ordering::Relaxed)) {
                shared.lock().unwrap().show = true;
                ctx.request_repaint();
            }
            let down = poll_down();
            let (recording, target) = {
                let s = shared.lock().unwrap();
                (s.recording, s.target.clone())
            };
            if recording != was_rec {
                rec.clear();
                progress = 0;
                was_rec = recording;
                last_activity = now;
            }
            if !down.is_empty() { last_activity = now; }
            let new: Vec<u8> = down.iter().filter(|k| !prev.contains(k)).cloned().collect();

            if recording {
                for k in new {
                    // A newly pressed key joins the current chord only while all
                    // previous chord keys are still held. Repeating the same key
                    // after releasing it starts a new sequence step (e.g. Space·Space).
                    let extend = rec.last().map_or(false, |(s, _)| {
                        !s.contains(&k) && s.iter().all(|x| down.contains(x))
                    });
                    if extend {
                        let last = rec.last_mut().unwrap();
                        last.0.push(k);
                        last.0.sort();
                        last.0.dedup();
                        last.1 = now;
                    } else {
                        rec.push((down.clone(), now));
                    }
                }
                // recording ends when every key is up and nothing was pressed for a moment
                if !rec.is_empty() && down.is_empty() && now.duration_since(last_activity) > Duration::from_millis(900) {
                    let steps: Vec<Step> = rec.iter().map(|(s, _)| s.clone()).collect();
                    let mut s = shared.lock().unwrap();
                    s.recorded = Some(steps);
                    s.recording = false;
                    rec.clear();
                    was_rec = false;
                    ctx.request_repaint();
                }
            } else if !target.is_empty() {
                // STRICT matching: the widget toggles only when the exact shortcut is typed,
                // step after step, with no other key in between.
                if progress > 0 && now.duration_since(progress_at) > Duration::from_millis(800) {
                    progress = 0;
                }
                if !new.is_empty() {
                    let advance = |p: &mut usize, at: &mut Instant| -> bool {
                        *p += 1;
                        *at = now;
                        if *p >= target.len() { *p = 0; true } else { false }
                    };
                    let mut fire = false;
                    if down == target[progress] {
                        fire = advance(&mut progress, &mut progress_at);
                    } else if is_subset(&down, &target[progress]) {
                        // still building the chord for this step: keep waiting
                    } else {
                        progress = 0; // some other key was pressed: start over
                        if down == target[0] {
                            fire = advance(&mut progress, &mut progress_at);
                        }
                    }
                    if fire {
                        shared.lock().unwrap().toggle = true;
                        ctx.request_repaint();
                    }
                }
            }
            prev = down;
        }
    });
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

// ---------------- painted widgets ----------------
fn round_check(ui: &mut egui::Ui, accent: Color32, done_t: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.12);
    let c = rect.center();
    let p = ui.painter();
    if done_t < 1.0 {
        if hv > 0.0 { p.circle_filled(c, 8.0, mix(Color32::WHITE, tint(accent), hv)); }
        p.circle_stroke(c, 8.0, Stroke::new(1.5_f32, mix(Color32::from_rgb(190, 196, 210), accent, hv)));
    }
    if done_t > 0.0 {
        p.circle_filled(c, 8.0 * done_t, accent);
        if done_t > 0.4 {
            let a = (((done_t - 0.4) / 0.6) * 255.0) as u8;
            let s = Stroke::new(1.8_f32, Color32::from_rgba_unmultiplied(255, 255, 255, a));
            p.line_segment([c + Vec2::new(-3.5, 0.0), c + Vec2::new(-1.0, 2.8)], s);
            p.line_segment([c + Vec2::new(-1.0, 2.8), c + Vec2::new(3.8, -2.8)], s);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn x_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
    let hv = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.12);
    let col = mix(Color32::from_rgb(200, 204, 214), Color32::from_rgb(226, 80, 80), hv);
    let c = rect.center();
    let s = Stroke::new(1.5_f32, col);
    ui.painter().line_segment([c + Vec2::new(-4.0, -4.0), c + Vec2::new(4.0, 4.0)], s);
    ui.painter().line_segment([c + Vec2::new(-4.0, 4.0), c + Vec2::new(4.0, -4.0)], s);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn gear_at(ui: &mut egui::Ui, rect: Rect, active: bool, accent: Color32) -> egui::Response {
    let resp = ui.interact(rect, ui.id().with("gear"), Sense::click());
    let col = if active || resp.hovered() { accent } else { MUTED };
    let c = rect.center();
    let p = ui.painter();
    for (dy, kx) in [(-4.5f32, -2.5f32), (0.0, 3.0), (4.5, -1.0)] {
        p.line_segment([c + Vec2::new(-6.0, dy), c + Vec2::new(6.0, dy)], Stroke::new(1.3_f32, col));
        p.circle_filled(c + Vec2::new(kx, dy), 2.1, col);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// "What needs to be done?" field + Add button. Returns true when a task should be added.
fn add_row(ui: &mut egui::Ui, text: &mut String, id: &str) -> bool {
    let mut add = false;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(text)
                .id(egui::Id::new(id))
                .hint_text("What needs to be done?")
                .desired_width(ui.available_width() - 54.0),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter || ui.button("Add").clicked() {
            add = true;
            if enter { r.request_focus(); } // keep typing the next task
        }
    });
    add
}

fn apply_theme(ctx: &egui::Context, accent: Color32) {
    let mut v = egui::Visuals::light();
    v.selection.bg_fill = accent;
    v.widgets.inactive.rounding = 8.0.into();
    v.widgets.hovered.rounding = 8.0.into();
    v.widgets.active.rounding = 8.0.into();
    ctx.set_visuals(v);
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
    plain_shortcut: bool,
    want_h: f32,
    expected: Option<Pos2>,
    last_pos: Pos2,
    still: u32,
    pos_dirty: bool,
    grace: f64,
}

/// A shortcut without Ctrl/Alt/Win (e.g. Space·Space) could be typed by accident in the task field.
fn is_plain(steps: &[Step]) -> bool {
    !steps.iter().flatten().any(|k| matches!(*k, 0x11 | 0x12 | 0x5B))
}

impl TodoApp {
    fn new(cc: &eframe::CreationContext<'_>, mut cfg: Config, start_hidden: bool) -> Self {
        let steps = parse_steps(&cfg.shortcut).unwrap_or_else(|| {
            cfg.shortcut = "Ctrl+Shift+T".into();
            parse_steps("Ctrl+Shift+T").unwrap()
        });
        cfg.accent = cfg.accent.min(PALETTE.len() - 1);
        let plain_shortcut = is_plain(&steps);
        let shared = Arc::new(Mutex::new(Shared { target: steps, ..Default::default() }));
        spawn_poller(shared.clone(), cc.egui_ctx.clone());
        apply_theme(&cc.egui_ctx, PALETTE[cfg.accent]);

        Self {
            cfg, shared, new_task: String::new(), show_settings: false, recording: false, rec_error: None,
            visible: !start_hidden, applied_visible: None, needs_save: false, plain_shortcut,
            want_h: 120.0, expected: None, last_pos: Pos2::ZERO, still: 0, pos_dirty: false, grace: 0.0,
        }
    }

    fn add_task(&mut self) {
        let t = self.new_task.trim().to_string();
        if t.is_empty() { return; }
        let id = self.cfg.next_id;
        self.cfg.next_id += 1;
        self.cfg.tasks.push(Task { id, text: t, done: false });
        self.new_task.clear();
        self.needs_save = true;
    }

    fn set_recording(&mut self, on: bool) {
        self.shared.lock().unwrap().recording = on;
        self.recording = on;
        self.rec_error = None;
    }
}

impl eframe::App for TodoApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        let accent = PALETTE[self.cfg.accent.min(PALETTE.len() - 1)];

        // events from the keyboard thread
        let (toggled, show_now, recorded) = {
            let mut s = self.shared.lock().unwrap();
            let t = s.toggle;
            s.toggle = false;
            let sh = s.show;
            s.show = false;
            (t, sh, s.recorded.take())
        };
        if show_now { self.visible = true; }
        if toggled {
            // never hide the widget because of letters typed into its own task field
            let typing_here = self.visible && self.plain_shortcut && ctx.wants_keyboard_input();
            if !typing_here { self.visible = !self.visible; }
        }
        if let Some(steps) = recorded {
            self.recording = false;
            if steps.len() == 1 && steps[0].len() == 1 {
                self.rec_error = Some("Use 2+ keys or taps (e.g. Ctrl+Alt+K, Space · Space)".into());
            } else {
                self.cfg.shortcut = fmt_steps(&steps);
                self.plain_shortcut = is_plain(&steps);
                self.shared.lock().unwrap().target = steps;
                self.rec_error = None;
                self.needs_save = true;
            }
        }

        // hidden = transparent + click-through (app keeps running).
        // The window never grabs keyboard focus by itself, so it can't interrupt what you are typing.
        if self.applied_visible != Some(self.visible) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(!self.visible));
            if !self.visible {
                self.show_settings = false;
                if self.recording { self.set_recording(false); }
            }
            self.applied_visible = Some(self.visible);
        }
        let fade = ctx.animate_bool_with_time(egui::Id::new("vis"), self.visible, 0.16);

        // settings close the instant the mouse is outside the widget
        // (only kept open while recording a shortcut, or typing in the focused field)
        let hovered = self.visible && ctx.input(|i| i.pointer.hover_pos()).is_some();
        let typing = ctx.wants_keyboard_input() && ctx.input(|i| i.focused);
        if self.show_settings && !hovered && !self.recording && !typing {
            self.show_settings = false;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                if fade <= 0.001 { return; }
                ui.set_opacity(fade);
                ui.style_mut().interaction.selectable_labels = false;
                let panel = ui.max_rect();

                // drag from anywhere on the card
                let bg = ui.interact(panel, ui.id().with("bg"), Sense::drag());
                if bg.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                let card = Color32::from_rgba_unmultiplied(255, 255, 255, self.cfg.alpha);
                let fr = egui::Frame::none()
                    .fill(card)
                    .stroke(Stroke::new(1.0_f32, LINE))
                    .rounding(14.0)
                    .inner_margin(egui::Margin { left: 14.0, right: 14.0, top: 10.0, bottom: 10.0 })
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());

                        // ---- settings ----
                        if self.show_settings {
                            ui.add_space(24.0);
                            egui::Frame::none().fill(FIELD).rounding(10.0).inner_margin(10.0).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(egui::RichText::new("Transparency").size(12.0).color(MUTED));
                                let mut pct = self.cfg.alpha as f32 / 255.0 * 100.0;
                                if ui.add(egui::Slider::new(&mut pct, 15.0..=100.0).suffix("%")).changed() {
                                    self.cfg.alpha = (pct * 2.55) as u8;
                                    self.needs_save = true;
                                }
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new("Screen edge margin").size(12.0).color(MUTED));
                                if ui.add(egui::Slider::new(&mut self.cfg.margin, 0.0..=80.0).suffix(" px")).changed() {
                                    self.needs_save = true;
                                }
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new("Color").size(12.0).color(MUTED));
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
                                            apply_theme(ctx, *col);
                                            self.needs_save = true;
                                        }
                                    }
                                });
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new("Show / hide shortcut").size(12.0).color(MUTED));
                                let label = if self.recording { "Press your keys…".to_string() } else { self.cfg.shortcut.clone() };
                                let btn = egui::Button::new(
                                    egui::RichText::new(label).size(13.0).color(if self.recording { accent } else { INK }),
                                )
                                .fill(Color32::WHITE)
                                .stroke(Stroke::new(1.0_f32, if self.recording { accent } else { LINE }))
                                .min_size(Vec2::new(ui.available_width(), 28.0));
                                if ui.add(btn).clicked() {
                                    let on = !self.recording;
                                    self.set_recording(on);
                                }
                                if let Some(e) = &self.rec_error {
                                    ui.label(egui::RichText::new(e).size(11.0).color(Color32::from_rgb(226, 80, 80)));
                                } else {
                                    ui.label(
                                        egui::RichText::new("Click, then press e.g. Ctrl+Shift+T, Space·Space, T·T·T")
                                            .size(11.0)
                                            .color(Color32::from_rgb(180, 185, 196)),
                                    );
                                }
                                ui.add_space(4.0);
                                if ui.checkbox(&mut self.cfg.autostart, "Start with Windows").changed() {
                                    set_autostart(self.cfg.autostart);
                                    self.needs_save = true;
                                }

                                // ---- add a task: still a setting, just set apart ----
                                ui.add_space(6.0);
                                ui.separator();
                                ui.add_space(6.0);
                                ui.label(egui::RichText::new("Add a task").size(12.0).color(MUTED));
                                if add_row(ui, &mut self.new_task, "settings_add") {
                                    self.add_task();
                                }
                            });
                            ui.add_space(8.0);
                        }

                        // ---- tasks (start right at the top) ----
                        let cap = ctx.input(|i| i.viewport().monitor_size).map_or(400.0, |m| m.y * 0.6 - 120.0).max(120.0);
                        egui::ScrollArea::vertical()
                            .max_height(cap)
                            .auto_shrink([false, true])
                            .drag_to_scroll(false)
                            .show(ui, |ui| {
                                if self.cfg.tasks.is_empty() && !self.show_settings {
                                    ui.add_space(4.0);
                                    if add_row(ui, &mut self.new_task, "inline_add") {
                                        self.add_task();
                                    }
                                    ui.add_space(4.0);
                                }
                                let mut remove: Option<usize> = None;
                                for i in 0..self.cfg.tasks.len() {
                                    let done = self.cfg.tasks[i].done;
                                    let done_t = ctx.animate_bool_with_time(egui::Id::new(("done", self.cfg.tasks[i].id)), done, 0.18);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        // done tasks stay in the list; click the circle again to undo
                                        if round_check(ui, accent, done_t).clicked() {
                                            self.cfg.tasks[i].done = !done;
                                            self.needs_save = true;
                                        }
                                        let col = mix(INK, Color32::from_rgb(200, 204, 214), done_t);
                                        let avail = (ui.available_width() - 56.0).max(40.0);
                                        ui.scope(|ui| {
                                            ui.set_max_width(avail);
                                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                                            let mut txt = egui::RichText::new(&self.cfg.tasks[i].text).size(14.0).color(col);
                                            if done { txt = txt.strikethrough(); }
                                            let task_resp = ui.add(egui::Label::new(txt).sense(Sense::click()));
                                            if task_resp.clicked() { self.show_settings = false; }
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.add_space(20.0); // keeps the corner free for the settings icon
                                            if x_button(ui).clicked() {
                                                remove = Some(i);
                                            }
                                        });
                                    });
                                    ui.add_space(3.0);
                                }
                                if let Some(i) = remove {
                                    self.cfg.tasks.remove(i);
                                    self.needs_save = true;
                                }
                            });
                    });
                self.want_h = fr.response.rect.height();

                // settings icon: top-right corner, only while hovering
                if hovered || self.show_settings {
                    let r = Rect::from_min_size(Pos2::new(panel.right() - 34.0, panel.top() + 6.0), Vec2::splat(22.0));
                    if gear_at(ui, r, self.show_settings, accent).clicked() {
                        self.show_settings = !self.show_settings;
                        if !self.show_settings && self.recording {
                            self.set_recording(false);
                        }
                    }
                }
            });

        // ---- freely position the widget; preserve its exact screen coordinates ----
        let mon = ctx.input(|i| i.viewport().monitor_size);
        let inner = ctx.input(|i| i.viewport().inner_rect);
        if let (Some(mon), Some(inner)) = (mon, inner) {
            let h = self.want_h.clamp(70.0, (mon.y - 2.0 * self.cfg.margin).max(120.0));
            if (inner.height() - h).abs() > 1.0 || (inner.width() - W).abs() > 1.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(W, h)));
            }
            let m = self.cfg.margin;
            let (max_x, max_y) = ((mon.x - W - m).max(0.0), (mon.y - h - m).max(0.0));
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

        if self.needs_save {
            save_config(&self.cfg);
            self.needs_save = false;
        }
        // Animations request their own frames, input wakes the app, and the shortcut thread
        // wakes it on a key match, so idle frames can be rare => near-zero CPU.
        ctx.request_repaint_after(Duration::from_millis(if self.visible { 400 } else { 1000 }));
    }
}

fn main() -> eframe::Result<()> {
    if single::already_running() { return Ok(()); }
    SHOW_EV.store(single::create_show_event(), std::sync::atomic::Ordering::Relaxed);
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
