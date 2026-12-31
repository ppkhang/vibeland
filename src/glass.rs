use std::cell::RefCell;
use std::ffi::c_void;
use std::ops::Range;
use std::sync::Once;
use std::thread;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::HRGN;
use windows::Win32::UI::Magnification::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Result, w};

use crate::canvas::{Picture, Rect};
use crate::motion::mix;

const BAND: f32 = 34.0;
const THICKNESS: f32 = 1.6;
const REFRACTION: f32 = 1.5;
const SPLIT: [f32; 3] = [1.015, 1.0, 0.985];
const TAPS: [f32; 4] = [-0.375, -0.125, 0.125, 0.375];
const EDGE_FROST: f32 = 0.12;
pub const FROST: usize = 2;
const RIM: f32 = 0.4;
const HOLLOW: f32 = 0.55;
const HOLLOW_TOP: f32 = 0.3;
const FLARE: f32 = 16.0;
const SHRINK: usize = 2;
const PAINTERS: usize = 3;
const ROWS_AT_ONCE: usize = 6;
const STEPS: u32 = 63;
const WHOLE: f32 = (STEPS * STEPS) as f32 * 255.0;

#[derive(PartialEq)]
pub struct Tone {
    pub center: f32,
    pub edge: f32,
    pub floor: f32,
    pub saturation: f32,
    pub glint: f32,
    pub clear: bool,
}

pub const COVER: Tone = Tone { center: 0.11, edge: 0.3, floor: 0.0, saturation: 2.1, glint: 0.12, clear: false };

pub const LIGHT_ART: Tone = Tone { center: 1.6, edge: 1.6, floor: 0.33, saturation: 1.0, glint: 0.0, clear: true };

pub const BLEND: Tone = Tone { center: 0.16, edge: 0.16, floor: 0.0, saturation: 1.0, glint: 0.0, clear: true };

pub fn live_tone(over_wallpaper: bool, bright: bool) -> Tone {
    let (center, edge, floor) = match (bright, over_wallpaper) {
        (true, _) => (1.6, 1.6, 0.4),
        (false, true) => (0.4, 0.9, 0.0),
        (false, false) => (0.25, 0.8, 0.0),
    };
    let saturation = if over_wallpaper { 1.2 } else { 1.8 };
    Tone { center, edge, floor, saturation, glint: 0.1, clear: true }
}

pub struct Grid {
    colors: Vec<u32>,
    width: usize,
    height: usize,
}

impl Grid {
    pub fn read(picture: &Picture, size: i32) -> Self {
        let colors = (0..size * size).map(|index| picture.pixel(index % size, index / size));
        Self { colors: colors.collect(), width: size as usize, height: size as usize }
    }

    fn blank(width: usize, height: usize) -> Self {
        Self { colors: vec![0; width * height], width, height }
    }

    // shortcut: 20 bits of place and 6 of each fraction, enough up to a million pixels (a 300% screen).
    fn spot(&self, u: f32, v: f32) -> u32 {
        let (last_x, last_y) = (self.width as f32 - 1.0, self.height as f32 - 1.0);
        let (x, y) = (u.clamp(0.0, 1.0) * last_x, v.clamp(0.0, 1.0) * last_y);
        let (column, row) = (x.min(last_x - 1.0) as usize, y.min(last_y - 1.0) as usize);
        let part = |rest: f32| (rest * STEPS as f32 + 0.5) as u32;
        ((row * self.width + column) as u32) << 12 | part(x - column as f32) << 6 | part(y - row as f32)
    }

    // One color channel at a spot, times WHOLE.
    fn part_at(&self, spot: u32, part: usize) -> u32 {
        let (start, right, down) = ((spot >> 12) as usize, spot >> 6 & STEPS, spot & STEPS);
        let channel = |color: u32| color >> (16 - 8 * part) & 0xFF;
        let mixed = |pair: &[u32]| channel(pair[0]) * (STEPS - right) + channel(pair[1]) * right;
        mixed(&self.colors[start..start + 2]) * (STEPS - down)
            + mixed(&self.colors[start + self.width..start + self.width + 2]) * down
    }

