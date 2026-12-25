//! The recursive task list and the inline timer panel.
use super::*;

pub(crate) enum Act {
    Check(u64), Open(u64), AddSub(u64), Remove(u64), Edit(u64), Hide(u64),
    Panel(u64), Start(u64, Timer), Pause(u64), Resume(u64), Reset(u64), Plus5(u64), NoTimer(u64),
}

/// What happened while drawing; applied after the frame.
pub(crate) struct Draw {
    pub(crate) acts: Vec<Act>,
    pub(crate) hover: Option<u64>,
    pub(crate) edit_ev: Ev,
    pub(crate) sub_ev: Ev,
    pub(crate) accent: Color32,
    pub(crate) pal: Pal,
    pub(crate) now_ms: u64,
}

/// Indentation per level shrinks and is capped, so deep trees stay inside the widget.
pub(crate) fn indent(depth: usize) -> f32 { [0.0, 26.0, 40.0, 50.0, 58.0, 64.0][depth.min(5)] }

/// Painted arrow: the bundled fonts have no arrow glyphs (they show as a square).
fn arrow(p: &egui::Painter, c: Pos2, down: bool, col: Color32) {
    let s = if down { 1.0 } else { -1.0 };
    let st = Stroke::new(1.3_f32, col);
    p.line_segment([c + Vec2::new(0.0, -4.0), c + Vec2::new(0.0, 4.0)], st);
    p.line_segment([c + Vec2::new(-2.5, 1.5 * s), c + Vec2::new(0.0, 4.0 * s)], st);
    p.line_segment([c + Vec2::new(2.5, 1.5 * s), c + Vec2::new(0.0, 4.0 * s)], st);
}

