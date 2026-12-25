//! Task tree (any depth) and timers. Pure logic: no UI, no Windows calls.
use serde::{Deserialize, Serialize};

/// Deepest nesting the UI allows. It protects the stack when saving / loading a very deep tree.
pub const MAX_DEPTH: usize = 100;

/// One task or subtask. The child list keeps its V2 name (`subs`), so V1 / V2 files load unchanged.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Node {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub subs: Vec<Node>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer: Option<Timer>,
    #[serde(skip)]
    pub open: bool,
}

/// A parent is done exactly when all its children are done. A leaf keeps its own state.
pub fn sync(v: &mut [Node]) {
    for n in v.iter_mut() {
        if !n.subs.is_empty() {
            sync(&mut n.subs);
            n.done = n.subs.iter().all(|c| c.done);
        }
    }
}
pub fn set_all(n: &mut Node, done: bool) {
    n.done = done;
    for c in n.subs.iter_mut() { set_all(c, done); }
}
pub fn find<'a>(v: &'a [Node], id: u64) -> Option<&'a Node> {
    for n in v {
        if n.id == id { return Some(n); }
        if let Some(x) = find(&n.subs, id) { return Some(x); }
    }
    None
}
pub fn find_mut<'a>(v: &'a mut [Node], id: u64) -> Option<&'a mut Node> {
    for n in v.iter_mut() {
        if n.id == id { return Some(n); }
        if let Some(x) = find_mut(&mut n.subs, id) { return Some(x); }
    }
    None
}
/// Removes a node together with its whole subtree.
pub fn remove(v: &mut Vec<Node>, id: u64) -> Option<Node> {
    if let Some(i) = v.iter().position(|n| n.id == id) { return Some(v.remove(i)); }
    for n in v.iter_mut() {
        if let Some(x) = remove(&mut n.subs, id) { return Some(x); }
    }
    None
}
pub fn ids(n: &Node, out: &mut Vec<u64>) {
    out.push(n.id);
    for c in &n.subs { ids(c, out); }
}
/// Reorders `id` among its own siblings only: the hierarchy never changes.
pub fn move_sibling(v: &mut Vec<Node>, id: u64, to: usize) -> bool {
    if let Some(from) = v.iter().position(|n| n.id == id) {
        if from == to || to >= v.len() { return false; }
        let x = v.remove(from);
        v.insert(to, x);
        return true;
    }
    v.iter_mut().any(|n| move_sibling(&mut n.subs, id, to))
}
/// Opens every ancestor of `id`, so that row can be seen.
pub fn reveal(v: &mut [Node], id: u64) -> bool {
    for n in v.iter_mut() {
        if n.id == id { return true; }
        if reveal(&mut n.subs, id) { n.open = true; return true; }
    }
    false
}
/// Earliest countdown end (ms since 1970) among all running countdowns.
pub fn next_deadline(v: &[Node]) -> Option<u64> {
    v.iter()
        .flat_map(|n| [n.timer.as_ref().and_then(Timer::deadline), next_deadline(&n.subs)])
        .flatten()
        .min()
}
pub fn any_running(v: &[Node]) -> bool {
    v.iter().any(|n| n.timer.as_ref().map_or(false, |t| t.started_ms.is_some()) || any_running(&n.subs))
}
/// Finishes every countdown whose end has passed and returns their ids.
pub fn fire_due(v: &mut [Node], now: u64, out: &mut Vec<u64>) {
    for n in v.iter_mut() {
        if n.timer.as_mut().map_or(false, |t| t.fire(now)) { out.push(n.id); }
        fire_due(&mut n.subs, now, out);
    }
}

// ---------------- timers ----------------
/// Wall-clock based, so it survives app restarts, Windows restarts and sleep.
#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Timer {
    pub down: bool,
    pub target_ms: u64,
    pub acc_ms: u64,             // time counted before the current run
    pub started_ms: Option<u64>, // Some = running
    pub finished: bool,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Timer {
    pub fn new(down: bool, secs: u64, now: u64) -> Timer {
        Timer { down, target_ms: secs.saturating_mul(1000), acc_ms: 0, started_ms: Some(now), finished: false }
    }
    pub fn elapsed(&self, now: u64) -> u64 {
        self.acc_ms.saturating_add(self.started_ms.map_or(0, |s| now.saturating_sub(s)))
    }
    /// Seconds to show: remaining for a countdown (rounded up), elapsed for a count-up.
    pub fn shown_secs(&self, now: u64) -> u64 {
        if self.down { (self.target_ms.saturating_sub(self.elapsed(now)) + 999) / 1000 } else { self.elapsed(now) / 1000 }
    }
    pub fn deadline(&self) -> Option<u64> {
        match self.started_ms {
            Some(s) if self.down && !self.finished => Some(s.saturating_add(self.target_ms.saturating_sub(self.acc_ms))),
            _ => None,
        }
    }
    pub fn fire(&mut self, now: u64) -> bool {
        if self.deadline().map_or(false, |d| d <= now) {
            self.acc_ms = self.target_ms;
            self.started_ms = None;
            self.finished = true;
            true
        } else { false }
    }
    pub fn pause(&mut self, now: u64) {
        self.acc_ms = self.elapsed(now);
        self.started_ms = None;
    }
    pub fn resume(&mut self, now: u64) {
        if self.started_ms.is_none() && !self.finished { self.started_ms = Some(now); }
    }
    pub fn reset(&mut self) {
        self.acc_ms = 0;
        self.started_ms = None;
        self.finished = false;
    }
    /// "+5 min": extends a countdown; a finished one starts again with just the extra time.
    pub fn add(&mut self, secs: u64, now: u64) {
        if self.finished {
            *self = Timer::new(true, secs, now);
        } else {
            self.target_ms = self.target_ms.saturating_add(secs * 1000);
        }
    }
}

/// `hm` = true: "h:mm" (a bare number is hours). false: "mm:ss" (a bare number is minutes).
pub fn parse_duration(s: &str, hm: bool) -> Result<u64, &'static str> {
    let bad = if hm { "Use hh:mm, up to 99:59." } else { "Use mm:ss, up to 999:59." };
    let mut it = s.trim().split(':');
    let a = it.next().unwrap_or("");
    let b = it.next().unwrap_or("0");
    if it.next().is_some() { return Err(bad); }
    let a: u64 = a.trim().parse().map_err(|_| bad)?;
    let b: u64 = b.trim().parse().map_err(|_| bad)?;
    if b >= 60 || a > if hm { 99 } else { 999 } { return Err(bad); }
    let secs = if hm { a * 3600 + b * 60 } else { a * 60 + b };
    if secs == 0 { Err("Enter a time above zero.") } else { Ok(secs) }
}
pub fn fmt_secs(s: u64) -> String {
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}
