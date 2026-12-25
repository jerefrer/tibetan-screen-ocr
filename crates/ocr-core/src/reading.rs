//! Reading one capture: prepare it, ask the model, and ask again when the answer cannot be true.

use image::DynamicImage;

use crate::preprocess::{CUT_LETTER_LINES, PrepInfo, encode_png, prepare_bands_cutting};
use crate::text::{clean_strips, looks_invented, without_loose_signs, without_repeated_line};

/// Widest piece of a letter erased at the sides for the second reading, as a share of the line height: every
/// letter but the widest ones. Too much for the first reading, which must keep a narrow letter that is whole.
const WIDE_CUT_LINES: f64 = 1.0;

#[derive(Debug)]
pub struct Reading {
    /// The cleaned text; `None` when the capture holds none.
    pub text: Option<String>,
    /// How the first strip was prepared.
    pub info: PrepInfo,
    /// Whether a strip was read a second time.
    pub reread: bool,
}

/// Read `img` with `ocr`, which gives the model's raw answer for a PNG.
///
/// A letter cut by a side of the capture can send the model into a loop of marks or invented lines. Which
/// pieces do cannot be told from their size: a narrow letter that is whole is no wider than some of them. So
/// the answer tells: when it cannot match the image, the strip is read again without the letters that touch
/// the sides, and the second answer is kept unless it is no better. Then the lines of mere signs go.
pub fn read_image<E>(img: &DynamicImage, ocr: &mut dyn FnMut(&[u8]) -> Result<String, E>) -> Result<Reading, E> {
    let bands = prepare_bands_cutting(img, CUT_LETTER_LINES);
    let mut raws = Vec::with_capacity(bands.len());
    let mut without_sides = None;
    let mut reread = false;
    for (i, (band, info)) in bands.iter().enumerate() {
        let mut raw = without_repeated_line(&ocr(&encode_png(band))?, info.text_lines).to_owned();
        if looks_invented(&raw, info.text_lines) {
            let others = without_sides.get_or_insert_with(|| prepare_bands_cutting(img, WIDE_CUT_LINES));
            // The same strips, unless a letter at a side was all there was between two lines.
            if others.len() == bands.len() && others[i].0 != *band {
                reread = true;
                let (other, other_info) = &others[i];
                let second = without_repeated_line(&ocr(&encode_png(other))?, other_info.text_lines).to_owned();
                if clean_strips(&[&second]).is_some() && !looks_invented(&second, other_info.text_lines) {
                    raw = second;
                }
            }
        }
        if looks_invented(&raw, info.text_lines) {
            raw = without_loose_signs(&raw, info.text_lines);
        }
        raws.push(raw);
    }
    Ok(Reading {
        text: clean_strips(&raws),
        info: bands[0].1.clone(),
        reread,
    })
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    const LOOP: &str = "སེམས་ཅན་྾྾྾྾྾྾྾྾྾྾\n༈ ༈ ༈ ༈\n༈ ། ༈ །";

    /// A line of six letters 20 points wide and 40 high; the right side of the capture cuts into the last
    /// one, of which `last` points are left.
    fn line_ending_in(last: u32) -> DynamicImage {
        let mut img = RgbImage::from_pixel(170 + last, 100, Rgb([255, 255, 255]));
        for letter in 0..6 {
            let left = 20 + letter * 30;
            for x in left..(left + 20).min(img.width()) {
                for y in 30..70 {
                    img.put_pixel(x, y, Rgb([0, 0, 0]));
                }
            }
        }
        DynamicImage::ImageRgb8(img)
    }

    /// Read with a model that gives `answers` in turn; the sizes of the images it saw come back too.
    fn read(img: &DynamicImage, answers: &[&str]) -> (Reading, usize) {
        let mut asked = 0;
        let reading = read_image::<()>(img, &mut |_| {
            asked += 1;
            Ok(answers[asked - 1].to_owned())
        })
        .unwrap();
        (reading, asked)
    }

    #[test]
    fn should_read_once_when_the_answer_can_be_true() {
        let (reading, asked) = read(&line_ending_in(15), &["སེམས་ཅན་ཐ"]);
        assert_eq!(
            (reading.text.as_deref(), reading.reread, asked),
            (Some("སེམས་ཅན་ཐ"), false, 1)
        );
    }

    #[test]
    fn should_read_again_without_the_cut_letter_when_the_answer_loops() {
        let (reading, asked) = read(&line_ending_in(15), &[LOOP, "སེམས་ཅན་"]);
        assert_eq!(
            (reading.text.as_deref(), reading.reread, asked),
            (Some("སེམས་ཅན་"), true, 2)
        );
    }

    #[test]
    fn should_keep_the_first_answer_when_the_second_is_no_better() {
        for second in ["ཀ\nཁ\nག", "empty page"] {
            let (reading, _) = read(&line_ending_in(15), &["ཅ\nཆ", second]);
            assert_eq!(reading.text.as_deref(), Some("ཅ\nཆ"), "{second}");
        }
    }

    #[test]
    fn should_not_read_again_when_no_letter_touches_a_side() {
        let mut img = line_ending_in(15).to_rgb8();
        for x in 165..img.width() {
            for y in 0..img.height() {
                img.put_pixel(x, y, Rgb([255, 255, 255]));
            }
        }
        let (reading, asked) = read(&DynamicImage::ImageRgb8(img), &[LOOP]);
        assert_eq!((reading.reread, asked), (false, 1));
        assert_eq!(reading.text.as_deref(), Some("སེམས་ཅན་"));
    }

    #[test]
    fn should_return_the_error_when_the_second_reading_fails() {
        let mut asked = 0;
        let result = read_image(&line_ending_in(15), &mut |_| {
            asked += 1;
            if asked == 1 {
                Ok(LOOP.to_owned())
            } else {
                Err("stopped")
            }
        });
        assert_eq!(result.unwrap_err(), "stopped");
    }
}
