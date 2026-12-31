use crate::model::{IslandAction, Media, Placement, Track, Transport};
use windows::Win32::Foundation::{POINT, SIZE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Expand,
    Control(Transport),
    Sources,
}

pub(super) fn buttons(track: &Track) -> [(Transport, f32); 3] {
    let main = if track.playing {
        Transport::Pause
    } else {
        Transport::Play
    };
    [
        (Transport::Previous, 173.0),
        (main, 225.0),
        (Transport::Next, 277.0),
    ]
}
pub(super) const BUTTON_Y: f32 = 80.0;
pub(super) const SOURCE_X: f32 = 315.0;
pub(super) const SOURCE_Y: f32 = 26.0;

impl Target {
    pub fn enabled(self, media: &Media) -> bool {
        let Some(track) = &media.current else {
            return false;
        };
        match self {
            Self::Expand => true,
            Self::Sources => media.sources.len() > 1,
            Self::Control(action) => {
                !media.pending
                    && match action {
                        Transport::Previous => track.can_previous,
                        Transport::Play | Transport::Pause => track.can_toggle,
                        Transport::Next => track.can_next,
                    }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub scale: f32,
    pub progress: f32,
    pub origin: POINT,
    pub size: SIZE,
}

impl Layout {
    pub fn new(area: Placement, progress: f32) -> Self {
        let scale = (area.dpi as f32 / 96.0).min(area.width as f32 / 376.0);
        let size = SIZE {
            cx: ((220.0 + 140.0 * progress) * scale).round() as i32,
            cy: ((36.0 + 76.0 * progress) * scale).round() as i32,
        };
        // 最后一点位移可能已被像素取整。此时画面与命中都按展开状态处理。
        let progress = if size.cx == (360.0 * scale).round() as i32
            && size.cy == (112.0 * scale).round() as i32
        {
            1.0
        } else {
            progress
        };
        let origin = POINT {
            x: area.center_x - size.cx / 2,
            y: area.top + (8.0 * scale).round() as i32,
        };
        Self {
            scale,
            progress,
            origin,
            size,
        }
    }

    pub fn target(&self, media: &Media, x: i32, y: i32) -> Option<Target> {
        let x = x as f32 / self.scale;
        let y = y as f32 / self.scale;
        let target = if self.progress < 1.0 {
            Target::Expand
        } else if (x - SOURCE_X).abs() <= 32.0 && (y - SOURCE_Y).abs() <= 15.0 {
            Target::Sources
        } else if (y - BUTTON_Y).abs() <= 21.0 {
            let (action, _) = buttons(media.current.as_ref()?)
                .into_iter()
                .find(|(_, center)| (x - center).abs() <= 21.0)?;
            Target::Control(action)
        } else {
            return None;
        };
        target.enabled(media).then_some(target)
    }
}

#[derive(Default)]
pub(super) struct Pointer {
    pub hover: Option<Target>,
    pressed: Option<(Target, String)>,
}

impl Pointer {
    pub fn press(&mut self, media: &Media, target: Option<Target>) {
        self.pressed = target.zip(media.current.as_ref().map(|track| track.id.clone()));
    }

    pub fn pressed(&self) -> Option<Target> {
        self.pressed.as_ref().map(|(target, _)| *target)
    }

    // 同一位置的播放与暂停是两个不同目标。按下到松开期间换源或改变操作都取消点击。
    pub fn release(&mut self, media: &Media, hit: Option<Target>) -> Option<IslandAction> {
        let (target, id) = self.pressed.take()?;
        if hit != Some(target) || id != media.current.as_ref()?.id {
            return None;
        }
        match target {
            Target::Control(action) => Some(IslandAction::Control(id, action)),
            Target::Sources => Some(IslandAction::OpenPanel),
            Target::Expand => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn media() -> Media {
        Media {
            current: Some(Track {
                id: "first".into(),
                can_toggle: true,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn area(dpi: u32) -> Placement {
        Placement {
            center_x: -960,
            top: 60,
            width: 1920,
            dpi,
        }
    }

    #[test]
    fn dpi_and_monitor_origin_match_visible_controls() {
        for dpi in [96, 120, 144, 192] {
            let layout = Layout::new(area(dpi), 1.0);
            assert_eq!(layout.origin.x + layout.size.cx / 2, -960);
            assert_eq!(layout.origin.y, 60 + (8 * dpi / 96) as i32);
            let x = (225 * dpi / 96) as i32;
            let y = (80 * dpi / 96) as i32;
            assert_eq!(
                layout.target(&media(), x, y),
                Some(Target::Control(Transport::Play))
            );
            assert_eq!(Layout::new(area(dpi), 0.0).size.cy, (36 * dpi / 96) as i32);
        }
    }

    #[test]
    fn rounded_final_frame_already_uses_the_visible_controls() {
        let layout = Layout::new(area(96), 0.998);
        assert_eq!(layout.size, Layout::new(area(96), 1.0).size);
        assert_eq!(
            layout.target(&media(), 225, 80),
            Some(Target::Control(Transport::Play))
        );
        let mut pointer = Pointer::default();
        pointer.press(&media(), Some(Target::Expand));
        assert!(pointer
            .release(&media(), layout.target(&media(), 225, 80))
            .is_none());
    }

    #[test]
    fn controls_only_exist_when_available_and_fully_expanded() {
        let mut media = media();
        let layout = Layout::new(area(96), 1.0);
        assert_eq!(layout.target(&media, 173, 80), None);
        assert_eq!(layout.target(&media, 277, 80), None);
        assert_eq!(layout.target(&media, 315, 26), None);
        media.sources = ["a", "b"]
            .map(|id| Source {
                id: id.into(),
                label: id.into(),
            })
            .into();
        assert_eq!(layout.target(&media, 315, 26), Some(Target::Sources));
        assert_eq!(
            Layout::new(area(96), 0.9).target(&media, 225, 80),
            Some(Target::Expand)
        );
        media.pending = true;
        assert_eq!(layout.target(&media, 225, 80), None);
    }

    #[test]
    fn held_play_button_cannot_reverse_direction_after_a_state_change() {
        let mut pointer = Pointer::default();
        let layout = Layout::new(area(96), 1.0);
        let mut media = media();
        for (playing, initial, updated) in [
            (true, Transport::Pause, Transport::Play),
            (false, Transport::Play, Transport::Pause),
        ] {
            media.current.as_mut().unwrap().playing = playing;
            let down = layout.target(&media, 225, 80);
            assert_eq!(down, Some(Target::Control(initial)));
            pointer.press(&media, down);
            media.current.as_mut().unwrap().playing = !playing;
            let up = layout.target(&media, 225, 80);
            assert_eq!(up, Some(Target::Control(updated)));
            assert!(pointer.release(&media, up).is_none());
            pointer.press(&media, up);
            assert!(matches!(
                pointer.release(&media, up),
                Some(IslandAction::Control(id, action)) if id == "first" && action == updated
            ));
        }
    }

    #[test]
    fn press_cannot_jump_to_a_new_session_or_another_button() {
        let mut pointer = Pointer::default();
        let layout = Layout::new(area(96), 1.0);
        let mut media = media();
        let play = layout.target(&media, 225, 80);
        pointer.press(&media, play);
        media.current.as_mut().unwrap().id = "second".into();
        assert!(pointer.release(&media, play).is_none());
        pointer.press(&media, play);
        assert!(pointer.release(&media, None).is_none());
        pointer.press(&media, play);
        assert!(matches!(
            pointer.release(&media, play),
            Some(IslandAction::Control(id, Transport::Play)) if id == "second"
        ));
        assert!(pointer.release(&media, play).is_none());
    }
}
