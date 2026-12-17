//! Screen capture, downscaling, the coordinate grid, and mapping screenshot pixels back to the screen.
//!
//! The model sees a screenshot scaled to `max_width`. Every coordinate it gives is in that image, so each
//! shot keeps the scale and the monitor origin. Input coordinates are in the OS's own units: physical
//! pixels on Windows (the app is per-monitor DPI aware), points on macOS.

use base64::Engine;
use image::{imageops, GrayImage, Rgba, RgbaImage};
use std::io::Cursor;

const JPEG_QUALITY: u8 = 72;
const THUMB_WIDTH: u32 = 200;
/// A pixel that moved more than this, 0..255, has changed.
const VISIBLE: u8 = 24;

#[derive(Clone)]
pub struct Shot {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Screen units per image pixel.
    pub scale: f64,
    pub left: i32,
    pub top: i32,
    /// Screen size in screen units.
    pub screen_w: i32,
    pub screen_h: i32,
    pub thumb: GrayImage,
}

impl Shot {
    pub fn to_screen(&self, x: f64, y: f64) -> (i32, i32) {
        let x = x.clamp(0.0, (self.width.saturating_sub(1)) as f64);
        let y = y.clamp(0.0, (self.height.saturating_sub(1)) as f64);
        (self.left + (x * self.scale).round() as i32, self.top + (y * self.scale).round() as i32)
    }

    pub fn to_image(&self, x: i32, y: i32) -> (i32, i32) {
        (((x - self.left) as f64 / self.scale).round() as i32, ((y - self.top) as f64 / self.scale).round() as i32)
    }

    pub fn len(&self, v: f64) -> i32 {
        (v * self.scale).round() as i32
    }

    pub fn b64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.jpeg)
    }

    /// The screen's rectangle in screen units: left, top, right, bottom.
    pub fn screen_rect(&self) -> (i32, i32, i32, i32) {
        (self.left, self.top, self.left + self.screen_w, self.top + self.screen_h)
    }
}

/// The share of pixels, 0..1, that differ between two thumbnails.
pub fn changed_share(a: &GrayImage, b: &GrayImage) -> f64 {
    if a.dimensions() != b.dimensions() {
        return 1.0;
    }
    let total = (a.width() * a.height()).max(1) as f64;
    let changed = a
        .as_raw()
        .iter()
        .zip(b.as_raw().iter())
        .filter(|(p, q)| p.abs_diff(**q) > VISIBLE)
        .count();
    changed as f64 / total
}

fn cursor_pos() -> Option<(i32, i32)> {
    use device_query::{DeviceQuery, DeviceState};
    let m = DeviceState::new().get_mouse();
    Some(m.coords)
}

/// The monitor the user is working on: the one under the cursor, else the primary one.
fn pick_monitor() -> anyhow::Result<xcap::Monitor> {
    let monitors = xcap::Monitor::all()?;
    if let Some((x, y)) = cursor_pos() {
        for m in &monitors {
            let (mx, my, mw, mh) = mon_rect(m);
            if x >= mx && x < mx + mw && y >= my && y < my + mh {
                return Ok(m.clone());
            }
        }
    }
    monitors
        .iter()
        .find(|m| mon_primary(m))
        .cloned()
        .or_else(|| monitors.into_iter().next())
        .ok_or_else(|| anyhow::anyhow!("no monitor found"))
}

pub fn mon_rect(m: &xcap::Monitor) -> (i32, i32, i32, i32) {
    (
        m.x().unwrap_or(0),
        m.y().unwrap_or(0),
        m.width().unwrap_or(1) as i32,
        m.height().unwrap_or(1) as i32,
    )
}

fn mon_primary(m: &xcap::Monitor) -> bool {
    m.is_primary().unwrap_or(false)
}

/// The rectangle of the monitor a capture would use, in screen units.
pub fn current_monitor_rect() -> Option<(i32, i32, i32, i32)> {
    pick_monitor().ok().map(|m| mon_rect(&m))
}

pub fn capture(max_width: u32, grid: bool) -> anyhow::Result<Shot> {
    let monitor = pick_monitor()?;
    let (left, top, sw, sh) = mon_rect(&monitor);
    let raw: RgbaImage = monitor.capture_image()?;
    let mut img = if raw.width() > max_width {
        let h = (raw.height() as f64 * max_width as f64 / raw.width() as f64).round() as u32;
        imageops::resize(&raw, max_width, h.max(1), imageops::FilterType::Triangle)
    } else {
        raw
    };
    let thumb_h = ((img.height() as f64 * THUMB_WIDTH as f64 / img.width() as f64).round() as u32).max(1);
    let thumb = imageops::grayscale(&imageops::resize(&img, THUMB_WIDTH, thumb_h, imageops::FilterType::Nearest));
    if grid {
        draw_grid(&mut img, 100);
    }
    let scale = sw as f64 / img.width() as f64;
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let mut jpeg = Vec::with_capacity(200_000);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpeg), JPEG_QUALITY)
        .encode_image(&rgb)?;
    Ok(Shot { jpeg, width: img.width(), height: img.height(), scale, left, top, screen_w: sw, screen_h: sh, thumb })
}

