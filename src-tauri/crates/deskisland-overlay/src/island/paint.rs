use super::{
    layout::{buttons, Layout, Pointer, Target, BUTTON_Y, SOURCE_X, SOURCE_Y},
    surface::{rect, Artwork, Canvas, Face, Frame},
};
use crate::model::{Island, Media, Placement, Track, Transport};

const INK: u32 = 0xff17191e;
const TEXT: u32 = 0xfff7f8fa;
const MUTED: u32 = 0xffb5bbc6;
const ACCENT: u32 = 0xffeef3ff;
const ERROR: u32 = 0xffffb3ad;
const DISABLED: u32 = 0xff656975;

pub(super) fn notice(placement: Placement, text: &str) -> Result<Frame, String> {
    let layout = Layout::new(placement, 0.0);
    Frame::render(layout, |canvas| {
        canvas.round(rect(0.0, 0.0, 220.0, 36.0), 18.0, 0xff42454c);
        canvas.round(rect(1.0, 1.0, 218.0, 34.0), 17.0, INK);
        canvas.text(
            "\u{e7e7}",
            rect(8.0, 6.0, 24.0, 24.0),
            Face::Symbol,
            14.0,
            0xff92c6ff,
        );
        canvas.text(text, rect(36.0, 5.0, 174.0, 26.0), Face::Title, 13.0, TEXT);
    })
}

fn fade(color: u32, opacity: f32) -> u32 {
    (color & 0x00ffffff) | (((255.0 * opacity).round() as u32) << 24)
}

