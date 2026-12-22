//! Ritning med GDI: typsnitt, textmått och de former som wizarden består av.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::core::{PCWSTR, w};

use crate::logic::icon::Image;

/// 0xRRGGBB
pub type Color = u32;

pub fn colorref(color: Color) -> COLORREF {
    COLORREF((color & 0xFF) << 16 | color & 0xFF00 | color >> 16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }
    pub fn inset(self, by: i32) -> Self {
        Self::new(self.x + by, self.y + by, self.w - 2 * by, self.h - 2 * by)
    }
}

impl From<Rect> for RECT {
    fn from(r: Rect) -> Self {
        RECT {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Body,
    Small,
    Bold,
    Title,
    Side,
    SideBold,
    Brand,
    Mark,
}

/// Höjd i pixlar vid 96 DPI, och fetstil.
const FONTS: [(Font, f64, bool); 8] = [
    (Font::Body, 14.0, false),
    (Font::Small, 12.0, false),
    (Font::Bold, 14.0, true),
    (Font::Title, 26.0, true),
    (Font::Side, 13.0, false),
    (Font::SideBold, 13.0, true),
    (Font::Brand, 15.0, true),
    (Font::Mark, 34.0, true),
];

/// Typsnitten i vald skala. Lever lika länge som processen.
pub struct Fonts {
    text: [HFONT; FONTS.len()],
    /// Samma storlekar för bocken och krysset, som saknas i Segoe UI.
    symbol: [HFONT; FONTS.len()],
}

impl Fonts {
    pub fn new(scale: f64) -> Self {
        let create = |face: PCWSTR| {
            FONTS.map(|(_, size, bold)| {
                let height = -(size * scale).round_ties_even() as i32;
                let weight = if bold { FW_BOLD } else { FW_NORMAL };
                // SAFETY: namnet är en statisk nollavslutad sträng.
                unsafe {
                    CreateFontW(
                        height,
                        0,
                        0,
                        0,
                        weight.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_TT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        DEFAULT_QUALITY,
                        0,
                        face,
                    )
                }
            })
        };
        Self {
            text: create(w!("Segoe UI")),
            symbol: create(w!("Segoe UI Symbol")),
        }
    }

    pub fn get(&self, font: Font) -> HFONT {
        self.text[font as usize]
    }

    /// Delar en text i en inledande symbol, med eget typsnitt, och resten.
    fn split<'a>(&self, font: Font, text: &'a str) -> (Option<(HFONT, &'a str)>, &'a str) {
        match text.chars().next() {
            Some(mark @ ('✓' | '✕')) => {
                let (mark, rest) = text.split_at(mark.len_utf8());
                (Some((self.symbol[font as usize], mark)), rest)
            }
            _ => (None, text),
        }
    }
}

/// Textens bredd och höjd, radbruten vid `wrap` pixlar (även mitt i långa ord som sökvägar).
pub fn measure(window: HWND, fonts: &Fonts, font: Font, text: &str, wrap: i32) -> (i32, i32) {
    let (mark, rest) = fonts.split(font, text);
    // SAFETY: enhetskontexten lämnas tillbaka efter användningen.
    unsafe {
        let dc = GetDC(Some(window));
        let mark_width = mark.map_or(0, |(symbol, mark)| extent(dc, symbol, mark));
        let old = SelectObject(dc, fonts.get(font).into());
        let mut rect = RECT {
            right: wrap - mark_width,
            ..Default::default()
        };
        // Minst en rad, även när texten bara är en symbol.
        let mut units = utf16(if rest.is_empty() { " " } else { rest });
        DrawTextW(dc, &mut units, &mut rect, TEXT_FLAGS | DT_CALCRECT);
        SelectObject(dc, old);
        // DrawText lägger till överhäng på bredden. För korta rader används den exakta bredden.
        let widest = rest.split('\n').map(|line| extent(dc, fonts.get(font), line)).max();
        ReleaseDC(Some(window), dc);
        let width = widest.unwrap_or(0).min(rect.right.max(0));
        (mark_width + width, rect.bottom)
    }
}

/// SAFETY: `dc` måste vara giltig.
unsafe fn extent(dc: HDC, font: HFONT, text: &str) -> i32 {
    let mut size = SIZE::default();
    // SAFETY: utparametern lever under anropet.
    unsafe {
        let old = SelectObject(dc, font.into());
        let _ = GetTextExtentPoint32W(dc, &utf16(text), &mut size);
        SelectObject(dc, old);
    }
    size.cx
}

const TEXT_FLAGS: DRAW_TEXT_FORMAT =
    DRAW_TEXT_FORMAT(DT_NOPREFIX.0 | DT_WORDBREAK.0 | DT_EDITCONTROL.0 | DT_LEFT.0 | DT_TOP.0);

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// En bild i minnet som visas i fönstret på en gång, så att inget flimrar.
pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    width: i32,
    height: i32,
}

impl Canvas {
    pub fn new(target: HDC, width: i32, height: i32) -> Self {
        // SAFETY: objekten ägs av värdet och frigörs i Drop.
        unsafe {
            let dc = CreateCompatibleDC(Some(target));
            let bitmap = CreateCompatibleBitmap(target, width, height);
            let old = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            Self {
                dc,
                bitmap,
                old,
                width,
                height,
            }
        }
    }

