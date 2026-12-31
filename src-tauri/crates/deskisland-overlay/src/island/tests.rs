use super::*;
use crate::model::{Media, Placement, Source, Track, Transport};
use std::time::Duration;
use windows::Win32::{
    Foundation::{POINT, RECT},
    UI::HiDpi::GetDpiForWindow,
};

static DESKTOP_TEST: Mutex<()> = Mutex::new(());

pub(super) fn sample() -> Island {
    Island {
        placement: Placement {
            center_x: 960,
            top: 0,
            width: 1920,
            dpi: 96,
        },
        media: Media {
            current: Some(Track {
                id: "test-source".into(),
                title: "北方的信 · Letters from the North".into(),
                artist: "DeskIsland".into(),
                source: "测试播放器".into(),
                playing: true,
                can_previous: true,
                can_toggle: true,
                can_next: true,
                ..Default::default()
            }),
            ..Default::default()
        },
    }
}

#[test]
fn notice_reuses_compact_geometry_at_every_scale_and_needs_no_track() {
    let _drawing = DrawingSession::start().unwrap();
    assert!(Presentation::new(None, None).is_none());
    let mut placement = sample().placement;
    for dpi in [96, 120, 144, 192] {
        placement.dpi = dpi;
        let text = "Codex CLI #17 · 本轮已回复".to_owned();
        let view = Presentation::new(None, Some((placement, text.clone()))).unwrap();
        assert!(view.island.media.current.is_none());
        let frame = paint::notice(placement, &text).unwrap();
        let blank = paint::notice(placement, "").unwrap();
        let compact = layout::Layout::new(placement, 0.0);
        assert_eq!(frame.layout.size, compact.size);
        assert_eq!(frame.layout.origin, compact.origin);
        assert!(!frame.contains(0, 0));
        assert!(frame.contains(compact.size.cx / 2, compact.size.cy / 2));
        assert!(frame.pixels() != blank.pixels());
    }
}

#[test]
fn real_bitmap_tracks_transparent_corners_and_draws_metadata() {
    let _drawing = DrawingSession::start().unwrap();
    let mut island = sample();
    for dpi in [96, 120, 144, 192] {
        island.placement.dpi = dpi;
        for progress in [0.0, 0.5, 1.0] {
            let frame = paint::render(&island, progress, &Pointer::default(), None).unwrap();
            let size = frame.layout.size;
            for x in [0, size.cx - 1] {
                for y in [0, size.cy - 1] {
                    assert!(!frame.contains(x, y));
                }
            }
            assert!(frame.contains(size.cx / 2, size.cy / 2));
            let mid = size.cx as usize / 2;
            let lit = frame
                .pixels()
                .chunks_exact(size.cx as usize)
                .take((38 * dpi / 96) as usize)
                .flat_map(|row| &row[mid - 30..mid + 30])
                .filter(|pixel| *pixel & 0xff > 170)
                .count();
            assert!(lit > 5, "曲名未绘制，DPI {dpi}，progress {progress}");
        }
    }
}

#[test]
fn decodes_artwork_and_falls_back_on_invalid_image() {
    let _drawing = DrawingSession::start().unwrap();
    let island = sample();
    assert!(Artwork::decode("data:image/jpeg;base64,bm90LWltYWdl", 96).is_none());
    // 2 × 2 红色 BMP，用中央像素验证真实解码、缩放与绘制。
    let image = Artwork::decode("data:image/bmp;base64,Qk1GAAAAAAAAADYAAAAoAAAAAgAAAAIAAAABABgAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAD/AAD/AAAAAP8AAP8AAA==", 96).unwrap();
    let frame = paint::render(&island, 1.0, &Pointer::default(), Some(&image)).unwrap();
    let center = frame.pixels()[56 * 360 + 56];
    assert!(center & 0xff0000 > 0xd00000 && center & 0xffff < 0x1010);
}

#[test]
fn source_title_fallback_does_not_repeat_on_a_second_line() {
    let _drawing = DrawingSession::start().unwrap();
    let mut island = sample();
    let track = island.media.current.as_mut().unwrap();
    track.artist.clear();
    track.title.clone_from(&track.source);
    let pointer = Pointer::default();
    let fallback = paint::render(&island, 1.0, &pointer, None).unwrap();
    island.media.current.as_mut().unwrap().source.clear();
    let title_only = paint::render(&island, 1.0, &pointer, None).unwrap();
    assert!(fallback.pixels() == title_only.pixels());
}

