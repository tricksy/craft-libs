//! The agent cursor shows where an automation client is working. It draws a second pointer over
//! the whole window and can pace canvas input so each event lands when the cursor reaches it.
//!
//! The host supplies screen coordinates and localized captions. It can hold a request until the
//! cursor arrives and use the window's input state to tell when a queued event has run. Pacing is
//! off by default: tool input lands immediately and the cursor is hidden until the host enables it.

use std::collections::VecDeque;

use craft_ui::canvas::{ToolHost, ToolInput};
use craft_ui::runtime::windows::WindowHost;

/// Screen points per second the cursor travels between two gestures.
const TRAVEL_SPEED: f32 = 1400.0;
/// Longest travel time, in seconds, for a glide to a work area.
#[cfg(not(target_arch = "wasm32"))]
const FOLLOW_GLIDE_SECONDS: f32 = 0.4;
/// Seconds between the starts of held work-area glides.
#[cfg(not(target_arch = "wasm32"))]
const FOLLOW_PERIOD_SECONDS: f64 = 1.0;
/// A short beat makes an action readable when the cursor is already at its target.
#[cfg(not(target_arch = "wasm32"))]
const ACTION_DWELL_SECONDS: f64 = 0.22;
/// Screen points per second while a button is held (a drag, a stroke): slower, so it can be followed.
const DRAG_SPEED: f32 = 350.0;
/// Seconds the cursor rests on a press or a release, so the click reads as a click.
const PRESS_DWELL: f64 = 0.12;
/// Seconds the trail behind the cursor stays visible.
const TRAIL_SECONDS: f64 = 0.45;
/// Seconds the cursor stays shown after its last movement.
const LINGER_SECONDS: f64 = 4.0;
/// Seconds a caption (the method or command the agent ran) stays beside the cursor.
const CAPTION_SECONDS: f64 = 2.5;
/// About the longest one leg of travel takes, a drag's included: on a long leg the cursor moves faster than its
/// speed, covering at least this share of the remaining distance each second, so a far point is reached soon.
const MAX_GLIDE_SECONDS: f32 = 1.5;
/// How far outside the window a point may lie and still be glided to; a point beyond is jumped to.
const OFF_SCREEN_MARGIN: f32 = 64.0;
/// Seconds the cursor may hold input without moving or the window taking an event before its input is dropped.
pub const STALL_SECONDS: f64 = 5.0;

/// Animation speed for travel, drags and the pause on a press or release.
#[derive(Clone, Copy, Default)]
pub enum CursorSpeed {
    Slow,
    #[default]
    Normal,
    Fast,
}

/// Why the cursor dropped the input still waiting for it.
#[derive(Clone, Copy)]
pub enum Stop {
    /// The active document or open workspace changed: the input was made for the old one.
    DocumentChanged,
    /// Nothing moved or arrived for `STALL_SECONDS`: the window stopped taking input.
    Stalled,
    #[cfg(not(target_arch = "wasm32"))]
    /// The window withdrew queued input or lost focus during a held gesture.
    InputWithdrawn,
}

/// One input that waits for the cursor.
enum Step {
    /// A tool event for `canvas`, delivered when the cursor reaches `at` (`None`: no position, e.g. Space held).
    Tool { canvas: egui::Id, at: Option<egui::Pos2>, input: ToolInput, press: Option<bool> },
}

/// Appearance and current status of a named worker cursor.
pub struct WorkerVisual<'a> {
    pub name: &'a str,
    pub accent: egui::Color32,
    pub ink: egui::Color32,
    pub waiting: Option<String>,
    pub active: bool,
}

/// A cursor's movement, pending tool input and visual state.
#[derive(Default)]
pub struct AgentCursor {
    /// Whether input waits for the cursor; off, it reaches the canvas at once and nothing is drawn.
    paced: bool,
    speed: CursorSpeed,
    /// Where the cursor is drawn now, in screen points. `None` until an agent first moves it.
    pos: Option<egui::Pos2>,
    pressed: bool,
    steps: VecDeque<Step>,
    /// Time the cursor may leave a press or release point.
    dwell_until: f64,
    trail: VecDeque<(egui::Pos2, f64)>,
    last_active: f64,
    caption: Option<(String, f64)>,
    /// A target a held request waits for the cursor to reach.
    glide_to: Option<egui::Pos2>,
    follow_speed: Option<f32>,
    #[cfg(not(target_arch = "wasm32"))]
    last_held_follow: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    action_beat: Option<(f64, f64)>,
    #[cfg(not(target_arch = "wasm32"))]
    created_document: Option<u64>,
    /// Time the cursor last moved, delivered an event, or was idle.
    progress_at: f64,
}

