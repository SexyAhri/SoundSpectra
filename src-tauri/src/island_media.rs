use crate::{
    card_controls::{self, MediaAction, BUILTIN_SESSION},
    now_playing::{self, NowPlaying},
    AppState,
};
use deskisland_overlay::model::{Track, Transport};
use std::sync::Arc;
use tauri::AppHandle;

struct SelectedTrack {
    revision: u64,
    id: String,
    media: NowPlaying,
}

impl SelectedTrack {
    fn read(state: &AppState) -> Option<Self> {
        let source = state.audio_source.lock().ok()?;
        let media = now_playing::snapshot(state).ok()?;
        Self::from_snapshot(media, source.revision, now_playing::now())
    }

    fn from_snapshot(media: NowPlaying, revision: u64, observed: u64) -> Option<Self> {
        let pid = media.process_id.filter(|pid| *pid != 0)?;
        if media.title.trim().is_empty() || !card_controls::valid_observation(&media, observed) {
            return None;
        }
        if media.session_id == BUILTIN_SESSION {
            if pid != std::process::id() || !media.track_id.starts_with("music:") {
                return None;
            }
        } else if !media
            .track_id
            .strip_prefix(&format!("{revision}:"))
            .is_some_and(|track| !track.is_empty())
        {
            return None;
        }
        // 两种来源的会话和曲目标识都可能包含冒号，显式记录边界。
        let id = format!(
            "{revision}:{pid}:{}:{}{}",
            media.session_id.len(),
            media.session_id,
            media.track_id
        );
        Some(Self {
            revision,
            id,
            media,
        })
    }

    fn view(self) -> Track {
        let toggle = if self.media.playing {
            MediaAction::Pause
        } else {
            MediaAction::Play
        };
        Track {
            can_toggle: toggle.available(&self.media),
            can_next: MediaAction::Next.available(&self.media),
            can_previous: MediaAction::Previous.available(&self.media),
            playing: self.media.playing,
            id: self.id,
            title: self.media.title,
            artist: self.media.artist,
            source: self.media.source,
            artwork: self.media.cover,
        }
    }

    fn checked_action(&self, id: &str, action: Transport) -> Result<MediaAction, String> {
        if id != self.id {
            return Err("音源或歌曲已切换，请重新操作".into());
        }
        let action = match action {
            Transport::Previous => MediaAction::Previous,
            Transport::Next => MediaAction::Next,
            Transport::Play => MediaAction::Play,
            Transport::Pause => MediaAction::Pause,
        };
        if !action.available(&self.media) {
            return Err("播放器当前不支持此操作".into());
        }
        Ok(action)
    }
}

pub(crate) fn snapshot(state: &AppState) -> Option<Track> {
    SelectedTrack::read(state).map(SelectedTrack::view)
}

