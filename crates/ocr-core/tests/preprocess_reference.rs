//! The Rust preprocessing must make the same decisions as the spike's `prep.py` on every test image.

use std::path::{Path, PathBuf};

use ocr_core::preprocess::prepare;

fn spike() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spike")
}

#[test]
fn should_match_spike_prep_for_every_test_image() {
    let info: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(spike().join("testset3/prep_info.json")).unwrap()).unwrap();
    let mut mismatches = Vec::new();
    for (stem, expected) in &info {
        let src = [
            spike().join(format!("testset2/{stem}.png")),
            spike().join(format!("testset2b/{stem}.png")),
        ]
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| panic!("no source image for {stem}"));
        let (out, got) = prepare(&image::open(&src).unwrap());
        let want_dims = image::image_dimensions(spike().join(format!("testset3/{stem}.png"))).unwrap();

        let rounded_scale = (got.scale * 100.0).round_ties_even() / 100.0;
        let checks = [
            ("inverted", got.inverted == expected["inverted"].as_bool().unwrap()),
            ("lines", got.lines as u64 == expected["lines"].as_u64().unwrap()),
            ("line_px", got.line_px == expected["line_px"].as_f64().unwrap()),
            ("scale", rounded_scale == expected["scale"].as_f64().unwrap()),
            ("dims", out.dimensions() == want_dims),
        ];
        for (what, ok) in checks {
            if !ok {
                mismatches.push(format!(
                    "{stem}: {what} differs (got {got:?}, {:?}; want {expected}, {want_dims:?})",
                    out.dimensions()
                ));
            }
        }
    }
    assert_eq!(info.len(), 120, "expected 120 reference images");
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