impl AgentCursor {
    pub fn set_speed(&mut self, speed: CursorSpeed) {
        self.speed = speed;
    }

    fn speed_factor(&self) -> f32 {
        match self.speed {
            CursorSpeed::Slow => 0.6,
            CursorSpeed::Normal => 1.0,
            CursorSpeed::Fast => 1.7,
        }
    }

    /// Turn pacing and drawing on.
    pub fn pace(&mut self) {
        self.paced = true;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_paced(&self) -> bool {
        self.paced
    }

    /// Queue one tool event, or deliver it at once when pacing is off. `press` is `Some(true)` for a
    /// button down, `Some(false)` for an up. See [`Self::stalled`] for when the host must poll before
    /// scheduling.
    pub fn queue_tool(&mut self, ctx: &egui::Context, canvas: egui::Id, at: Option<egui::Pos2>, input: ToolInput, press: Option<bool>) {
        if self.paced {
            self.steps.push_back(Step::Tool { canvas, at, input, press });
        } else {
            ToolHost::inject(ctx, canvas, input);
        }
    }

    /// Move the cursor to `at` before the request that asked for it runs. See [`Self::stalled`] for
    /// when the host must poll before scheduling.
    pub fn glide(&mut self, at: egui::Pos2) {
        self.glide_to = Some(at);
    }

    /// Bring the cursor to the work area in screen points. A started glide holds the request.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn follow(&mut self, ctx: &egui::Context, rect: egui::Rect, now: f64) -> bool {
        if !self.paced {
            return false;
        }
        let target = rect.center();
        if !target.x.is_finite() || !target.y.is_finite() || !on_screen(ctx, target) {
            return false;
        }
        let from = self.pos;
        if from.is_some_and(|pos| rect.contains(pos)) {
            return false;
        }
        if let Some(pos) = from.filter(|pos| ctx.content_rect().contains(*pos))
            && self.last_held_follow.is_none_or(|last| now - last >= FOLLOW_PERIOD_SECONDS)
        {
            self.glide(target);
            self.follow_speed = Some(TRAVEL_SPEED.max(pos.distance(target) / FOLLOW_GLIDE_SECONDS));
            self.last_held_follow = Some(now);
            self.progress_at = now;
            return true;
        }
        if let Some(pos) = from {
            self.trail.push_back((pos, now));
        }
        self.move_to(target, now);
        self.last_active = now;
        false
    }

    /// A direct edit can happen instantly at an already-reached point. Give the viewer time
    /// to see the cursor there before applying the edit.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_action(&mut self, ctx: &egui::Context, now: f64) -> bool {
        ctx.request_repaint();
        if ctx.global_style().animation_time <= 0.0 {
            return false;
        }
        self.action_beat = Some((now, now + ACTION_DWELL_SECONDS / f64::from(self.speed_factor())));
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn action_progress(&self, now: f64) -> Option<f32> {
        self.action_beat.filter(|&(_, end)| now < end).map(|(start, end)| ((now - start) / (end - start)).clamp(0.0, 1.0) as f32)
    }