    pub fn tinted(&self, tone: &Tone) -> Self {
        let colors = self.colors.iter().map(|color| pack(tint(channels(*color), tone, 0.0)));
        Self { colors: colors.collect(), ..*self }
    }

    fn blur_from(&mut self, sharp: &Grid, softness: usize) {
        for index in 0..self.colors.len() {
            let (x, y) = (index % self.width * SHRINK, index / self.width * SHRINK);
            let block = (y..y + SHRINK).flat_map(|row| &sharp.colors[row * sharp.width + x..][..SHRINK]);
            self.colors[index] = average(block.copied());
        }
        if softness == 0 {
            return;
        }
        let (width, height) = (self.width, self.height);
        for _ in 0..3 {
            (0..height).for_each(|row| self.smear(row * width, 1, width, softness));
            (0..width).for_each(|column| self.smear(column, width, height, softness));
        }
    }

    fn smear(&mut self, start: usize, step: usize, length: usize, reach: usize) {
        let line: Vec<[u32; 3]> = (0..length)
            .map(|place| self.colors[start + place * step])
            .map(|color| [color >> 16 & 0xFF, color >> 8 & 0xFF, color & 0xFF])
            .collect();
        let near = |place: usize| line[place.saturating_sub(reach).min(length - 1)];
        let count = 2 * reach as u32 + 1;
        let mut sum = [0; 3];
        for place in 0..count as usize {
            let color = near(place);
            sum = [0, 1, 2].map(|part| sum[part] + color[part]);
        }
        for place in 0..length {
            let [r, g, b] = sum.map(|value| (value + count / 2) / count);
            self.colors[start + place * step] = r << 16 | g << 8 | b;
            let (leaving, entering) = (near(place), near(place + 2 * reach + 1));
            sum = [0, 1, 2].map(|part| sum[part] + entering[part] - leaving[part]);
        }
    }
}

// How much light from the top left, and a little from the opposite side, falls on the rim here.
fn lit(normal: (f32, f32)) -> f32 {
    let facing = -(normal.0 + normal.1) * std::f32::consts::FRAC_1_SQRT_2;
    facing.max(0.0).powf(1.6) + 0.55 * (-facing).max(0.0).powf(2.2)
}

fn shine(depth: f32, band: f32, lit: f32) -> f32 {
    let line = (-depth.max(0.0).powi(2)).exp() * (0.22 + 0.78 * lit);
    let glow = 0.22 * (-depth.max(0.0) / (0.55 * band)).exp() * lit;
    RIM * (line + glow)
}

fn average(colors: impl Iterator<Item = u32>) -> u32 {
    let (mut sum, mut count) = ([0; 3], 0);
    for color in colors {
        sum = [sum[0] + (color >> 16 & 0xFF), sum[1] + (color >> 8 & 0xFF), sum[2] + (color & 0xFF)];
        count += 1;
    }
    let [r, g, b] = sum.map(|value| (value + count / 2) / count);
    r << 16 | g << 8 | b
}

pub struct Backdrop {
    pub soft: Grid,
    pub sharp: Grid,
    pub area: Rect,
}

// Where one pixel near the rim looks, worked out once for as long as the island keeps its shape.
struct Spot {
    x: i32,
    y: i32,
    lens: f32,
    frost: f32,
    shine: f32,
    glint: f32,
    soft: u32,
    sharp: [[u32; TAPS.len()]; 3],
}

#[derive(Clone, PartialEq)]
pub struct Pane {
    pub body: Rect,
    pub corner: f32,
    // Where it hangs from the top of the screen. Without one it is a window, round at the top too.
    pub flare: f32,
    pub scale: f32,
}

impl Pane {
    fn edge(&self, x: f32, y: f32) -> (f32, (f32, f32)) {
        let corner = self.corner;
        if y < self.flare {
            let from_left = x < self.body.w / 2.0;
            let side = if from_left { x } else { self.body.w - x } + self.flare;
            let rise = self.flare - y;
            let distance = side.hypot(rise).max(0.001);
            let outward = if from_left { -side } else { side };
            return ((distance - self.flare).min(corner), (outward / distance, rise / distance));
        }
        let across = x - x.clamp(corner, (self.body.w - corner).max(corner));
        let up = if self.flare == 0.0 { (y - corner).min(0.0) } else { 0.0 };
        let down = (y - (self.body.h - corner)).max(up);
        let distance = across.hypot(down);
        let normal = if distance > 0.0 { (across / distance, down / distance) } else { (0.0, 0.0) };
        (corner - distance, normal)
    }

