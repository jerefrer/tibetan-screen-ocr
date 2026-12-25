//! The capture-to-clipboard flow, free of Tauri types so it can be tested with fakes.

use ocr_core::preprocess::{encode_png, prepare_bands};
use ocr_core::text::{OutputOptions, clean_strips, format_output, without_repeated_line};

#[derive(Debug, PartialEq)]
pub enum CaptureOutcome {
    Cancelled,
    NoText,
    /// `chars` counts the characters copied; the text itself is not kept.
    Copied {
        preview: String,
        chars: usize,
    },
    Failed {
        message: String,
    },
}

pub struct Effects<'a> {
    /// PNG bytes of the selected region; `None` when the user cancelled.
    pub capture: &'a mut dyn FnMut() -> Result<Option<Vec<u8>>, String>,
    /// Raw model text for one band.
    pub ocr: &'a mut dyn FnMut(&[u8]) -> Result<String, String>,
    pub write_clipboard: &'a mut dyn FnMut(&str) -> Result<(), String>,
}

pub fn run_capture(fx: Effects, opts: OutputOptions) -> CaptureOutcome {
    let failed = |message: String| CaptureOutcome::Failed { message };
    let png = match (fx.capture)() {
        Ok(Some(png)) => png,
        Ok(None) => return CaptureOutcome::Cancelled,
        Err(message) => return failed(message),
    };
    let img = match image::load_from_memory(&png) {
        Ok(img) => img,
        Err(e) => return failed(e.to_string()),
    };
    let mut raws = Vec::new();
    for (band, info) in prepare_bands(&img) {
        match (fx.ocr)(&encode_png(&band)) {
            Ok(raw) => raws.push(without_repeated_line(&raw, info.lines).to_owned()),
            Err(message) => return failed(message),
        }
    }
    let Some(text) = clean_strips(&raws) else {
        return CaptureOutcome::NoText;
    };
    let text = format_output(&text, opts);
    match (fx.write_clipboard)(&text) {
        Ok(()) => CaptureOutcome::Copied {
            preview: preview(&text),
            chars: text.chars().count(),
        },
        Err(message) => failed(message),
    }
}

