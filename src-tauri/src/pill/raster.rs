//! The reading pill's pixels, for platforms where the app draws it itself (Windows, Linux): a capsule with an
//! anti-aliased edge and a hairline border, a soft shadow below it, and a spinner of fading dots. Buffers
//! are 32-bit BGRA, top row first, as a GDI DIB section holds them; `finish` leaves them premultiplied,
//! as a layered window wants them.
#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))] // drawn on Windows and Linux; tested everywhere

/// A rectangle in pixels, origin at its top-left corner, y going down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Colours as RGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub fill: [u8; 3],
    pub ink: [u8; 3],
    pub border: [u8; 3],
    /// Opacity of the shadow right under the pill's edge.
    pub shadow: f64,
}

/// Windows 11's flyout colours, light and dark.
pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            fill: [0x2C, 0x2C, 0x2C],
            ink: [0xFF, 0xFF, 0xFF],
            border: [0x45, 0x45, 0x45],
            shadow: 0.45,
        }
    } else {
        Palette {
            fill: [0xF9, 0xF9, 0xF9],
            ink: [0x1A, 0x1A, 0x1A],
            border: [0xDE, 0xDE, 0xDE],
            shadow: 0.22,
        }
    }
}

/// How far the shadow reaches past the pill, and how far it drops, in pixels at 100 % scale.
pub const SHADOW_BLUR: f64 = 8.0;
pub const SHADOW_DROP: f64 = 2.0;

/// Signed distance from (x, y) to the edge of the capsule `b`: negative inside.
fn capsule_distance(x: f64, y: f64, b: Bounds) -> f64 {
    let r = b.height / 2.0;
    let cy = b.top + r;
    let (x0, x1) = (b.left + r, (b.left + b.width - r).max(b.left + r));
    let nearest = x.clamp(x0, x1);
    ((x - nearest).powi(2) + (y - cy).powi(2)).sqrt() - r
}

/// How much of the pixel at column `px`, row `py` the capsule `b` covers, from 0 to 1.
pub fn coverage(px: usize, py: usize, b: Bounds) -> f64 {
    (0.5 - capsule_distance(px as f64 + 0.5, py as f64 + 0.5, b)).clamp(0.0, 1.0)
}

/// Paint every pixel `fill`, opaque: text drawn next lands on the pill's own colour.
pub fn fill(buf: &mut [u8], rgb: [u8; 3]) {
    for px in buf.as_chunks_mut::<4>().0 {
        *px = [rgb[2], rgb[1], rgb[0], 255];
    }
}

fn blend(px: &mut [u8], rgb: [u8; 3], amount: f64) {
    let amount = amount.clamp(0.0, 1.0);
    for (channel, target) in [(0, rgb[2]), (1, rgb[1]), (2, rgb[0])] {
        let from = f64::from(px[channel]);
        px[channel] = (from + (f64::from(target) - from) * amount).round() as u8;
    }
}

/// Number of dots in the spinner.
pub const DOTS: usize = 8;

/// Eight dots on a circle of `radius` around `centre`, the one at `phase` (mod 8) in full ink and each
/// one behind it fainter, so the ring seems to turn as `phase` grows.
pub fn spinner(buf: &mut [u8], width: usize, centre: (f64, f64), radius: f64, dot: f64, phase: usize, ink: [u8; 3]) {
    let height = buf.len() / 4 / width;
    for i in 0..DOTS {
        let angle = std::f64::consts::TAU * i as f64 / DOTS as f64 - std::f64::consts::FRAC_PI_2;
        let (dx, dy) = (centre.0 + radius * angle.cos(), centre.1 + radius * angle.sin());
        let behind = (phase + DOTS - i % DOTS) % DOTS;
        let strength = 1.0 - behind as f64 / DOTS as f64 * 0.85;
        let (x0, x1) = (
            (dx - dot - 1.0).floor().max(0.0) as usize,
            ((dx + dot + 1.0).ceil() as usize).min(width),
        );
        let (y0, y1) = (
            (dy - dot - 1.0).floor().max(0.0) as usize,
            ((dy + dot + 1.0).ceil() as usize).min(height),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                let d = ((x as f64 + 0.5 - dx).powi(2) + (y as f64 + 0.5 - dy).powi(2)).sqrt() - dot;
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let i = (y * width + x) * 4;
                    blend(&mut buf[i..i + 4], ink, cover * strength);
                }
            }
        }
    }
}