    // A picture behind the glass sinks into it: darker towards the edge, with the same light on the rim.
    pub fn sink(&self, x: i32, y: i32, color: u32) -> u32 {
        let (kept, shine) = self.hollow(x, y);
        color & 0xFF000000 | pack(channels(color).map(|value| mix(value * kept, 1.0, shine)))
    }

    // The same as a see-through layer of its own.
    pub fn shade(&self, x: i32, y: i32) -> u32 {
        let (kept, shine) = self.hollow(x, y);
        ((1.0 - kept * (1.0 - shine)) * 255.0).round() as u32 * 0x01000000 | pack([shine; 3])
    }

    // How much of a picture's light is left here, and how much the rim adds.
    fn hollow(&self, x: i32, y: i32) -> (f32, f32) {
        let (left, top) = ((x as f32 + 0.5) / self.scale - self.body.x, (y as f32 + 0.5) / self.scale - self.body.y);
        let (depth, normal) = self.edge(left, top.max(0.0));
        let near = |depth: f32| (1.0 - depth / BAND).clamp(0.0, 1.0).powi(2);
        let (side, above) = (HOLLOW * near(depth), HOLLOW_TOP * near(top.max(0.0)));
        if side == 0.0 && above == 0.0 {
            return (1.0, 0.0);
        }
        // Dark again outside the rim, which shows for a moment while the island changes its shape.
        let shine = shine(depth.abs(), BAND, lit(normal)) * (top / 24.0).clamp(0.0, 1.0);
        ((1.0 - side) * (1.0 - above), shine)
    }

    pub fn paint(
        &self,
        backdrop: &Backdrop,
        center: &Grid,
        tone: &Tone,
        rows: Range<i32>,
        put: impl FnMut(i32, i32, u32),
    ) {
        self.fill(backdrop, center, tone, rows.clone(), &self.spots(backdrop, rows), put);
    }

    fn pixels(&self, length: f32) -> i32 {
        (length * self.scale).ceil() as i32
    }

    fn columns(&self) -> Range<i32> {
        self.pixels(self.body.x - FLARE)..self.pixels(self.body.x + self.body.w + FLARE)
    }

    fn spots(&self, backdrop: &Backdrop, rows: Range<i32>) -> Vec<Spot> {
        let band = BAND.min(self.corner);
        let bends: Vec<f32> = (0..=band as usize * 4 + 8)
            .map(|step| refraction(step as f32 / 4.0 / band) * THICKNESS * band)
            .collect();
        let bend_at = |depth: f32| {
            let step = (depth.max(0.0) * 4.0).min(bends.len() as f32 - 2.0);
            mix(bends[step as usize], bends[step as usize + 1], step.fract())
        };
        let area = backdrop.area;
        let mut spots = Vec::new();
        for (y, x) in (rows.start..rows.end.min(self.pixels(self.body.h))).flat_map(|y| self.columns().map(move |x| (y, x))) {
            let (left, top) = ((x as f32 + 0.5) / self.scale - self.body.x, (y as f32 + 0.5) / self.scale);
            let (depth, normal) = self.edge(left, top);
            let lens = (1.0 - depth / band).clamp(0.0, 1.0).powi(2);
            if lens == 0.0 && depth > 3.0 {
                continue;
            }
            let spot = |grid: &Grid, bend: f32| {
                let (x, y) = (left - normal.0 * bend, top - normal.1 * bend);
                grid.spot((x - area.x) / area.w, (y - area.y) / area.h)
            };
            let lit = lit(normal);
            let below_top = if self.flare == 0.0 { 1.0 } else { (top / 24.0).clamp(0.0, 1.0) };
            let taps = TAPS.map(|tap| tap / self.scale).map(|tap| (tap, bend_at(depth + tap)));
            spots.push(Spot {
                x,
                y,
                lens,
                frost: if lens > 0.0 { mix(EDGE_FROST, 1.0, smooth(depth / band)) } else { 1.0 },
                shine: shine(depth, band, lit) * below_top,
                glint: lens * lit * below_top,
                soft: spot(&backdrop.soft, bend_at(depth)),
                sharp: SPLIT.map(|split| taps.map(|(tap, bend)| spot(&backdrop.sharp, tap + bend * split))),
            });
        }
        spots
    }

