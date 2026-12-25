//! The model download job: one at a time, on its own thread, paused through a cancel flag.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ocr_core::models::{ModelError, activate, cpu_has, download, fetch_manifest};
use serde::Serialize;

use crate::settings::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Paused,
    Verifying,
    Done,
    Error,
}

/// Payload of the `download-progress` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    pub downloaded: u64,
    pub total: u64,
    pub state: State,
    pub message: Option<String>,
}

/// Settings override, else the environment, else the URL baked into the app config.
pub fn manifest_url(settings: &Settings, env: Option<String>, config: &str) -> String {
    let usable = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    usable(&settings.model_manifest_url)
        .or_else(|| usable(&env))
        .unwrap_or_else(|| config.to_string())
}

/// Fetch the manifest, download and verify the files this machine needs, make the version active. Emits
/// `Running` while bytes arrive, then `Verifying` and `Done`, or `Paused` after a cancel, or `Error`.
pub fn run_job(root: &Path, url: &str, cancel: &AtomicBool, emit: &mut dyn FnMut(Progress)) {
    run_job_for_cpu(root, url, cancel, emit, cpu_has)
}

/// [`run_job`] with the CPU features given by `has` (tests stand in for the real CPU).
fn run_job_for_cpu(
    root: &Path,
    url: &str,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(Progress),
    has: impl Fn(&str) -> bool,
) {
    let event = |downloaded, total, state, message| Progress {
        downloaded,
        total,
        state,
        message,
    };
    let manifest = match fetch_manifest(url) {
        Ok(m) => {
            let chosen = m.for_cpu(&has);
            for (listed, used) in m.files.iter().zip(&chosen.files) {
                if listed.name != used.name {
                    crate::applog::log(&format!(
                        "models: this processor gets {} instead of {}",
                        used.name, listed.name
                    ));
                }
            }
            chosen
        }
        Err(e) => return emit(event(0, 0, State::Error, Some(e.to_string()))),
    };
    let total: u64 = manifest.files.iter().map(|f| f.size).sum();
    if let Err(e) = std::fs::create_dir_all(root) {
        return emit(event(0, total, State::Error, Some(e.to_string())));
    }
    emit(event(0, total, State::Running, None));
    let mut last_emit = Instant::now();
    let mut last_done = 0;
    let result = download(root, url, &manifest, cancel, &mut |done, total| {
        last_done = done;
        // The progress callback fires per 64 KiB chunk: the window needs a few updates a second, not thousands.
        if last_emit.elapsed() >= Duration::from_millis(100) || done == total {
            last_emit = Instant::now();
            emit(event(done, total, State::Running, None));
        }
    });
    match result {
        Ok(()) => {
            emit(event(total, total, State::Verifying, None));
            match activate(root, &manifest) {
                Ok(_) => emit(event(total, total, State::Done, None)),
                Err(e) => emit(event(total, total, State::Error, Some(e.to_string()))),
            }
        }
        Err(ModelError::Cancelled) => emit(event(last_done, total, State::Paused, None)),
        Err(e) => emit(event(last_done, total, State::Error, Some(e.to_string()))),
    }
}

/// The one running job, if any. The entry holds its cancel flag and is cleared when the job ends
/// (before the terminal event goes out, so the window can restart at once).
#[derive(Default)]
pub struct Downloads {
    running: Mutex<Option<Arc<AtomicBool>>>,
}

