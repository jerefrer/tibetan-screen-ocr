//! Capture preprocessing: invert dark captures, then upscale so text lines reach the height the model
//! reads best. A faithful port of the spike's reference implementation, `spike/prep.py`, plus a crop and
//! a cap for captures larger than the vision encoder accepts.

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
/// The vision encoder's `clip.vision.image_max_pixels`: llama.cpp shrinks larger images before
/// encoding, which would undo the upscale.
pub const MAX_PIXELS: f64 = 1_003_520.0;

/// What preprocessing measured and did, for logs and the bench.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrepInfo {
    pub inverted: bool,
    pub line_px: f64,
    pub lines: usize,
    /// Unrounded upscale factor (1.0 when the image was left as is).
    pub scale: f64,
    /// Whether the image was cropped to its ink to stay within the encoder's pixel limit.
    pub cropped: bool,
    /// Number of encoder strips the capture was cut into (1 when it fits).
    pub bands: usize,
}

/// Inked row runs `[start, end)`, top to bottom, before any filtering. A run closes after more than
/// two blank rows (a literal port of prep.py).
fn row_runs(gray: &GrayImage) -> Vec<(u32, u32)> {
    let width = gray.width() as usize;
    let min_ink = f64::max(2.0, 0.01 * width as f64);
    let rows: Vec<bool> = gray
        .as_raw()
        .chunks_exact(width.max(1))
        .map(|row| row.iter().filter(|&&v| v < INK_BELOW).count() as f64 > min_ink)
        .collect();

    let mut runs: Vec<(u32, u32)> = Vec::new();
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
                runs.push((s as u32, (y - gap + 1) as u32));
                start = None;
                gap = 0;
            }
        }
    }
    if let Some(s) = start {
        runs.push((s as u32, (rows.len() - gap) as u32));
    }
    runs
}

/// Heights of the inked text bands, top to bottom, after dropping noise and small bands.
pub fn line_heights(gray: &GrayImage) -> Vec<u32> {
    let mut runs: Vec<u32> = row_runs(gray).into_iter().map(|(s, e)| e - s).collect();
    runs.retain(|&h| h >= 3);
    let Some(&tallest) = runs.iter().max() else { return runs };
    runs.retain(|&h| h as f64 >= 0.4 * tallest as f64);
    runs
}

/// Pillow's `L` conversion, so measurements match the reference exactly.
fn pil_gray(img: &RgbImage) -> GrayImage {
    GrayImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b] = img.get_pixel(x, y).0;
        Luma([pil_luma(r, g, b)])
    })
}

fn pil_luma(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 19595 + g as u32 * 38470 + b as u32 * 7471 + 0x8000) >> 16) as u8
}

