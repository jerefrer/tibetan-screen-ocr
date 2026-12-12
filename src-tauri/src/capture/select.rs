//! The parts of our own selection overlay that need no window: the dragged rectangle, the dimmed
//! backdrop and the crop. Pixels are 32-bit BGRA rows, top row first, as a Windows DIB section holds them.

/// A rectangle in the overlay's pixels; `x`, `y` is its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Below this many pixels on a side, a release is taken for a stray click, not a selection.
const MIN_SIDE: i32 = 4;

/// How much of each colour the backdrop keeps outside the selection.
const DIM_KEEP: u32 = 55;

impl Rect {
    /// The rectangle a drag from `a` to `b` covers, whichever way it went.
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Rect {
        Rect {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            width: (a.0 - b.0).abs(),
            height: (a.1 - b.1).abs(),
        }
    }

    /// The part of the rectangle inside a `width` × `height` image.
    pub fn clamp(self, width: i32, height: i32) -> Rect {
        let left = self.x.clamp(0, width);
        let top = self.y.clamp(0, height);
        let right = (self.x + self.width).clamp(0, width);
        let bottom = (self.y + self.height).clamp(0, height);
        Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }

    /// Whether the drag was meant as a selection.
    pub fn is_selection(&self) -> bool {
        self.width >= MIN_SIDE && self.height >= MIN_SIDE
    }
}

/// The backdrop: every colour darkened, alpha left alone.
pub fn dim(bgra: &[u8]) -> Vec<u8> {
    bgra.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let keep = |c: u8| (u32::from(c) * DIM_KEEP / 100) as u8;
            [keep(p[0]), keep(p[1]), keep(p[2]), p[3]]
        })
        .collect()
}

/// The pixels under `r` (already clamped) of an image `width` pixels wide, as RGBA rows with full alpha:
/// a screen DIB leaves its alpha byte undefined.
pub fn crop_to_rgba(bgra: &[u8], width: i32, r: Rect) -> Vec<u8> {
    let stride = width as usize * 4;
    let mut out = Vec::with_capacity(r.width as usize * r.height as usize * 4);
    for row in r.y..r.y + r.height {
        let start = row as usize * stride + r.x as usize * 4;
        for p in bgra[start..start + r.width as usize * 4].as_chunks::<4>().0 {
            out.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_cover_the_drag_when_dragged_down_and_right() {
        assert_eq!(
            Rect::between((10, 20), (110, 70)),
            Rect {
                x: 10,
                y: 20,
                width: 100,
                height: 50
            }
        );
    }

    #[test]
    fn should_cover_the_drag_when_dragged_up_and_left() {
        assert_eq!(
            Rect::between((110, 70), (10, 20)),
            Rect {
                x: 10,
                y: 20,
                width: 100,
                height: 50
            }
        );
    }

    #[test]
    fn should_keep_only_the_part_inside_the_image_when_clamped() {
        let r = Rect {
            x: -5,
            y: 90,
            width: 20,
            height: 30,
        };
        assert_eq!(
            r.clamp(100, 100),
            Rect {
                x: 0,
                y: 90,
                width: 15,
                height: 10
            }
        );
    }

    #[test]
    fn should_be_empty_when_clamped_outside_the_image() {
        let r = Rect {
            x: 120,
            y: 0,
            width: 10,
            height: 10,
        };
        assert!(!r.clamp(100, 100).is_selection());
    }

    #[test]
    fn should_take_a_tiny_drag_for_a_click() {
        assert!(!Rect::between((10, 10), (13, 40)).is_selection());
    }

    #[test]
    fn should_take_a_drag_of_four_pixels_a_side_for_a_selection() {
        assert!(Rect::between((10, 10), (14, 14)).is_selection());
    }

    #[test]
    fn should_darken_colours_and_keep_alpha_when_dimmed() {
        assert_eq!(
            dim(&[200, 100, 0, 255, 255, 255, 255, 7]),
            vec![110, 55, 0, 255, 140, 140, 140, 7]
        );
    }

    #[test]
    fn should_return_the_rectangle_as_opaque_rgba_when_cropped() {
        // A 3 × 2 image; each pixel's blue byte is its index, red is 100 + index.
        let bgra: Vec<u8> = (0..6u8).flat_map(|i| [i, 50, 100 + i, 0]).collect();
        let r = Rect {
            x: 1,
            y: 0,
            width: 2,
            height: 2,
        };
        assert_eq!(
            crop_to_rgba(&bgra, 3, r),
            vec![101, 50, 1, 255, 102, 50, 2, 255, 104, 50, 4, 255, 105, 50, 5, 255]
        );
    }
}
