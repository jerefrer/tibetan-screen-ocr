//! Model download against a local HTTP server on an ephemeral port: Range support, dropped connections.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ocr_core::models::{
    Manifest, ManifestFile, ModelError, activate, active_model, delete_downloaded, download,
    download_with_stall_timeout, fetch_manifest, resolve_model_dir,
};
use sha2::{Digest, Sha256};

#[derive(Default)]
struct State {
    /// Drop the connection after this many body bytes, once (consumed by the first file request).
    drop_after: Option<usize>,
    /// Like `drop_after` but the socket is held open without sending anything (half-open connection).
    stall_after: Option<usize>,
    ignore_range: bool,
    /// `Range` header of every file request, in order.
    ranges: Vec<Option<String>>,
    body_bytes_served: usize,
}

struct TestServer {
    base: String,
    state: Arc<Mutex<State>>,
}

fn serve(files: HashMap<String, Vec<u8>>) -> TestServer {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(State::default()));
    let st = state.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (files, st) = (files.clone(), st.clone());
            std::thread::spawn(move || {
                let mut head = Vec::new();
                let mut buf = [0u8; 1024];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => head.extend_from_slice(&buf[..n]),
                    }
                }
                let text = String::from_utf8_lossy(&head).into_owned();
                let path = text
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/')
                    .to_string();
                let range = text.lines().find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(|r| r.trim().to_string())
                });
                let Some(body) = files.get(&path) else {
                    let _ =
                        stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    return;
                };
                let (mut drop_after, ignore_range, stall_after) = {
                    let mut s = st.lock().unwrap();
                    if path != "manifest.json" {
                        s.ranges.push(range.clone());
                    }
                    let stall = if path != "manifest.json" {
                        s.stall_after.take()
                    } else {
                        None
                    };
                    (s.drop_after, s.ignore_range, stall)
                };
                let start = match (&range, ignore_range) {
                    (Some(r), false) => r.trim_end_matches('-').parse::<usize>().unwrap_or(0),
                    _ => 0,
                };
                let part = &body[start..];
                let status = if start > 0 {
                    format!(
                        "206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\n",
                        body.len() - 1,
                        body.len()
                    )
                } else {
                    "200 OK\r\n".to_string()
                };
                let header = format!(
                    "HTTP/1.1 {status}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    part.len()
                );
                let _ = stream.write_all(header.as_bytes());
                if path != "manifest.json" && drop_after.is_some() {
                    st.lock().unwrap().drop_after = None; // drop only once
                } else {
                    drop_after = None;
                }
                let send = stall_after.or(drop_after).map_or(part.len(), |n| n.min(part.len()));
                let _ = stream.write_all(&part[..send]);
                if stall_after.is_some() {
                    st.lock().unwrap().body_bytes_served += send;
                    let _ = stream.flush();
                    std::thread::sleep(std::time::Duration::from_secs(10)); // hold the socket, send nothing
                    return;
                }
                if path != "manifest.json" {
                    st.lock().unwrap().body_bytes_served += send;
                }
                let _ = stream.flush();
                let _ = stream.shutdown(Shutdown::Both);
            });
        }
    });
    TestServer { base, state }
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

/// Two files (text model + mmproj) and their manifest, served at `/manifest.json`.
fn fixture(version: &str) -> (TestServer, Manifest, String) {
    let text = bytes(200_000, 1);
    let mmproj = bytes(50_000, 2);
    let manifest = Manifest {
        version: version.into(),
        files: vec![
            ManifestFile {
                name: "model-Q4.gguf".into(),
                size: text.len() as u64,
                sha256: sha(&text),
            },
            ManifestFile {
                name: "model-mmproj.gguf".into(),
                size: mmproj.len() as u64,
                sha256: sha(&mmproj),
            },
        ],
        alternatives: vec![],
    };
    let mut files = HashMap::new();
    files.insert("model-Q4.gguf".to_string(), text);
    files.insert("model-mmproj.gguf".to_string(), mmproj);
    files.insert("manifest.json".to_string(), serde_json::to_vec(&manifest).unwrap());
    let server = serve(files);
    let url = format!("{}/manifest.json", server.base);
    (server, manifest, url)
}

fn no_cancel() -> AtomicBool {
    AtomicBool::new(false)
}

fn total(m: &Manifest) -> u64 {
    m.files.iter().map(|f| f.size).sum()
}

#[test]
fn should_download_and_verify_files_when_hashes_match() {
    let (_server, m, url) = fixture("v1");
    let root = tempfile::tempdir().unwrap();
    let mut last = (0, 0);

    download(root.path(), &url, &m, &no_cancel(), &mut |d, t| last = (d, t)).unwrap();

    assert_eq!(last, (total(&m), total(&m)));
    for f in &m.files {
        let data = std::fs::read(root.path().join("v1").join(&f.name)).unwrap();
        assert_eq!(sha(&data), f.sha256);
    }
    assert!(root.path().join("v1/manifest.json").is_file());
    assert!(!root.path().join(".staging-v1").exists());
}

#[test]
fn should_fetch_manifest_from_url() {
    let (_server, m, url) = fixture("v1");
    assert_eq!(fetch_manifest(&url).unwrap(), m);
}