/// RGB view of the input. Translucent pixels are composited onto a background that contrasts with
/// the ink: white behind dark ink, black behind light ink (Pillow would drop alpha, which turns a
/// transparent background black whatever the ink).
fn to_rgb(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    if rgba.pixels().all(|p| p[3] == 255) {
        return img.to_rgb8();
    }
    let (mut weighted, mut total) = (0u64, 0u64);
    for p in rgba.pixels() {
        let [r, g, b, a] = p.0;
        weighted += a as u64 * pil_luma(r, g, b) as u64;
        total += a as u64;
    }
    let background: u32 = if total > 0 && weighted / total >= 128 { 0 } else { 255 };
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let a = a as u32;
        let blend = |c: u8| ((c as u32 * a + background * (255 - a) + 127) / 255) as u8;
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

/// Blank border kept around the ink when cropping.
const CROP_MARGIN_PX: u32 = 16;

/// Median line height and line count, as prep.py measures them.
fn measure(gray: &GrayImage) -> (f64, usize) {
    let heights = line_heights(gray);
    let line_px = if heights.is_empty() {
        TARGET_LINE_PX
    } else {
        median(&heights)
    };
    (line_px, heights.len())
}

fn scale_for(line_px: f64, height: u32) -> f64 {
    MAX_SCALE.min(1.0_f64.max(TARGET_LINE_PX / line_px).max(MIN_HEIGHT_PX / height as f64))
}

/// Bounding box `(x, y, width, height)` of the ink, grown by `margin` and clipped to the image.
fn ink_bounds(gray: &GrayImage, margin: u32) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in gray.enumerate_pixels() {
        if p[0] < INK_BELOW {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    if x0 == u32::MAX {
        return None;
    }
    let (x0, y0) = (x0.saturating_sub(margin), y0.saturating_sub(margin));
    let x1 = (x1 + margin).min(gray.width() - 1);
    let y1 = (y1 + margin).min(gray.height() - 1);
    Some((x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

fn exceeds_encoder_limit(width: u32, height: u32, scale: f64) -> bool {
    width as f64 * height as f64 * scale * scale > MAX_PIXELS
}

/// Prepare a capture for the model.
///
/// Up to the encoder's pixel limit this is exactly `spike/prep.py`. Beyond it (large captures, mostly
/// blank screens) the image is first cropped to its ink, then the upscale is capped so llama.cpp does
/// not shrink the result again.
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
    let (mut line_px, mut lines) = measure(&gray);
    let mut scale = scale_for(line_px, rgb.height());
    let mut cropped = false;
    let mut capped = false;
    if exceeds_encoder_limit(rgb.width(), rgb.height(), scale) {
        if let Some((x, y, w, h)) = ink_bounds(&gray, CROP_MARGIN_PX)
            && (w, h) != rgb.dimensions()
        {
            rgb = image::imageops::crop_imm(&rgb, x, y, w, h).to_image();
            gray = image::imageops::crop_imm(&gray, x, y, w, h).to_image();
            (line_px, lines) = measure(&gray);
            scale = scale_for(line_px, rgb.height());
            cropped = true;
        }
        if exceeds_encoder_limit(rgb.width(), rgb.height(), scale) {
            let limit = (MAX_PIXELS / (rgb.width() as f64 * rgb.height() as f64)).sqrt();
            scale = scale.min(limit);
            capped = true;
        }
    }
    if scale > 1.05 || capped {
        // Rounding as Python does keeps parity with prep.py; a capped size rounds down to stay under the limit.
        let size = |v: u32| {
            let s = v as f64 * scale;
            (if capped { s.floor() } else { s.round_ties_even() }) as u32
        };
        rgb = image::imageops::resize(&rgb, size(rgb.width()), size(rgb.height()), FilterType::Lanczos3);
    }
    (
        rgb,
        PrepInfo {
            inverted,
            line_px,
            lines,
            scale,
            cropped,
            bands: 1,
        },
    )
}

/// The row of `[from, to)` with the fewest ink pixels; among equals, the one closest to the middle
/// (the lower one when two are equally close).
fn quietest_row(gray: &GrayImage, from: u32, to: u32) -> u32 {
    let mid = (from + to) / 2;
    (from..to)
        .min_by_key(|&y| {
            let ink = (0..gray.width())
                .filter(|&x| gray.get_pixel(x, y)[0] < INK_BELOW)
                .count();
            (ink, y.abs_diff(mid), y)
        })
        .unwrap_or(mid)
}

/// Cut a page into half-open row ranges, contiguous and covering the whole image, so that each band
/// stays within the encoder's pixel limit at `scale`. Cuts fall in the gap between two text lines, on
/// its row with the least ink (the middle one on a tie), so sparse marks below the ink threshold are
/// not clipped. A single line taller than the limit stays alone in its band.
pub fn split_bands(gray: &GrayImage, scale: f64) -> Vec<(u32, u32)> {
    let height = gray.height();
    let runs = row_runs(gray);
    if runs.len() < 2 {
        return vec![(0, height)];
    }
    // `ends[i]`: where the band would stop if line `i` is its last one.
    let ends: Vec<u32> = (0..runs.len())
        .map(|i| match runs.get(i + 1) {
            Some(next) => quietest_row(gray, runs[i].1, next.0),
            None => height,
        })
        .collect();
    let fits = |start: u32, end: u32| !exceeds_encoder_limit(gray.width(), end - start, scale);
    let mut bands = Vec::new();
    let mut start = 0;
    for i in 1..runs.len() {
        if !fits(start, ends[i]) {
            bands.push((start, ends[i - 1]));
            start = ends[i - 1];
        }
    }
    bands.push((start, height));
    bands
}

/// Like [`prepare`], but a page that cannot fit the encoder at the wanted scale, even after cropping to
/// its ink, comes back as several strips cut between text lines, top to bottom. Callers join the
/// strips' texts with a newline. Anything that fits yields the single image `prepare` returns.
pub fn prepare_bands(img: &DynamicImage) -> Vec<(RgbImage, PrepInfo)> {
    let mut rgb = to_rgb(img);
    let mut gray = pil_gray(&rgb);
    let pixels = gray.as_raw().len().max(1) as f64;
    let inverted = gray.as_raw().iter().map(|&v| v as f64).sum::<f64>() / pixels < 128.0;
    if inverted {
        image::imageops::invert(&mut rgb);
        image::imageops::invert(&mut gray);
    }
    let (mut line_px, _) = measure(&gray);
    let mut scale = scale_for(line_px, rgb.height());
    if !exceeds_encoder_limit(rgb.width(), rgb.height(), scale) {
        return vec![prepare(img)];
    }
    if let Some((x, y, w, h)) = ink_bounds(&gray, CROP_MARGIN_PX)
        && (w, h) != rgb.dimensions()
    {
        rgb = image::imageops::crop_imm(&rgb, x, y, w, h).to_image();
        gray = image::imageops::crop_imm(&gray, x, y, w, h).to_image();
        (line_px, _) = measure(&gray);
        scale = scale_for(line_px, rgb.height());
    }
    if !exceeds_encoder_limit(rgb.width(), rgb.height(), scale) {
        return vec![prepare(img)];
    }
    let ranges = split_bands(&gray, scale);
    if ranges.len() == 1 {
        return vec![prepare(img)];
    }
    let count = ranges.len();
    ranges
        .into_iter()
        .map(|(top, bottom)| {
            // Cut from the already inverted page, so every strip is judged on dark-on-light text.
            let strip =
                DynamicImage::ImageRgb8(image::imageops::crop_imm(&rgb, 0, top, rgb.width(), bottom - top).to_image());
            let (out, mut info) = prepare(&strip);
            info.inverted = inverted;
            info.bands = count;
            (out, info)
        })
        .collect()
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

    #[test]
    fn should_keep_light_text_on_transparent_background_readable() {
        // White glyphs whose shape is carried by alpha, as exported for dark pages.
        let img = RgbaImage::from_fn(100, 60, |_, y| {
            if (20..40).contains(&y) {
                Rgba([255, 255, 255, 255])
            } else {
                Rgba([255, 255, 255, 0])
            }
        });
        let (out, info) = prepare(&DynamicImage::ImageRgba8(img));
        assert_eq!(info.lines, 1);
        assert_eq!(
            out.get_pixel(0, 0),
            &Rgb([255, 255, 255]),
            "background must end up white"
        );
    }

    /// White canvas with three 17-row text bands, 400 px wide, in its top-left area.
    fn screen_with_small_text_block() -> DynamicImage {
        let g = GrayImage::from_fn(2560, 1600, |x, y| {
            let in_band = [(100, 117), (130, 147), (160, 177)]
                .iter()
                .any(|&(s, e)| y >= s && y < e);
            if in_band && (100..500).contains(&x) {
                Luma([0])
            } else {
                Luma([255])
            }
        });
        rgb_from_gray(&g)
    }

    #[test]
    fn should_crop_to_ink_when_upscaled_capture_would_exceed_encoder_limit() {
        let (out, info) = prepare(&screen_with_small_text_block());
        assert!(info.cropped);
        assert_eq!(info.line_px, 17.0);
        assert!(
            (out.width() * out.height()) as f64 <= MAX_PIXELS,
            "{:?}",
            out.dimensions()
        );
        assert!(
            out.width() < 1200,
            "crop should keep only the text block: {:?}",
            out.dimensions()
        );
    }

    #[test]
    fn should_cap_scale_at_encoder_pixel_limit() {
        // Full-width 20-row lines every 30 rows: needs 2x, but 1200x1000 exceeds the encoder's limit.
        let bands: Vec<(u32, u32)> = (0..16).map(|i| (10 + 30 * i, 30 + 30 * i)).collect();
        let (out, info) = prepare(&rgb_from_gray(&gray_with_bands(600, 500, &bands)));
        assert!(
            (out.width() * out.height()) as f64 <= MAX_PIXELS,
            "{:?}",
            out.dimensions()
        );
        assert!(info.scale > 1.05 && info.scale < 2.0, "scale {}", info.scale);
    }

    #[test]
    fn should_not_crop_when_within_encoder_limit() {
        let g = gray_with_bands(400, 200, &[(80, 120)]);
        let (_, info) = prepare(&rgb_from_gray(&g));
        assert!(!info.cropped);
    }

    #[test]
    fn should_return_one_band_when_image_fits_limit() {
        let g = gray_with_bands(600, 200, &[(20, 40), (80, 100), (140, 160)]);
        let img = rgb_from_gray(&g);
        let bands = prepare_bands(&img);
        assert_eq!(bands.len(), 1);
        assert_eq!(bands[0].0, prepare(&img).0);
        assert_eq!(bands[0].1.bands, 1);
    }

    fn page_of_sixty_lines() -> GrayImage {
        let lines: Vec<(u32, u32)> = (0..60).map(|i| (10 + 50 * i, 30 + 50 * i)).collect();
        gray_with_bands(1200, 3000, &lines)
    }

    #[test]
    fn should_cut_bands_only_in_gaps_when_page_exceeds_limit() {
        let g = page_of_sixty_lines();
        let bands = split_bands(&g, 2.0);
        assert!(bands.len() > 1);
        assert_eq!(bands.first().unwrap().0, 0);
        assert_eq!(bands.last().unwrap().1, 3000);
        for pair in bands.windows(2) {
            assert_eq!(pair[0].1, pair[1].0, "bands must be contiguous");
            let cut = pair[1].0;
            assert_eq!(g.get_pixel(0, cut - 1)[0], 255, "ink above cut {cut}");
            assert_eq!(g.get_pixel(0, cut)[0], 255, "ink below cut {cut}");
        }
        for &(top, bottom) in &bands {
            assert!(!exceeds_encoder_limit(1200, bottom - top, 2.0), "band {top}..{bottom}");
        }
        let prepared = prepare_bands(&rgb_from_gray(&g));
        assert_eq!(prepared.len(), bands.len());
        for (out, info) in &prepared {
            assert!(
                (out.width() * out.height()) as f64 <= MAX_PIXELS,
                "{:?}",
                out.dimensions()
            );
            assert_eq!(info.bands, bands.len());
        }
    }

    #[test]
    fn should_cut_at_row_with_least_ink_when_gap_holds_sparse_marks() {
        // Sixty lines; a few dark pixels (below the 1% row threshold) sit on the middle row of every gap.
        let mut g = page_of_sixty_lines();
        for i in 0..59u32 {
            let mid = (30 + 50 * i + 10 + 50 * (i + 1)) / 2;
            for x in 100..104 {
                g.put_pixel(x, mid, Luma([0]));
            }
        }
        let bands = split_bands(&g, 2.0);
        assert!(bands.len() > 1);
        for pair in bands.windows(2) {
            let cut = pair[1].0;
            let ink = |y: u32| (0..g.width()).filter(|&x| g.get_pixel(x, y)[0] < INK_BELOW).count();
            assert_eq!(ink(cut), 0, "cut row {cut} holds ink");
            assert_eq!(ink(cut - 1), 0, "row above cut {cut} holds ink");
        }
    }

    #[test]
    fn should_pick_closest_to_middle_when_several_rows_are_equally_quiet() {
        let g = gray_with_bands(100, 100, &[]);
        assert_eq!(quietest_row(&g, 30, 60), 45);
    }

    #[test]
    fn should_fall_back_to_capped_scale_when_one_line_exceeds_limit() {
        let g = GrayImage::from_fn(4200, 400, |x, y| {
            if (100..4100).contains(&x) && (50..350).contains(&y) {
                Luma([0])
            } else {
                Luma([255])
            }
        });
        let bands = prepare_bands(&rgb_from_gray(&g));
        assert_eq!(bands.len(), 1);
        assert!((bands[0].0.width() * bands[0].0.height()) as f64 <= MAX_PIXELS);
    }
}
