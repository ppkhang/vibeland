use crate::canvas::{Picture, Rect, fade_at, mix_color};
use crate::motion::mix;
use crate::glass::{BLEND, Backdrop, COVER, Grid, LIGHT_ART, Pane, channels, pack, tint};
use crate::{COVER_SIZE, CANVAS_WIDTH, MARGIN, OPEN_CORNER, FLARE, PANEL_HEIGHT, PANEL_WIDTH, TILE_SIZE};

const SAMPLES: i32 = 12;
// The cover as pixel art, on the note in the loft.
pub const PIXEL_COVER: f32 = 42.0;
const PIXELS: i32 = 21;
const READABLE: f32 = 0.35;
const DETAIL: i32 = 32;
const EVEN_CONTRAST: f32 = 0.18;
const BRIGHT_GLASS: f32 = 0.8;
const COVER_FADE: (f32, f32) = (0.25, 1.0);
// Left of the texts the cover keeps its own colors.
const TRUE_COLORS: (f32, f32) = (30.0, 78.0);
const BRIGHTEST: f32 = 0.25;
const SPARKLE: f32 = 0.45;
const LIGHT_FADE: (f32, f32) = (0.3, 0.85);

pub struct Artwork {
    pub tile: Picture,
    pub pixelated: Picture,
    pub cover: Picture,
    pub light_cover: Picture,
    pub glass: Option<Picture>,
    pub accent: u32,
    samples: Vec<u32>,
}

impl Artwork {
    // Its own glass is only for when nothing behind the island can be seen.
    pub fn decode(bytes: &[u8], scale: f32, needs_glass: bool) -> Option<Self> {
        let mut source = Picture::from_bytes(bytes)?;
        if has_spotify_frame(&source) {
            source.crop(Rect::new(34.0, 1.0, 232.0, 232.0));
        }
        let pixels = |length: f32| (length * scale).ceil() as i32;
        let tile = source.cover(pixels(TILE_SIZE * 2.0), pixels(TILE_SIZE * 2.0))?;
        let (coarse, wide) = (source.cover(PIXELS, PIXELS)?, pixels(PIXEL_COVER));
        let nearest = (0..wide * wide).map(|index| coarse.pixel(index % wide * PIXELS / wide, index / wide * PIXELS / wide));
        let pixelated = Picture::owning(nearest.collect(), wide, wide);
        let sample = source.cover(SAMPLES, SAMPLES)?;
        let colors: Vec<u32> = (0..SAMPLES * SAMPLES)
            .map(|index| sample.pixel(index % SAMPLES, index / SAMPLES))
            .collect();
        let glass = if needs_glass { glass(&source, scale) } else { None };
        let accent = accent(&colors);
        let calm = |color: u32, tone| pack(tint(channels(color), tone, 0.0));
        let square = source.cover(pixels(COVER_SIZE), pixels(COVER_SIZE))?;
        let width = pixels(PANEL_WIDTH + 2.0 * FLARE);
        let body = Rect::new(FLARE, (COVER_SIZE - PANEL_HEIGHT) / 2.0, PANEL_WIDTH, PANEL_HEIGHT);
        let pane = Pane { body, corner: OPEN_CORNER, flare: FLARE, scale };
        let dimmed = dimmed_by(&colors);
        let look = |x: i32, y: i32, color: u32| {
            let own = fade_at(x as f32 / scale - FLARE, TRUE_COLORS);
            let shown = fade_at((x as f32 + 0.5) / (COVER_SIZE * scale), COVER_FADE);
            pane.sink(x, y, mix_color(pack(under_text(channels(color), dimmed, shown)), color, own))
        };
        let cover = square.blending(width, look, calm(accent, &BLEND), COVER_FADE);
        let light_cover = square.blending(width, |x, y, color| pane.sink(x, y, color), calm(accent, &LIGHT_ART), LIGHT_FADE);
        Some(Self { tile, pixelated, cover, light_cover, glass, accent, samples: colors })
    }

    pub fn is_dark_at(&self, area: Rect) -> bool {
        is_dark_at(&self.samples, area)
    }
}

// How much a whole cover is dimmed under white text, so its contrast stays.
fn dimmed_by(samples: &[u32]) -> f32 {
    let mut lights: Vec<f32> = samples.iter().map(|color| luminance(channels(*color))).collect();
    lights.sort_by(f32::total_cmp);
    (BRIGHTEST / lights[lights.len() * 9 / 10].max(BRIGHTEST)).powf(1.0 / 2.2)
}

// Where the cover fades out it gets darker anyway, so it needs less dimming there.
fn under_text(color: [f32; 3], dimmed: f32, shown: f32) -> [f32; 3] {
    let behind = 0.35 * (1.0 - shown);
    let most = |wanted: f32| ((wanted - behind) / shown.max(0.01)).clamp(0.0, 1.0);
    let color = color.map(|value| value * most(dimmed));
    let limit = most(BRIGHTEST.powf(1.0 / 2.2)).powf(2.2);
    // The few brighter spots only get softer, or a face would turn flat.
    let light = luminance(color).max(0.0001);
    let wanted = if light > limit { mix(limit, light, SPARKLE) } else { light };
    color.map(|value| value * (wanted / light).powf(1.0 / 2.2))
}

fn has_spotify_frame(source: &Picture) -> bool {
    let blank = |x, y| {
        let color = source.pixel(x, y);
        color >> 24 < 16 || channels(color).into_iter().all(|value| value < 0.06)
    };
    source.is_size(300, 300) && [20, 120, 220].into_iter().all(|y| blank(14, y) && blank(286, y))
}