/// The last pass: the hairline border, then the alpha of each pixel from the capsule and its shadow, with
/// the colours premultiplied. `scale` is the monitor's (1.0 at 96 dpi).
pub fn finish(buf: &mut [u8], width: usize, pill: Bounds, scale: f64, palette: Palette) {
    let border = scale.max(1.0);
    let inner = Bounds {
        left: pill.left + border,
        top: pill.top + border,
        width: pill.width - 2.0 * border,
        height: pill.height - 2.0 * border,
    };
    let shadow = Bounds {
        top: pill.top + SHADOW_DROP * scale,
        ..pill
    };
    let blur = SHADOW_BLUR * scale;
    for (n, px) in buf.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (n % width, n / width);
        let outer = coverage(x, y, pill);
        // The ring between the outer edge and the inset one.
        blend(px, palette.border, outer - coverage(x, y, inner));
        let d = capsule_distance(x as f64 + 0.5, y as f64 + 0.5, shadow).max(0.0);
        let falloff = (1.0 - d / blur).clamp(0.0, 1.0);
        let shade = palette.shadow * falloff * falloff;
        let alpha = outer + shade * (1.0 - outer);
        for channel in &mut px[..3] {
            *channel = (f64::from(*channel) * outer).round() as u8;
        }
        px[3] = (alpha * 255.0).round() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PILL: Bounds = Bounds {
        left: 10.0,
        top: 10.0,
        width: 100.0,
        height: 34.0,
    };

    fn pixel(buf: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * width + x) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn should_cover_the_middle_of_the_pill_fully() {
        assert_eq!(coverage(60, 27, PILL), 1.0);
    }

    #[test]
    fn should_leave_the_corner_outside_the_rounded_end_empty() {
        assert_eq!(coverage(10, 10, PILL), 0.0);
    }

    #[test]
    fn should_cover_half_a_pixel_that_straddles_the_straight_edge() {
        let edge = Bounds { top: 10.5, ..PILL };

        assert!((coverage(60, 10, edge) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn should_make_the_inside_opaque_in_the_fill_colour() {
        let (width, height) = (120, 60);
        let mut buf = vec![0; width * height * 4];
        let p = palette(false);
        fill(&mut buf, p.fill);

        finish(&mut buf, width, PILL, 1.0, p);

        assert_eq!(pixel(&buf, width, 60, 27), [0xF9, 0xF9, 0xF9, 255]);
    }

    #[test]
    fn should_shade_below_the_pill_with_black_only() {
        let (width, height) = (120, 60);
        let mut buf = vec![0; width * height * 4];
        let p = palette(false);
        fill(&mut buf, p.fill);

        finish(&mut buf, width, PILL, 1.0, p);

        let below = pixel(&buf, width, 60, 46);
        assert_eq!(&below[..3], &[0, 0, 0]);
        assert!(below[3] > 0, "{below:?}");
    }

    #[test]
    fn should_leave_pixels_past_the_shadow_fully_transparent() {
        let (width, height) = (120, 60);
        let mut buf = vec![0; width * height * 4];
        let p = palette(true);
        fill(&mut buf, p.fill);

        finish(&mut buf, width, PILL, 1.0, p);

        assert_eq!(pixel(&buf, width, 60, 59), [0, 0, 0, 0]);
    }

    #[test]
    fn should_draw_the_leading_dot_in_full_ink() {
        let (width, height) = (40, 40);
        let mut buf = vec![0; width * height * 4];
        fill(&mut buf, [255, 255, 255]);

        spinner(&mut buf, width, (20.0, 20.0), 6.0, 2.0, 0, [0, 0, 0]);

        // Dot 0 sits straight above the centre.
        assert_eq!(pixel(&buf, width, 19, 13), [0, 0, 0, 255]);
    }

    #[test]
    fn should_draw_the_dots_behind_the_leader_fainter() {
        let (width, height) = (40, 40);
        let mut buf = vec![0; width * height * 4];
        fill(&mut buf, [255, 255, 255]);

        spinner(&mut buf, width, (20.0, 20.0), 6.0, 2.0, 0, [0, 0, 0]);

        // Dot 4 sits straight below the centre, four steps behind the leader.
        let below = pixel(&buf, width, 19, 26);
        assert!(below[0] > 0 && below[0] < 255, "{below:?}");
    }

    #[test]
    fn should_leave_the_spinner_centre_untouched() {
        let (width, height) = (40, 40);
        let mut buf = vec![0; width * height * 4];
        fill(&mut buf, [255, 255, 255]);

        spinner(&mut buf, width, (20.0, 20.0), 6.0, 2.0, 3, [0, 0, 0]);

        assert_eq!(pixel(&buf, width, 20, 20), [255, 255, 255, 255]);
    }
}
