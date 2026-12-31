use std::{
    mem::size_of,
    ptr::{null, null_mut},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HWND, POINT},
        Graphics::{Gdi::*, GdiPlus as gp},
        System::Com::IStream,
        UI::{
            Shell::SHCreateMemStream,
            WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA},
        },
    },
};

use super::layout::Layout;

// GDI+ 预乘 BGRA，与 UpdateLayeredWindow 读取的像素格式一致。
const PARGB: i32 =
    (11 | (32 << 8) | gp::PixelFormatGDI | gp::PixelFormatAlpha | gp::PixelFormatPAlpha) as i32;

// 展开时封面为 80 DIP。常用显示器共用 160px 缩略图，更高缩放保留对应原生像素。
pub(super) fn cover_pixels(dpi: u32) -> i32 {
    (80 * dpi.max(192)).div_ceil(96) as i32
}

pub(super) struct DrawingSession(usize);

impl DrawingSession {
    pub fn start() -> Result<Self, String> {
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: true.into(),
            ..Default::default()
        };
        let mut token = 0;
        if unsafe { gp::GdiplusStartup(&mut token, &input, null_mut()) } != gp::Ok {
            return Err("无法初始化浮层绘制".into());
        }
        Ok(Self(token))
    }
}

impl Drop for DrawingSession {
    fn drop(&mut self) {
        unsafe { gp::GdiplusShutdown(self.0) };
    }
}

pub(super) struct Artwork {
    image: *mut gp::GpImage,
    crop: gp::RectF,
    // GDI+ 可能在绘制时才解码数据，图像释放前流必须有效。
    _stream: Option<IStream>,
}

impl Artwork {
    pub fn decode(uri: &str, dpi: u32) -> Option<Self> {
        let original = Self::decode_original(uri)?;
        let pixels = cover_pixels(dpi);
        if original.crop.Width <= pixels as f32 {
            return Some(original);
        }
        Some(original.downsample(pixels).unwrap_or(original))
    }

    fn decode_original(uri: &str) -> Option<Self> {
        let (_, encoded) = uri.split_once(";base64,")?;
        let bytes = STANDARD.decode(encoded).ok()?;
        let stream = unsafe { SHCreateMemStream(Some(&bytes)) }?;
        let mut bitmap = null_mut();
        let status = unsafe { gp::GdipCreateBitmapFromStream(&stream, &mut bitmap) };
        let mut original = (status == gp::Ok).then(|| Self {
            image: bitmap.cast(),
            crop: gp::RectF::default(),
            _stream: Some(stream),
        })?;
        let (mut width, mut height) = (0, 0);
        unsafe {
            gp::GdipGetImageWidth(original.image, &mut width);
            gp::GdipGetImageHeight(original.image, &mut height);
        }
        let side = width.min(height) as f32;
        if side == 0.0 {
            return None;
        }
        original.crop = rect(
            (width as f32 - side) / 2.0,
            (height as f32 - side) / 2.0,
            side,
            side,
        );
        Some(original)
    }

    fn downsample(&self, pixels: i32) -> Option<Self> {
        let mut bitmap = null_mut();
        let mut graphics = null_mut();
        let side = pixels as f32;
        unsafe {
            if gp::GdipCreateBitmapFromScan0(pixels, pixels, 0, PARGB, None, &mut bitmap) != gp::Ok
            {
                return None;
            }
            let small = Self {
                image: bitmap.cast(),
                crop: rect(0.0, 0.0, side, side),
                _stream: None,
            };
            if gp::GdipGetImageGraphicsContext(small.image, &mut graphics) != gp::Ok {
                return None;
            }
            gp::GdipSetPageUnit(graphics, gp::UnitPixel);
            gp::GdipSetCompositingMode(graphics, gp::CompositingModeSourceCopy);
            gp::GdipSetPixelOffsetMode(graphics, gp::PixelOffsetModeHalf);
            gp::GdipSetInterpolationMode(graphics, gp::InterpolationModeHighQualityBicubic);
            let drawn = self.draw(graphics, small.crop);
            gp::GdipDeleteGraphics(graphics);
            drawn.then_some(small)
        }
    }

    fn draw(&self, graphics: *mut gp::GpGraphics, area: gp::RectF) -> bool {
        unsafe {
            gp::GdipDrawImageRectRect(
                graphics,
                self.image,
                area.X,
                area.Y,
                area.Width,
                area.Height,
                self.crop.X,
                self.crop.Y,
                self.crop.Width,
                self.crop.Height,
                gp::UnitPixel,
                null(),
                0,
                null_mut(),
            ) == gp::Ok
        }
    }
}