/// Only the thumbnail, for watching the screen settle without encoding a JPEG each time.
pub fn thumbnail() -> anyhow::Result<GrayImage> {
    let monitor = pick_monitor()?;
    let raw = monitor.capture_image()?;
    let h = ((raw.height() as f64 * 1280.0 / raw.width() as f64).round() as u32).max(1);
    let mid = imageops::resize(&raw, 1280.min(raw.width()), h, imageops::FilterType::Nearest);
    let th = ((mid.height() as f64 * THUMB_WIDTH as f64 / mid.width() as f64).round() as u32).max(1);
    Ok(imageops::grayscale(&imageops::resize(&mid, THUMB_WIDTH, th, imageops::FilterType::Nearest)))
}

// --- grid -------------------------------------------------------------------------------------------

const LINE: Rgba<u8> = Rgba([255, 0, 90, 70]);
const LABEL: Rgba<u8> = Rgba([255, 0, 90, 230]);
const LABEL_BG: Rgba<u8> = Rgba([255, 255, 255, 150]);

/// 3x5 bitmaps for the digits 0-9, one row per u8 (low 3 bits).
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

fn blend(img: &mut RgbaImage, x: i64, y: i64, c: Rgba<u8>) {
    if x < 0 || y < 0 || x >= img.width() as i64 || y >= img.height() as i64 {
        return;
    }
    let p = img.get_pixel_mut(x as u32, y as u32);
    let a = c.0[3] as u32;
    for i in 0..3 {
        p.0[i] = ((p.0[i] as u32 * (255 - a) + c.0[i] as u32 * a) / 255) as u8;
    }
}

fn draw_number(img: &mut RgbaImage, x: i64, y: i64, n: u32) {
    let text = n.to_string();
    let scale = 2i64;
    let w = text.len() as i64 * 4 * scale;
    for yy in -1..(5 * scale + 1) {
        for xx in -1..(w + 1) {
            blend(img, x + xx, y + yy, LABEL_BG);
        }
    }
    for (i, ch) in text.bytes().enumerate() {
        let d = (ch - b'0') as usize;
        for (row, bits) in DIGITS[d].iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            blend(img, x + i as i64 * 4 * scale + col * scale + sx, y + row as i64 * scale + sy, LABEL);
                        }
                    }
                }
            }
        }
    }
}

/// A faint labelled grid every `step` pixels. Vision models place clicks far better with it.
pub fn draw_grid(img: &mut RgbaImage, step: u32) {
    let (w, h) = img.dimensions();
    let mut x = step;
    while x < w {
        for y in 0..h {
            blend(img, x as i64, y as i64, LINE);
        }
        draw_number(img, x as i64 + 3, 3, x);
        x += step;
    }
    let mut y = step;
    while y < h {
        for x in 0..w {
            blend(img, x as i64, y as i64, LINE);
        }
        draw_number(img, 3, y as i64 + 3, y);
        y += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(scale: f64) -> Shot {
        Shot {
            jpeg: vec![],
            width: 1280,
            height: 720,
            scale,
            left: 100,
            top: 50,
            screen_w: (1280.0 * scale) as i32,
            screen_h: (720.0 * scale) as i32,
            thumb: GrayImage::new(1, 1),
        }
    }

    #[test]
    fn maps_and_clamps() {
        let s = shot(1.5);
        assert_eq!(s.to_screen(100.0, 100.0), (250, 200));
        assert_eq!(s.to_screen(-5.0, 9999.0), (100, 50 + (719.0 * 1.5f64).round() as i32));
        assert_eq!(s.to_image(250, 200), (100, 100));
    }

    #[test]
    fn change_share() {
        let a = GrayImage::from_pixel(10, 10, image::Luma([0]));
        let mut b = a.clone();
        assert_eq!(changed_share(&a, &b), 0.0);
        b.put_pixel(0, 0, image::Luma([200]));
        assert!((changed_share(&a, &b) - 0.01).abs() < 1e-9);
    }

    #[test]
    fn grid_draws() {
        let mut img = RgbaImage::from_pixel(300, 300, Rgba([0, 0, 0, 255]));
        draw_grid(&mut img, 100);
        assert_ne!(img.get_pixel(100, 150), &Rgba([0, 0, 0, 255]));
    }
}
