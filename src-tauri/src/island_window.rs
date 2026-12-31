//! The island is a top-level window. It must never be attached to Explorer's
//! desktop view or inherit the desktop card's rectangular input region.
use crate::{island_media, AppState};
use deskisland_overlay::{
    model::{Island, IslandAction, Media, Placement, Track, Transport},
    screens, Overlay,
};
use std::{
    sync::{atomic::Ordering, Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

#[derive(Default)]
pub(crate) struct Host(Mutex<Option<Window>>);

struct Window {
    overlay: Overlay,
    presentation: Presentation,
}

#[derive(Default)]
struct Presentation {
    view: Option<Island>,
    error_until: Option<Instant>,
}

pub fn sync(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let state = app.state::<Arc<AppState>>();
    let active = enabled && !state.shutdown.load(Ordering::Relaxed);
    let handle = app.clone();
    state.island.set_enabled(active, move |action| {
        if let IslandAction::Control(id, action) = action {
            let app = handle.clone();
            tauri::async_runtime::spawn_blocking(move || control(&app, &id, action));
        }
    })
}

impl Host {
    fn set_enabled(
        &self,
        enabled: bool,
        dispatch: impl Fn(IslandAction) + Send + 'static,
    ) -> Result<(), String> {
        let mut window = self.0.lock().map_err(|e| e.to_string())?;
        if !enabled {
            window.take();
        } else if window.is_none() {
            *window = Some(Window {
                overlay: Overlay::start_embedded(dispatch)?,
                presentation: Presentation::default(),
            });
        }
        Ok(())
    }

    pub fn ready(&self) -> bool {
        self.0.lock().is_ok_and(|slot| slot.is_some())
    }

    pub fn stop(&self) {
        if let Ok(mut window) = self.0.lock() {
            window.take();
        }
    }

    // Reuse the existing desktop visibility tick and cached media. An unchanged
    // song, including changes only to the timeline, sends no window message.
    pub fn refresh(&self, state: &AppState) {
        self.change(|view| {
            let next = island_media::snapshot(state).and_then(|track| {
                let screen = screens::connected()
                    .into_iter()
                    .find(|s| s.display.primary)?;
                (!screen.fullscreen()).then_some((track, screen.placement))
            });
            view.replace(next, Instant::now())
        });
    }

    fn change(&self, f: impl FnOnce(&mut Presentation) -> bool) -> bool {
        let Ok(mut slot) = self.0.lock() else {
            return false;
        };
        let Some(window) = slot.as_mut() else {
            return false;
        };
        if !f(&mut window.presentation) {
            return false;
        }
        window.overlay.update(window.presentation.view.clone());
        true
    }
}

fn control(app: &AppHandle, id: &str, action: Transport) {
    let state = app.state::<Arc<AppState>>();
    if state.shutdown.load(Ordering::Relaxed)
        || !state
            .settings
            .lock()
            .is_ok_and(|settings| settings.island_enabled())
        || !state.island.change(|view| view.begin(id))
    {
        return;
    }
    let result = island_media::control(app, &state, id, action);
    state
        .island
        .change(|view| view.finish(id, result, Instant::now()));
}

impl Presentation {
    fn replace(&mut self, next: Option<(Track, Placement)>, now: Instant) -> bool {
        let Some((track, placement)) = next else {
            self.error_until = None;
            return self.view.take().is_some();
        };
        if let Some(view) = self.view.as_mut() {
            if view
                .media
                .current
                .as_ref()
                .is_some_and(|old| old.id == track.id)
            {
                let expired = self.error_until.is_some_and(|deadline| now >= deadline);
                if expired {
                    self.error_until = None;
                    view.media.error = None;
                }
                if view.media.current.as_ref() == Some(&track) && view.placement == placement {
                    return expired;
                }
                view.placement = placement;
                view.media.current = Some(track);
                return true;
            }
        }
        self.error_until = None;
        self.view = Some(Island {
            media: Media {
                current: Some(track),
                ..Default::default()
            },
            placement,
        });
        true
    }

    fn current(&mut self, id: &str) -> Option<&mut Media> {
        let media = &mut self.view.as_mut()?.media;
        (media.current.as_ref()?.id == id).then_some(media)
    }

    fn begin(&mut self, id: &str) -> bool {
        let Some(media) = self.current(id).filter(|media| !media.pending) else {
            return false;
        };
        media.pending = true;
        media.error = None;
        self.error_until = None;
        true
    }

    fn finish(&mut self, id: &str, result: Result<(), String>, now: Instant) -> bool {
        let Some(media) = self.current(id).filter(|media| media.pending) else {
            return false;
        };
        media.pending = false;
        media.error = result.err();
        self.error_until = media.error.as_ref().map(|_| now + Duration::from_secs(4));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> (Track, Placement) {
        (
            Track {
                id: id.into(),
                can_toggle: true,
                ..Default::default()
            },
            Placement {
                center_x: 960,
                top: 0,
                width: 1920,
                dpi: 96,
            },
        )
    }

    #[test]
    #[ignore = "Windows only, creates hidden native windows without a media source"]
    fn toggling_an_empty_island_releases_the_native_host() {
        let host = Host::default();
        assert!(!host.ready());
        for _ in 0..20 {
            host.set_enabled(true, |_| {}).unwrap();
            assert!(host.ready());
            host.set_enabled(true, |_| {}).unwrap();
            assert!(!host.change(|view| view.replace(None, Instant::now())));
            host.set_enabled(false, |_| {}).unwrap();
            assert!(!host.ready());
        }
        host.set_enabled(true, |_| {}).unwrap();
        host.stop();
        assert!(!host.ready());
    }

    #[test]
    fn changing_song_or_hiding_discards_old_requests() {
        let mut view = Presentation::default();
        let now = Instant::now();
        assert!(!view.begin("one"));
        assert!(view.replace(Some(song("one")), now));
        assert!(!view.begin("two"));
        assert!(view.begin("one"));
        assert!(!view.begin("one"));
        assert!(!view.replace(Some(song("one")), now));
        assert!(view.replace(Some(song("two")), now));
        assert!(view.begin("two"));
        assert!(!view.finish("one", Err("过期失败".into()), now));
        assert!(view.view.as_ref().unwrap().media.pending);
        assert!(view.replace(None, now));
        assert!(!view.finish("two", Ok(()), now));
        assert!(!view.replace(None, now));
    }

    #[test]
    fn only_changed_content_geometry_and_temporary_feedback_redraw() {
        let mut view = Presentation::default();
        let now = Instant::now();
        let mut item = song("one");
        assert!(view.replace(Some(item.clone()), now));
        assert!(view.begin("one"));
        assert!(view.finish("one", Err("操作失败".into()), now));
        assert!(!view.replace(Some(item.clone()), now));
        assert_eq!(
            view.view.as_ref().unwrap().media.error.as_deref(),
            Some("操作失败")
        );
        assert!(view.replace(Some(item.clone()), now + Duration::from_secs(4)));
        assert!(view.view.as_ref().unwrap().media.error.is_none());
        item.1.dpi = 144;
        assert!(view.replace(Some(item.clone()), now));
        item.0.playing = true;
        assert!(view.replace(Some(item.clone()), now));
        assert!(!view.replace(Some(item), now));
    }
}