/// First 40 characters on one line, "…" when cut.
pub fn preview(text: &str) -> String {
    const MAX: usize = 40;
    let flat: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    if flat.chars().count() <= MAX {
        return flat;
    }
    let mut cut: String = flat.chars().take(MAX).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn png_of(img: RgbImage) -> Vec<u8> {
        ocr_core::preprocess::encode_png(&img)
    }

    /// A small page with a few dark bars on white.
    fn small_page() -> Vec<u8> {
        let mut img = RgbImage::from_pixel(300, 200, Rgb([255, 255, 255]));
        for y in [40u32, 80, 120] {
            for yy in y..y + 20 {
                for x in 20..280 {
                    img.put_pixel(x, yy, Rgb([0, 0, 0]));
                }
            }
        }
        png_of(img)
    }

    /// A page too tall for one encoder pass: sixty dark lines (20 px, every 50 px) on 1200x3000.
    fn tall_page() -> Vec<u8> {
        let mut img = RgbImage::from_pixel(1200, 3000, Rgb([255, 255, 255]));
        for i in 0..60u32 {
            for y in 10 + 50 * i..30 + 50 * i {
                for x in 0..1200 {
                    img.put_pixel(x, y, Rgb([0, 0, 0]));
                }
            }
        }
        png_of(img)
    }

    const TIBETAN: &str = "བཀྲ་ཤིས་བདེ་ལེགས།";

    /// Runs the flow with fakes; returns the outcome and the clipboard writes.
    fn run(
        capture: Result<Option<Vec<u8>>, String>,
        mut ocr: impl FnMut(&[u8]) -> Result<String, String>,
        clipboard_ok: bool,
        opts: OutputOptions,
    ) -> (CaptureOutcome, Vec<String>) {
        let mut writes = Vec::new();
        let outcome = {
            let mut cap = || capture.clone();
            let mut wr = |t: &str| {
                writes.push(t.to_owned());
                if clipboard_ok {
                    Ok(())
                } else {
                    Err("pasteboard busy".to_owned())
                }
            };
            run_capture(
                Effects {
                    capture: &mut cap,
                    ocr: &mut ocr,
                    write_clipboard: &mut wr,
                },
                opts,
            )
        };
        (outcome, writes)
    }

    #[test]
    fn should_not_touch_clipboard_when_capture_cancelled() {
        let (out, writes) = run(Ok(None), |_| Ok(TIBETAN.into()), true, OutputOptions::default());
        assert_eq!(out, CaptureOutcome::Cancelled);
        assert!(writes.is_empty());
    }

    #[test]
    fn should_not_touch_clipboard_when_no_tibetan_found() {
        let (out, writes) = run(
            Ok(Some(small_page())),
            |_| Ok("empty page".into()),
            true,
            OutputOptions::default(),
        );
        assert_eq!(out, CaptureOutcome::NoText);
        assert!(writes.is_empty());
    }

    #[test]
    fn should_leave_no_empty_page_line_when_one_strip_has_no_text() {
        let png = tall_page();
        let mut n = 0;
        let (out, writes) = run(
            Ok(Some(png)),
            |_| {
                n += 1;
                Ok(if n == 2 { "empty page".into() } else { TIBETAN.into() })
            },
            true,
            OutputOptions::default(),
        );
        assert!(matches!(out, CaptureOutcome::Copied { .. }), "{out:?}");
        assert_eq!(writes.len(), 1);
        assert!(!writes[0].contains("empty page"), "{:?}", writes[0]);
        assert!(writes[0].contains(TIBETAN));
    }

    #[test]
    fn should_not_touch_clipboard_when_ocr_fails() {
        let (out, writes) = run(
            Ok(Some(small_page())),
            |_| Err("server died".into()),
            true,
            OutputOptions::default(),
        );
        assert!(matches!(out, CaptureOutcome::Failed { ref message } if message.contains("server died")));
        assert!(writes.is_empty());
    }

    #[test]
    fn should_not_touch_clipboard_when_capture_fails() {
        let (out, writes) = run(
            Err("no permission".into()),
            |_| Ok(TIBETAN.into()),
            true,
            OutputOptions::default(),
        );
        assert!(matches!(out, CaptureOutcome::Failed { ref message } if message.contains("no permission")));
        assert!(writes.is_empty());
    }

    #[test]
    fn should_copy_wylie_when_wylie_option_set() {
        let opts = OutputOptions {
            wylie: true,
            join_lines: false,
        };
        let (out, writes) = run(Ok(Some(small_page())), |_| Ok(TIBETAN.into()), true, opts);
        assert_eq!(writes, vec!["bkra shis bde legs/".to_owned()]);
        assert_eq!(
            out,
            CaptureOutcome::Copied {
                preview: "bkra shis bde legs/".into(),
                chars: 19,
            }
        );
    }

    #[test]
    fn should_join_band_texts_in_order_when_page_has_bands() {
        let png = tall_page();
        let bands = ocr_core::preprocess::prepare_bands(&image::load_from_memory(&png).unwrap());
        assert!(
            bands.len() >= 2,
            "fixture must produce several bands, got {}",
            bands.len()
        );
        let mut n = 0;
        let (_, writes) = run(
            Ok(Some(png)),
            |_| {
                n += 1;
                // Band index as a Tibetan digit so the answer counts as Tibetan text.
                Ok(format!("ཀ{}", char::from_u32(0x0F20 + n - 1).unwrap()))
            },
            true,
            OutputOptions::default(),
        );
        let expected: Vec<String> = (0..bands.len() as u32)
            .map(|i| format!("ཀ{}", char::from_u32(0x0F20 + i).unwrap()))
            .collect();
        assert_eq!(writes, vec![expected.join("\n")]);
    }

    #[test]
    fn should_report_failed_when_clipboard_write_fails() {
        let (out, _) = run(
            Ok(Some(small_page())),
            |_| Ok(TIBETAN.into()),
            false,
            OutputOptions::default(),
        );
        assert!(matches!(out, CaptureOutcome::Failed { ref message } if message.contains("pasteboard busy")));
    }

    #[test]
    fn should_cut_preview_at_40_chars_without_splitting_a_char() {
        let long = "བཀྲ་ཤིས་བདེ་ལེགས།\nབཀྲ་ཤིས་བདེ་ལེགས།\nབཀྲ་ཤིས་བདེ་ལེགས།";
        let p = preview(long);
        assert_eq!(p.chars().count(), 41);
        assert!(p.ends_with('…'));
        assert!(!p.contains('\n'));
        assert_eq!(preview("ཀ་ཁ"), "ཀ་ཁ");
    }
}