    fn fill(
        &self,
        backdrop: &Backdrop,
        center: &Grid,
        tone: &Tone,
        rows: Range<i32>,
        spots: &[Spot],
        mut put: impl FnMut(i32, i32, u32),
    ) {
        let area = backdrop.area;
        let grain = |x: i32, y: i32| ((x * 7 + y * 13) % 16) as f32 / 16.0 / 255.0 - 0.002;
        // Every channel gets 21 bits of its own, so one sum mixes all three.
        let spread = |color: u32| ((color & 0xFF0000) as u64) << 26 | ((color & 0xFF00) as u64) << 13 | (color & 0xFF) as u64;
        let grains: Vec<u64> = (0..16).map(|step| ((step as f32 / 16.0 - 0.51 + 0.5).max(0.0) * 4096.0) as u64 * (1 << 42 | 1 << 21 | 1)).collect();
        let place = |spot: f32, start: f32, length: f32, count: usize| {
            let at = ((spot + 0.5) / self.scale - start).max(0.0) / length;
            let at = at.min(1.0) * (count as f32 - 1.0);
            let from = at.min(count as f32 - 2.0) as usize;
            (from, ((at - from as f32) * 64.0 + 0.5) as u64)
        };
        let columns: Vec<(i32, usize, u64)> = self
            .columns()
            .map(|x| (x, place(x as f32, self.body.x + area.x, area.w, center.width)))
            .map(|(x, (from, right))| (x, from, right))
            .collect();
        for y in rows.start..rows.end.min(self.pixels(self.body.h)) {
            let (row, down) = place(y as f32, area.y, area.h, center.height);
            let (above, below) = center.colors[row * center.width..][..2 * center.width].split_at(center.width);
            for (x, from, right) in &columns {
                let mixed = |line: &[u32]| spread(line[*from]) * (64 - right) + spread(line[from + 1]) * right;
                let sum = mixed(above) * (64 - down) + mixed(below) * down + grains[((x * 7 + y * 13) & 15) as usize];
                let channel = |shift: u32| (sum >> shift + 12) as u32 & 0xFF;
                put(*x, y, 0xFF000000 | channel(42) << 16 | channel(21) << 8 | channel(0));
            }
        }
        for spot in spots {
            let mut color = [0, 1, 2].map(|part| backdrop.soft.part_at(spot.soft, part) as f32 * (1.0 / WHOLE));
            if spot.lens > 0.0 {
                color = [0, 1, 2].map(|part| {
                    let sharp: u32 = spot.sharp[part].iter().map(|tap| backdrop.sharp.part_at(*tap, part)).sum();
                    mix(sharp as f32 * (1.0 / (WHOLE * TAPS.len() as f32)), color[part], spot.frost)
                });
            }
            let shine = spot.shine + tone.glint * spot.glint;
            let color = tint(color, tone, spot.lens);
            put(spot.x, spot.y, 0xFF000000 | pack(color.map(|value| mix(value, 1.0, shine) + grain(spot.x, spot.y))));
        }
    }
}

fn refraction(depth: f32) -> f32 {
    if depth >= 1.0 {
        return 0.0;
    }
    let left = 1.0 - depth.max(0.001);
    let height = (1.0 - left.powi(4)).powf(0.25);
    let arriving = (THICKNESS * (left / height).powi(3)).atan();
    (arriving - (arriving.sin() / REFRACTION).asin()).tan()
}

