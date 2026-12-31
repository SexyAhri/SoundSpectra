mod layout;
mod motion;
mod paint;
mod surface;

#[cfg(test)]
mod tests;

use std::{
    cell::RefCell,
    mem::size_of,
    sync::{
        mpsc::{self, Receiver, Sender},
        Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    core::{w, BOOL, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Dwm::DwmFlush,
        System::{
            Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{
                WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
                NOTIFY_FOR_THIS_SESSION,
            },
        },
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            WindowsAndMessaging::*,
        },
    },
};

use crate::model::{Island, IslandAction, Placement};
use layout::{Pointer, Target};
use motion::{Motion, ENTER_DELAY_MS, LEAVE_DELAY_MS};
use surface::{cover_pixels, Artwork, DrawingSession, Frame};

const CLASS: PCWSTR = w!("DeskIsland.NativeOverlay");
/// 宿主可通过此类名定位 SoundSpectra 浮层，再按可见性和所在显示器决定是否避让。
pub const EMBEDDED_CLASS: PCWSTR = w!("SoundSpectra.NativeIsland");
const UPDATE: u32 = WM_APP + 10;
const HOVER: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Session {
    Standalone,
    Embedded,
    Locked,
}

#[derive(PartialEq, Eq)]
struct Presentation {
    island: Island,
    notice: Option<String>,
}

impl Presentation {
    fn new(next: Option<Island>, notice: Option<(Placement, String)>) -> Option<Self> {
        let island = next.filter(|v| v.media.current.is_some()).or_else(|| {
            Some(Island {
                placement: notice.as_ref()?.0,
                media: Default::default(),
            })
        })?;
        Some(Self {
            island,
            notice: notice.map(|(_, text)| text),
        })
    }
}

/// 独立的非激活窗口。回调在窗口消息线程执行，宿主应将耗时操作投递给自己的工作线程。
pub struct Overlay {
    hwnd: isize,
    updates: Sender<Option<Presentation>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Overlay {
    /// 独立版由宿主统一管理锁屏、全屏和手动隐藏。
    pub fn start(dispatch: impl Fn(IslandAction) + Send + 'static) -> Result<Self, String> {
        Self::launch(Session::Standalone, dispatch)
    }

    /// 嵌入版自行监听当前会话的锁屏与解锁，使用独立窗口类名。
    pub fn start_embedded(
        dispatch: impl Fn(IslandAction) + Send + 'static,
    ) -> Result<Self, String> {
        Self::launch(Session::Embedded, dispatch)
    }

    fn launch(
        session: Session,
        dispatch: impl Fn(IslandAction) + Send + 'static,
    ) -> Result<Self, String> {
        let (updates, inbox) = mpsc::channel();
        let (ready, startup) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("deskisland-overlay".into())
            .spawn(move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                if initialized.is_err() {
                    let _ = ready.send(Err("无法初始化浮层线程".to_owned()));
                    return;
                }
                if let Err(error) = run(session, inbox, Box::new(dispatch), &ready) {
                    let _ = ready.send(Err(error));
                }
                unsafe { CoUninitialize() };
            })
            .map_err(|error| error.to_string())?;
        let hwnd = startup.recv().map_err(|error| error.to_string())??;
        Ok(Self {
            hwnd,
            updates,
            thread: Mutex::new(Some(worker)),
        })
    }

    /// 更新当前显示内容。传入 None 会撤销显示和命中区，锁屏时也会清除待恢复的内容。
    pub fn update(&self, next: Option<Island>) {
        self.update_with_notice(next, None);
    }

