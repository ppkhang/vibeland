use crate::canvas::{Canvas, Rect, fade};

pub const PAGE: [&str; 4] = ["FFF.", "FfFF", "FffF", "FFFF"];
pub const PHOTO: [&str; 4] = ["FFFFF", "FaaYF", "FaGaF", "FFFFF"];
pub const OPEN_BOX: [&str; 8] = [
    "CC.........CC",
    ".COOOOOOOOOC.",
    ".CCCCCCCCCCC.",
    ".CCCcCCCcCCC.",
    ".CCCcccccCCC.",
    ".CCCCcccCCCC.",
    ".CCCCCcCCCCC.",
    ".CCCCCCCCCCC.",
];
const PLASTER: [&str; 3] = [".CCFFCC.", "CCCFFCCC", ".CCFFCC."];

pub fn paint(
    canvas: &Canvas,
    rows: &[&str],
    left: f32,
    top: f32,
    pixel: f32,
    opacity: f32,
    color: impl Fn(u8) -> Option<u32>,
) {
    for (y, row) in rows.iter().enumerate() {
        for (x, length, key) in runs(row).filter(|(_, _, key)| *key != b'.') {
            if let Some(color) = color(key) {
                let area =
                    Rect::new(left + x as f32 * pixel, top + y as f32 * pixel, length as f32 * pixel, pixel);
                canvas.fill(area, 0.0, fade(color, opacity));
            }
        }
    }
}

pub fn runs(row: &str) -> impl Iterator<Item = (usize, usize, u8)> {
    let mut x = 0;
    row.as_bytes().chunk_by(|a, b| a == b).map(move |run| {
        x += run.len();
        (x - run.len(), run.len(), run[0])
    })
}

pub fn color(key: u8) -> Option<u32> {
    Some(match key {
        b'C' => 0xC2A27E,
        b'c' => 0xF29AA0,
        b'O' => 0x7A5236,
        b'F' => 0xFFFFFF,
        b'f' => 0x9AA0AC,
        b'a' => 0x6EC6E8,
        b'Y' => 0xFFC93C,
        b'G' => 0x6FBF73,
        _ => return None,
    })
}

// Big enough to click.
pub fn draw_zip_box(canvas: &Canvas, (x, y): (f32, f32), files: usize, opacity: f32) {
    let (pixel, left, top) = (2.5, x - 16.25, y - 5.0);
    for (index, thing) in [&PAGE, &PHOTO, &PAGE].into_iter().take(files).enumerate() {
        paint(canvas, thing, left + [5.0, 17.5, 11.0][index], top - [6.0, 5.0, 10.0][index], pixel, opacity, color);
    }
    paint(canvas, &OPEN_BOX, left, top, pixel, opacity, color);
}

pub fn draw_plaster(canvas: &Canvas, x: f32, y: f32, opacity: f32) {
    canvas.turned((x, y), -24.0, || paint(canvas, &PLASTER, x - 8.0, y - 3.0, 2.0, opacity, color));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_has_a_color() {
        for row in [&PAGE[..], &PHOTO, &OPEN_BOX, &PLASTER].concat() {
            assert!(row.bytes().all(|key| key == b'.' || color(key).is_some()), "{row}");
        }
    }
}
