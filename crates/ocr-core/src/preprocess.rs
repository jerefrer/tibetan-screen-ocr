//! Capture preprocessing: invert dark captures, then upscale so text lines reach the height the model
//! reads best. A faithful port of the spike's reference implementation, `spike/prep.py`.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgb, RgbImage};
use serde::Serialize;

/// Gray level below which a pixel counts as ink.
const INK_BELOW: u8 = 128;

/// Median inked-band height aimed for (2x captures measure 36-49 px).
pub const TARGET_LINE_PX: f64 = 40.0;
/// Short strips (one line) come out duplicated below this height.
pub const MIN_HEIGHT_PX: f64 = 180.0;
pub const MAX_SCALE: f64 = 4.0;

/// What preprocessing measured and did, for logs and the bench.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrepInfo {
    pub inverted: bool,
    pub line_px: f64,
    pub lines: usize,
    /// Unrounded upscale factor (1.0 when the image was left as is).
    pub scale: f64,
}

/// Heights of the inked text bands, top to bottom, after dropping noise and small bands.
pub fn line_heights(gray: &GrayImage) -> Vec<u32> {
    let width = gray.width() as usize;
    let min_ink = f64::max(2.0, 0.01 * width as f64);
    let rows: Vec<bool> = gray
        .as_raw()
        .chunks_exact(width.max(1))
        .map(|row| row.iter().filter(|&&v| v < INK_BELOW).count() as f64 > min_ink)
        .collect();

    // Literal port of prep.py: a run closes after more than two blank rows.
    let mut runs: Vec<u32> = Vec::new();
    let mut start: Option<usize> = None;
    let mut gap = 0usize;
    for (y, &on) in rows.iter().enumerate() {
        if on {
            if start.is_none() {
                start = Some(y);
            }
            gap = 0;
        } else if let Some(s) = start {
            gap += 1;
            if gap > 2 {
                runs.push((y - gap - s + 1) as u32);
                start = None;
                gap = 0;
            }
        }
    }
    if let Some(s) = start {
        runs.push((rows.len() - gap - s) as u32);
    }
    runs.retain(|&h| h >= 3);
    let Some(&tallest) = runs.iter().max() else { return runs };
    runs.retain(|&h| h as f64 >= 0.4 * tallest as f64);
    runs
}

/// Pillow's `L` conversion, so measurements match the reference exactly.
fn pil_gray(img: &RgbImage) -> GrayImage {
    GrayImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b] = img.get_pixel(x, y).0;
        let l = (r as u32 * 19595 + g as u32 * 38470 + b as u32 * 7471 + 0x8000) >> 16;
        Luma([l as u8])
    })
}

/// RGB view of the input; translucent pixels are composited onto white (Pillow would drop alpha,
/// turning a transparent background black).
fn to_rgb(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    if rgba.pixels().all(|p| p[3] == 255) {
        return img.to_rgb8();
    }
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let a = a as u32;
        let blend = |c: u8| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        Rgb([blend(r), blend(g), blend(b)])
    })
}

/// Median with Python `statistics.median` semantics.
fn median(values: &[u32]) -> f64 {
    let mut v = values.to_vec();
    v.sort_unstable();
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2] as f64
    } else {
        (v[n / 2 - 1] as f64 + v[n / 2] as f64) / 2.0
    }
}

/// Prepare a capture for the model.
pub fn prepare(img: &DynamicImage) -> (RgbImage, PrepInfo) {
    let mut rgb = to_rgb(img);
    let mut gray = pil_gray(&rgb);
    let pixels = gray.as_raw().len().max(1) as f64;
    let mean = gray.as_raw().iter().map(|&v| v as f64).sum::<f64>() / pixels;
    let inverted = mean < 128.0;
    if inverted {
        image::imageops::invert(&mut rgb);
        image::imageops::invert(&mut gray);
    }
    let heights = line_heights(&gray);
    let line_px = if heights.is_empty() {
        TARGET_LINE_PX
    } else {
        median(&heights)
    };
    let scale = MAX_SCALE.min(
        1.0_f64
            .max(TARGET_LINE_PX / line_px)
            .max(MIN_HEIGHT_PX / rgb.height() as f64),
    );
    if scale > 1.05 {
        let w = (rgb.width() as f64 * scale).round_ties_even() as u32;
        let h = (rgb.height() as f64 * scale).round_ties_even() as u32;
        rgb = image::imageops::resize(&rgb, w, h, FilterType::Lanczos3);
    }
    (
        rgb,
        PrepInfo {
            inverted,
            line_px,
            lines: heights.len(),
            scale,
        },
    )
}