fn smooth(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

pub fn tint(color: [f32; 3], tone: &Tone, lens: f32) -> [f32; 3] {
    let gray = color.iter().sum::<f32>() / 3.0;
    let color = color.map(|value| (gray + (value - gray) * tone.saturation).clamp(0.0, 1.0));
    let light = brightness(color);
    let limit = mix(tone.center, tone.edge, lens);
    let wanted = if tone.clear {
        light / (1.0 + (light / limit).powi(4)).sqrt().sqrt()
    } else {
        limit * light / (light + 0.12)
    };
    let dim = (wanted / light.max(0.0001)).sqrt().min(1.0);
    let lift = ((tone.floor - light) / (1.0 - light).max(0.0001)).max(0.0).sqrt();
    color.map(|value| mix(value * dim, 1.0, lift))
}

fn brightness(color: [f32; 3]) -> f32 {
    0.2126 * color[0] * color[0] + 0.7152 * color[1] * color[1] + 0.0722 * color[2] * color[2]
}

pub fn channels(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| (color >> shift & 0xFF) as f32 * (1.0 / 255.0))
}

pub fn pack(color: [f32; 3]) -> u32 {
    color
        .into_iter()
        .fold(0, |packed, value| packed << 8 | (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32)
}

thread_local! {
    static BEHIND: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn keep_image(
    _: HWND,
    source: *mut c_void,
    header: MAGIMAGEHEADER,
    _: *mut c_void,
    _: MAGIMAGEHEADER,
    _: RECT,
    _: RECT,
    _: HRGN,
) -> BOOL {
    BEHIND.with_borrow_mut(|behind| {
        behind.clear();
        for row in 0..header.height as usize {
            unsafe {
                let line = source.cast::<u8>().add(header.offset as usize + row * header.stride as usize);
                behind.extend_from_slice(std::slice::from_raw_parts(line.cast(), header.width as usize));
            }
        }
    });
    BOOL(1)
}

pub struct LiveGlass {
    pub picture: Picture,
    pixels: Vec<u32>,
    backdrop: Backdrop,
    center: Option<(Tone, Grid)>,
    spots: Option<(Pane, Vec<Vec<Spot>>)>,
    softness: usize,
    host: HWND,
    magnifier: HWND,
    width: i32,
    height: i32,
}

impl LiveGlass {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        let (columns, rows) = (width as usize, height as usize);
        let mut pixels = vec![0; columns * rows];
        let window = |style, kind, title, looks, parent| unsafe {
            CreateWindowExW(style, kind, title, looks, 0, 0, width, height, parent, None, None, None)
        };
        unsafe {
            // Never ended, because the island and the settings can both have glass.
            static READY: Once = Once::new();
            READY.call_once(|| {
                let _ = MagInitialize();
            });
            let host = window(WS_EX_LAYERED | WS_EX_TOOLWINDOW, w!("Static"), w!(""), WS_POPUP, None)?;
            let magnifier = window(Default::default(), w!("Magnifier"), w!(""), WS_CHILD, Some(host))?;
            let glass = Self {
                picture: Picture::over(&mut pixels, width, height),
                pixels,
                backdrop: Backdrop {
                    soft: Grid::blank(columns / SHRINK, rows / SHRINK),
                    sharp: Grid::blank(columns, rows),
                    area: Rect::new(0.0, 0.0, 1.0, 1.0),
                },
                center: None,
                spots: None,
                softness: 0,
                host,
                magnifier,
                width,
                height,
            };
            MagSetImageScalingCallback(magnifier, Some(keep_image)).ok()?;
            Ok(glass)
        }
    }

    pub fn see_through(&self, windows: &mut [HWND]) -> bool {
        unsafe { MagSetWindowFilterList(self.magnifier, MW_FILTERMODE_EXCLUDE, windows.len() as i32, windows.as_mut_ptr()) }.as_bool()
    }

    pub fn look_behind(&mut self, own: &mut [HWND], (left, top): (i32, i32), softness: usize) -> bool {
        // Every time, because Windows says yes to a window that isn't on the screen yet and then forgets it.
        if !self.see_through(own) {
            return false;
        }
        let area = RECT { left, top, right: left + self.width, bottom: top + self.height };
        BEHIND.with_borrow_mut(Vec::clear);
        let _ = unsafe { MagSetWindowSource(self.magnifier, area) };
        BEHIND.with_borrow(|behind| {
            let seen = &mut self.backdrop.sharp.colors;
            if behind.len() != seen.len() || (behind == seen && softness == self.softness) {
                return false;
            }
            seen.clone_from(behind);
            self.center = None;
            self.softness = softness;
            self.backdrop.soft.blur_from(&self.backdrop.sharp, softness);
            true
        })
    }

    // Gives back what is quickly made again the next time it opens.
    pub fn rest(&mut self) {
        (self.spots, self.center) = (None, None);
        BEHIND.take();
    }

    pub fn brightness(&self) -> f32 {
        let colors = &self.backdrop.soft.colors;
        let total: f32 = colors.iter().step_by(16).map(|color| brightness(channels(*color))).sum();
        total / colors.len().div_ceil(16) as f32
    }

    pub fn average(&self, tone: &Tone) -> u32 {
        pack(tint(channels(average(self.backdrop.soft.colors.iter().copied())), tone, 0.0))
    }

    pub fn paint(&mut self, pane: &Pane, tone: Tone) {
        let (width, height) = (self.width, self.height);
        let size = |length: i32| length as f32 / pane.scale;
        self.backdrop.area = Rect::new(-pane.body.x, 0.0, size(width), size(height));
        let kept = self.center.take().filter(|(kept, _)| *kept == tone);
        let (tone, center) = kept.unwrap_or_else(|| {
            let center = self.backdrop.soft.tinted(&tone);
            (tone, center)
        });
        let backdrop = &self.backdrop;
        let parts = self.pixels.chunks_mut(ROWS_AT_ONCE * width as usize);
        let is_known = self.spots.as_ref().is_some_and(|(known, _)| known == pane);
        let (known, spots) = self.spots.get_or_insert_with(|| (pane.clone(), Vec::new()));
        known.clone_from(pane);
        spots.resize_with(parts.len(), Vec::new);
        let mut shares: [Vec<(i32, &mut [u32], &mut Vec<Spot>)>; PAINTERS] = Default::default();
        for (part, (pixels, spots)) in parts.zip(spots).enumerate() {
            shares[part % PAINTERS].push(((part * ROWS_AT_ONCE) as i32, pixels, spots));
        }
        thread::scope(|scope| {
            for share in shares {
                let (tone, center) = (&tone, &center);
                scope.spawn(move || {
                    for (first, pixels, spots) in share {
                        let last = first + (pixels.len() / width as usize) as i32;
                        if !is_known {
                            *spots = pane.spots(backdrop, first..last);
                        }
                        pane.fill(backdrop, center, tone, first..last, spots, |x, y, color| {
                            if (0..width).contains(&x) {
                                pixels[((y - first) * width + x) as usize] = color;
                            }
                        });
                    }
                });
            }
        });
        self.center = Some((tone, center));
    }
}

impl Drop for LiveGlass {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.host);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_readable_under_white_and_dark_text() {
        for color in [0xFFFFFF, 0xFFFF00, 0x00FF80, 0x123456, 0x000000] {
            for tone in [COVER, live_tone(false, false)] {
                assert!(brightness(tint(channels(color), &tone, 0.0)) < 0.27);
            }
            for tone in [LIGHT_ART, live_tone(false, true)] {
                assert!(brightness(tint(channels(color), &tone, 0.0)) > 0.3);
            }
        }
    }

    #[test]
    fn wallpaper_glass_leaves_ordinary_colors_alone() {
        let color = channels(0x8A5FA8);
        let seen = tint(color, &Tone { saturation: 1.0, ..live_tone(true, false) }, 0.0);
        assert!((0..3).all(|part| (seen[part] - color[part]).abs() < 0.06));
    }

    #[test]
    fn glass_bends_light_most_at_the_edge() {
        let bends = [0.0, 0.1, 0.3, 0.6, 1.0].map(refraction);
        assert!(bends.windows(2).all(|pair| pair[0] > pair[1]));
        assert!(bends[0] < 1.2 && bends[4] == 0.0);
    }

    #[test]
    fn a_picture_sinks_into_the_glass_only_near_the_edge() {
        let pane = Pane { body: Rect::new(14.0, 0.0, 380.0, 186.0), corner: 34.0, flare: 14.0, scale: 1.0 };
        let grey = |x, y| pane.sink(x + 14, y, 0xFF808080) & 0xFF;
        assert_eq!(pane.sink(204, 90, 0xFF123456), 0xFF123456);
        assert!(grey(8, 90) < grey(20, 90) && grey(20, 90) < 0x80);
        assert!(grey(190, 180) < 0x80 && grey(190, 2) < 0x80);
        assert!(grey(0, 90) > grey(4, 90) && grey(-6, 90) < grey(0, 90) - 20);
        assert_eq!(pane.shade(204, 90), 0);
        assert!(pane.shade(18, 90) >> 24 > 0x60);
    }

    #[test]
    fn edges_point_outward_except_at_the_top() {
        let pane = Pane { body: Rect::new(32.0, 0.0, 380.0, 186.0), corner: 34.0, flare: 14.0, scale: 1.0 };
        assert_eq!(pane.edge(190.0, 0.0).0, 34.0);
        let (above, below) = (pane.edge(3.0, 13.99), pane.edge(3.0, 14.0));
        assert!((above.0 - below.0).abs() < 0.01 && (above.1.0 - below.1.0).abs() < 0.01);
        assert!(pane.edge(-10.0, 0.2).0 > 0.0 && pane.edge(-10.0, 12.0).0 < 0.0);
        assert!(pane.edge(390.0, 0.2).0 > 0.0 && pane.edge(390.0, 12.0).0 < 0.0);
        assert_eq!(pane.edge(0.0, 60.0), (0.0, (-1.0, 0.0)));
        assert_eq!(pane.edge(190.0, 186.0), (0.0, (0.0, 1.0)));
    }

    #[test]
    fn a_window_of_glass_is_round_on_all_sides() {
        let pane = Pane { body: Rect::new(0.0, 0.0, 530.0, 384.0), corner: 18.0, flare: 0.0, scale: 1.0 };
        assert_eq!((pane.edge(265.0, 0.0), pane.edge(265.0, 384.0)), ((0.0, (0.0, -1.0)), (0.0, (0.0, 1.0))));
        assert!([(0.0, 0.0), (530.0, 0.0), (0.0, 384.0), (530.0, 384.0)].iter().all(|(x, y)| pane.edge(*x, *y).0 < -7.0));
        assert_eq!(pane.edge(265.0, 190.0).0, 18.0);
    }

    #[test]
    fn a_flat_color_stays_flat_in_the_middle() {
        let grid = |width, height| Grid { colors: vec![0x8060C0; width * height], width, height };
        let backdrop = Backdrop { soft: grid(222, 113), sharp: grid(444, 226), area: Rect::new(-32.0, 0.0, 444.0, 226.0) };
        let pane = Pane { body: Rect::new(32.0, 0.0, 380.0, 186.0), corner: 34.0, flare: 14.0, scale: 1.0 };
        let center = backdrop.soft.tinted(&live_tone(false, false));
        let (mut painted, wanted) = (0, channels(center.colors[0]));
        pane.paint(&backdrop, &center, &live_tone(false, false), 0..186, |x, y, color| {
            if (80..360).contains(&x) && (50..140).contains(&y) {
                painted += 1;
                assert!((0..3).all(|part| (channels(color)[part] - wanted[part]).abs() < 0.006), "{x} {y} {color:x}");
            }
        });
        assert_eq!(painted, 280 * 90);
    }

    #[test]
    fn blur_keeps_a_flat_color_and_softens_a_line() {
        let mut sharp = Grid::blank(64, 64);
        sharp.colors.fill(0x808080);
        let mut soft = Grid::blank(64 / SHRINK, 64 / SHRINK);
        soft.blur_from(&sharp, 2);
        assert!(soft.colors.iter().all(|color| *color == 0x808080));
        sharp.colors.iter_mut().skip(32).step_by(64).for_each(|color| *color = 0xFFFFFF);
        soft.blur_from(&sharp, 2);
        assert!(soft.colors.iter().all(|color| color & 0xFF < 0xA0));
    }
}