use super::*;

use super::*;

#[test]
fn old_config_without_subtasks_still_loads() {
    let old = r#"{"pos_x":10.0,"alpha":200,"shortcut":"Ctrl+Shift+T","tasks":[{"id":1,"text":"hello","done":true}],"next_id":2}"#;
    let c: Config = serde_json::from_str(old).unwrap();
    assert_eq!(c.tasks.len(), 1);
    assert!(c.tasks[0].done && c.tasks[0].subs.is_empty());
    assert_eq!(c.bg_mode, 0);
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

// ---------------- V3 ----------------
use crate::list::Act;
use crate::model::{self, Node, Timer};

fn node(id: u64, subs: Vec<Node>) -> Node { Node { id, text: format!("item{id}"), subs, ..Default::default() } }

#[test]
fn v2_config_migrates_without_loss() {
    let old = r#"{"tasks":[{"id":1,"text":"p","done":false,"subs":[{"id":2,"text":"c","done":true}]}],"next_id":3}"#;
    let c = parse_config(old).unwrap();
    assert_eq!(c.tasks[0].subs[0].text, "c");
    assert!(c.tasks[0].done); // recomputed from the children
    assert_eq!((c.schema_version, c.width), (SCHEMA, DEF_W));
}

#[test]
fn deep_tree_sync_reorder_and_round_trip() {
    let mut n = node(80, vec![]);
    for id in (1..80).rev() { n = node(id, vec![n]); }
    let mut c = Config::default();
    c.tasks = vec![n, node(100, vec![])];
    model::set_all(model::find_mut(&mut c.tasks, 80).unwrap(), true);
    model::sync(&mut c.tasks);
    assert!(c.tasks[0].done);
    model::find_mut(&mut c.tasks, 79).unwrap().subs.push(node(101, vec![]));
    model::sync(&mut c.tasks);
    assert!(!c.tasks[0].done); // an open child reopens every ancestor
    assert!(model::move_sibling(&mut c.tasks, 101, 0));
    assert_eq!(model::find(&c.tasks, 79).unwrap().subs[0].id, 101);
    let back = parse_config(&serde_json::to_string(&c).unwrap()).unwrap();
    assert!(model::find(&back.tasks, 80).is_some());
}

#[test]
fn timer_math_uses_wall_clock() {
    let mut t = Timer::new(true, 60, 1_000);
    assert_eq!(t.shown_secs(31_000), 30);
    t.pause(31_000);
    assert_eq!(t.shown_secs(999_000), 30);
    t.resume(100_000);
    assert_eq!(t.deadline(), Some(130_000));
    assert!(!t.fire(129_999));
    assert!(t.fire(9_000_000)); // e.g. it ended while the PC was off
    assert_eq!((t.shown_secs(9_000_000), t.finished), (0, true));
    let up = Timer::new(false, 0, 5_000);
    assert_eq!(up.shown_secs(70_000), 65);
    assert_eq!(model::parse_duration("25:00", false), Ok(1500));
    assert_eq!(model::parse_duration("1:30", true), Ok(5400));
    assert!(model::parse_duration("1:75", false).is_err());
    assert!(model::parse_duration("0", false).is_err());
}

#[test]
fn damaged_config_falls_back_to_backup() {
    let dir = std::env::temp_dir().join(format!("mtw-bak-{}", std::process::id()));
    let p = dir.join("config.json");
    let mut c = Config::default();
    c.tasks = vec![node(1, vec![])];
    save_to(&p, &c).unwrap();
    save_to(&p, &c).unwrap(); // second save creates the backup
    std::fs::write(&p, "{ broken").unwrap();
    let (back, notice) = load_from(&p);
    assert_eq!(back.tasks.len(), 1);
    assert!(notice.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

// ---- the REAL update code, driven frame by frame ----
struct H { ctx: egui::Context, app: TodoApp, t: f64, size: Vec2, pos: Pos2, texts: Vec<(String, Pos2)> }

fn collect(s: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
    match s {
        egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.pos)),
        egui::Shape::Vec(v) => for x in v { collect(x, out); },
        _ => {}
    }
}

impl H {
    fn new(tasks: Vec<Node>, hidden: bool) -> H {
        let ctx = egui::Context::default();
        let mut cfg = Config::default();
        cfg.tasks = tasks;
        cfg.next_id = 1000;
        cfg.timer_sound = false;
        let app = TodoApp::with_ctx(&ctx, cfg, hidden);
        let mut h = H { ctx, app, t: 0.0, size: Vec2::new(DEF_W, 40.0), pos: Pos2::ZERO, texts: vec![] };
        h.run(90);
        h
    }
    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            self.t += 1.0 / 60.0;
            let mut input = egui::RawInput { time: Some(self.t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)), ..Default::default() };
            input.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo {
                monitor_size: Some(Vec2::new(1920.0, 1080.0)),
                inner_rect: Some(Rect::from_min_size(self.pos, self.size)),
                ..Default::default()
            });
            let ctx = self.ctx.clone();
            let app = &mut self.app;
            let out = ctx.run(input, |c| app.step(c));
            self.texts.clear();
            for s in &out.shapes { collect(&s.shape, &mut self.texts); }
            if let Some(v) = out.viewport_output.get(&egui::ViewportId::ROOT) {
                for cmd in &v.commands {
                    match cmd {
                        egui::ViewportCommand::InnerSize(s) => self.size = *s,
                        egui::ViewportCommand::OuterPosition(p) => self.pos = *p,
                        _ => {}
                    }
                }
            }
        }
    }
    fn at(&self, id: u64) -> Pos2 {
        let want = format!("item{id}");
        self.texts.iter().find(|(t, _)| *t == want).map(|(_, p)| *p).expect("row not drawn")
    }
    fn assert_fits(&self) { assert!((self.size.y - self.app.card_h.max(36.0)).abs() <= 1.0, "window {} card {}", self.size.y, self.app.card_h); }
}