#[test]
fn multi_source_and_error_states_are_visible() {
    let _drawing = DrawingSession::start().unwrap();
    let mut island = sample();
    let pointer = Pointer::default();
    let single = paint::render(&island, 1.0, &pointer, None).unwrap();
    island.media.sources = ["a", "b"]
        .map(|id| Source {
            id: id.into(),
            label: id.into(),
        })
        .into();
    let multi = paint::render(&island, 1.0, &pointer, None).unwrap();
    assert_ne!(
        single.pixels()[24 * 360 + 290],
        multi.pixels()[24 * 360 + 290]
    );
    island.media.error = Some("无法切换曲目".into());
    let error = paint::render(&island, 1.0, &pointer, None).unwrap();
    let line = 36 * 360..55 * 360;
    assert_ne!(&multi.pixels()[line.clone()], &error.pixels()[line]);
}

fn wait_for(condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(3), "浮层等待超时");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn pointer_activation_handler_declines_focus() {
    // WM_POINTERACTIVATE 需要 Windows 正在处理的指针标识。这里只验证窗口过程，不模拟触笔设备。
    let result = unsafe { window_proc(HWND::default(), WM_POINTERACTIVATE, WPARAM(0), LPARAM(0)) };
    assert_eq!(result, LRESULT(PA_NOACTIVATE as _));
}

#[test]
#[ignore = "在未锁定的 Windows 桌面短暂显示隔离浮层，只给自己的 HWND 发送测试消息"]
fn desktop_overlay() {
    let _exclusive = DESKTOP_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let (actions, received) = mpsc::channel();
    let overlay = Overlay::start(move |action| {
        let _ = actions.send(action);
    })
    .unwrap();
    let hwnd = HWND(overlay.hwnd as _);
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let screens = crate::screens::connected();
        assert!(!screens.is_empty(), "当前桌面未检测到显示器");
        assert!(!IsWindowVisible(hwnd).as_bool());
        let foreground = GetForegroundWindow();
        let styles = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as _);
        assert!(
            styles.contains(WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST)
        );
        assert_eq!(foreground, GetForegroundWindow());
        assert_eq!(
            SendMessageW(hwnd, WM_MOUSEACTIVATE, None, None),
            LRESULT(MA_NOACTIVATE as _)
        );
        let window_rect = || {
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect).unwrap();
            rect
        };
        let click = |x: i32, y: i32| {
            let lp = LPARAM(((y << 16) | x) as isize);
            SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(lp));
            SendMessageW(hwnd, WM_LBUTTONUP, None, Some(lp));
        };
        let mut previous_center = None;
        for screen in screens {
            let placement = screen.placement;
            let compact = layout::Layout::new(placement, 0.0);
            let expanded = layout::Layout::new(placement, 1.0);
            let mut island = Island {
                placement,
                ..sample()
            };
            overlay.update(Some(island.clone()));
            wait_for(|| {
                let rect = window_rect();
                IsWindowVisible(hwnd).as_bool()
                    && rect.left >= screen.bounds.left
                    && rect.right <= screen.bounds.right
                    && rect.top >= screen.bounds.top
                    && rect.bottom <= screen.bounds.bottom
            });
            let check_layout = |layout: layout::Layout| {
                let rect = window_rect();
                assert_eq!(GetDpiForWindow(hwnd), placement.dpi);
                assert_eq!(rect.right - rect.left, layout.size.cx);
                assert_eq!(rect.bottom - rect.top, layout.size.cy);
                assert_eq!(rect.left + layout.size.cx / 2, placement.center_x);
                assert_eq!(
                    rect.top - placement.top,
                    (8.0 * layout.scale).round() as i32
                );
                assert_ne!(WindowFromPoint(layout.origin), hwnd);
                assert_eq!(foreground, GetForegroundWindow());
                rect
            };
            let compact_rect = check_layout(compact);
            let center = POINT {
                x: placement.center_x,
                y: compact_rect.top + compact.size.cy / 2,
            };
            assert_eq!(WindowFromPoint(center), hwnd);
            if let Some(previous) = previous_center.replace(center) {
                assert_ne!(WindowFromPoint(previous), hwnd, "切屏后旧工作区仍命中浮层");
            }
            click(compact.size.cx / 2, compact.size.cy / 2);
            check_layout(expanded);
            assert!(received.try_recv().is_err());
            let x = (225.0 * expanded.scale).round() as i32;
            let y = (80.0 * expanded.scale).round() as i32;
            let control = POINT {
                x: expanded.origin.x + x,
                y: expanded.origin.y + y,
            };
            assert_eq!(WindowFromPoint(control), hwnd);
            click(x, y);
            assert!(matches!(received.recv_timeout(Duration::from_secs(1)),
                Ok(IslandAction::Control(id, Transport::Pause)) if id == "test-source"));

            // 两次鼠标消息之间向本窗口送达同会话的新播放状态。
            let lp = LPARAM(((y << 16) | x) as isize);
            SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(lp));
            island.media.current.as_mut().unwrap().playing = false;
            overlay.update(Some(island));
            SendMessageW(hwnd, UPDATE, None, None);
            SendMessageW(hwnd, WM_LBUTTONUP, None, Some(lp));
            assert!(received.try_recv().is_err());
            click(x, y);
            assert!(matches!(received.recv_timeout(Duration::from_secs(1)),
                Ok(IslandAction::Control(id, Transport::Play)) if id == "test-source"));
            assert_eq!(foreground, GetForegroundWindow());
            SendMessageW(hwnd, WM_MOUSELEAVE, None, None);
            wait_for(|| window_rect() == compact_rect);
            assert_eq!(WindowFromPoint(center), hwnd);
            assert_ne!(WindowFromPoint(control), hwnd);
            assert_eq!(foreground, GetForegroundWindow());
            println!(
                "{}，{} DPI，中心 X={}，距工作区顶部 {} px，收放和命中通过",
                screen.display.label,
                placement.dpi,
                placement.center_x,
                compact_rect.top - placement.top
            );
        }
        overlay.update(None);
        wait_for(|| !IsWindowVisible(hwnd).as_bool());
        assert_ne!(WindowFromPoint(previous_center.unwrap()), hwnd);
        overlay.shutdown();
        assert!(!IsWindow(Some(hwnd)).as_bool());
    }
}