/// Clock (hidden until the row is hovered) or, once a timer exists, arrow + time.
fn timer_button(ui: &mut egui::Ui, t: Option<&Timer>, row_hv: f32, d: &Draw) -> egui::Response {
    let w = if t.is_some() { 52.0 } else { 18.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::click());
    let own = ui.ctx().animate_bool_with_time(resp.id.with("hv"), resp.hovered(), 0.12);
    let p = ui.painter();
    match t {
        Some(t) => {
            let col = if t.finished { d.accent } else if t.started_ms.is_some() { mix(d.pal.ink, d.accent, own) } else { mix(d.pal.muted, d.accent, own) };
            let c = Pos2::new(rect.left() + 4.0, rect.center().y);
            arrow(p, c, t.down, col);
            p.text(Pos2::new(rect.left() + 10.0, rect.center().y), egui::Align2::LEFT_CENTER,
                   model::fmt_secs(t.shown_secs(d.now_ms)), egui::FontId::monospace(10.0), col);
        }
        None => if row_hv > 0.02 {
            let col = mix(d.pal.muted, d.accent, own).gamma_multiply(row_hv);
            let st = Stroke::new(1.3_f32, col);
            let c = rect.center();
            p.circle_stroke(c, 6.0, st);
            p.line_segment([c, c + Vec2::new(0.0, -3.5)], st);
            p.line_segment([c, c + Vec2::new(2.8, 0.0)], st);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl TodoApp {
    /// Draws one sibling list and returns how far the last row's children are revealed.
    pub(crate) fn draw_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, nodes: &[Node], depth: usize, d: &mut Draw) -> f32 {
        let (accent, pal) = (d.accent, d.pal);
        let ptr_y = ctx.input(|i| i.pointer.interact_pos()).map(|p| p.y);
        let dragged = self.drag.and_then(|id| nodes.iter().position(|n| n.id == id));
        let mut blocks: Vec<Rect> = Vec::new();
        let mut last_ease = 0.0_f32;
        let inset = indent(depth);
        for (i, n) in nodes.iter().enumerate() {
            let id = n.id;
            let block_top = ui.cursor().top();
            let done_t = ctx.animate_bool_with_time(egui::Id::new(("done", id)), n.done, 0.18);
            let open_t = ctx.animate_bool_with_time(egui::Id::new(("open", id)), n.open, 0.16);
            let hid_t = ctx.animate_bool_with_time(egui::Id::new(("hid", id)), self.cfg.hidden.contains(&id), 0.15);
            let row_hv = ctx.animate_bool_with_time(egui::Id::new(("rowhv", id)), self.hover_row == Some(id), 0.1);
            let dragging = self.drag == Some(id);
            let editing = self.editing == Some(id);
            let base_op = ui.opacity();
            if dragging { ui.set_opacity(base_op * 0.4); }
            let glow = ui.painter().add(egui::Shape::Noop);
            let (check, size) = if depth == 0 { (20.0, 14.0) } else { (16.0, 13.0) };
            let row = ui.push_id(id, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if depth > 0 { ui.add_space(inset); }
                    if round_check(ui, accent, done_t, pal, check).clicked() { d.acts.push(Act::Check(id)); }
                    let right = 14.0 + 18.0 + 8.0 + if n.subs.is_empty() { 26.0 } else { 40.0 }
                        + if n.timer.is_some() { 60.0 } else { 26.0 };
                    let avail = (ui.available_width() - right).max(36.0);
                    ui.scope(|ui| {
                        ui.set_max_width(avail);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                        if editing {
                            d.edit_ev = edit_field(ui, &mut self.edit_buf, egui::Id::new(("edit", id)), avail, &mut self.focus_edit);
                        } else {
                            let col = mix(pal.ink, pal.faint, done_t);
                            // hidden text keeps its exact size (just invisible), so the row never changes
                            let mut txt = egui::RichText::new(&n.text).size(size).color(col.gamma_multiply(1.0 - hid_t));
                            if n.done { txt = txt.strikethrough(); }
                            let r = ui.add(egui::Label::new(txt));
                            if hid_t > 0.01 { eye_icon(ui.painter(), Pos2::new(r.rect.left() + 9.0, r.rect.top() + 9.0), 1.0 - hid_t, pal.faint.gamma_multiply(hid_t)); }
                            let hit = Rect::from_min_size(r.rect.min, Vec2::new(r.rect.width().max(24.0), r.rect.height().max(16.0)));
                            let rc = ui.interact(hit, egui::Id::new(("txt", id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if rc.double_clicked() { d.acts.push(Act::Edit(id)); d.acts.push(Act::Hide(id)); } // undo the 1st click's toggle
                            else if rc.clicked() { self.show_settings = false; d.acts.push(Act::Hide(id)); }
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(14.0); // keeps the corner free for the settings icon
                        if x_button(ui, pal, if depth == 0 { 18.0 } else { 16.0 }).clicked() { d.acts.push(Act::Remove(id)); }
                        if !n.subs.is_empty() {
                            let counts = (n.subs.iter().filter(|c| c.done).count(), n.subs.len());
                            if arrow_button(ui, accent, pal, open_t, Some(counts)).clicked() { d.acts.push(Act::Open(id)); }
                        } else if depth + 1 < model::MAX_DEPTH && plus_button(ui, accent, pal, row_hv).clicked() {
                            d.acts.push(Act::AddSub(id));
                        }
                        if timer_button(ui, n.timer.as_ref(), row_hv, d).clicked() { d.acts.push(Act::Panel(id)); }
                    });
                })
                .response
                .rect
            })
            .inner;
            if n.timer.map_or(false, |t| t.finished) {
                let pulsing = ctx.input(|i| i.time) < self.pulse_until;
                let a = if pulsing { ctx.request_repaint(); 0.12 + 0.1 * (ctx.input(|i| i.time) * 4.0).sin() as f32 } else { 0.1 };
                ui.painter().set(glow, egui::Shape::rect_filled(row.expand2(Vec2::new(2.0, 1.0)), 6.0, accent.gamma_multiply(a)));
            }
            let hc = Pos2::new(row.left() + if depth == 0 { -4.5 } else { inset - 5.5 }, row.center().y);
            let grip = drag_handle(ui, egui::Id::new(("grip", id)), hc, row_hv, dragging, accent, pal);
            if grip.drag_started() { self.drag = Some(id); self.drop_to = None; }
            if self.visible && ctx.input(|i| i.pointer.hover_pos()).map_or(false, |p| ui.clip_rect().contains(p)
                && Rect::from_min_max(row.min - Vec2::new(14.0, 2.0), row.max + Vec2::new(0.0, 2.0)).contains(p)) {
                d.hover = Some(id);
            }
            ui.add_space(3.0);
            if self.timer_edit == Some(id) { self.timer_panel(ui, n, inset + 4.0, d); }

            last_ease = 0.0;
            if n.open || open_t > 0.001 {
                // children: laid out in their own area, then revealed by height (clipped + faded)
                let animating = !n.open || open_t < 0.999;
                let w = ui.available_width();
                let start = ui.cursor().min;
                let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("kids", id))
                    .max_rect(Rect::from_min_size(start, Vec2::new(w, 100_000.0)))
                    .layout(egui::Layout::top_down(egui::Align::Min)));
                let body_id = egui::Id::new(("subh", id));
                let last_full: f32 = ctx.data(|m| m.get_temp(body_id)).unwrap_or(0.0);
                let eased = open_t * open_t * (3.0 - 2.0 * open_t);
                last_ease = eased;
                if animating {
                    child.set_clip_rect(Rect::from_min_max(Pos2::new(start.x - 14.0, start.y), Pos2::new(start.x + w, start.y + last_full * eased)).intersect(ui.clip_rect()));
                    let op = ui.opacity() * open_t;
                    child.set_opacity(op);
                }
                self.draw_list(&mut child, ctx, &n.subs, depth + 1, d);
                if depth + 1 < model::MAX_DEPTH {
                    child.push_id(("add", id), |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(indent(depth + 1));
                            if self.adding_sub == Some(id) {
                                d.sub_ev = input_row(ui, &mut self.sub_buf, "sub_add", "New subtask", &mut self.focus_sub);
                            } else if plus_link(ui, "Add subtask", 12.0, accent, pal).clicked() {
                                self.adding_sub = Some(id);
                                self.focus_sub = true;
                            }
                        });
                    });
                }
                child.add_space(4.0);
                let full_h = child.min_rect().height();
                if (full_h - last_full).abs() > 0.5 { ctx.request_repaint(); }
                ctx.data_mut(|m| m.insert_temp(body_id, full_h));
                let gap = ui.spacing().item_spacing.y;
                ui.spacing_mut().item_spacing.y = gap * eased;
                ui.allocate_space(Vec2::new(w, if animating { last_full * eased } else { full_h }));
                ui.spacing_mut().item_spacing.y = gap;
            }
            if dragging { ui.set_opacity(base_op); }
            blocks.push(Rect::from_min_max(Pos2::new(row.left(), block_top), Pos2::new(row.right(), ui.cursor().top())));
        }
        // drop position among the siblings of the dragged row
        if let (Some(py), Some(from)) = (ptr_y, dragged) {
            let ins = blocks.iter().filter(|b| b.center().y < py).count();
            let (x0, x1) = (blocks[0].left() + inset, blocks[0].right());
            if ins != from && ins != from + 1 {
                let y = if ins < blocks.len() { blocks[ins].top() - 1.5 } else { blocks[blocks.len() - 1].bottom() };
                ui.painter().line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(2.0_f32, accent));
            }
            self.drop_to = Some(if ins > from { ins - 1 } else { ins });
            let r = Rect::from_center_size(Pos2::new((x0 + x1) / 2.0, py), Vec2::new((x1 - x0 - 8.0).max(40.0), 26.0));
            paint_ghost(ctx, &nodes[from].text, r, accent, pal);
        }
        last_ease
    }

    /// Inline (not floating): the window is never bigger than the card, so a popup would be cut off.
    fn timer_panel(&mut self, ui: &mut egui::Ui, n: &Node, left: f32, d: &mut Draw) {
        let id = n.id;
        ui.push_id(("timer", id), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(left);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    ui.horizontal_wrapped(|ui| {
                        let dir = ui.small_button(if self.timer_down { "     Down" } else { "     Up" });
                        arrow(ui.painter(), Pos2::new(dir.rect.left() + 9.0, dir.rect.center().y), self.timer_down, ui.visuals().text_color());
                        if dir.clicked() { self.timer_down = !self.timer_down; }
                        if self.timer_down {
                            if ui.small_button(if self.timer_hm { "hh:mm" } else { "mm:ss" }).clicked() { self.timer_hm = !self.timer_hm; }
                            ui.add(egui::TextEdit::singleline(&mut self.timer_buf).desired_width(48.0));
                        }
                        if ui.small_button("Start").clicked() {
                            let secs = if self.timer_down { model::parse_duration(&self.timer_buf, self.timer_hm) } else { Ok(0) };
                            match secs {
                                Ok(s) => d.acts.push(Act::Start(id, Timer::new(self.timer_down, s, d.now_ms))),
                                Err(e) => self.timer_error = Some(e),
                            }
                        }
                    });
                    if self.timer_down {
                        ui.horizontal_wrapped(|ui| {
                            for m in [5u64, 15, 25, 50] {
                                if ui.small_button(format!("{m}:00")).clicked() { d.acts.push(Act::Start(id, Timer::new(true, m * 60, d.now_ms))); }
                            }
                        });
                    }
                    if let Some(t) = n.timer {
                        ui.horizontal_wrapped(|ui| {
                            if t.started_ms.is_some() {
                                if ui.small_button("Pause").clicked() { d.acts.push(Act::Pause(id)); }
                            } else if !t.finished && ui.small_button("Resume").clicked() { d.acts.push(Act::Resume(id)); }
                            if ui.small_button("Reset").clicked() { d.acts.push(Act::Reset(id)); }
                            if t.down && ui.small_button("+5 min").clicked() { d.acts.push(Act::Plus5(id)); }
                            if ui.small_button("Remove").clicked() { d.acts.push(Act::NoTimer(id)); }
                        });
                    }
                    if let Some(e) = self.timer_error {
                        ui.label(egui::RichText::new(e).size(11.0).color(Color32::from_rgb(226, 80, 80)));
                    }
                });
            });
        });
        ui.add_space(4.0);
    }

    pub(crate) fn apply(&mut self, act: Act, now_ms: u64) {
        match act {
            Act::Check(id) => {
                if let Some(n) = model::find_mut(&mut self.cfg.tasks, id) {
                    let done = !n.done;
                    model::set_all(n, done);
                }
            }
            Act::Open(id) => { if let Some(n) = model::find_mut(&mut self.cfg.tasks, id) { n.open = !n.open; } return; }
            Act::AddSub(id) => {
                if let Some(n) = model::find_mut(&mut self.cfg.tasks, id) { n.open = true; self.adding_sub = Some(id); self.focus_sub = true; }
                return;
            }
            Act::Remove(id) => {
                if let Some(n) = model::remove(&mut self.cfg.tasks, id) {
                    let mut gone = vec![];
                    model::ids(&n, &mut gone);
                    self.cfg.hidden.retain(|x| !gone.contains(x));
                    if self.editing.map_or(false, |e| gone.contains(&e)) { self.editing = None; }
                    if self.adding_sub.map_or(false, |e| gone.contains(&e)) { self.adding_sub = None; }
                    if self.timer_edit.map_or(false, |e| gone.contains(&e)) { self.timer_edit = None; }
                }
            }
            Act::Edit(id) => {
                if let Some(n) = model::find(&self.cfg.tasks, id) { self.edit_buf = n.text.clone(); self.editing = Some(id); self.focus_edit = true; }
                return;
            }
            Act::Hide(id) => {
                if let Some(k) = self.cfg.hidden.iter().position(|x| *x == id) { self.cfg.hidden.remove(k); } else { self.cfg.hidden.push(id); }
            }
            Act::Panel(id) => {
                self.timer_edit = if self.timer_edit == Some(id) { None } else { Some(id) };
                self.timer_error = None;
                return;
            }
            Act::Start(id, t) => {
                if let Some(n) = model::find_mut(&mut self.cfg.tasks, id) { n.timer = Some(t); }
                self.timer_edit = None;
                self.timer_error = None;
            }
            Act::Pause(id) | Act::Resume(id) | Act::Reset(id) | Act::Plus5(id) => {
                if let Some(t) = model::find_mut(&mut self.cfg.tasks, id).and_then(|n| n.timer.as_mut()) {
                    match act {
                        Act::Pause(_) => t.pause(now_ms),
                        Act::Resume(_) => t.resume(now_ms),
                        Act::Reset(_) => t.reset(),
                        _ => t.add(300, now_ms),
                    }
                }
            }
            Act::NoTimer(id) => {
                if let Some(n) = model::find_mut(&mut self.cfg.tasks, id) { n.timer = None; }
                self.timer_edit = None;
            }
        }
        model::sync(&mut self.cfg.tasks);
        self.needs_save = true;
    }
}
