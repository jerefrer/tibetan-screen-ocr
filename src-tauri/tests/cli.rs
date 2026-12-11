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
fn should_run_ocr_subcommand_without_starting_gui() {
    // Finder adds `-psn_*` to the arguments of a launched app; the CLI must not see it.
    for args in [&["ocr", "--help"][..], &["-psn_0_12345", "ocr", "--help"][..]] {
        let o = run(args, &[]);
        let out = String::from_utf8_lossy(&o.stdout);
        assert_eq!(o.status.code(), Some(0), "{args:?}: {}", stderr(&o));
        assert!(out.contains("Read the Tibetan text in image files"), "{args:?}: {out}");
    }
}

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

/// Waits up to `timeout` for `cond`.
#[cfg(unix)]
fn wait_for(timeout: std::time::Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if cond() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    cond()
}

#[cfg(unix)]
fn process_alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

#[cfg(unix)]
#[test]
fn should_stop_server_when_cli_is_terminated() {
    use std::os::unix::fs::PermissionsExt;
    // A fake server that records its PID and never becomes ready, so the CLI is waiting on it.
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("server.pid");
    let server = dir.path().join("fake-server");
    std::fs::write(
        &server,
        format!("#!/bin/sh\necho $$ > '{}'\nexec sleep 30\n", pid_file.display()),
    )
    .unwrap();
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.path().join("a-Q4_K_M.gguf"), b"").unwrap();
    std::fs::write(dir.path().join("a-mmproj-f16.gguf"), b"").unwrap();

    let mut cli = Command::new(env!("CARGO_BIN_EXE_tibetan-screen-ocr"))
        .current_dir(root())
        .args(["ocr", "--model-dir", dir.path().to_str().unwrap(), PROSE])
        .env("TSO_LLAMA_SERVER", &server)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_for(std::time::Duration::from_secs(10), || {
        std::fs::read_to_string(&pid_file).is_ok_and(|s| !s.trim().is_empty())
    }));
    let server_pid = std::fs::read_to_string(&pid_file).unwrap().trim().to_owned();

    assert!(
        Command::new("kill")
            .args(["-TERM", &cli.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    cli.wait().unwrap();

    let stopped = wait_for(std::time::Duration::from_secs(3), || !process_alive(&server_pid));
    if !stopped {
        let _ = Command::new("kill").args(["-9", &server_pid]).status();
    }
    assert!(
        stopped,
        "server {server_pid} still running after the CLI was terminated"
    );
}

#[cfg(unix)]
#[test]
#[ignore]
fn should_exit_server_when_parent_is_killed() {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_tibetan-screen-ocr"))
        .current_dir(root())
        .args(["ocr", "--model", MODEL, "--mmproj", MMPROJ, PROSE])
        .env_remove("TSO_MODEL_DIR")
        .env_remove("TSO_LLAMA_SERVER")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let cli_pid = cli.id().to_string();
    let mut server_pid = String::new();
    let found = wait_for(std::time::Duration::from_secs(30), || {
        let out = Command::new("pgrep")
            .args(["-P", &cli_pid, "llama-server"])
            .output()
            .unwrap();
        server_pid = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .to_owned();
        !server_pid.is_empty()
    });
    assert!(found, "no llama-server child of CLI {cli_pid}");

    // SIGKILL gives the CLI no chance to clean up: only the server's own watch can end it.
    cli.kill().unwrap();
    cli.wait().unwrap();

    let stopped = wait_for(std::time::Duration::from_secs(5), || !process_alive(&server_pid));
    if !stopped {
        let _ = Command::new("kill").args(["-9", &server_pid]).status();
    }
    assert!(stopped, "server {server_pid} survived the death of its parent");
}