#[test]
fn should_resume_from_partial_file_when_server_supports_range() {
    let (server, m, url) = fixture("v1");
    server.state.lock().unwrap().drop_after = Some(100_000);
    let root = tempfile::tempdir().unwrap();

    let first = download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {});
    assert!(matches!(first, Err(ModelError::Http(_))), "{first:?}");
    let part = root.path().join(".staging-v1/model-Q4.gguf.part");
    let kept = std::fs::metadata(&part).unwrap().len();
    assert!(kept > 0 && kept < 200_000);

    download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {}).unwrap();

    let state = server.state.lock().unwrap();
    assert_eq!(state.ranges[1], Some(format!("{kept}-")));
    assert!((state.body_bytes_served as f64) < 1.5 * total(&m) as f64);
    let data = std::fs::read(root.path().join("v1/model-Q4.gguf")).unwrap();
    assert_eq!(sha(&data), m.files[0].sha256);
}

#[test]
fn should_restart_from_zero_when_server_ignores_range() {
    let (server, m, url) = fixture("v1");
    server.state.lock().unwrap().drop_after = Some(100_000);
    let root = tempfile::tempdir().unwrap();
    let _ = download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {});
    server.state.lock().unwrap().ignore_range = true;

    download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {}).unwrap();

    assert!(
        server.state.lock().unwrap().ranges[1].is_some(),
        "a range was requested"
    );
    let data = std::fs::read(root.path().join("v1/model-Q4.gguf")).unwrap();
    assert_eq!(sha(&data), m.files[0].sha256);
}

#[test]
fn should_stop_with_cancelled_and_keep_partial_when_cancel_is_set() {
    let (_server, m, url) = fixture("v1");
    let root = tempfile::tempdir().unwrap();
    let cancel = AtomicBool::new(false);

    let result = download(root.path(), &url, &m, &cancel, &mut |done, _| {
        if done > 0 {
            cancel.store(true, Ordering::SeqCst);
        }
    });

    assert!(matches!(result, Err(ModelError::Cancelled)), "{result:?}");
    let part = root.path().join(".staging-v1/model-Q4.gguf.part");
    assert!(std::fs::metadata(part).unwrap().len() > 0);
    assert!(!root.path().join("v1").exists());
}

#[test]
fn should_keep_previous_model_when_hash_mismatches() {
    let (_server, mut m, url) = fixture("v2");
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("active.json"), r#"{"version":"v1"}"#).unwrap();
    m.files[1].sha256 = "0".repeat(64);

    let result = download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {});

    assert!(
        matches!(&result, Err(ModelError::Hash { name }) if name == "model-mmproj.gguf"),
        "{result:?}"
    );
    assert_eq!(
        std::fs::read_to_string(root.path().join("active.json")).unwrap(),
        r#"{"version":"v1"}"#
    );
    assert!(!root.path().join("v2").exists());
}

fn managed_version(root: &Path, version: &str) {
    let dir = root.join(version);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("manifest.json"), "{}").unwrap();
    std::fs::write(dir.join("a.gguf"), "t").unwrap();
    std::fs::write(dir.join("a-mmproj.gguf"), "m").unwrap();
}

#[test]
fn should_switch_active_version_and_remove_old_one_when_activating() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("flat.gguf"), "x").unwrap();
    managed_version(root.path(), "v1");
    let manifest = |v: &str| Manifest {
        version: v.into(),
        files: vec![],
        alternatives: vec![],
    };
    activate(root.path(), &manifest("v1")).unwrap();
    assert_eq!(active_model(root.path()).unwrap().0, "v1");
    managed_version(root.path(), "v2");

    let dir = activate(root.path(), &manifest("v2")).unwrap();

    assert_eq!(dir, root.path().join("v2"));
    let (version, files) = active_model(root.path()).unwrap();
    assert_eq!(version, "v2");
    assert_eq!(files.text, root.path().join("v2/a.gguf"));
    assert!(!root.path().join("v1").exists());
    assert!(root.path().join("flat.gguf").exists());
}

fn activate_version(root: &std::path::Path, version: &str) {
    managed_version(root, version);
    let m = Manifest {
        version: version.into(),
        files: vec![],
        alternatives: vec![],
    };
    activate(root, &m).unwrap();
}