#[test]
#[ignore = "仅向本测试的两个真实 HWND 模拟会话消息，不实际锁屏或控制播放器"]
fn embedded_overlay_session_and_window_identity() {
    let _exclusive = DESKTOP_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let standalone = Overlay::start(|_| {}).unwrap();
    let embedded = Overlay::start_embedded(|_| {}).unwrap();
    let first = HWND(standalone.hwnd as _);
    let second = HWND(embedded.hwnd as _);
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        for (hwnd, class, title) in [
            (first, "DeskIsland.NativeOverlay", "DeskIsland Overlay"),
            (second, "SoundSpectra.NativeIsland", "SoundSpectra Island"),
        ] {
            let mut text = [0; 64];
            let len = GetClassNameW(hwnd, &mut text);
            assert_eq!(String::from_utf16_lossy(&text[..len as usize]), class);
            let len = GetWindowTextW(hwnd, &mut text);
            assert_eq!(String::from_utf16_lossy(&text[..len as usize]), title);
        }
        let mut island = Island {
            placement: crate::screens::connected()[0].placement,
            ..sample()
        };
        let session = |hwnd, event: u32| {
            SendMessageW(
                hwnd,
                WM_WTSSESSION_CHANGE,
                Some(WPARAM(event as usize)),
                None,
            );
        };
        standalone.update(Some(island.clone()));
        wait_for(|| IsWindowVisible(first).as_bool());
        session(first, WTS_SESSION_LOCK);
        assert!(IsWindowVisible(first).as_bool());
        standalone.shutdown();
        assert!(!IsWindow(Some(first)).as_bool());
        assert!(IsWindow(Some(second)).as_bool());

        embedded.update(Some(island.clone()));
        wait_for(|| IsWindowVisible(second).as_bool());
        let layout = layout::Layout::new(island.placement, 0.0);
        let center = POINT {
            x: island.placement.center_x,
            y: layout.origin.y + layout.size.cy / 2,
        };
        assert_eq!(WindowFromPoint(center), second);
        session(second, WTS_SESSION_LOCK);
        assert!(!IsWindowVisible(second).as_bool());
        assert_ne!(WindowFromPoint(center), second);
        island.placement.center_x += 36;
        let expected_x = island.placement.center_x;
        embedded.update(Some(island));
        SendMessageW(second, UPDATE, None, None);
        assert!(!IsWindowVisible(second).as_bool());
        session(second, WTS_SESSION_UNLOCK);
        wait_for(|| IsWindowVisible(second).as_bool());
        let mut rect = RECT::default();
        GetWindowRect(second, &mut rect).unwrap();
        assert_eq!(rect.left + (rect.right - rect.left) / 2, expected_x);
        session(second, WTS_SESSION_LOCK);
        embedded.update(None);
        session(second, WTS_SESSION_UNLOCK);
        SendMessageW(second, UPDATE, None, None);
        assert!(!IsWindowVisible(second).as_bool());
        assert_ne!(WindowFromPoint(center), second);
        embedded.shutdown();
        assert!(!IsWindow(Some(second)).as_bool());
    }
}
