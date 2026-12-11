//! The `ocr` command as scripts see it: exit codes, stdout blocks, stderr messages.
//! Live tests (#[ignore]) need the built server and the spike's GGUF files:
//! cargo test -p tibetan-screen-ocr --test cli -- --ignored --test-threads=1 (outside the macOS sandbox).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn run(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tibetan-screen-ocr"));
    cmd.current_dir(root())
        .args(args)
        .env_remove("TSO_MODEL_DIR")
        .env_remove("TSO_LLAMA_SERVER");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

const MODEL: &str = "spike/gguf/yigdzin-Q4_K_M.gguf";
const MMPROJ: &str = "spike/gguf/yigdzin-mmproj-f16.gguf";
const PROSE: &str = "spike/testset2/jomolhari__prose1.png";
const MANTRA: &str = "spike/testset2/jomolhari__mantra3.png";

#[test]
fn should_reject_model_without_mmproj() {
    let o = run(&["ocr", "--model", "a.gguf", "x.png"], &[]);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
}

#[test]
fn should_require_at_least_one_image() {
    let o = run(&["ocr"], &[]);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
}

#[test]
fn should_report_unreadable_image_without_starting_engine() {
    let o = run(&["ocr", "/nonexistent.png"], &[("TSO_LLAMA_SERVER", "/nonexistent")]);
    let err = stderr(&o);
    assert_eq!(o.status.code(), Some(1), "{err}");
    assert!(err.contains("/nonexistent.png"), "{err}");
    assert!(!err.contains("server"), "{err}");
}

#[test]
fn should_explain_missing_server() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a-Q4_K_M.gguf"), b"").unwrap();
    std::fs::write(dir.path().join("a-mmproj-f16.gguf"), b"").unwrap();
    let model_dir = dir.path().to_str().unwrap();
    let o = run(
        &["ocr", "--model-dir", model_dir, PROSE],
        &[("TSO_LLAMA_SERVER", "/nonexistent")],
    );
    let err = stderr(&o);
    assert_eq!(o.status.code(), Some(1), "{err}");
    assert!(err.contains("scripts/build-llama-server.sh"), "{err}");
}

#[test]
#[ignore]
fn should_print_two_blocks_for_two_images() {
    let o = run(&["ocr", "--model", MODEL, "--mmproj", MMPROJ, PROSE, MANTRA], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let out = String::from_utf8(o.stdout).unwrap();
    let blocks: Vec<&str> = out.trim_end().split("\n\n").collect();
    assert_eq!(blocks.len(), 2, "{out}");
    assert!(blocks.iter().all(|b| !b.trim().is_empty()), "{out}");
}

#[test]
#[ignore]
fn should_emit_json_with_one_entry_per_file() {
    let o = run(
        &[
            "ocr",
            "--format",
            "json",
            "--model",
            MODEL,
            "--mmproj",
            MMPROJ,
            PROSE,
            MANTRA,
            "/nonexistent.png",
        ],
        &[],
    );
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    assert!(files[0]["text"].is_string() && files[0]["error"].is_null());
    assert_eq!(files[0]["stem"], "jomolhari__prose1");
    assert!(files[2]["text"].is_null() && files[2]["error"].is_string());
    assert!(v["load_seconds"].as_f64().unwrap() > 0.0);
}
