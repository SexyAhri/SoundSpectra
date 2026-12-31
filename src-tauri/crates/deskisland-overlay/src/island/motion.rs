use std::time::{Duration, Instant};

pub(super) const ENTER_DELAY_MS: u32 = 100;
pub(super) const LEAVE_DELAY_MS: u32 = 120;

#[derive(Default)]
pub(super) struct Motion {
    pub progress: f32,
    transition: Option<Transition>,
}

struct Transition {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Motion {
    pub fn running(&self) -> bool {
        self.transition.is_some()
    }

    // 反向从已经交给合成器的那一帧开始，不再沿旧方向多走一步。
    pub fn target(&mut self, to: f32, animate: bool, now: Instant) -> bool {
        if !animate || self.progress == to {
            self.transition = None;
            return self.set_progress(to);
        }
        if !self.transition.as_ref().is_some_and(|t| t.to == to) {
            let seconds = if to == 1.0 { 0.210 } else { 0.180 };
            self.transition = Some(Transition {
                from: self.progress,
                to,
                start: now,
                duration: Duration::from_secs_f32(seconds * (to - self.progress).abs().sqrt()),
            });
        }
        false
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        let Some(t) = &self.transition else {
            return false;
        };
        let elapsed = now.saturating_duration_since(t.start);
        let progress = if elapsed >= t.duration {
            t.to
        } else {
            let x = elapsed.as_secs_f32() / t.duration.as_secs_f32();
            let eased = x * x * (3.0 - 2.0 * x);
            t.from + (t.to - t.from) * eased
        };
        // 离终点不足 0.1 DIP 时提交精确终态，让按钮命中与可见尺寸同时生效。
        let distance = (progress - t.to).abs();
        if distance < 0.0007 {
            let end = t.to;
            self.transition = None;
            return self.set_progress(end);
        }
        self.set_progress(progress)
    }

    fn set_progress(&mut self, value: f32) -> bool {
        let changed = self.progress != value;
        self.progress = value;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_directions_ease_in_and_out_and_stop() {
        let mut motion = Motion::default();
        for (target, duration) in [(1.0, 210), (0.0, 180)] {
            let start = Instant::now();
            assert!(!motion.target(target, true, start));
            for step in 1..=10 {
                let last = motion.progress;
                let now = start + Duration::from_millis(duration * step / 10);
                assert!(motion.advance(now));
                let delta = (motion.progress - last) * (2.0 * target - 1.0);
                assert!(delta > 0.0 && delta < 0.15);
                if step == 1 || step == 10 {
                    assert!(delta < 0.03);
                }
            }
            assert_eq!(motion.progress, target);
            assert!(!motion.running());
            assert!(!motion.advance(Instant::now()));
        }
    }

    #[test]
    fn reentry_reverses_the_last_frame_and_shortens_the_return_trip() {
        let mut motion = Motion::default();
        let start = Instant::now();
        assert!(motion.target(1.0, false, start));
        motion.target(0.0, true, start);
        motion.advance(start + Duration::from_millis(60));
        let before = motion.progress;
        assert!(before > 0.7 && before < 0.8);
        let back = start + Duration::from_millis(65);
        assert!(!motion.target(1.0, true, back));
        assert_eq!(motion.progress, before);
        motion.advance(back + Duration::from_millis(8));
        assert!(motion.progress > before);
        motion.target(1.0, true, back + Duration::from_millis(60));
        motion.advance(back + Duration::from_millis(110));
        assert_eq!(motion.progress, 1.0);
        assert!(!motion.running());
    }

    #[test]
    fn canceled_first_frame_and_direct_click_do_not_leave_an_animation() {
        let start = Instant::now();
        let mut motion = Motion::default();
        motion.target(1.0, true, start);
        assert!(!motion.target(0.0, true, start));
        assert!(!motion.running());
        motion.target(1.0, true, start);
        motion.advance(start + Duration::from_millis(40));
        assert!(motion.target(1.0, false, start));
        assert_eq!(motion.progress, 1.0);
        assert!(!motion.running());
        assert!(!motion.target(1.0, true, start));
        assert!(!motion.running());
    }
}
