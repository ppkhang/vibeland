use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Result, w};

use crate::canvas::{Align, Rect};

pub const PICTURE: char = '\u{FFFC}';
const PICTURE_SPACE: &str = "口";

pub struct Drawn {
    pub pixels: Vec<u32>,
    pub pictures: Vec<Rect>,
}

pub struct Painter {
    shapes: ID2D1Factory,
    letters: IDWriteFactory,
    images: IWICImagingFactory,
}

pub fn is_in(text: &str) -> bool {
    text.chars().any(|letter| {
        matches!(letter, PICTURE | '\u{20E3}' | '\u{2190}'..='\u{2BFF}' | '\u{FE0F}' | '\u{1F000}'..='\u{1FAFF}')
    })
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Self {
                shapes: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                letters: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                images: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
            })
        }
    }

    pub fn draw(
        &self,
        text: &str,
        font: &str,
        size: f32,
        color: u32,
        (width, height): (u32, u32),
        align: Option<Align>,
    ) -> Result<Drawn> {
        let (family, weight) = match font.strip_suffix(" Semibold") {
            Some(family) => (family, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            None => (font, DWRITE_FONT_WEIGHT_NORMAL),
        };
        let letters: Vec<u16> = text.replace(PICTURE, PICTURE_SPACE).encode_utf16().collect();
        let gaps = text.char_indices().filter(|(_, letter)| *letter == PICTURE);
        let gaps: Vec<u32> = gaps.map(|(at, _)| text[..at].encode_utf16().count() as u32).collect();
        unsafe {
            let bitmap = self.images.CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let look = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let target = self.shapes.CreateWicBitmapRenderTarget(&bitmap, &look)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let part = |shift: u32| (color >> shift & 0xFF) as f32 / 255.0;
            let ink = D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: 1.0 };
            let ink = target.CreateSolidColorBrush(&ink, None)?;
            let nothing = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;

            let format = self.letters.CreateTextFormat(
                &HSTRING::from(family),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, size * 1.33, size * 1.06)?;
            if let Some(align) = align {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                format.SetTextAlignment(match align {
                    Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                    Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                    Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                })?;
            }
            let dots = self.letters.CreateEllipsisTrimmingSign(&format)?;
            let trimming =
                DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            format.SetTrimming(&trimming, &dots)?;
            let layout = self.letters.CreateTextLayout(&letters, &format, width as f32, height as f32)?;
            for at in &gaps {
                let range = DWRITE_TEXT_RANGE { startPosition: *at, length: 1 };
                layout.SetDrawingEffect(&nothing, range)?;
                layout.SetFontSize(size * 1.25, range)?;
            }

            target.BeginDraw();
            target.Clear(None);
            let options = D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP;
            target.DrawTextLayout(Default::default(), &layout, &ink, options);
            target.EndDraw(None, None)?;

            let mut bytes = vec![0; (width * height * 4) as usize];
            bitmap.CopyPixels(std::ptr::null(), width * 4, &mut bytes)?;
            let mut pictures = Vec::new();
            for at in gaps {
                let (mut x, mut y, mut spot) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
                layout.HitTestTextPosition(at, false, &mut x, &mut y, &mut spot)?;
                if spot.isTrimmed.as_bool() || spot.top + spot.height > height as f32 + 1.0 {
                    break;
                }
                let top = spot.top + (spot.height - spot.width) / 2.0;
                pictures.push(Rect::new(spot.left, top, spot.width, spot.width));
            }
            let pixels = bytes.as_chunks().0.iter().map(|pixel| u32::from_le_bytes(*pixel)).collect();
            Ok(Drawn { pixels, pictures })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::OleInitialize;

    #[test]
    fn emojis_have_color_and_pictures_have_room() {
        unsafe { OleInitialize(None).unwrap() };
        let painter = Painter::new().unwrap();
        let draw = |text: &str| painter.draw(text, "Segoe UI", 13.0, 0xFFFFFF, (200, 54), None).unwrap();
        let is_colorful = |pixel: &u32| (pixel >> 16 & 0xFF).abs_diff(pixel & 0xFF) > 60;
        assert!(draw("hi 😂").pixels.iter().any(is_colorful));
        assert!(!draw("hi").pixels.iter().any(is_colorful));
        let spots = draw("a \u{FFFC} b \u{FFFC}").pictures;
        assert!(spots.len() == 2 && spots[0].x + spots[0].w < spots[1].x);
        let long = format!("{}\u{FFFC}", "long words ".repeat(60));
        assert!(draw(&long).pictures.is_empty());
        assert!(is_in("👍🏽") && is_in("❤️") && !is_in("Mai: chào… · 日本"));
    }
}