fn three() -> Vec<Node> { vec![node(1, vec![]), node(2, vec![]), node(3, vec![node(4, vec![node(5, vec![])])])] }

#[test]
fn grows_from_a_small_window_and_rows_stay_put() {
    let mut h = H::new(three(), false);
    h.assert_fits();
    let (a, c) = (h.at(1), h.at(3));
    h.app.apply(Act::Check(2), 0);
    for _ in 0..30 { h.run(1); assert_eq!((h.at(1), h.at(3)), (a, c)); }
    h.app.apply(Act::Open(3), 0);
    for _ in 0..30 { h.run(1); assert_eq!((h.at(1), h.at(3)), (a, c)); }
    h.app.apply(Act::Open(4), 0);
    h.run(60);
    assert!(h.at(5).y > h.at(4).y);
    h.assert_fits();
    h.app.apply(Act::Remove(2), 0);
    h.run(60);
    assert_eq!(h.at(1), a);
    h.assert_fits();
}

#[test]
fn width_applies_live() {
    let mut h = H::new(three(), false);
    h.app.cfg.width = 420.0;
    h.run(30);
    assert_eq!(h.size.x, 420.0);
    h.assert_fits();
}

#[test]
fn slide_can_be_reversed_midway() {
    let mut h = H::new(three(), false);
    h.app.visible = false;
    h.run(3);
    if win::animations_enabled() { assert!(h.app.slide_p > 0.0 && h.app.slide_p < 1.0); }
    h.app.visible = true;
    h.run(30);
    assert_eq!(h.app.slide_p, 1.0);
}

#[test]
fn countdown_that_ended_shows_a_hidden_widget() {
    let mut n = node(1, vec![]);
    n.timer = Some(Timer::new(true, 1, 0)); // ended long ago, as after a reboot
    let h = H::new(vec![n], true);
    assert!(h.app.visible);
    assert!(h.app.cfg.tasks[0].timer.unwrap().finished);
    assert!(!h.app.cfg.tasks[0].done); // never completed automatically by default
}

#[test]
fn window_move_releases_the_pointer_once() {
    let mut h = H::new(three(), false);
    h.app.release_drag = true;
    let mut raw = egui::RawInput::default();
    eframe::App::raw_input_hook(&mut h.app, &h.ctx, &mut raw);
    assert!(matches!(raw.events[..], [egui::Event::PointerButton { pressed: false, .. }]));
    raw.events.clear();
    eframe::App::raw_input_hook(&mut h.app, &h.ctx, &mut raw);
    assert!(raw.events.is_empty());
}