impl Drop for Artwork {
    fn drop(&mut self) {
        unsafe { gp::GdipDisposeImage(self.image) };
    }
}

pub(super) struct Frame {
    bitmap: HBITMAP,
    pixels: *mut u32,
    pub layout: Layout,
}

impl Frame {
    #[cfg(test)]
    pub fn pixels(&self) -> &[u32] {
        let count = (self.layout.size.cx * self.layout.size.cy) as usize;
        unsafe { std::slice::from_raw_parts(self.pixels, count) }
    }

    pub fn render(layout: Layout, draw: impl FnOnce(&Canvas)) -> Result<Self, String> {
        let width = layout.size.cx;
        let height = layout.size.cy;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = null_mut();
        let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixels, None, 0) }
            .map_err(|error| error.to_string())?;
        let frame = Self {
            bitmap,
            pixels: pixels.cast(),
            layout,
        };
        // UpdateLayeredWindow 读取预乘 BGRA，直接让 GDI+ 写入同一个自上而下的 DIB。
        let mut image = null_mut();
        let mut graphics = null_mut();
        unsafe {
            if gp::GdipCreateBitmapFromScan0(
                width,
                height,
                width * 4,
                PARGB,
                Some(pixels.cast()),
                &mut image,
            ) != gp::Ok
            {
                return Err("无法创建浮层图像".into());
            }
            if gp::GdipGetImageGraphicsContext(image.cast(), &mut graphics) != gp::Ok {
                gp::GdipDisposeImage(image.cast());
                return Err("无法创建浮层绘图上下文".into());
            }
            gp::GdipGraphicsClear(graphics, 0);
            gp::GdipSetPageUnit(graphics, gp::UnitPixel);
            gp::GdipScaleWorldTransform(
                graphics,
                layout.scale,
                layout.scale,
                gp::MatrixOrderAppend,
            );
            gp::GdipSetSmoothingMode(graphics, gp::SmoothingModeAntiAlias8x8);
            gp::GdipSetPixelOffsetMode(graphics, gp::PixelOffsetModeHalf);
            gp::GdipSetTextRenderingHint(graphics, gp::TextRenderingHintAntiAliasGridFit);
            gp::GdipSetInterpolationMode(graphics, gp::InterpolationModeHighQualityBicubic);
            draw(&Canvas(graphics));
            gp::GdipDeleteGraphics(graphics);
            gp::GdipDisposeImage(image.cast());
        }
        Ok(frame)
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        let size = self.layout.size;
        if !(0..size.cx).contains(&x) || !(0..size.cy).contains(&y) {
            return false;
        }
        let index = (y * size.cx + x) as usize;
        unsafe { *self.pixels.add(index) >> 24 != 0 }
    }

    pub fn present(&self, hwnd: HWND) -> Result<(), String> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err("无法创建浮层位图设备".into());
            }
            let previous = SelectObject(dc, self.bitmap.into());
            let result = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&self.layout.origin),
                Some(&self.layout.size),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, previous);
            let _ = DeleteDC(dc);
            result.map_err(|error| error.to_string())
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

pub(super) fn rect(x: f32, y: f32, width: f32, height: f32) -> gp::RectF {
    gp::RectF {
        X: x,
        Y: y,
        Width: width,
        Height: height,
    }
}

pub(super) struct Canvas(*mut gp::GpGraphics);

#[derive(Clone, Copy)]
pub(super) enum Face {
    Title,
    Body,
    Symbol,
}

fn with_brush(color: u32, draw: impl FnOnce(*mut gp::GpBrush)) {
    let mut brush = null_mut();
    unsafe {
        if gp::GdipCreateSolidFill(color, &mut brush) == gp::Ok {
            draw(brush.cast());
            gp::GdipDeleteBrush(brush.cast());
        }
    }
}

fn with_round_path(area: gp::RectF, radius: f32, draw: impl FnOnce(*mut gp::GpPath)) {
    let mut path = null_mut();
    let d = radius * 2.0;
    let right = area.X + area.Width - d;
    let bottom = area.Y + area.Height - d;
    unsafe {
        if gp::GdipCreatePath(gp::FillModeWinding, &mut path) != gp::Ok {
            return;
        }
        gp::GdipAddPathArc(path, area.X, area.Y, d, d, 180.0, 90.0);
        gp::GdipAddPathArc(path, right, area.Y, d, d, 270.0, 90.0);
        gp::GdipAddPathArc(path, right, bottom, d, d, 0.0, 90.0);
        gp::GdipAddPathArc(path, area.X, bottom, d, d, 90.0, 90.0);
        gp::GdipClosePathFigure(path);
        draw(path);
        gp::GdipDeletePath(path);
    }
}