/// Encode as PNG, the format sent to the engine.
pub fn encode_png(img: &RgbImage) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .expect("PNG encoding into memory cannot fail");
    buf.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgb, Rgba, RgbaImage};

    /// White gray image with black rows in each `[start, end)` range across the full width.
    fn gray_with_bands(w: u32, h: u32, bands: &[(u32, u32)]) -> GrayImage {
        GrayImage::from_fn(w, h, |_, y| {
            if bands.iter().any(|&(s, e)| y >= s && y < e) {
                Luma([0])
            } else {
                Luma([255])
            }
        })
    }

    fn rgb_from_gray(g: &GrayImage) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(g.width(), g.height(), |x, y| {
            let v = g.get_pixel(x, y)[0];
            Rgb([v, v, v])
        }))
    }

    #[test]
    fn should_measure_two_bands_when_separated_by_three_blank_rows() {
        let g = gray_with_bands(100, 40, &[(5, 15), (18, 28)]);
        assert_eq!(line_heights(&g), vec![10, 10]);
    }

    #[test]
    fn should_merge_bands_when_gap_is_two_rows() {
        let g = gray_with_bands(100, 40, &[(5, 15), (17, 27)]);
        assert_eq!(line_heights(&g), vec![22]);
    }

    #[test]
    fn should_drop_bands_shorter_than_three_rows() {
        let g = gray_with_bands(100, 40, &[(5, 7), (20, 30)]);
        assert_eq!(line_heights(&g), vec![10]);
    }

    #[test]
    fn should_drop_bands_under_forty_percent_of_tallest() {
        let g = gray_with_bands(100, 40, &[(0, 30), (35, 40)]);
        assert_eq!(line_heights(&g), vec![30]);
    }

    #[test]
    fn should_measure_band_touching_bottom_edge() {
        let g = gray_with_bands(100, 40, &[(30, 40)]);
        assert_eq!(line_heights(&g), vec![10]);
    }

    #[test]
    fn should_ignore_rows_with_two_or_fewer_ink_pixels() {
        let g = GrayImage::from_fn(100, 40, |x, y| {
            if (5..15).contains(&y) && x < 2 {
                Luma([0])
            } else {
                Luma([255])
            }
        });
        assert_eq!(line_heights(&g), Vec::<u32>::new());
    }

    #[test]
    fn should_invert_when_mean_is_dark() {
        let g = GrayImage::from_fn(
            200,
            200,
            |_, y| if (50..60).contains(&y) { Luma([255]) } else { Luma([0]) },
        );
        let (out, info) = prepare(&rgb_from_gray(&g));
        assert!(info.inverted);
        assert_eq!(out.get_pixel(0, 0), &Rgb([255, 255, 255]));
    }

    #[test]
    fn should_not_resize_when_scale_at_most_1_05() {
        let g = gray_with_bands(400, 200, &[(80, 120)]);
        let (out, info) = prepare(&rgb_from_gray(&g));
        assert_eq!(info.scale, 1.0);
        assert_eq!(out.dimensions(), (400, 200));
    }

    #[test]
    fn should_upscale_short_strip_to_min_height() {
        // Ink on the left third only, so the strip stays mostly white and is not inverted.
        let g = GrayImage::from_fn(300, 60, |x, y| {
            if (10..50).contains(&y) && x < 100 {
                Luma([0])
            } else {
                Luma([255])
            }
        });
        let (out, _) = prepare(&rgb_from_gray(&g));
        assert_eq!(out.dimensions(), (900, 180));
    }

    #[test]
    fn should_return_upscaled_image_when_input_is_1x1() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(1, 1, Rgb([255, 255, 255])));
        let (out, info) = prepare(&img);
        assert_eq!(info.lines, 0);
        assert_eq!(out.dimensions(), (4, 4));
    }

    #[test]
    fn should_flatten_transparent_pixels_onto_white() {
        let img = RgbaImage::from_fn(100, 60, |_, y| {
            if (20..40).contains(&y) {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        });
        let (out, info) = prepare(&DynamicImage::ImageRgba8(img));
        assert!(!info.inverted);
        assert_eq!(info.lines, 1);
        assert_eq!(out.get_pixel(0, 0), &Rgb([255, 255, 255]));
    }

    #[test]
    fn should_encode_a_decodable_png() {
        let img = RgbImage::from_pixel(3, 2, Rgb([10, 20, 30]));
        let decoded = image::load_from_memory(&encode_png(&img)).unwrap().to_rgb8();
        assert_eq!(decoded, img);
    }
}