fn reveal(progress: f32, start: f32, end: f32) -> f32 {
    let t = ((progress - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn caption<'a>(media: &'a Media, track: &'a Track) -> Option<(&'a str, u32)> {
    if media.pending {
        Some(("正在处理…", MUTED))
    } else if let Some(message) = &media.error {
        Some((message.as_str(), ERROR))
    } else if !track.artist.is_empty() {
        Some((track.artist.as_str(), MUTED))
    } else if !track.source.is_empty() && track.source != track.title {
        Some((track.source.as_str(), MUTED))
    } else {
        None
    }
}

pub(super) fn render(
    view: &Island,
    progress: f32,
    pointer: &Pointer,
    cover: Option<&Artwork>,
) -> Result<Frame, String> {
    let layout = Layout::new(view.placement, progress);
    let progress = layout.progress;
    let media = &view.media;
    let track = media.current.as_ref().ok_or("没有可显示的媒体")?;
    let w = layout.size.cx as f32 / layout.scale;
    let h = layout.size.cy as f32 / layout.scale;
    let r = (18.0 + progress * 6.0).min(h / 2.0);
    let inset = 6.0 + progress * 10.0;
    let side = 24.0 + progress * 56.0;
    // 相对屏幕中心定位标题，避免窗口高度舍入让文字横向来回跳动。
    let title_x = w * 0.5 - 74.0 + progress * 3.0;
    let multi = media.sources.len() > 1;
    let margin = if multi { 38.0 + 44.0 * progress } else { 38.0 };
    let caption = caption(media, track);
    let offset = if caption.is_none() && !multi {
        16.0
    } else {
        7.0
    };
    let title_y = 18.0 + offset * progress;
    Frame::render(layout, |canvas| {
        canvas.round(rect(0.0, 0.0, w, h), r, 0xff42454c);
        canvas.round(rect(1.0, 1.0, w - 2.0, h - 2.0), r - 1.0, INK);
        let area = rect(inset, inset, side, side);
        let radius = 6.0 + 6.0 * progress;
        canvas.round(area, radius, 0xff2c3039);
        if !cover.is_some_and(|art| canvas.cover(art, area, radius)) {
            canvas.text("\u{ec4f}", area, Face::Symbol, side * 0.46, MUTED);
        }
        canvas.text(
            if track.title.is_empty() {
                "未命名曲目"
            } else {
                &track.title
            },
            rect(title_x, title_y - 13.0, w - title_x - margin, 26.0),
            Face::Title,
            13.0 + 3.0 * progress,
            TEXT,
        );
        let status_alpha = if multi {
            1.0 - reveal(progress, 0.25, 0.55)
        } else {
            1.0
        };
        if status_alpha > 0.0 {
            status(canvas, media, track, w - 22.0, title_y, status_alpha);
        }
        if progress <= 0.35 {
            return;
        }
        if let Some((line, color)) = caption {
            canvas.text(
                line,
                rect(title_x, title_y + 13.0, w - title_x - 16.0, 20.0),
                Face::Body,
                13.0,
                fade(color, reveal(progress, 0.35, 0.9)),
            );
        }
        if multi && progress > 0.55 {
            let opacity = reveal(progress, 0.55, 1.0);
            let x = SOURCE_X - (360.0 - w);
            let background = if pointer.hover == Some(Target::Sources) {
                0xff484c56
            } else {
                0xff2e3139
            };
            canvas.round(
                rect(x - 30.0, SOURCE_Y - 13.0, 60.0, 26.0),
                13.0,
                fade(background, opacity),
            );
            canvas.text(
                "来源",
                rect(x - 22.0, SOURCE_Y - 11.0, 32.0, 22.0),
                Face::Body,
                12.0,
                fade(TEXT, opacity),
            );
            canvas.text(
                "\u{e8a7}",
                rect(x + 4.0, SOURCE_Y - 10.0, 20.0, 20.0),
                Face::Symbol,
                11.0,
                fade(MUTED, opacity),
            );
        }
        if progress > 0.6 {
            controls(canvas, media, track, pointer, reveal(progress, 0.6, 1.0));
        }
    })
}

fn status(canvas: &Canvas, media: &Media, track: &Track, x: f32, y: f32, opacity: f32) {
    let bounds = rect(x - 12.0, y - 12.0, 24.0, 24.0);
    if media.pending {
        canvas.text("\u{e712}", bounds, Face::Symbol, 14.0, fade(MUTED, opacity));
    } else if media.error.is_some() {
        canvas.text("\u{e7ba}", bounds, Face::Symbol, 14.0, fade(ERROR, opacity));
    } else if track.playing {
        for (i, length) in [6.0, 13.0, 9.0, 15.0, 6.0].into_iter().enumerate() {
            canvas.round(
                rect(x - 9.0 + i as f32 * 4.0, y - length / 2.0, 2.0, length),
                1.0,
                fade(0xff92c6ff, opacity),
            );
        }
    } else {
        canvas.text("\u{e769}", bounds, Face::Symbol, 13.0, fade(MUTED, opacity));
    }
}

fn controls(canvas: &Canvas, media: &Media, track: &Track, pointer: &Pointer, opacity: f32) {
    let y = BUTTON_Y - 15.0 * (1.0 - opacity);
    for (action, x) in buttons(track) {
        let target = Target::Control(action);
        let enabled = target.enabled(media);
        let hover = pointer.hover == Some(target) && enabled;
        let pressed = hover && pointer.pressed() == Some(target);
        let primary = matches!(action, Transport::Play | Transport::Pause);
        let radius = if pressed { 16.0 } else { 12.0 + 6.0 * opacity };
        if primary && enabled {
            let fill = if hover { 0xffc7dcff } else { ACCENT };
            canvas.circle(x, y, radius, fade(fill, opacity));
        } else if hover || primary {
            canvas.circle(x, y, radius, fade(0xff32353e, opacity));
        }
        let glyph = match action {
            Transport::Previous => "\u{e892}",
            Transport::Next => "\u{e893}",
            Transport::Pause => "\u{e769}",
            Transport::Play => "\u{e768}",
        };
        let color = if !enabled {
            DISABLED
        } else if primary {
            INK
        } else {
            TEXT
        };
        canvas.text(
            glyph,
            rect(x - 15.0, y - 15.0, 30.0, 30.0),
            Face::Symbol,
            16.0,
            fade(color, opacity),
        );
    }
}
