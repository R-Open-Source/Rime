//! Interruptible transitions. Only request frames while something is moving.
use super::*;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Slide {
    start: Option<Instant>,
    origin: f32,
    target: f32,
    value: f32,
}
impl Slide {
    fn advance(&mut self, shown: bool, now: Instant, snap: bool) -> bool {
        let to = if shown { 1. } else { 0. };
        if snap {
            self.target = to;
            self.value = to;
            self.start = None;
            return false;
        }
        if self.target != to {
            self.origin = self.value;
            self.target = to;
            self.start = Some(now);
        }
        let Some(start) = self.start else {
            return false;
        };
        let t = (now.saturating_duration_since(start).as_secs_f32() / 0.185).min(1.);
        self.value = to + (self.origin - to) * (1. - t).powi(3);
        if t >= 1. {
            self.start = None;
        }
        self.start.is_some()
    }
}

#[derive(Default)]
pub(crate) struct Motion {
    chrome: Slide,
    drawer: Slide,
    shelf: Slide,
    reading: Option<bool>,
    turn: Option<(Instant, i32)>,
    pub shift: f32,
}

impl Motion {
    pub fn bars(&self) -> f32 {
        self.chrome.value
    }
    pub fn panel(&self) -> f32 {
        self.drawer.value
    }
    pub fn sidebar(&self) -> f32 {
        self.shelf.value
    }
    pub fn flip(&mut self, dir: i32) {
        self.turn = Some((Instant::now(), dir));
    }
}

impl Reader {
    pub(crate) fn compact(&self) -> bool {
        self.viewport.width < px(720.)
    }
    pub(crate) fn docked(&self) -> bool {
        self.panel_visible() && !self.compact()
    }
    pub(crate) fn available_width(&self) -> f32 {
        f32::from(self.viewport.width) - if self.docked() { 240. } else { 0. }
    }
    pub(crate) fn advance_motion(&mut self, w: &mut Window, cx: &App) {
        let prev = self.compact();
        self.viewport = w.viewport_size();
        if prev != self.compact() {
            self.compact_nav = false;
        }
        let reading = self.reading.is_some();
        let shelf = !reading
            && if self.compact() {
                self.compact_nav
            } else {
                self.appearance.sidebar
            };
        let panel = reading && self.panel_visible();
        let now = Instant::now();
        let motion = &mut self.motion;
        let instant = cx.reduce_motion() || cx.is_test() || motion.reading != Some(reading);
        motion.reading = Some(reading);
        let mut active = motion.chrome.advance(!self.immersive, now, instant);
        active |= motion.shelf.advance(
            shelf,
            now,
            instant || prev != (self.viewport.width < px(720.)),
        );
        active |= motion.drawer.advance(panel, now, instant);
        motion.shift = 0.;
        if let Some((started, direction)) = motion.turn {
            let t = now.duration_since(started).as_secs_f32()
                / Duration::from_millis(195).as_secs_f32();
            if !instant && t < 1. && self.appearance.turn != Turn::Scroll {
                motion.shift = direction as f32 * (1. - t).powi(3);
                active = true;
            } else {
                motion.turn = None;
            }
        }
        if active {
            w.request_animation_frame();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Slide};
    #[test]
    fn hidden_and_open_drawers_reverse_without_jumping() {
        let now = Instant::now();
        let mut s = Slide::default();
        assert!(s.advance(true, now, false));
        let halfway = now + Duration::from_millis(60);
        assert!(s.advance(true, halfway, false));
        let value = s.value;
        assert!(value > 0. && value < 1.);
        assert!(s.advance(false, halfway, false));
        assert_eq!(s.value, value);
        assert!(!s.advance(false, now + Duration::from_secs(1), false));
        assert_eq!(s.value, 0.);
        assert!(!s.advance(true, now, true));
        assert_eq!(s.value, 1.);
    }
}