impl Downloads {
    fn slot(&self) -> std::sync::MutexGuard<'_, Option<Arc<AtomicBool>>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Start a job on a thread unless one runs. `emit` gets every event; it runs on the job thread.
    pub fn start(
        self: &Arc<Self>,
        root: PathBuf,
        url: String,
        emit: impl Fn(Progress) + Send + 'static,
    ) -> Result<(), String> {
        let mut slot = self.slot();
        if slot.is_some() {
            return Err("a download is already running".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *slot = Some(Arc::clone(&cancel));
        drop(slot);
        let this = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("model-download".into())
            .spawn(move || {
                run_job(&root, &url, &cancel, &mut |p| {
                    if p.state != State::Running && p.state != State::Verifying {
                        *this.slot() = None;
                    }
                    emit(p);
                });
                // A panic or an early return still frees the slot.
                *this.slot() = None;
            });
        if let Err(e) = spawned {
            *self.slot() = None;
            return Err(e.to_string());
        }
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.slot().is_some()
    }

    /// Ask the running job to stop; it keeps its partial files and reports `Paused`.
    pub fn pause(&self) {
        if let Some(cancel) = self.slot().as_ref() {
            cancel.store(true, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn should_prefer_settings_manifest_url_over_env_and_config() {
        let mut s = Settings {
            model_manifest_url: Some("http://settings/m.json".into()),
            ..Settings::default()
        };
        assert_eq!(
            manifest_url(&s, Some("http://env/m.json".into()), "http://config/m.json"),
            "http://settings/m.json"
        );
        s.model_manifest_url = None;
        assert_eq!(
            manifest_url(&s, Some("http://env/m.json".into()), "http://config/m.json"),
            "http://env/m.json"
        );
        assert_eq!(manifest_url(&s, None, "http://config/m.json"), "http://config/m.json");
        // Blank values do not count as an override.
        s.model_manifest_url = Some("  ".into());
        assert_eq!(
            manifest_url(&s, Some("".into()), "http://config/m.json"),
            "http://config/m.json"
        );
    }

    /// A one-shot-per-request HTTP server on an ephemeral port serving fixed bodies.
    fn serve(files: HashMap<String, Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let files = files.clone();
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
                    match files.get(&path) {
                        Some(body) => {
                            let h = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(h.as_bytes());
                            let _ = stream.write_all(body);
                        }
                        None => {
                            let _ = stream
                                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        }
                    }
                });
            }
        });
        base
    }

    #[test]
    fn should_emit_done_after_verifying_when_download_succeeds() {
        let text = vec![7u8; 50_000];
        let mmproj = vec![9u8; 20_000];
        let sum = |b: &[u8]| Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect::<String>();
        let manifest = format!(
            r#"{{"version":"v1","files":[{{"name":"model-Q4.gguf","size":{},"sha256":"{}"}},{{"name":"mmproj-f16.gguf","size":{},"sha256":"{}"}}]}}"#,
            text.len(),
            sum(&text),
            mmproj.len(),
            sum(&mmproj)
        );
        let base = serve(HashMap::from([
            ("manifest.json".to_string(), manifest.into_bytes()),
            ("model-Q4.gguf".to_string(), text),
            ("mmproj-f16.gguf".to_string(), mmproj),
        ]));
        let root = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        run_job(root.path(), &format!("{base}/manifest.json"), &cancel, &mut |p| {
            events.push(p)
        });

        let states: Vec<State> = events.iter().map(|e| e.state).collect();
        assert_eq!(
            &states[states.len() - 2..],
            [State::Verifying, State::Done],
            "{events:?}"
        );
        assert!(states[..states.len() - 2].iter().all(|s| *s == State::Running));
        let last = events.last().unwrap();
        assert_eq!((last.downloaded, last.total), (70_000, 70_000));
        assert!(ocr_core::models::active_model(root.path()).is_some());
    }

    #[test]
    fn should_download_the_alternative_when_the_cpu_lacks_its_feature() {
        let text = vec![7u8; 5_000];
        let f16 = vec![9u8; 2_000];
        let q8 = vec![3u8; 1_500];
        let sum = |b: &[u8]| Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect::<String>();
        let manifest = format!(
            r#"{{"version":"v1","files":[{{"name":"model-Q4.gguf","size":{},"sha256":"{}"}},{{"name":"mmproj-f16.gguf","size":{},"sha256":"{}"}}],"alternatives":[{{"replaces":"mmproj-f16.gguf","when_cpu_lacks":"f16c","file":{{"name":"mmproj-q8.gguf","size":{},"sha256":"{}"}}}}]}}"#,
            text.len(),
            sum(&text),
            f16.len(),
            sum(&f16),
            q8.len(),
            sum(&q8)
        );
        let base = serve(HashMap::from([
            ("manifest.json".to_string(), manifest.into_bytes()),
            ("model-Q4.gguf".to_string(), text),
            ("mmproj-f16.gguf".to_string(), f16),
            ("mmproj-q8.gguf".to_string(), q8),
        ]));
        let root = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);

        run_job_for_cpu(
            root.path(),
            &format!("{base}/manifest.json"),
            &cancel,
            &mut |_| {},
            |f| f != "f16c",
        );

        let (_, files) = ocr_core::models::active_model(root.path()).expect("an active model");
        assert_eq!(files.mmproj.file_name().unwrap(), "mmproj-q8.gguf");
    }
}