    /// 宿主负责提示到期。与媒体一起提交，避免分两次切换时清除原有按压和动画。
    pub fn update_with_notice(&self, next: Option<Island>, notice: Option<(Placement, String)>) {
        if self.updates.send(Presentation::new(next, notice)).is_ok() {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.hwnd as _)), UPDATE, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn shutdown(&self) {
        let thread = self.thread.lock().unwrap().take();
        if let Some(thread) = thread {
            if !thread.is_finished() {
                unsafe {
                    let _ =
                        PostMessageW(Some(HWND(self.hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            let _ = thread.join();
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.shutdown();
    }
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
}

fn run(
    session: Session,
    inbox: Receiver<Option<Presentation>>,
    dispatch: Box<dyn Fn(IslandAction)>,
    ready: &Sender<Result<isize, String>>,
) -> Result<(), String> {
    let _drawing = DrawingSession::start()?;
    let (class_name, title) = match session {
        Session::Standalone => (CLASS, w!("DeskIsland Overlay")),
        Session::Embedded | Session::Locked => (EMBEDDED_CLASS, w!("SoundSpectra Island")),
    };
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)
            .map_err(|error| error.to_string())?
            .into();
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread().to_string());
        }
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST,
            class_name,
            title,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        );
        if let Ok(hwnd) = window {
            if session == Session::Embedded {
                if let Err(error) = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) {
                    let _ = DestroyWindow(hwnd);
                    let _ = UnregisterClassW(class_name, Some(instance));
                    return Err(format!("无法监听当前 Windows 会话，{error}"));
                }
            }
            WINDOW.set(Some(Window {
                hwnd,
                session,
                inbox,
                dispatch,
                view: None,
                frame: None,
                artwork: None,
                pointer: Pointer::default(),
                inside: false,
                hover_due: None,
                motion: Motion::default(),
            }));
            let _ = ready.send(Ok(hwnd.0 as isize));
            message_loop();
            WINDOW.set(None);
        }
        let _ = UnregisterClassW(class_name, Some(instance));
        window.map(|_| ()).map_err(|error| error.to_string())
    }
}