    pub fn present(&self, target: HDC) {
        // SAFETY: båda enhetskontexterna är giltiga.
        let _ = unsafe { BitBlt(target, 0, 0, self.width, self.height, Some(self.dc), 0, 0, SRCCOPY) };
    }

    pub fn fill(&self, rect: Rect, color: Color) {
        // SAFETY: penseln frigörs direkt efter användningen.
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            FillRect(self.dc, &rect.into(), brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// Fylld ruta med en pixels ram.
    pub fn framed(&self, rect: Rect, fill: Color, border: Color) {
        self.fill(rect, border);
        self.fill(rect.inset(1), fill);
    }

    /// Ram utan fyllning.
    pub fn outline(&self, rect: Rect, width: i32, color: Color) {
        let Rect { x, y, w, h } = rect;
        for side in [
            Rect::new(x, y, w, width),
            Rect::new(x, rect.bottom() - width, w, width),
            Rect::new(x, y, width, h),
            Rect::new(rect.right() - width, y, width, h),
        ] {
            self.fill(side, color);
        }
    }

    pub fn ellipse(&self, rect: Rect, color: Color) {
        // SAFETY: penna och pensel återställs och frigörs efter användningen.
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            let pen = CreatePen(PS_SOLID, 1, colorref(color));
            let (old_brush, old_pen) = (SelectObject(self.dc, brush.into()), SelectObject(self.dc, pen.into()));
            let _ = Ellipse(self.dc, rect.x, rect.y, rect.right(), rect.bottom());
            SelectObject(self.dc, old_brush);
            SelectObject(self.dc, old_pen);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(pen.into());
        }
    }

    /// Stapel med runda ändar.
    pub fn pill(&self, rect: Rect, color: Color) {
        let r = rect.h / 2;
        self.ellipse(Rect::new(rect.x, rect.y, rect.h + 1, rect.h + 1), color);
        self.ellipse(Rect::new(rect.right() - rect.h, rect.y, rect.h + 1, rect.h + 1), color);
        self.fill(Rect::new(rect.x + r, rect.y, rect.w - 2 * r, rect.h), color);
    }

    pub fn text(&self, fonts: &Fonts, font: Font, rect: Rect, text: &str, color: Color) {
        let (mark, rest) = fonts.split(font, text);
        let mut area: RECT = rect.into();
        // SAFETY: buffertarna och rektangeln lever under anropen.
        unsafe {
            let old = SelectObject(self.dc, fonts.get(font).into());
            SetTextColor(self.dc, colorref(color));
            if let Some((symbol, mark)) = mark {
                // Symbolen ska stå på samma baslinje som texten.
                let ascent = || {
                    let mut metrics = TEXTMETRICW::default();
                    let _ = GetTextMetricsW(self.dc, &mut metrics);
                    metrics.tmAscent
                };
                let text_ascent = ascent();
                SelectObject(self.dc, symbol.into());
                let _ = TextOutW(self.dc, area.left, area.top + text_ascent - ascent(), &utf16(mark));
                area.left += extent(self.dc, symbol, mark);
                SelectObject(self.dc, fonts.get(font).into());
            }
            if !rest.is_empty() {
                area.right += 1; // plats för överhäng, så att en rad som precis ryms inte bryts
                DrawTextW(self.dc, &mut utf16(rest), &mut area, TEXT_FLAGS | DT_NOCLIP);
            }
            SelectObject(self.dc, old);
        }
    }

    /// Bild ovanpå en enfärgad bakgrund.
    pub fn image(&self, x: i32, y: i32, image: &Image, background: Color) {
        let blend = |c: u8, a: u8, shift: u32| {
            let under = background >> shift & 0xFF;
            ((u32::from(c) * u32::from(a) + under * (255 - u32::from(a)) + 127) / 255) as u8
        };
        let bgra: Vec<[u8; 4]> = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, a]| [blend(b, a, 0), blend(g, a, 8), blend(r, a, 16), 0])
            .collect();
        let side = image.size as i32;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let bits = Some(bgra.as_ptr().cast::<c_void>());
        // SAFETY: `bits` är side*side*4 byte enligt `info`.
        unsafe {
            StretchDIBits(
                self.dc,
                x,
                y,
                side,
                side,
                0,
                0,
                side,
                side,
                bits,
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: objekten är våra; bitmappen väljs bort innan den frigörs.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