    /// The canvas position becomes available when the new document is drawn.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn note_document_created(&mut self, generation: u64) {
        self.created_document = Some(generation);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_created_document(&mut self) -> Option<u64> {
        self.created_document.take()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn reveal_created_document(&mut self, at: egui::Pos2, now: f64) {
        self.move_to(at, now);
        self.last_active = now;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_if_new(&mut self, at: egui::Pos2, now: f64) {
        if self.pos.is_none() {
            self.move_to(at, now);
        }
    }

    /// The current screen position, if an agent has moved the cursor.
    pub fn pos(&self) -> Option<egui::Pos2> {
        self.pos
    }

    /// Drop a glide without changing the caption.
    pub fn clear_glide(&mut self) {
        self.glide_to = None;
        self.follow_speed = None;
    }

    /// Whether a request aimed at `at` may run now: pacing is off, the cursor already stands on it
    /// (within a point), or the point lies off the window, where there is nothing to watch.
    pub fn at(&self, ctx: &egui::Context, at: egui::Pos2) -> bool {
        !self.paced || self.pos.is_some_and(|p| p.distance(at) < 1.0) || !on_screen(ctx, at)
    }

    /// Whether queued input or a glide is still under way.
    fn moving(&self) -> bool {
        !self.steps.is_empty() || self.glide_to.is_some()
    }

    /// Whether this cursor still has its own movement, input or action beat.
    pub fn busy(&self, _ctx: &egui::Context) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.action_progress(_ctx.input(|i| i.time)).is_some() {
            return true;
        }
        self.moving()
    }

    /// Whether the cursor has held input for `STALL_SECONDS` without moving or the window taking an
    /// event. Input already handed to the window is the window's to run, one event per pass, and is not timed.
    ///
    /// The stall clock starts at the last call made while the cursor was idle, so a host calls this
    /// on every frame, idle frames included, before it schedules work with [`Self::glide`] or
    /// [`Self::queue_tool`]. Otherwise the first piece of work is timed from the cursor's creation.
    pub fn stalled(&mut self, now: f64) -> bool {
        if !self.moving() {
            self.progress_at = now;
            return false;
        }
        now - self.progress_at > STALL_SECONDS
    }

    /// Drop pending input and any glide, then display the host's caption for the stop reason.
    pub fn cancel(&mut self, why: Stop, now: f64, caption_for: impl FnOnce(Stop) -> String) {
        self.steps.clear();
        self.clear_glide();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.action_beat = None;
        }
        self.pressed = false;
        self.progress_at = now;
        self.caption(caption_for(why), now);
    }

    /// Show `text` beside the cursor for a moment (the request or command name).
    pub fn caption(&mut self, text: String, now: f64) {
        self.caption = Some((text, now));
        self.last_active = now;
    }

