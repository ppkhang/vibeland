use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{GUID, HSTRING, Result};

use crate::emoji::{self, Painter};

const PREMULTIPLIED_ARGB: i32 = 0xE200B;
const OPAQUE_RGB: i32 = 0x22009;
const JPEG: GUID = GUID::from_u128(0x557cf401_1a04_11d3_9a73_0000f81ef32e);
const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
const QUALITY: GUID = GUID::from_u128(0x1d5be4b5_fa4a_452d_9cdd_5db35105e7eb);
const GOOD_QUALITY: u32 = 82;
const TURNED: u32 = 0x112;
const BLEND_OPACITY: f32 = 0.16;
const SHADOW: f32 = 0.155;
const SHADOW_REACH: f32 = 30.0;
const ROUND: f32 = 0.5523;
const EMOJI_LINES_KEPT: usize = 8;

#[derive(Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub fn fade(color: u32, opacity: f32) -> u32 {
    let own = if color >> 24 == 0 { 255 } else { color >> 24 };
    ((opacity.clamp(0.0, 1.0) * own as f32) as u32) << 24 | color & 0xFFFFFF
}

pub fn mix_color(from: u32, to: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    [16, 8, 0].into_iter().fold(0, |packed, shift| {
        let (a, b) = ((from >> shift & 0xFF) as f32, (to >> shift & 0xFF) as f32);
        packed << 8 | (a + (b - a) * amount).round() as u32
    })
}

pub fn fade_at(across: f32, (start, end): (f32, f32)) -> f32 {
    let left = ((end - across) / (end - start)).clamp(0.0, 1.0);
    left * left * (3.0 - 2.0 * left)
}

fn dimmed(color: u32, amount: u32) -> u32 {
    let (red_blue, alpha_green) = (color & 0xFF00FF, color >> 8 & 0xFF00FF);
    (red_blue * amount >> 8 & 0xFF00FF) | (alpha_green * amount & 0xFF00FF00)
}

fn over(under: u32, color: u32) -> u32 {
    let alpha = color >> 24;
    color + dimmed(under, 256 - alpha - (alpha >> 7))
}

pub struct Picture {
    bitmap: *mut GpBitmap,
    width: i32,
    height: i32,
    view: Rect,
    pixels: *const u32,
    _owned: Vec<u32>,
}

impl Picture {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        unsafe {
            let stream = SHCreateMemStream(Some(bytes))?;
            let mut bitmap = null_mut();
            if GdipCreateBitmapFromStream(&stream, &mut bitmap) != Ok {
                return None;
            }
            let (mut width, mut height) = (0, 0);
            GdipGetImageWidth(bitmap.cast(), &mut width);
            GdipGetImageHeight(bitmap.cast(), &mut height);
            Some(Self::new(bitmap, width as i32, height as i32))
        }
    }

    pub fn over(pixels: &mut [u32], width: i32, height: i32) -> Self {
        let mut bitmap = null_mut();
        let start = Some(pixels.as_ptr().cast());
        unsafe {
            GdipCreateBitmapFromScan0(width, height, width * 4, OPAQUE_RGB, start, &mut bitmap);
        }
        let mut picture = Self::new(bitmap, width, height);
        picture.pixels = pixels.as_ptr();
        picture
    }

    fn new(bitmap: *mut GpBitmap, width: i32, height: i32) -> Self {
        let view = Rect::new(0.0, 0.0, width as f32, height as f32);
        Self { bitmap, width, height, view, pixels: null(), _owned: Vec::new() }
    }

    pub fn size(&self) -> (f32, f32) {
        (self.width as f32, self.height as f32)
    }

    pub fn is_size(&self, width: i32, height: i32) -> bool {
        self.width == width && self.height == height
    }

    pub fn crop(&mut self, view: Rect) {
        self.view = view;
    }

    pub fn save_png(&self, file: &Path) -> Option<()> {
        let saved = unsafe { GdipSaveImageToFile(self.bitmap.cast(), &HSTRING::from(file), &PNG, null()) };
        (saved == Ok).then_some(())
    }

    fn is_see_through(&self) -> bool {
        let mut color = 0;
        let mut points = (0..self.height).flat_map(|y| (0..self.width).map(move |x| (x, y)));
        points.any(|(x, y)| unsafe { GdipBitmapGetPixel(self.bitmap, x, y, &mut color) } == Ok && color >> 24 < 250)
    }

    pub fn cover(&self, width: i32, height: i32) -> Option<Self> {
        self.cover_as(width, height, OPAQUE_RGB)
    }

    fn cover_as(&self, width: i32, height: i32, format: i32) -> Option<Self> {
        unsafe {
            let mut bitmap = null_mut();
            GdipCreateBitmapFromScan0(width, height, 0, format, None, &mut bitmap);
            let copy = Self::new(bitmap, width, height);
            let scale = (width as f32 / self.view.w).max(height as f32 / self.view.h);
            let (w, h) = (self.view.w * scale, self.view.h * scale);
            let area = RectF {
                X: (width as f32 - w) / 2.0,
                Y: (height as f32 - h) / 2.0,
                Width: w,
                Height: h,
            };
            let mut edges = null_mut();
            GdipCreateImageAttributes(&mut edges);
            GdipSetImageAttributesWrapMode(edges, WrapModeTileFlipXY, 0, false);
            let graphics = copy.graphics();
            GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
            let drawn = GdipDrawImageRectRect(
                graphics,
                self.bitmap.cast(),
                area.X,
                area.Y,
                area.Width,
                area.Height,
                self.view.x,
                self.view.y,
                self.view.w,
                self.view.h,
                UnitPixel,
                edges,
                0,
                null_mut(),
            );
            GdipDeleteGraphics(graphics);
            GdipDisposeImageAttributes(edges);
            (drawn == Ok).then_some(copy)
        }
    }

    pub fn blending(&self, width: i32, look: impl Fn(i32, i32, u32) -> u32, blend: u32, fade: (f32, f32)) -> Self {
        let pixels: Vec<u32> = (0..self.height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| {
                let shown = fade_at((x as f32 + 0.5) / self.width as f32, fade);
                // It turns see-through instead of mixing with the blend, so black does not go hazy.
                let art = dimmed(0xFF000000 | look(x, y, self.pixel(x, y)), (shown * 256.0) as u32);
                over(dimmed(0xFF000000 | blend, (BLEND_OPACITY * 256.0) as u32), art)
            })
            .collect();
        Self::owning(pixels, width, self.height)
    }

    pub fn owning(pixels: Vec<u32>, width: i32, height: i32) -> Self {
        let mut bitmap = null_mut();
        let start = Some(pixels.as_ptr().cast());
        unsafe {
            GdipCreateBitmapFromScan0(width, height, width * 4, PREMULTIPLIED_ARGB, start, &mut bitmap);
        }
        let mut picture = Self::new(bitmap, width, height);
        picture.pixels = pixels.as_ptr();
        picture._owned = pixels;
        picture
    }

    pub fn pixel(&self, x: i32, y: i32) -> u32 {
        let mut color = 0;
        unsafe {
            GdipBitmapGetPixel(self.bitmap, x, y, &mut color);
        }
        color
    }

    pub fn set_pixel(&self, x: i32, y: i32, color: u32) {
        unsafe {
            GdipBitmapSetPixel(self.bitmap, x, y, color);
        }
    }

    fn graphics(&self) -> *mut GpGraphics {
        let mut graphics = null_mut();
        unsafe {
            GdipGetImageGraphicsContext(self.bitmap.cast(), &mut graphics);
        }
        graphics
    }
}
impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.bitmap.cast());
        }
    }
}