pub(crate) fn control(
    app: &AppHandle,
    state: &Arc<AppState>,
    id: &str,
    action: Transport,
) -> Result<(), String> {
    let selected = SelectedTrack::read(state).ok_or("当前没有可控制的歌曲")?;
    let action = selected.checked_action(id, action)?;
    card_controls::dispatch(
        app,
        state,
        action,
        &selected.media.track_id,
        &selected.media.session_id,
        Some(selected.revision),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card_controls::MediaCapabilities;

    #[test]
    #[ignore = "Requires QQ Music with an active Windows media session. Reads metadata only."]
    fn installed_qqmusic_island_read_only() {
        let media = now_playing::read_installed_player("qqmusic", 7).unwrap();
        let selected = SelectedTrack::from_snapshot(media.clone(), 7, now_playing::now())
            .expect("该播放器当前没有可确认的曲目");
        assert!(SelectedTrack::from_snapshot(media.clone(), 8, now_playing::now()).is_none());
        let view = selected.view();
        assert!(
            view.title == media.title && view.artist == media.artist && view.artwork == media.cover
        );
        assert!(view.source == media.source && !media.session_id.is_empty());
        assert_eq!(view.playing, media.playing);
        assert_eq!(view.can_previous, media.controls.previous);
        assert_eq!(view.can_next, media.controls.next);
        assert_eq!(
            view.can_toggle,
            if media.playing {
                media.controls.pause
            } else {
                media.controls.play
            }
        );
        eprintln!(
            "QQ Music read only, artwork={}, previous={}, toggle={}, next={}",
            view.artwork.is_some(),
            view.can_previous,
            view.can_toggle,
            view.can_next
        );
    }

    fn captured() -> NowPlaying {
        NowPlaying {
            title: "晨光".into(),
            artist: "示例歌手".into(),
            source: "QQ 音乐".into(),
            session_id: "Tencent.QQMusic".into(),
            process_id: Some(41),
            track_id: "7:song".into(),
            updated: 10_000,
            playback_available: true,
            playing: true,
            controls: MediaCapabilities {
                previous: false,
                next: true,
                play: false,
                pause: true,
            },
            ..NowPlaying::default()
        }
    }

    #[test]
    fn unavailable_observations_cannot_leave_a_visible_track() {
        for media in [
            NowPlaying {
                title: "  ".into(),
                ..captured()
            },
            NowPlaying {
                track_id: String::new(),
                ..captured()
            },
            NowPlaying {
                track_id: "6:song".into(),
                ..captured()
            },
            NowPlaying {
                process_id: None,
                ..captured()
            },
            NowPlaying {
                playback_available: false,
                ..captured()
            },
            NowPlaying {
                updated: 5_999,
                ..captured()
            },
            NowPlaying {
                updated: 12_001,
                ..captured()
            },
            NowPlaying {
                issue: Some("正在切换".into()),
                ..captured()
            },
        ] {
            assert!(SelectedTrack::from_snapshot(media, 7, 10_000).is_none());
        }
    }

    #[test]
    fn captured_track_exposes_only_its_available_direction_and_controls() {
        let original = SelectedTrack::from_snapshot(captured(), 7, 10_000).unwrap();
        assert!(original
            .checked_action(&original.id, Transport::Pause)
            .is_ok());
        assert!(original
            .checked_action(&original.id, Transport::Previous)
            .is_err());
        let view = original.view();
        assert!(view.playing && view.can_toggle && view.can_next && !view.can_previous);
        let mut paused = captured();
        paused.playing = false;
        paused.updated += 500;
        let updated = SelectedTrack::from_snapshot(paused, 7, 10_500).unwrap();
        assert_eq!(updated.id, view.id);
        assert!(updated.checked_action(&view.id, Transport::Pause).is_err());
        assert!(!updated.view().can_toggle);
        let mut read_only = captured();
        read_only.session_id.clear();
        let view = SelectedTrack::from_snapshot(read_only, 7, 10_000)
            .unwrap()
            .view();
        assert!(!view.can_toggle && !view.can_previous && !view.can_next);
    }

    #[test]
    fn source_process_session_and_track_changes_cancel_old_clicks() {
        let old = SelectedTrack::from_snapshot(captured(), 7, 10_000).unwrap();
        for changed in [
            NowPlaying {
                process_id: Some(42),
                ..captured()
            },
            NowPlaying {
                session_id: "netease-window:41".into(),
                ..captured()
            },
            NowPlaying {
                track_id: "7:other".into(),
                ..captured()
            },
        ] {
            let current = SelectedTrack::from_snapshot(changed, 7, 10_000).unwrap();
            assert!(current.checked_action(&old.id, Transport::Next).is_err());
        }
    }

    #[test]
    fn builtin_requires_the_current_source_revision_and_queue_generation() {
        let mut media = captured();
        media.process_id = Some(std::process::id());
        media.session_id = BUILTIN_SESSION.into();
        media.track_id = "music:2:same".into();
        let old = SelectedTrack::from_snapshot(media.clone(), 7, 10_000).unwrap();
        let switched = SelectedTrack::from_snapshot(media.clone(), 8, 10_000).unwrap();
        assert!(switched.checked_action(&old.id, Transport::Next).is_err());
        media.track_id = "music:3:same".into();
        let restarted = SelectedTrack::from_snapshot(media, 7, 10_000).unwrap();
        assert!(restarted.checked_action(&old.id, Transport::Next).is_err());
    }
}