    /// Advance the cursor by one frame and deliver every event it reached.
    pub fn tick(&mut self, ctx: &egui::Context, now: f64, dt: f32) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.action_progress(now).is_some() {
            ctx.request_repaint();
        }
        if !self.moving() {
            return;
        }
        ctx.request_repaint();
        self.last_active = now;
        if now < self.dwell_until && !(self.steps.is_empty() && self.follow_speed.is_some()) {
            return;
        }
        let speed = self.speed_factor();
        let dt = dt.clamp(0.0, 0.1) * speed;
        let mut budget = dt * if self.pressed { DRAG_SPEED } else { TRAVEL_SPEED };
        loop {
            let target = match self.steps.front() {
                Some(Step::Tool { at, .. }) => *at,
                None => self.glide_to,
            };
            // The window runs one handed event per pass: the next waits until it took the last, so
            // the cursor never runs ahead of what the canvas shows.
            if !self.steps.is_empty() && !WindowHost::of(ctx).injected_idle() {
                return;
            }
            let Some(target) = target else {
                // No position (a held key) or nothing left.
                match self.steps.pop_front() {
                    Some(Step::Tool { canvas, input, .. }) => {
                        ToolHost::inject(ctx, canvas, input);
                        self.progress_at = now;
                        continue;
                    }
                    None => return,
                }
            };
            let from = *self.pos.get_or_insert(target);
            let gap = from.distance(target);
            // A far point is reached sooner than its speed allows (see MAX_GLIDE_SECONDS); a glide from or to a point off
            // the window jumps.
            let reach = match self.follow_speed.filter(|_| self.steps.is_empty()) {
                Some(speed) => speed * dt,
                None => budget.max(gap * dt / MAX_GLIDE_SECONDS),
            };
            if gap > reach && on_screen(ctx, from) && on_screen(ctx, target) {
                let next = from + (target - from) * (reach / gap);
                // A step too small to change the position (far from the origin in f32) arrives.
                if next != from {
                    self.move_to(next, now);
                    return;
                }
            }
            budget = (budget - gap).max(0.0);
            self.move_to(target, now);
            match self.steps.pop_front() {
                Some(Step::Tool { canvas, input, press, .. }) => {
                    ToolHost::inject(ctx, canvas, input);
                    self.progress_at = now;
                    if let Some(down) = press {
                        self.pressed = down;
                        self.dwell_until = now + PRESS_DWELL / f64::from(speed);
                        return;
                    }
                }
                None => {
                    self.clear_glide();
                    return;
                }
            }
        }
    }

    fn move_to(&mut self, p: egui::Pos2, now: f64) {
        self.pos = Some(p);
        self.progress_at = now;
        self.trail.push_back((p, now));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn visible(&self, now: f64) -> bool {
        self.paced && self.pos.is_some() && now - self.last_active < LINGER_SECONDS
    }

    /// Draw the cursor, its trail and its caption above every window and panel, using the
    /// host's localized label (such as "AI").
    pub fn paint(&mut self, ctx: &egui::Context, now: f64, label: &str) {
        self.paint_with(ctx, now, label, None);
    }

    /// Draw a named worker cursor with the host's colors and waiting status.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn paint_worker(&mut self, ctx: &egui::Context, now: f64, style: WorkerVisual<'_>) {
        self.paint_with(ctx, now, style.name, Some(style));
    }

    fn paint_with(&mut self, ctx: &egui::Context, now: f64, label: &str, worker: Option<WorkerVisual<'_>>) {
        if !self.paced {
            return;
        }
        while self.trail.front().is_some_and(|(_, t)| now - t > TRAIL_SECONDS) {
            self.trail.pop_front();
        }
        let Some(pos) = self.pos else { return };
        let active = worker.as_ref().is_some_and(|worker| worker.active);
        let idle = if active { 0.0 } else { now - self.last_active };
        if idle > LINGER_SECONDS {
            return;
        }
        // Keep frames coming while the cursor fades or the trail shrinks.
        ctx.request_repaint();
        let fade = (1.0 - ((idle - LINGER_SECONDS + 1.0).max(0.0) as f32)).clamp(0.0, 1.0);
        let visuals = ctx.global_style().visuals.clone();
        let (accent, ink, layer) = worker.as_ref().map_or_else(
            || (visuals.selection.bg_fill, visuals.extreme_bg_color, egui::Id::unique("agent-cursor")),
            |worker| (worker.accent, worker.ink, egui::Id::unique(("worker-cursor", worker.name))),
        );
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, layer));

        for pair in self.trail.iter().collect::<Vec<_>>().windows(2) {
            let ((a, ta), (b, _)) = (pair[0], pair[1]);
            let life = (1.0 - ((now - ta) / TRAIL_SECONDS) as f32).clamp(0.0, 1.0);
            painter.line_segment([*a, *b], egui::Stroke::new(3.0 * life, accent.gamma_multiply(0.5 * life * fade)));
        }
        if self.pressed {
            painter.circle_stroke(pos, 11.0, egui::Stroke::new(2.0, accent.gamma_multiply(fade)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(progress) = self.action_progress(now) {
            painter.circle_stroke(pos, 9.0 + progress * 10.0, egui::Stroke::new(2.0, accent.gamma_multiply(1.0 - progress)));
        }
        // An arrow, tip at `pos`, in the accent colour with a contrasting rim.
        let arrow = [(0.0, 0.0), (0.0, 20.0), (5.0, 15.5), (9.0, 24.0), (12.5, 22.5), (8.5, 14.0), (15.0, 14.0)];
        let points: Vec<egui::Pos2> = arrow.iter().map(|(x, y)| pos + egui::vec2(*x, *y)).collect();
        painter.add(egui::Shape::convex_polygon(points.clone(), accent.gamma_multiply(fade), egui::Stroke::NONE));
        painter.add(egui::Shape::closed_line(points, egui::Stroke::new(1.5, ink.gamma_multiply(fade))));

        let worker_caption = worker.is_some();
        let label = if let Some(worker) = worker {
            worker.waiting.or_else(|| self.caption.as_ref().map(|(text, _)| text.clone())).unwrap_or_else(|| worker.name.to_owned())
        } else {
            match &self.caption {
                Some((text, since)) if now - since < CAPTION_SECONDS => format!("{label} · {text}"),
                _ => label.to_owned(),
            }
        };
        let font = egui::FontId::proportional(12.0);
        let mut at = pos + egui::vec2(18.0, 24.0);
        let galley = if worker_caption {
            let bounds = ctx.content_rect().shrink2(egui::vec2(6.0, 3.0));
            let galley = painter.layout(label, font, ink.gamma_multiply(fade), bounds.width().clamp(1.0, 320.0));
            at = at.min(bounds.max - galley.size()).max(bounds.min);
            galley
        } else {
            painter.layout_no_wrap(label, font, ink.gamma_multiply(fade))
        };
        let rect = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(6.0, 3.0));
        painter.rect_filled(rect, 4.0, accent.gamma_multiply(fade));
        painter.galley(at, galley, ink);
    }
}

/// Whether `at` lies on the window or just beside it.
fn on_screen(ctx: &egui::Context, at: egui::Pos2) -> bool {
    ctx.content_rect().expand(OFF_SCREEN_MARGIN).contains(at)
}