fn entries(root: &std::path::Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn should_leave_nothing_behind_when_deleting_the_downloaded_model() {
    let root = tempfile::tempdir().unwrap();
    activate_version(root.path(), "v1");
    for leftover in [".staging-v2", ".old-v1", ".old-v0"] {
        std::fs::create_dir(root.path().join(leftover)).unwrap();
        std::fs::write(root.path().join(leftover).join("a.gguf.part"), "x").unwrap();
    }

    delete_downloaded(root.path()).unwrap();

    assert!(active_model(root.path()).is_none());
    assert_eq!(entries(root.path()), Vec::<String>::new());
}

#[test]
fn should_keep_files_placed_by_hand_when_deleting_the_downloaded_model() {
    let root = tempfile::tempdir().unwrap();
    activate_version(root.path(), "v1");
    std::fs::write(root.path().join("flat.gguf"), "x").unwrap();
    std::fs::create_dir(root.path().join("mine")).unwrap();
    std::fs::write(root.path().join("mine/other.gguf"), "x").unwrap();

    delete_downloaded(root.path()).unwrap();

    assert_eq!(entries(root.path()), ["flat.gguf", "mine"]);
    assert!(root.path().join("mine/other.gguf").exists());
}

#[test]
fn should_succeed_when_there_is_no_model_to_delete() {
    let root = tempfile::tempdir().unwrap();
    delete_downloaded(root.path()).unwrap();
    delete_downloaded(&root.path().join("never-created")).unwrap();
}

#[test]
fn should_resolve_flat_dir_when_no_active_version() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(resolve_model_dir(root.path()), root.path());
    managed_version(root.path(), "v1");
    activate(
        root.path(),
        &Manifest {
            version: "v1".into(),
            files: vec![],
            alternatives: vec![],
        },
    )
    .unwrap();
    assert_eq!(resolve_model_dir(root.path()), root.path().join("v1"));
}

fn manifest_with(version: &str, name: &str) -> Manifest {
    Manifest {
        version: version.into(),
        files: vec![ManifestFile {
            name: name.into(),
            size: 1,
            sha256: "0".repeat(64),
        }],
        alternatives: vec![],
    }
}

#[test]
fn should_reject_unsafe_names_and_versions_when_downloading_or_activating() {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("models");
    std::fs::create_dir(&root).unwrap();
    let cancel = no_cancel();
    for bad in ["../x", "a/b", ".hidden", "manifest.json"] {
        let by_name = manifest_with("v1", bad);
        let r = download(
            &root,
            "http://127.0.0.1:1/manifest.json",
            &by_name,
            &cancel,
            &mut |_, _| {},
        );
        assert!(matches!(r, Err(ModelError::BadManifest(_))), "name {bad}: {r:?}");
        if bad != "manifest.json" {
            let by_version = manifest_with(bad, "a.gguf");
            let r = download(
                &root,
                "http://127.0.0.1:1/manifest.json",
                &by_version,
                &cancel,
                &mut |_, _| {},
            );
            assert!(matches!(r, Err(ModelError::BadManifest(_))), "version {bad}: {r:?}");
            let r = activate(&root, &by_version);
            assert!(matches!(r, Err(ModelError::BadManifest(_))), "activate {bad}: {r:?}");
        }
    }
    let outside: Vec<_> = std::fs::read_dir(outer.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(outside, vec![std::ffi::OsString::from("models")]);
    assert_eq!(
        std::fs::read_dir(&root).unwrap().count(),
        0,
        "nothing written in root either"
    );
}

#[test]
fn should_reject_manifest_with_duplicate_file_names() {
    let root = tempfile::tempdir().unwrap();
    let mut m = manifest_with("v1", "a.gguf");
    m.files.push(m.files[0].clone());
    let r = download(
        root.path(),
        "http://127.0.0.1:1/manifest.json",
        &m,
        &no_cancel(),
        &mut |_, _| {},
    );
    assert!(matches!(r, Err(ModelError::BadManifest(_))), "{r:?}");
}

#[test]
fn should_keep_active_model_usable_when_redownloading_the_active_version() {
    let (_server, m, url) = fixture("v1");
    let root = tempfile::tempdir().unwrap();
    download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {}).unwrap();
    activate(root.path(), &m).unwrap();

    download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {}).unwrap();

    assert_eq!(active_model(root.path()).unwrap().0, "v1");
    let names: Vec<_> = std::fs::read_dir(root.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.starts_with(".old-")), "{names:?}");
}

#[test]
fn should_keep_previous_files_when_redownload_fails_verification() {
    let (_server, mut m, url) = fixture("v1");
    let root = tempfile::tempdir().unwrap();
    download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {}).unwrap();
    activate(root.path(), &m).unwrap();
    m.files[0].sha256 = "0".repeat(64);

    let r = download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {});

    assert!(matches!(r, Err(ModelError::Hash { .. })));
    assert!(active_model(root.path()).is_some());
}

#[test]
fn should_fail_in_bounded_time_and_resume_when_server_stalls_mid_body() {
    let (server, m, url) = fixture("v1");
    server.state.lock().unwrap().stall_after = Some(100_000);
    let root = tempfile::tempdir().unwrap();

    let started = std::time::Instant::now();
    let first = download_with_stall_timeout(
        root.path(),
        &url,
        &m,
        &no_cancel(),
        &mut |_, _| {},
        std::time::Duration::from_millis(500),
    );

    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert!(
        matches!(first, Err(ModelError::Http(_) | ModelError::Io(_))),
        "{first:?}"
    );
    let part = root.path().join(".staging-v1/model-Q4.gguf.part");
    let kept = std::fs::metadata(&part).unwrap().len();
    assert!(kept > 0 && kept < 200_000, "{kept}");

    download(root.path(), &url, &m, &no_cancel(), &mut |_, _| {}).unwrap();
    assert_eq!(server.state.lock().unwrap().ranges[1], Some(format!("{kept}-")));
}
