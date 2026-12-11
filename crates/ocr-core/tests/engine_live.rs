//! Live tests against the built `llama-server` and the spike's GGUF files.
//! Run with: cargo test -p ocr-core --test engine_live -- --ignored --test-threads=1 (outside the macOS sandbox).

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use image::{DynamicImage, RgbImage};
use ocr_core::engine::{Engine, EngineConfig, ModelFiles, locate_server};
use ocr_core::preprocess::{encode_png, prepare};
use ocr_core::text::clean_output;
use unicode_normalization::UnicodeNormalization;

fn spike() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spike")
}

fn start(log_dir: &Path) -> Engine {
    let model = ModelFiles {
        text: spike().join("gguf/yigdzin-Q4_K_M.gguf"),
        mmproj: spike().join("gguf/yigdzin-mmproj-f16.gguf"),
    };
    let cfg = EngineConfig::new(locate_server().unwrap(), model, log_dir.join("llama-server.log"));
    Engine::start(cfg).unwrap()
}

fn truth(stem: &str) -> String {
    let t: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(spike().join("testset2/truth.json")).unwrap()).unwrap();
    t[stem].as_str().unwrap().to_owned()
}

/// Character error rate as the spike scores it: NFD, U+0F0C as U+0F0B, whitespace ignored, capped at 1.
fn cer(hyp: &str, reference: &str) -> f64 {
    let norm = |s: &str| -> Vec<char> {
        s.nfd()
            .map(|c| if c == '\u{0F0C}' { '\u{0F0B}' } else { c })
            .filter(|c| !c.is_whitespace())
            .collect()
    };
    let (a, b) = (norm(hyp), norm(reference));
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push((prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + usize::from(ca != cb)));
        }
        prev = cur;
    }
    (prev[b.len()] as f64 / b.len().max(1) as f64).min(1.0)
}

fn png_of(img: &DynamicImage) -> Vec<u8> {
    encode_png(&prepare(img).0)
}

#[test]
#[ignore]
fn should_read_tibetan_from_preprocessed_capture() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let img = image::open(spike().join("testset2/jomolhari__prose1.png")).unwrap();
    let text = clean_output(&engine.ocr_png(&png_of(&img)).unwrap()).expect("text");
    let c = cer(&text, &truth("jomolhari__prose1"));
    assert!(c < 0.05, "CER {c}: {text}");
}

#[test]
#[ignore]
fn should_report_no_text_for_blank_image() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let blank = DynamicImage::ImageRgb8(RgbImage::from_pixel(400, 200, image::Rgb([255, 255, 255])));
    let raw = engine.ocr_png(&png_of(&blank)).unwrap();
    assert_eq!(clean_output(&raw), None, "raw answer: {raw:?}");
}

#[test]
#[ignore]
fn should_reject_requests_without_api_key() {
    let dir = tempfile::tempdir().unwrap();
    let engine = start(dir.path());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .build()
        .into();
    let resp = agent
        .post(format!("{}/completion", engine.base_url()))
        .send_json(serde_json::json!({"prompt": "x"}));
    assert_eq!(resp.unwrap().status(), 401);
}

#[test]
#[ignore]
fn should_read_text_from_full_screen_capture() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let snippet = image::open(spike().join("testset2/jomolhari__prose1.png"))
        .unwrap()
        .to_rgb8();
    let mut screen = RgbImage::from_pixel(2560, 1600, image::Rgb([255, 255, 255]));
    image::imageops::overlay(&mut screen, &snippet, 100, 100);
    let raw = engine.ocr_png(&png_of(&DynamicImage::ImageRgb8(screen))).unwrap();
    let text = clean_output(&raw).expect("text");
    let c = cer(&text, &truth("jomolhari__prose1"));
    assert!(c < 0.10, "CER {c}: {text}");
}

#[test]
#[ignore]
fn should_fail_fast_when_server_dies() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = start(dir.path());
    let killed = std::process::Command::new("kill")
        .args(["-9", &engine.pid().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    std::thread::sleep(Duration::from_millis(200));
    let img = image::open(spike().join("testset2/jomolhari__prose1.png")).unwrap();
    let started = Instant::now();
    assert!(engine.ocr_png(&png_of(&img)).is_err());
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
#[ignore]
fn should_stop_server_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let engine = start(dir.path());
    let addr = engine.base_url().trim_start_matches("http://").to_owned();
    assert!(TcpStream::connect(&addr).is_ok());
    drop(engine);
    assert!(TcpStream::connect(&addr).is_err());
}