impl Canvas {
    pub fn round(&self, area: gp::RectF, radius: f32, color: u32) {
        with_brush(color, |brush| {
            with_round_path(area, radius, |path| unsafe {
                gp::GdipFillPath(self.0, brush, path);
            });
        });
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32, color: u32) {
        with_brush(color, |brush| unsafe {
            gp::GdipFillEllipse(
                self.0,
                brush,
                x - radius,
                y - radius,
                radius * 2.0,
                radius * 2.0,
            );
        });
    }

    pub fn cover(&self, art: &Artwork, area: gp::RectF, radius: f32) -> bool {
        let mut drawn = false;
        with_round_path(area, radius, |path| unsafe {
            gp::GdipSetClipPath(self.0, path, gp::CombineModeReplace);
            drawn = art.draw(self.0, area);
            gp::GdipResetClip(self.0);
        });
        drawn
    }

    pub fn text(&self, value: &str, area: gp::RectF, face: Face, size: f32, color: u32) {
        let (name, fallback) = match face {
            Face::Symbol => (w!("Segoe Fluent Icons"), w!("Segoe MDL2 Assets")),
            Face::Title => (w!("Segoe UI Semibold"), w!("Segoe UI")),
            Face::Body => (w!("Segoe UI"), w!("Microsoft YaHei UI")),
        };
        let mut family = null_mut();
        let mut font = null_mut();
        let mut format = null_mut();
        let chars: Vec<_> = value.encode_utf16().collect();
        unsafe {
            if gp::GdipCreateFontFamilyFromName(name, null_mut(), &mut family) != gp::Ok
                && gp::GdipCreateFontFamilyFromName(fallback, null_mut(), &mut family) != gp::Ok
            {
                return;
            }
            let status = gp::GdipCreateFont(
                family,
                size,
                gp::FontStyleRegular.0,
                gp::UnitPixel,
                &mut font,
            );
            gp::GdipDeleteFontFamily(family);
            if status != gp::Ok {
                return;
            }
            if gp::GdipCreateStringFormat(gp::StringFormatFlagsNoWrap.0, 0, &mut format) == gp::Ok {
                gp::GdipSetStringFormatLineAlign(format, gp::StringAlignmentCenter);
                if matches!(face, Face::Symbol) {
                    gp::GdipSetStringFormatAlign(format, gp::StringAlignmentCenter);
                } else {
                    gp::GdipSetStringFormatTrimming(format, gp::StringTrimmingEllipsisCharacter);
                }
                with_brush(color, |brush| {
                    gp::GdipDrawString(
                        self.0,
                        PCWSTR(chars.as_ptr()),
                        chars.len() as i32,
                        font,
                        &area,
                        format,
                        brush,
                    );
                });
                gp::GdipDeleteStringFormat(format);
            }
            gp::GdipDeleteFont(font);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        island::{layout::Pointer, paint},
        model::{Island, Media, Placement, Track},
    };
    use std::time::Instant;

    // 合成 24 位 BMP，不依赖播放器、用户封面或显示器。三色条可检查居中裁剪。
    fn test_cover(width: u32, height: u32) -> String {
        assert_eq!(width % 4, 0);
        let len = 54 + width * height * 3;
        let mut bmp = vec![0u8; len as usize];
        bmp[..2].copy_from_slice(b"BM");
        for (offset, value) in [(2, len), (10, 54), (14, 40), (18, width), (22, height)] {
            bmp[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        bmp[26] = 1;
        bmp[28] = 24;
        for (i, pixel) in bmp[54..].chunks_exact_mut(3).enumerate() {
            let x = i as u32 % width;
            pixel[(x * 3 / width) as usize] = 255;
        }
        format!("data:image/bmp;base64,{}", STANDARD.encode(bmp))
    }

    #[test]
    fn large_cover_keeps_its_center_crop_and_rounded_alpha_after_resizing() {
        let _drawing = DrawingSession::start().unwrap();
        let art = Artwork::decode(&test_cover(1024, 512), 96).unwrap();
        assert!(art._stream.is_none());
        assert_eq!(art.crop.Width, 160.0);
        assert_eq!(cover_pixels(288), 240);
        for dpi in [96, 192, 96] {
            let layout = Layout::new(
                Placement {
                    center_x: 960,
                    top: 0,
                    width: 1920,
                    dpi,
                },
                1.0,
            );
            let frame = Frame::render(layout, |canvas| {
                assert!(canvas.cover(&art, rect(16.0, 16.0, 80.0, 80.0), 12.0));
            })
            .unwrap();
            let scale = dpi as usize / 96;
            assert!(!frame.contains(16 * scale as i32, 16 * scale as i32));
            let sample = |x: usize| frame.pixels()[scale * (56 * layout.size.cx as usize + x)];
            // 裁掉左右各 256 px 后，绿色的中间条应占宽度的 2/3。
            assert_eq!(sample(24), 0xff0000ff);
            assert_eq!(sample(36), 0xff00ff00);
            assert_eq!(sample(76), 0xff00ff00);
            assert_eq!(sample(88), 0xffff0000);
        }
    }

    #[test]
    #[ignore = "手动测量离屏封面与整帧绘制耗时"]
    fn profile_artwork() {
        let _drawing = DrawingSession::start().unwrap();
        let uri = test_cover(1024, 1024);
        for dpi in [96, 192] {
            for original in [true, false] {
                measure(&uri, dpi, original);
            }
        }
    }

    #[test]
    #[ignore = "测量隐藏分层窗口的收放间隔，不显示窗口或操作媒体"]
    fn profile_hidden_transition() {
        use crate::island::motion::Motion;
        use std::time::Duration;
        use windows::Win32::{Graphics::Dwm::DwmFlush, UI::WindowsAndMessaging::*};
        let _drawing = DrawingSession::start().unwrap();
        let art = Artwork::decode(&test_cover(1024, 1024), 96).unwrap();
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let mut view = crate::island::tests::sample();
        let pointer = Pointer::default();
        for dpi in [96, 192] {
            view.placement.dpi = dpi;
            let mut gaps = Vec::new();
            let mut motion = Motion::default();
            let mut last = None;
            for target in [1.0, 0.0, 1.0, 0.0, 1.0, 0.0] {
                motion.target(target, true, Instant::now());
                while motion.running() {
                    unsafe { DwmFlush().unwrap() };
                    if !motion.advance(Instant::now()) {
                        continue;
                    }
                    let frame =
                        paint::render(&view, motion.progress, &pointer, Some(&art)).unwrap();
                    frame.present(hwnd).unwrap();
                    let now = Instant::now();
                    if let Some(previous) = last.replace(now) {
                        gaps.push(now.duration_since(previous));
                    }
                    assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
                    assert!(!frame.contains(0, 0));
                }
                assert_eq!(motion.progress, target);
            }
            gaps.sort_unstable();
            let n = gaps.len();
            let mean = gaps.iter().sum::<Duration>() / n as u32;
            eprintln!(
                "{dpi} DPI n={n} mean={mean:?} median={:?} p95={:?} max={:?}",
                gaps[n / 2],
                gaps[(n * 95 - 1) / 100],
                gaps[n - 1]
            );
        }
        unsafe { DestroyWindow(hwnd).unwrap() };
    }

    fn measure(uri: &str, dpi: u32, original: bool) {
        let view = Island {
            placement: Placement {
                center_x: 960,
                top: 0,
                width: 1920,
                dpi,
            },
            media: Media {
                current: Some(Track {
                    title: "封面绘制测试".into(),
                    artist: "DeskIsland".into(),
                    playing: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
        };
        let start = Instant::now();
        let art = if original {
            Artwork::decode_original(uri)
        } else {
            Artwork::decode(uri, dpi)
        }
        .unwrap();
        let pointer = Pointer::default();
        let _ = paint::render(&view, 0.0, &pointer, Some(&art)).unwrap();
        eprintln!(
            "{dpi} DPI original={original} decode + first frame {:?}",
            start.elapsed()
        );
        for full in [false, true] {
            let mut times = vec![];
            for i in 0..120 {
                let progress = (20 - (i % 40i32 - 20).abs()) as f32 / 20.0;
                let start = Instant::now();
                let frame = if full {
                    paint::render(&view, progress, &pointer, Some(&art)).unwrap()
                } else {
                    let layout = Layout::new(view.placement, progress);
                    let inset = 6.0 + progress * 10.0;
                    let side = layout.size.cy as f32 / layout.scale - 2.0 * inset;
                    Frame::render(layout, |canvas| {
                        let area = rect(inset, inset, side, side);
                        assert!(canvas.cover(&art, area, 6.0 + 6.0 * progress));
                    })
                    .unwrap()
                };
                times.push(start.elapsed());
                assert!(!frame.contains(0, 0));
                assert!(frame.contains(frame.layout.size.cy / 2, frame.layout.size.cy / 2));
            }
            times.sort_unstable();
            let mean = times.iter().sum::<std::time::Duration>() / times.len() as u32;
            eprintln!(
                "{dpi} DPI original={original} full={full} mean={mean:?} median={:?} p95={:?}",
                times[times.len() / 2],
                times[times.len() * 95 / 100 - 1]
            );
        }
    }
}