// 只在收放期间等待桌面合成。浮层有独立的消息线程，不阻塞宿主与媒体订阅。
fn message_loop() {
    let mut msg = MSG::default();
    loop {
        let moving = WINDOW.with_borrow(|slot| slot.as_ref().is_some_and(|w| w.motion.running()));
        unsafe {
            if !moving {
                if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
            if DwmFlush().is_err() {
                thread::sleep(Duration::from_millis(16));
            }
            // 先应用等待期间到达的移入、移出、隐藏和关闭，再决定这一帧的方向。
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        WINDOW.with_borrow_mut(|slot| {
            if let Some(window) = slot {
                window.advance_frame(Instant::now());
            }
        });
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as _),
        WM_POINTERACTIVATE => return LRESULT(PA_NOACTIVATE as _),
        _ => {}
    }
    // 窗口更新可能同步重入窗口过程。嵌套的系统消息交由默认处理，避免重复借用状态。
    let result = WINDOW.with(|slot| {
        let mut window = slot.try_borrow_mut().ok()?;
        window.as_mut()?.handle(msg, wp, lp)
    });
    result.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

struct Window {
    hwnd: HWND,
    session: Session,
    inbox: Receiver<Option<Presentation>>,
    dispatch: Box<dyn Fn(IslandAction)>,
    view: Option<Presentation>,
    artwork: Option<Artwork>,
    frame: Option<Frame>,
    pointer: Pointer,
    inside: bool,
    hover_due: Option<Instant>,
    motion: Motion,
}

impl Window {
    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let x = lp.0 as i16 as i32;
        let y = (lp.0 >> 16) as i16 as i32;
        match msg {
            WM_DESTROY => unsafe {
                if self.session != Session::Standalone {
                    let _ = WTSUnRegisterSessionNotification(self.hwnd);
                }
                PostQuitMessage(0);
            },
            WM_WTSSESSION_CHANGE => match (self.session, wp.0 as u32) {
                (Session::Embedded, WTS_SESSION_LOCK) => {
                    self.session = Session::Locked;
                    self.hide();
                }
                (Session::Locked, WTS_SESSION_UNLOCK) => {
                    self.session = Session::Embedded;
                    // 解锁消息可能先于已排队的更新到达，直接恢复最后一次提交的内容。
                    let saved = self.view.take();
                    let latest = self.inbox.try_iter().last().unwrap_or(saved);
                    self.update(latest);
                }
                _ => return None,
            },
            UPDATE => {
                if let Some(next) = self.inbox.try_iter().last() {
                    self.update(next);
                }
            }
            WM_NCHITTEST => {
                let interactive = self
                    .view
                    .as_ref()
                    .is_some_and(|v| v.island.media.current.is_some());
                let inside = interactive
                    && self.frame.as_ref().is_some_and(|frame| {
                        let origin = frame.layout.origin;
                        frame.contains(x - origin.x, y - origin.y)
                    });
                return Some(LRESULT(if inside {
                    HTCLIENT as _
                } else {
                    HTTRANSPARENT as _
                }));
            }
            WM_SETCURSOR => return Some(LRESULT(1)),
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => self.mouse(msg, x, y),
            WM_MOUSELEAVE | WM_CANCELMODE => self.leave(),
            WM_TIMER if wp.0 == HOVER => self.hover_timer(),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn update(&mut self, next: Option<Presentation>) {
        if self.session == Session::Locked {
            self.view = next;
            return;
        }
        let Some(next) = next else {
            self.hide();
            return;
        };
        let old = self.view.as_ref();
        if old == Some(&next) {
            return;
        }
        let old = old.map(|v| &v.island);
        let old_track = old.and_then(|v| v.media.current.as_ref());
        let track = next.island.media.current.as_ref();
        let dpi = next.island.placement.dpi;
        let cover = track.and_then(|v| v.artwork.as_deref());
        if old_track.and_then(|v| v.artwork.as_deref()) != cover
            || old.is_some_and(|v| cover_pixels(v.placement.dpi) != cover_pixels(dpi))
        {
            self.artwork = cover.and_then(|uri| Artwork::decode(uri, dpi));
        }
        if old_track.map(|v| &v.id) != track.map(|v| &v.id) || next.island.media.pending {
            self.pointer = Pointer::default();
        }
        if old.is_none() || old_track.is_some() != track.is_some() {
            // 分层窗口只有提示时连不透明像素也要透传到下层进程。
            unsafe {
                let style = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
                let flag = WS_EX_TRANSPARENT.0;
                let next_style = if track.is_some() {
                    style & !flag
                } else {
                    style | flag
                };
                if style != next_style {
                    SetWindowLongW(self.hwnd, GWL_EXSTYLE, next_style as i32);
                }
            }
        }
        if track.is_none() || old.is_some_and(|v| v.placement != next.island.placement) {
            self.reset_motion();
        }
        self.view = Some(next);
        self.redraw();
    }

    fn redraw(&mut self) {
        if self.session == Session::Locked {
            return;
        }
        let Some(view) = &self.view else { return };
        let notice = view.notice.as_deref().filter(|_| {
            !self.inside && self.pointer.pressed().is_none() && self.motion.progress == 0.0
        });
        let result = if let Some(text) = notice {
            paint::notice(view.island.placement, text)
        } else {
            paint::render(
                &view.island,
                self.motion.progress,
                &self.pointer,
                self.artwork.as_ref(),
            )
        }
        .and_then(|frame| {
            frame.present(self.hwnd)?;
            if self.frame.is_none() {
                unsafe {
                    SetWindowPos(
                        self.hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                    )
                }
                .map_err(|error| error.to_string())?;
            }
            Ok(frame)
        });
        match result {
            Ok(frame) => self.frame = Some(frame),
            Err(error) => {
                eprintln!("浮层显示失败，{error}");
                self.hide();
            }
        }
    }

    fn reset_motion(&mut self) {
        self.cancel_hover();
        self.motion = Motion::default();
        self.inside = false;
        self.pointer = Pointer::default();
    }

    fn hide(&mut self) {
        self.reset_motion();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.frame = None;
        if self.session != Session::Locked {
            self.view = None;
        }
        self.artwork = None;
    }

    fn mouse(&mut self, msg: u32, x: i32, y: i32) {
        let (Some(view), Some(frame)) = (&self.view, &self.frame) else {
            return;
        };
        if view.island.media.current.is_none() {
            return;
        }
        if !frame.contains(x, y) {
            self.leave();
            return;
        }
        let restore_media = view.notice.is_some() && !self.inside && self.motion.progress == 0.0;
        let view = &view.island;
        let target = frame.layout.target(&view.media, x, y);
        let changed = self.pointer.hover != target;
        self.pointer.hover = target;
        if msg == WM_LBUTTONDOWN {
            self.pointer.press(&view.media, target);
            self.cancel_hover();
            if target != Some(Target::Expand) || restore_media {
                self.redraw();
            }
            return;
        }
        let mut expand = false;
        if msg == WM_LBUTTONUP {
            expand = target == Some(Target::Expand) && self.pointer.pressed() == target;
            if let Some(action) = self.pointer.release(&view.media, target) {
                (self.dispatch)(action);
            }
        }
        if !self.inside {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            self.inside = unsafe { TrackMouseEvent(&mut track) }.is_ok();
            self.cancel_hover();
            if !expand && self.inside {
                if self.motion.running() {
                    self.animate_to(1.0, false);
                } else if self.motion.progress == 0.0 {
                    self.defer_hover(ENTER_DELAY_MS);
                }
            }
        }
        if expand {
            self.animate_to(1.0, true);
            return;
        }
        if msg == WM_MOUSEMOVE {
            set_cursor(target);
        }
        // 紧凑条和中间帧不绘制按钮悬停态，鼠标移动无需额外绘制。
        if restore_media || self.motion.progress == 1.0 && (changed || msg == WM_LBUTTONUP) {
            self.redraw();
        }
    }

    fn leave(&mut self) {
        let highlight = self.pointer.hover.is_some() && self.motion.progress == 1.0;
        self.pointer = Pointer::default();
        if !self.inside {
            return;
        }
        self.inside = false;
        self.cancel_hover();
        if self.motion.running() {
            self.animate_to(0.0, false);
        } else if self.motion.progress == 1.0 {
            self.defer_hover(LEAVE_DELAY_MS);
        }
        if highlight
            || self.motion.progress == 0.0 && self.view.as_ref().is_some_and(|v| v.notice.is_some())
        {
            self.redraw();
        }
    }

    fn defer_hover(&mut self, ms: u32) {
        self.hover_due = Some(Instant::now() + Duration::from_millis(ms.into()));
        if unsafe { SetTimer(Some(self.hwnd), HOVER, ms, None) } == 0 {
            self.hover_due = None;
            self.animate_to(if self.inside { 1.0 } else { 0.0 }, false);
        }
    }

    fn cancel_hover(&mut self) {
        if self.hover_due.take().is_some() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), HOVER);
            }
        }
    }

    fn hover_timer(&mut self) {
        let Some(due) = self.hover_due else { return };
        // KillTimer 不会清掉排队中的 WM_TIMER。旧消息不能提前启动下一轮悬停。
        let remaining = due.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            unsafe {
                SetTimer(Some(self.hwnd), HOVER, remaining.as_millis() as u32, None);
            }
            return;
        }
        self.cancel_hover();
        if self.pointer.pressed().is_none() {
            self.animate_to(if self.inside { 1.0 } else { 0.0 }, false);
        }
    }

    fn animate_to(&mut self, to: f32, immediate: bool) {
        let mut enabled = BOOL::default();
        if !immediate {
            unsafe {
                let _ = SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some((&raw mut enabled).cast()),
                    Default::default(),
                );
            }
        }
        if self.motion.target(to, enabled.as_bool(), Instant::now()) {
            self.redraw();
        }
    }

    fn advance_frame(&mut self, now: Instant) {
        if !self.motion.advance(now) {
            return;
        }
        if self.inside && self.motion.progress == 1.0 {
            if let Some(view) = &self.view {
                let view = &view.island;
                // 窗口在指针下移动，最后一帧可能没有新的 WM_MOUSEMOVE。
                let layout = layout::Layout::new(view.placement, 1.0);
                let mut point = POINT::default();
                if unsafe { GetCursorPos(&mut point) }.is_ok() {
                    self.pointer.hover = layout.target(
                        &view.media,
                        point.x - layout.origin.x,
                        point.y - layout.origin.y,
                    );
                    set_cursor(self.pointer.hover);
                }
            }
        }
        self.redraw();
    }
}

fn set_cursor(target: Option<Target>) {
    let cursor = if target.is_some() {
        IDC_HAND
    } else {
        IDC_ARROW
    };
    unsafe {
        SetCursor(LoadCursorW(None, cursor).ok());
    }
}