type Layer = Option<(*mut GpBitmap, Rect, f32)>;

#[derive(PartialEq)]
struct Looks {
    body: Rect,
    shape: [f32; 4],
    base: u32,
    layers: [Layer; 4],
}

pub struct Canvas {
    bits: *mut u32,
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bitmap: *mut GpBitmap,
    graphics: *mut GpGraphics,
    size: SIZE,
    scale: f32,
    backdrop: RefCell<Option<(Looks, Vec<u32>)>>,
    shadow: RefCell<Option<((Rect, f32, f32), Vec<u32>)>>,
    mixed: RefCell<Option<(Vec<u32>, Picture)>>,
    painter: Option<Painter>,
    emoji_lines: RefCell<Vec<(String, Picture, Vec<Rect>)>>,
    // Where nothing is clipped or turned, as (left, top, right, bottom): the whole island above its round corners, and between them.
    open: Cell<[(i32, i32, i32, i32); 2]>,
}

impl Canvas {
    pub fn new(width: f32, height: f32, scale: f32) -> Result<Self> {
        unsafe {
            let size = SIZE {
                cx: (width * scale).ceil() as i32,
                cy: (height * scale).ceil() as i32,
            };
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.cx,
                    biHeight: -size.cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, dib.into());
            let mut bitmap = null_mut();
            GdipCreateBitmapFromScan0(
                size.cx,
                size.cy,
                size.cx * 4,
                PREMULTIPLIED_ARGB,
                Some(bits as *const u8),
                &mut bitmap,
            );
            let (mut graphics, backdrop) = (null_mut(), RefCell::default());
            GdipGetImageGraphicsContext(bitmap.cast(), &mut graphics);
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
            GdipSetTextRenderingHint(graphics, TextRenderingHintAntiAlias);
            GdipScaleWorldTransform(graphics, scale, scale, MatrixOrderPrepend);
            Result::Ok(Self {
                bits: bits.cast(),
                dc,
                dib,
                old,
                bitmap,
                graphics,
                size,
                scale,
                backdrop,
                shadow: RefCell::default(),
                mixed: RefCell::default(),
                painter: Painter::new().ok(),
                emoji_lines: RefCell::default(),
                open: Cell::default(),
            })
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn width(&self) -> i32 {
        self.size.cx
    }

    pub fn height(&self) -> i32 {
        self.size.cy
    }

    pub fn begin(
        &self,
        body: Rect,
        flare: f32,
        slant: f32,
        radius: f32,
        shadow: f32,
        base: u32,
        glass: Option<(&Picture, Rect, f32)>,
        covers: [Option<(&Picture, Rect, f32)>; 3],
    ) {
        unsafe {
            GdipFlush(self.graphics, FlushIntentionSync);
            let (scale, low) = (self.scale, self.size.cy.min((body.h * self.scale) as i32));
            let across = |inset: f32| (((body.x + inset) * scale).ceil().max(0.0) as i32, self.size.cx.min(((body.x + body.w - inset) * scale) as i32));
            let ((left, right), (round_left, round_right)) = (across(0.0), across(radius));
            self.open.set([(left, 0, right, ((body.h - radius) * scale) as i32), (round_left, 0, round_right, low)]);
            let layer = |(picture, area, shown): (&Picture, Rect, f32)| (picture.bitmap, area, shown);
            let [old, dark, bright] = covers.map(|cover| cover.map(layer));
            let looks = Looks { body, shape: [flare, slant, radius, shadow], base, layers: [glass.map(layer), old, dark, bright] };
            let path = island(body, flare, slant, radius.min(body.h / 2.0));
            let pixels = std::slice::from_raw_parts_mut(self.bits, (self.size.cx * self.size.cy) as usize);
            let mut backdrop = self.backdrop.borrow_mut();
            if let Some((_, kept)) = backdrop.as_ref().filter(|(kept, _)| *kept == looks) {
                pixels.copy_from_slice(kept);
                GdipSetClipPath(self.graphics, path, CombineModeReplace);
                GdipDeletePath(path);
                return;
            }
            GdipResetClip(self.graphics);
            GdipGraphicsClear(self.graphics, 0);
            self.shade(body, radius, shadow);
            if let Some((picture, _, light)) = glass.filter(|(picture, ..)| !picture.pixels.is_null()) {
                self.fill_whole(path, (body, flare, radius), base, (picture, light), covers);
            } else {
                self.fill_layers(path, base, glass, covers);
            }
            GdipFlush(self.graphics, FlushIntentionSync);
            match backdrop.as_mut() {
                Some((kept, copy)) => {
                    *kept = looks;
                    copy.copy_from_slice(pixels);
                }
                None => *backdrop = Some((looks, pixels.to_vec())),
            }
            GdipSetClipPath(self.graphics, path, CombineModeReplace);
            GdipDeletePath(path);
        }
    }

    // For an ordinary window, which has no shape of its own.
    pub fn clear(&self, color: u32) {
        unsafe { GdipGraphicsClear(self.graphics, color) };
    }

    pub fn show(&self, dc: HDC) {
        unsafe {
            GdipFlush(self.graphics, FlushIntentionSync);
            let _ = BitBlt(dc, 0, 0, self.size.cx, self.size.cy, Some(self.dc), 0, 0, SRCCOPY);
        }
    }

    pub fn copy(&self) -> Picture {
        unsafe {
            GdipFlush(self.graphics, FlushIntentionSync);
            let pixels = std::slice::from_raw_parts(self.bits, (self.size.cx * self.size.cy) as usize);
            Picture::owning(pixels.to_vec(), self.size.cx, self.size.cy)
        }
    }

    // The slow way, for an island without glass.
    unsafe fn fill_layers(&self, path: *mut GpPath, base: u32, glass: Option<(&Picture, Rect, f32)>, covers: [Option<(&Picture, Rect, f32)>; 3]) {
        unsafe {
            GdipSetInterpolationMode(self.graphics, InterpolationModeNearestNeighbor);
            let light = glass.map_or(0.0, |(picture, area, light)| {
                self.texture_path(path, picture, area, 1.0, WrapModeTileFlipXY);
                light
            });
            GdipSetInterpolationMode(self.graphics, InterpolationModeBilinear);
            if light < 1.0 {
                self.fill_path(path, fade(base, 1.0 - light));
            }
            for (picture, area, opacity) in covers.into_iter().flatten() {
                self.texture_path(path, picture, area, opacity, WrapModeClamp);
            }
        }
    }

    // Gives back what only an open island needs.
    pub fn rest(&self) {
        self.shadow.take();
        // The picture reads from the pixels, so it goes first.
        if let Some((pixels, picture)) = self.mixed.take() {
            drop(picture);
            drop(pixels);
        }
    }

    pub fn repaint_backdrop(&self) {
        self.backdrop.take();
    }

    fn shade(&self, body: Rect, radius: f32, strength: f32) {
        if strength <= 0.0 {
            return;
        }
        let (width, height) = (self.size.cx as usize, self.size.cy as usize);
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, width * height) };
        let mut shadow = self.shadow.borrow_mut();
        if let Some((_, kept)) = shadow.as_ref().filter(|(shape, _)| *shape == (body, radius, strength)) {
            return pixels.copy_from_slice(kept);
        }
        let shades: Vec<u32> = (0..=SHADOW_REACH as usize * 4)
            .map(|step| fade(0, SHADOW * strength * (1.0 - (step as f32 / 4.0 / SHADOW_REACH).powf(0.67))))
            .collect();
        let (left, right, low) = (body.x + radius, body.x + body.w - radius, body.h + 4.0 - radius);
        let covered = ((body.x + 1.0) * self.scale) as usize..((body.x + body.w - 1.0) * self.scale) as usize;
        for (row, line) in pixels.chunks_exact_mut(width).enumerate() {
            let y = (row as f32 + 0.5) / self.scale;
            let down = (y - low).max(0.0);
            for (column, pixel) in line.iter_mut().enumerate() {
                if y < body.h - radius && covered.contains(&column) {
                    continue;
                }
                let x = (column as f32 + 0.5) / self.scale;
                let across = x - x.clamp(left, right.max(left));
                let away = (across * across + down * down).sqrt() - radius;
                *pixel = shades.get((away.max(0.0) * 4.0) as usize).copied().unwrap_or(0);
            }
        }
        let (shape, kept) = shadow.get_or_insert_with(|| ((body, radius, strength), Vec::new()));
        *shape = (body, radius, strength);
        kept.clear();
        kept.extend_from_slice(pixels);
    }

    // Mixes all layers here, so Windows only has to smooth the edges, and only once.
    unsafe fn fill_whole(
        &self,
        path: *mut GpPath,
        (body, flare, radius): (Rect, f32, f32),
        base: u32,
        (glass, light): (&Picture, f32),
        covers: [Option<(&Picture, Rect, f32)>; 3],
    ) {
        let (width, height) = (self.size.cx as usize, self.size.cy as usize);
        let left = ((body.x - flare) * self.scale).max(0.0) as usize;
        let right = (((body.x + body.w + flare) * self.scale).ceil() as usize).min(width).max(left);
        let low = ((body.h * self.scale).ceil() as usize).min(height);
        let spots = |from: Range<usize>, start: f32, length: f32, count: i32| -> Vec<usize> {
            let spot = |place: usize| ((place as f32 + 0.5) / self.scale - start) / length * count as f32;
            from.map(|place| spot(place).clamp(0.0, count as f32 - 1.0) as usize).collect()
        };
        let covers = covers.map(|cover| {
            cover.map(|(picture, area, shown)| {
                let columns = spots(left..right, area.x, area.w, picture.width);
                let rows = spots(0..low, area.y, area.h, picture.height);
                (picture, columns, rows, (shown.clamp(0.0, 1.0) * 256.0) as u32)
            })
        });
        let light = (light.clamp(0.0, 1.0) * 256.0) as u32;
        let base = dimmed(base, 256 - light);
        let (pixels, glass) = unsafe {
            let count = width * height;
            (std::slice::from_raw_parts_mut(self.bits, count), std::slice::from_raw_parts(glass.pixels, count))
        };
        let mut mixed = self.mixed.borrow_mut();
        let (mixed, picture) = mixed.get_or_insert_with(|| {
            let mut mixed = vec![0; width * height];
            let picture = Picture::over(&mut mixed, self.size.cx, self.size.cy);
            (mixed, picture)
        });
        for row in 0..low {
            let line = &mut mixed[row * width..][left..right];
            for (pixel, glass) in line.iter_mut().zip(&glass[row * width..][left..right]) {
                *pixel = 0xFF000000 | (dimmed(*glass, light) + base);
            }
            for (picture, columns, rows, shown) in covers.iter().flatten() {
                let start = rows[row] * picture.width as usize;
                let cover = unsafe { std::slice::from_raw_parts(picture.pixels.add(start), picture.width as usize) };
                for (pixel, column) in line.iter_mut().zip(columns) {
                    *pixel = over(*pixel, dimmed(cover[*column], *shown));
                }
            }
        }
        // Straight in where no edge is near.
        let inner = ((body.x + 1.0) * self.scale).ceil().max(0.0) as usize;
        let outer = (((body.x + body.w - 1.0) * self.scale) as usize).min(width).max(inner);
        let deep = (((body.h - radius).max(0.0) * self.scale) as usize).min(height);
        for row in 0..deep {
            let part = row * width + inner..row * width + outer;
            pixels[part.clone()].copy_from_slice(&mixed[part]);
        }
        let [x, w, h] = [inner, outer - inner, deep].map(|length| length as f32 / self.scale);
        let area = Rect::new(0.0, 0.0, width as f32 / self.scale, height as f32 / self.scale);
        unsafe {
            GdipSetClipRect(self.graphics, x, 0.0, w, h, CombineModeExclude);
            GdipSetInterpolationMode(self.graphics, InterpolationModeNearestNeighbor);
            self.texture_path(path, picture, area, 1.0, WrapModeTileFlipXY);
            GdipSetInterpolationMode(self.graphics, InterpolationModeBilinear);
        }
    }

    pub fn fill(&self, rect: Rect, radius: f32, color: u32) {
        unsafe {
            // Sprites are hundreds of these every frame, and a path costs far more than a rectangle.
            if radius <= 0.0 {
                if let Some(area) = self.whole_pixels(rect) {
                    return self.fill_pixels(area, color);
                }
                let mut brush = null_mut();
                GdipCreateSolidFill(color, &mut brush);
                GdipFillRectangle(self.graphics, brush.cast(), rect.x, rect.y, rect.w, rect.h);
                GdipDeleteBrush(brush.cast());
                return;
            }
            let path = path(rect, radius, radius);
            self.fill_path(path, color);
            GdipDeletePath(path);
        }
    }

    fn whole_pixels(&self, rect: Rect) -> Option<(i32, i32, i32, i32)> {
        let edges = [rect.x, rect.y, rect.x + rect.w, rect.y + rect.h].map(|edge| edge * self.scale);
        if edges.iter().any(|edge| (edge - edge.round()).abs() > 0.001) {
            return None;
        }
        let [left, top, right, bottom] = edges.map(|edge| edge.round() as i32);
        let is_open = |(x, y, end, low): (i32, i32, i32, i32)| left >= x && top >= y && right <= end && bottom <= low;
        self.open.get().into_iter().any(is_open).then_some((left, top, right, bottom))
    }

    unsafe fn fill_pixels(&self, (left, top, right, bottom): (i32, i32, i32, i32), color: u32) {
        unsafe {
            GdipFlush(self.graphics, FlushIntentionSync);
            for y in top..bottom {
                let row = self.bits.add((y * self.size.cx + left) as usize);
                blend(std::slice::from_raw_parts_mut(row, (right - left).max(0) as usize), color);
            }
        }
    }

    // While something is clipped or turned, every fill has to go through GDI+.
    fn covered(&self, draw: impl FnOnce()) {
        let open = self.open.take();
        draw();
        self.open.set(open);
    }

    pub fn shape(&self, x: f32, y: f32, points: &[(f32, f32)], color: u32) {
        unsafe {
            let points: Vec<PointF> = points
                .iter()
                .map(|point| PointF { X: x + point.0, Y: y + point.1 })
                .collect();
            let mut path = null_mut();
            GdipCreatePath(FillModeAlternate, &mut path);
            GdipAddPathPolygon(path, points.as_ptr(), points.len() as i32);
            self.fill_path(path, color);
            let mut pen = null_mut();
            GdipCreatePen1(color, 2.0, UnitWorld, &mut pen);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawPath(self.graphics, pen, path);
            GdipDeletePen(pen);
            GdipDeletePath(path);
        }
    }

    pub fn within(&self, rect: Rect, draw: impl FnOnce()) {
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.graphics, &mut state);
            GdipSetClipRect(self.graphics, rect.x, rect.y, rect.w, rect.h, CombineModeIntersect);
            self.covered(draw);
            GdipRestoreGraphics(self.graphics, state);
        }
    }

    pub fn turned(&self, (x, y): (f32, f32), degrees: f32, draw: impl FnOnce()) {
        if degrees == 0.0 {
            return draw();
        }
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.graphics, &mut state);
            GdipTranslateWorldTransform(self.graphics, x, y, MatrixOrderPrepend);
            GdipRotateWorldTransform(self.graphics, degrees, MatrixOrderPrepend);
            GdipTranslateWorldTransform(self.graphics, -x, -y, MatrixOrderPrepend);
            self.covered(draw);
            GdipRestoreGraphics(self.graphics, state);
        }
    }

    pub fn line(&self, from: (f32, f32), to: (f32, f32), thickness: f32, color: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(color, thickness, UnitWorld, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            GdipDrawLine(self.graphics, pen, from.0, from.1, to.0, to.1);
            GdipDeletePen(pen);
        }
    }

    pub fn arc(&self, x: f32, y: f32, radius: f32, thickness: f32, start: f32, sweep: f32, color: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(color, thickness, UnitWorld, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            let d = radius * 2.0;
            GdipDrawArc(self.graphics, pen, x - radius, y - radius, d, d, start, sweep);
            GdipDeletePen(pen);
        }
    }

    pub fn picture(&self, picture: &Picture, rect: Rect, radius: f32, opacity: f32) {
        unsafe {
            let path = path(rect, radius, radius);
            self.texture_path(path, picture, rect, opacity, WrapModeTileFlipXY);
            GdipDeletePath(path);
        }
    }

    fn emoji_text(
        &self,
        text: &str,
        font: &str,
        size: f32,
        color: u32,
        rect: Rect,
        align: Option<Align>,
    ) -> Option<Vec<Rect>> {
        if !emoji::is_in(text) || rect.w < 1.0 {
            return None;
        }
        let scale = self.scale();
        let (width, height) = ((rect.w * scale).ceil() as i32, (rect.h * scale).ceil() as i32);
        let key = format!("{text}|{font}|{size}|{:x}|{width}|{height}|{align:?}", color & 0xFFFFFF);
        let mut kept = self.emoji_lines.borrow_mut();
        let line = match kept.iter().position(|(known, ..)| *known == key) {
            Some(line) => line,
            None => {
                let painter = self.painter.as_ref()?;
                let area = (width as u32, height as u32);
                let drawn = painter.draw(text, font, size * scale, color & 0xFFFFFF, area, align).ok()?;
                if kept.len() == EMOJI_LINES_KEPT {
                    kept.remove(0);
                }
                kept.push((key, Picture::owning(drawn.pixels, width, height), drawn.pictures));
                kept.len() - 1
            }
        };
        let (_, picture, spots) = &kept[line];
        let area = Rect::new(rect.x, rect.y, width as f32 / scale, height as f32 / scale);
        self.picture(picture, area, 0.5, (color >> 24) as f32 / 255.0);
        let place = |spot: &Rect| {
            Rect::new(rect.x + spot.x / scale, rect.y + spot.y / scale, spot.w / scale, spot.h / scale)
        };
        Some(spots.iter().map(place).collect())
    }

    pub fn text(&self, text: &str, font: &str, size: f32, color: u32, rect: Rect, align: Align) -> Vec<Rect> {
        if let Some(spots) = self.emoji_text(text, font, size, color, rect, Some(align)) {
            return spots;
        }
        let flags = StringFormatFlagsNoWrap.0 | StringFormatFlagsNoFitBlackBox.0;
        with_font(text, font, size, flags, |face, format| unsafe {
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            GdipSetStringFormatAlign(
                format,
                match align {
                    Align::Left => StringAlignmentNear,
                    Align::Center => StringAlignmentCenter,
                    Align::Right => StringAlignmentFar,
                },
            );
            self.write(text, face, format, color, rect);
        });
        Vec::new()
    }

    pub fn lines(&self, text: &str, font: &str, size: f32, color: u32, rect: Rect) -> Vec<Rect> {
        if let Some(spots) = self.emoji_text(text, font, size, color, rect, None) {
            return spots;
        }
        with_font(text, font, size, StringFormatFlagsLineLimit.0, |face, format| unsafe {
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisWord);
            self.write(text, face, format, color, rect);
        });
        Vec::new()
    }

    pub fn paragraph(&self, text: &str, font: &str, size: f32, color: u32, rect: Rect, scroll: f32) {
        with_font(text, font, size, StringFormatFlagsNoClip.0, |face, format| unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.graphics, &mut state);
            GdipSetClipRect(self.graphics, rect.x, rect.y, rect.w, rect.h, CombineModeIntersect);
            self.write(text, face, format, color, Rect::new(rect.x, rect.y - scroll, rect.w, 100_000.0));
            GdipRestoreGraphics(self.graphics, state);
        });
    }

    pub fn measure(&self, text: &str, font: &str, size: f32, width: f32) -> (f32, f32) {
        let mut bounds = RectF::default();
        with_font(text, font, size, StringFormatFlagsMeasureTrailingSpaces.0, |face, format| unsafe {
            let area = RectF { Width: width, Height: 100_000.0, ..Default::default() };
            let text = HSTRING::from(text);
            GdipMeasureString(self.graphics, &text, -1, face, &area, format, &mut bounds, null_mut(), null_mut());
        });
        (bounds.Width, bounds.Height)
    }

    unsafe fn write(&self, text: &str, face: *mut GpFont, format: *mut GpStringFormat, color: u32, rect: Rect) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            let area = RectF { X: rect.x, Y: rect.y, Width: rect.w, Height: rect.h };
            GdipDrawString(self.graphics, &HSTRING::from(text), -1, face, &area, format, brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }
    pub fn present(&self, window: HWND, position: POINT) {
        unsafe {
            GdipFlush(self.graphics, FlushIntentionSync);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let _ = UpdateLayeredWindow(
                window,
                None,
                Some(&position),
                Some(&self.size),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    unsafe fn texture_path(&self, path: *mut GpPath, picture: &Picture, area: Rect, opacity: f32, wrap: WrapMode) {
        unsafe {
            let mut brush = null_mut();
            if opacity < 1.0 {
                let mut matrix = ColorMatrix::default();
                for (index, value) in [1.0, 1.0, 1.0, opacity.max(0.0), 1.0].into_iter().enumerate() {
                    matrix.m[index * 6] = value;
                }
                let mut look = null_mut();
                GdipCreateImageAttributes(&mut look);
                GdipSetImageAttributesWrapMode(look, wrap, 0, false);
                GdipSetImageAttributesColorMatrix(
                    look,
                    ColorAdjustTypeBitmap,
                    true,
                    &matrix,
                    null(),
                    ColorMatrixFlagsDefault,
                );
                let (width, height) = (picture.width as f32, picture.height as f32);
                GdipCreateTextureIA(picture.bitmap.cast(), look, 0.0, 0.0, width, height, &mut brush);
                GdipDisposeImageAttributes(look);
            } else {
                GdipCreateTexture(picture.bitmap.cast(), wrap, &mut brush);
            }
            GdipTranslateTextureTransform(brush, area.x, area.y, MatrixOrderPrepend);
            let (across, down) = (area.w / picture.width as f32, area.h / picture.height as f32);
            GdipScaleTextureTransform(brush, across, down, MatrixOrderPrepend);
            GdipFillPath(self.graphics, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
        }
    }

    unsafe fn fill_path(&self, path: *mut GpPath, color: u32) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            GdipFillPath(self.graphics, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.graphics);
            GdipDisposeImage(self.bitmap.cast());
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.dib.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

type Face = (String, f32, i32, *mut GpFont, *mut GpStringFormat);

thread_local! {
    static FACES: RefCell<Vec<Face>> = const { RefCell::new(Vec::new()) };
}

// Text that grows while the island opens needs a new size every frame.
const MOST_FACES: usize = 128;

fn with_font(text: &str, font: &str, size: f32, flags: i32, run: impl FnOnce(*mut GpFont, *mut GpStringFormat)) {
    let japanese = text.chars().any(|letter| matches!(letter, '\u{3040}'..='\u{9FFF}'));
    let font = match font {
        "Segoe UI Semibold" if japanese => "Yu Gothic UI Semibold",
        "Segoe UI" if japanese => "Yu Gothic UI",
        _ => font,
    };
    let known = FACES.with_borrow(|faces| {
        let mut faces = faces.iter();
        faces.find(|face| face.1 == size && face.2 == flags && face.0 == font).map(|face| (face.3, face.4))
    });
    if let Some((face, format)) = known {
        return run(face, format);
    }
    unsafe {
        let mut family = null_mut();
        if GdipCreateFontFamilyFromName(&HSTRING::from(font), null_mut(), &mut family) != Ok {
            return;
        }
        let mut face = null_mut();
        GdipCreateFont(family, size, FontStyleRegular.0, UnitWorld, &mut face);
        let mut format = null_mut();
        let mut tight = null_mut();
        GdipStringFormatGetGenericTypographic(&mut tight);
        GdipCloneStringFormat(tight, &mut format);
        GdipSetStringFormatFlags(format, flags);
        GdipDeleteFontFamily(family);
        FACES.with_borrow_mut(|faces| {
            if faces.len() >= MOST_FACES {
                let (.., face, format) = faces.remove(0);
                GdipDeleteFont(face);
                GdipDeleteStringFormat(format);
            }
            faces.push((font.into(), size, flags, face, format));
        });
        run(face, format);
    }
}

// Puts one color over a row of premultiplied pixels.
fn blend(row: &mut [u32], color: u32) {
    let alpha = color >> 24;
    if alpha == 255 {
        return row.fill(color);
    }
    let part = |value: u32, share: u32| (value * share + 127) / 255;
    let channels = |pixel: u32| [0, 8, 16, 24].map(|shift| pixel >> shift & 255);
    let [blue, green, red, _] = channels(color).map(|value| part(value, alpha));
    let over = [blue, green, red, alpha];
    for pixel in row {
        let under = channels(*pixel);
        *pixel = (0..4).fold(0, |mixed, spot| mixed | (over[spot] + part(under[spot], 255 - alpha)).min(255) << (8 * spot));
    }
}

unsafe fn island(body: Rect, flare: f32, slant: f32, radius: f32) -> *mut GpPath {
    unsafe {
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let lean = |y: f32| slant * (y / body.h - 1.0);
        let (bend, turn) = (flare * ROUND, body.h - radius);
        let side = [
            (-slant - flare, 0.0),
            (-slant - flare + bend, 0.0),
            (lean(flare - bend), flare - bend),
            (lean(flare), flare),
            (lean(flare), flare),
            (lean(turn), turn),
            (lean(turn), turn),
            (lean(turn + radius * ROUND), turn + radius * ROUND),
            (radius * (1.0 - ROUND), body.h),
            (radius, body.h),
        ];
        let left = side.map(|(x, y)| PointF { X: body.x + x, Y: y });
        let mut right = side.map(|(x, y)| PointF { X: body.x + body.w - x, Y: y });
        right.reverse();
        GdipAddPathBeziers(path, left.as_ptr(), left.len() as i32);
        GdipAddPathBeziers(path, right.as_ptr(), right.len() as i32);
        GdipClosePathFigure(path);
        path
    }
}

unsafe fn path(rect: Rect, top: f32, bottom: f32) -> *mut GpPath {
    unsafe {
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let (right, low) = (rect.x + rect.w, rect.y + rect.h);
        if top > 0.0 {
            let d = top * 2.0;
            GdipAddPathArc(path, rect.x, rect.y, d, d, 180.0, 90.0);
            GdipAddPathArc(path, right - d, rect.y, d, d, 270.0, 90.0);
        } else {
            GdipAddPathLine(path, rect.x, rect.y, right, rect.y);
        }
        if bottom > 0.0 {
            let d = bottom * 2.0;
            GdipAddPathArc(path, right - d, low - d, d, d, 0.0, 90.0);
            GdipAddPathArc(path, rect.x, low - d, d, d, 90.0, 90.0);
        } else {
            GdipAddPathLine(path, right, low, rect.x, low);
        }
        GdipClosePathFigure(path);
        path
    }
}

// Saves a smaller copy: a .jpg, or a .png when the picture has see-through parts.
pub fn shrink_picture(file: &Path, longest: f32, name: impl Fn(&str) -> PathBuf) -> Option<PathBuf> {
    unsafe {
        let mut bitmap = null_mut();
        if GdipCreateBitmapFromFile(&HSTRING::from(file), &mut bitmap) != Ok {
            return None;
        }
        let mut whole = Picture::new(bitmap, 0, 0);
        turn_upright(bitmap);
        let (mut width, mut height) = (0, 0);
        GdipGetImageWidth(bitmap.cast(), &mut width);
        GdipGetImageHeight(bitmap.cast(), &mut height);
        (whole.width, whole.height) = (width as i32, height as i32);
        whole.view = Rect::new(0.0, 0.0, width as f32, height as f32);
        let scale = (longest / width.max(height) as f32).min(1.0);
        let side = |side: u32| ((side as f32 * scale).round() as i32).max(1);
        let small = whole.cover_as(side(width), side(height), PREMULTIPLIED_ARGB)?;
        if small.is_see_through() {
            let target = name("png");
            return small.save_png(&target).map(|_| target);
        }
        let target = name("jpg");
        let quality = GOOD_QUALITY;
        let value = (&raw const quality).cast_mut().cast();
        let setting = EncoderParameter { Guid: QUALITY, NumberOfValues: 1, Type: 4, Value: value };
        let settings = EncoderParameters { Count: 1, Parameter: [setting] };
        let saved = GdipSaveImageToFile(small.bitmap.cast(), &HSTRING::from(target.as_path()), &JPEG, &settings);
        (saved == Ok).then_some(target)
    }
}

// Phones save photos sideways with a note about which way is up, and a new copy loses that note.
fn turn_upright(bitmap: *mut GpBitmap) {
    unsafe {
        let mut length = 0;
        if GdipGetPropertyItemSize(bitmap.cast(), TURNED, &mut length) != Ok || length == 0 {
            return;
        }
        let mut room = vec![0u64; length as usize / 8 + 1];
        let item: *mut PropertyItem = room.as_mut_ptr().cast();
        if GdipGetPropertyItem(bitmap.cast(), TURNED, length, item) != Ok || (*item).value.is_null() {
            return;
        }
        let way = (*item).value.cast::<u16>().read_unaligned();
        let turn = [0, 0, 4, 2, 6, 5, 1, 7, 3].get(way as usize).copied().unwrap_or(0);
        GdipImageRotateFlip(bitmap.cast(), RotateFlipType(turn));
    }
}

pub fn start_graphics() {
    let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
    let mut token = 0;
    unsafe {
        GdiplusStartup(&mut token, &input, null::<GdiplusStartupOutput>().cast_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_rectangle_looks_like_its_path() {
        start_graphics();
        for scale in [1.0, 1.25, 1.5] {
            let draw = |is_path: bool| {
                let canvas = Canvas::new(120.0, 60.0, scale).unwrap();
                canvas.begin(Rect::new(10.0, 0.0, 100.0, 50.0), 4.0, 0.0, 8.0, 1.0, 0x203040, None, [None; 3]);
                let paint = |area: Rect, color: u32| match is_path {
                    true => unsafe {
                        let path = path(area, 0.0, 0.0);
                        canvas.fill_path(path, color);
                        GdipDeletePath(path);
                    },
                    false => canvas.fill(area, 0.0, color),
                };
                for step in 0..60 {
                    let way = step as f32;
                    let area = Rect::new(8.0 + way * 1.73, way * 0.77, 1.5 + way % 7.0, 1.5 + way % 3.0 / 2.0);
                    paint(area, fade(0xF0A030 + step * 991, 1.0 - way / 90.0));
                    paint(Rect::new((way * 1.7).round() * 2.0 / scale, (way * 0.8).round() / scale, (1.0 + way % 9.0) / scale, 2.0 / scale), fade(0x30C080 + step * 577, 1.0 - way / 70.0));
                    canvas.turned((area.x, area.y), way * 6.0, || paint(area, 0xFF30A0F0));
                }
                unsafe {
                    GdipFlush(canvas.graphics, FlushIntentionSync);
                    std::slice::from_raw_parts(canvas.bits, (canvas.width() * canvas.height()) as usize).to_vec()
                }
            };
            let apart = draw(true).iter().zip(draw(false)).filter(|(path, plain)| **path != *plain).count();
            assert_eq!(apart, 0, "at {scale}");
        }
    }

    #[test]
    fn covers_blend_over_the_glass() {
        assert_eq!(dimmed(0xFF804020, 256), 0xFF804020);
        assert_eq!(over(0xFF102030, 0xFF804020), 0xFF804020);
        assert_eq!(over(0xFF102030, 0), 0xFF102030);
        let half = over(0xFFFFFFFF, dimmed(0xFF000000, 128));
        assert!(half >> 24 >= 0xFE && (0x7D..=0x82).contains(&(half & 0xFF)));
    }

    #[test]
    fn the_cover_fades_out_to_the_right() {
        let fade = |across| fade_at(across, (0.25, 1.0));
        assert_eq!((fade(0.0), fade(0.25), fade(1.0)), (1.0, 1.0, 0.0));
        assert!(fade(0.5) > fade(0.7) && fade(0.7) > fade(0.9));
    }
}