fn glass(source: &Picture, scale: f32) -> Option<Picture> {
    let backdrop = Backdrop {
        soft: Grid::read(&source.cover(6, 6)?.cover(DETAIL, DETAIL)?, DETAIL),
        sharp: Grid::read(&source.cover(DETAIL, DETAIL)?, DETAIL),
        area: Rect::new(0.0, 0.0, PANEL_WIDTH, PANEL_HEIGHT),
    };
    let pixels = |length: f32| (length * scale).ceil() as i32;
    let picture = source.cover(pixels(CANVAS_WIDTH), pixels(PANEL_HEIGHT))?;
    let body = Rect::new(MARGIN, 0.0, PANEL_WIDTH, PANEL_HEIGHT);
    let pane = Pane { body, corner: OPEN_CORNER, flare: FLARE, scale };
    let center = backdrop.soft.tinted(&COVER);
    let rows = 0..pixels(PANEL_HEIGHT);
    pane.paint(&backdrop, &center, &COVER, rows, |x, y, color| picture.set_pixel(x, y, color));
    Some(picture)
}

fn hue(color: [f32; 3]) -> usize {
    let [r, g, b] = color;
    let angle = (3f32.sqrt() * (g - b)).atan2(2.0 * r - g - b).to_degrees();
    (angle.rem_euclid(360.0) / 30.0).round() as usize % 12
}

fn luminance(color: [f32; 3]) -> f32 {
    let [r, g, b] = color.map(|value| value.powf(2.2));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn is_dark_at(samples: &[u32], area: Rect) -> bool {
    let cell = COVER_SIZE / SAMPLES as f32;
    let top = (COVER_SIZE - PANEL_HEIGHT) / 2.0;
    let place = |length: f32| ((length / cell) as i32).clamp(0, SAMPLES - 1);
    let (left, right) = (area.x + FLARE, area.x + area.w + FLARE);
    let mut lights = Vec::new();
    for y in place(area.y + top)..=place(area.y + area.h + top) {
        for x in place(left)..=place(right) {
            lights.push(luminance(channels(samples[(y * SAMPLES + x) as usize])));
        }
    }
    let shown = fade_at((left + right) / 2.0 / COVER_SIZE, LIGHT_FADE);
    let cover = (lights.iter().sum::<f32>() / lights.len() as f32).powf(1.0 / 2.2);
    mix(BRIGHT_GLASS, cover, shown).powf(2.2) < EVEN_CONTRAST
}

fn accent(colors: &[u32]) -> u32 {
    let mut hues = [([0.0; 3], 0.0); 12];
    for color in colors {
        let color = channels(*color);
        let high = color.into_iter().fold(0.0, f32::max);
        let low = color.into_iter().fold(1.0, f32::min);
        let weight = (high - low).powi(2) + 0.0001;
        let (sum, total) = &mut hues[hue(color)];
        for (slot, value) in sum.iter_mut().zip(color) {
            *slot += value * weight;
        }
        *total += weight;
    }
    let (sum, total) = hues.into_iter().fold(([0.0; 3], 0.0), |best, next| {
        if next.1 > best.1 { next } else { best }
    });
    let color = sum.map(|value| value / total);
    let high = color.into_iter().fold(0.0, f32::max);
    let mut color = if high < 0.05 { [1.0; 3] } else { color.map(|value| value / high) };
    while luminance(color) < READABLE {
        color = color.map(|value| value + (1.0 - value) * 0.08);
    }
    pack(color)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_is_always_readable_on_black() {
        for color in [0x000000, 0x0000FF, 0x101040, 0x808080, 0xFFFFFF, 0x7A0010] {
            assert!(luminance(channels(accent(&[color; 4]))) >= READABLE - 0.01);
        }
    }

    #[test]
    fn only_bright_covers_are_dimmed_and_as_a_whole() {
        assert_eq!(dimmed_by(&[0x303060; 10]), 1.0);
        let white = dimmed_by(&[0xFFFFFF; 10]);
        assert!((luminance([white; 3]) - BRIGHTEST).abs() < 0.01);
        assert_eq!(dimmed_by(&[[0x101010; 5], [0xFFFFFF; 5]].concat()), white);
    }

    #[test]
    fn white_text_stays_readable_on_every_cover() {
        for color in [0xFFFFFF, 0xFFE060, 0x80C0FF, 0xE03020, 0x101010] {
            for shown in [1.0, 0.8, 0.5, 0.2] {
                let seen = under_text(channels(color), dimmed_by(&[color]), shown).map(|value| value * shown + 0.35 * (1.0 - shown));
                assert!(luminance(seen) < BRIGHTEST + 0.02, "{color:X} {shown} {}", luminance(seen));
            }
        }
    }

    #[test]
    fn accent_does_not_blend_opposite_colours_into_gray() {
        let [r, _, b] = channels(accent(&[0x2050F0, 0x2050F0, 0xF09030]));
        assert!(b - r > 0.2);
    }

    #[test]
    fn accent_prefers_the_colourful_part() {
        let [r, _, b] = channels(accent(&[0x202020, 0x202020, 0x202020, 0xE03020]));
        assert!(r > b);
    }

    #[test]
    fn only_the_cover_under_a_spot_decides_if_it_is_dark() {
        let halves = [[0x202020; 72], [0xFFFFFF; 72]].concat();
        let spot = |x, y| Rect::new(x, y, 20.0, 20.0);
        assert!(is_dark_at(&halves, spot(60.0, 20.0)));
        assert!(!is_dark_at(&halves, spot(60.0, 150.0)));
        assert!(!is_dark_at(&halves, spot(300.0, 20.0)));
    }
}
