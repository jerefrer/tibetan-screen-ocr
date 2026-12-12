//! Model manager: manifest with SHA-256, resumable download into a staging folder, atomic activation.
//!
//! Layout under the models root: `.staging-<version>/<name>.part` while downloading, `<version>/` with the
//! verified files plus a copy of `manifest.json`, and `active.json` (`{"version": "..."}`) naming the version in use.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ureq::Agent;

use crate::engine::ModelFiles;

pub const DEFAULT_MANIFEST_URL: &str = "https://huggingface.co/frerejeremy/tibetan-ocr-GGUF/resolve/main/manifest.json";

const APP_DIR: &str = "tibetan-screen-ocr";
const ACTIVE_FILE: &str = "active.json";
const MANIFEST_FILE: &str = "manifest.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub files: Vec<ManifestFile>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ManifestFile {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("download failed: {0}")]
    Http(String),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the downloaded file {name} does not match its checksum")]
    Hash { name: String },
    #[error("download cancelled")]
    Cancelled,
    #[error("invalid model manifest: {0}")]
    BadManifest(String),
}

#[derive(Serialize, Deserialize)]
struct Active {
    version: String,
}

/// `<platform local data dir>/tibetan-screen-ocr/models`. The local one, because on Windows the other
/// (`%APPDATA%`) roams: a company network may copy it from PC to PC at every sign-in, and the model is
/// over a gigabyte. Elsewhere both are the same folder.
pub fn models_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR)
        .join("models")
}

/// How long a socket may stay silent (connect, response head, each body read) before the call fails.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);

/// Download agent: honours the proxy environment, `stall` for connect / response / each read, no global
/// timeout (files are large). A half-open socket therefore ends in an error instead of blocking forever.
fn agent(stall: Duration) -> Agent {
    Agent::config_builder()
        .timeout_connect(Some(stall))
        .timeout_recv_response(Some(stall))
        .timeout_per_read(Some(stall))
        .http_status_as_error(false)
        .build()
        .into()
}

fn http_err(e: impl std::fmt::Display) -> ModelError {
    ModelError::Http(e.to_string())
}

/// A name that stays inside its folder.
fn safe_component(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('.') && !s.contains(['/', '\\', '\0'])
}

fn validate(m: &Manifest) -> Result<(), ModelError> {
    if !safe_component(&m.version) {
        return Err(ModelError::BadManifest(format!("unsafe version {:?}", m.version)));
    }
    if m.files.is_empty() {
        return Err(ModelError::BadManifest("no files".into()));
    }
    let mut seen = std::collections::HashSet::new();
    for f in &m.files {
        if !safe_component(&f.name) || f.name == MANIFEST_FILE {
            return Err(ModelError::BadManifest(format!("unsafe file name {:?}", f.name)));
        }
        if !seen.insert(f.name.as_str()) {
            return Err(ModelError::BadManifest(format!("duplicate file name {:?}", f.name)));
        }
    }
    Ok(())
}

pub fn fetch_manifest(url: &str) -> Result<Manifest, ModelError> {
    let mut resp = agent(STALL_TIMEOUT).get(url).call().map_err(http_err)?;
    if !resp.status().is_success() {
        return Err(ModelError::Http(format!("{url}: HTTP {}", resp.status())));
    }
    let m: Manifest = resp
        .body_mut()
        .read_json()
        .map_err(|e| ModelError::BadManifest(e.to_string()))?;
    validate(&m)?;
    Ok(m)
}

/// URL of `name` next to the manifest.
pub fn file_url(manifest_url: &str, name: &str) -> String {
    match manifest_url.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{name}"),
        None => name.to_string(),
    }
}

fn hex(digest: impl AsRef<[u8]>) -> String {
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_file(path: &Path) -> Result<Sha256, ModelError> {
    let mut hasher = Sha256::new();
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hasher);
        }
        hasher.update(&buf[..n]);
    }
}

/// Download every file of `m` into `root/.staging-<version>`, verify them, then move the folder to
/// `root/<version>`. Partial files are kept (and resumed with a `Range` request) after an error or a cancel.
/// `progress(done, total)` counts bytes over all files, including those already on disk.
pub fn download(
    root: &Path,
    manifest_url: &str,
    m: &Manifest,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), ModelError> {
    download_with_stall_timeout(root, manifest_url, m, cancel, progress, STALL_TIMEOUT)
}

/// [`download`] with a custom stall timeout (tests use a short one).
#[doc(hidden)]
pub fn download_with_stall_timeout(
    root: &Path,
    manifest_url: &str,
    m: &Manifest,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
    stall: Duration,
) -> Result<(), ModelError> {
    validate(m)?;
    let staging = root.join(format!(".staging-{}", m.version));
    fs::create_dir_all(&staging)?;
    let total: u64 = m.files.iter().map(|f| f.size).sum();
    let mut done_before = 0u64;
    let agent = agent(stall);
    for f in &m.files {
        let part = staging.join(format!("{}.part", f.name));
        download_file(&agent, &file_url(manifest_url, &f.name), f, &part, cancel, &mut |n| {
            progress(done_before + n, total)
        })?;
        done_before += f.size;
    }

    for f in &m.files {
        fs::rename(staging.join(format!("{}.part", f.name)), staging.join(&f.name))?;
    }
    fs::write(
        staging.join(MANIFEST_FILE),
        serde_json::to_vec_pretty(m).expect("manifest serializes"),
    )?;

    // Swap in without a window where the version is missing: park the old folder, move the new one in,
    // and put the old one back if that fails.
    let dest = root.join(&m.version);
    let old = root.join(format!(".old-{}", m.version));
    if old.exists() {
        fs::remove_dir_all(&old)?;
    }
    let had_old = dest.exists();
    if had_old {
        fs::rename(&dest, &old)?;
    }
    if let Err(e) = fs::rename(&staging, &dest) {
        if had_old {
            let _ = fs::rename(&old, &dest);
        }
        return Err(e.into());
    }
    if had_old {
        let _ = fs::remove_dir_all(&old);
    }
    Ok(())
}

fn download_file(
    agent: &Agent,
    url: &str,
    f: &ManifestFile,
    part: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), ModelError> {
    let mut have = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if have > f.size {
        fs::remove_file(part)?;
        have = 0;
    }
    let mut hasher = if have > 0 { hash_file(part)? } else { Sha256::new() };

    if have < f.size {
        if cancel.load(Ordering::SeqCst) {
            return Err(ModelError::Cancelled);
        }
        let mut req = agent.get(url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let mut resp = req.call().map_err(http_err)?;
        let status = resp.status().as_u16();
        let mut out = match status {
            206 if have > 0 => {
                let start = resp
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes "))
                    .and_then(|v| v.split('-').next())
                    .and_then(|v| v.trim().parse::<u64>().ok());
                if start != Some(have) {
                    let _ = fs::remove_file(part);
                    return Err(ModelError::Http(format!(
                        "{url}: unexpected Content-Range {start:?}, restarting"
                    )));
                }
                OpenOptions::new().append(true).open(part)?
            }
            200 => {
                // The server ignored the range (or there was none): start over.
                have = 0;
                hasher = Sha256::new();
                File::create(part)?
            }
            416 => {
                // The partial file cannot be continued: drop it, the next attempt starts from zero.
                fs::remove_file(part)?;
                return Err(ModelError::Http(format!("{url}: HTTP 416, restarting")));
            }
            s => return Err(ModelError::Http(format!("{url}: HTTP {s}"))),
        };
        progress(have);
        let mut reader = resp.body_mut().as_reader();
        let mut buf = vec![0u8; 1 << 16];
        while have < f.size {
            if cancel.load(Ordering::SeqCst) {
                out.flush()?;
                return Err(ModelError::Cancelled);
            }
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => {
                    out.flush()?;
                    return Err(http_err(e));
                }
            };
            let n = n.min((f.size - have) as usize);
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            have += n as u64;
            progress(have);
        }
        out.flush()?;
        if have < f.size {
            return Err(ModelError::Http(format!(
                "{url}: connection closed after {have} of {} bytes",
                f.size
            )));
        }
    } else {
        progress(have);
    }

    if hex(hasher.finalize()) != f.sha256.to_ascii_lowercase() {
        let _ = fs::remove_file(part);
        return Err(ModelError::Hash { name: f.name.clone() });
    }
    Ok(())
}

fn read_active(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join(ACTIVE_FILE)).ok()?;
    serde_json::from_str::<Active>(&text).ok().map(|a| a.version)
}

/// Make `m.version` the active model (temp file + rename) and delete the other managed versions
/// (folders holding a `manifest.json`). Flat `.gguf` files in `root` are left alone.
pub fn activate(root: &Path, m: &Manifest) -> Result<PathBuf, ModelError> {
    if !safe_component(&m.version) {
        return Err(ModelError::BadManifest(format!("unsafe version {:?}", m.version)));
    }
    let dir = root.join(&m.version);
    if !dir.is_dir() {
        return Err(ModelError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} does not exist", dir.display()),
        )));
    }
    let tmp = root.join(format!("{ACTIVE_FILE}.tmp"));
    let json = serde_json::to_vec(&Active {
        version: m.version.clone(),
    })
    .expect("active serializes");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, root.join(ACTIVE_FILE))?;

    for entry in fs::read_dir(root)?.flatten() {
        let path = entry.path();
        let is_old = path.is_dir()
            && path.join(MANIFEST_FILE).is_file()
            && path
                .file_name()
                .is_some_and(|n| *n != *m.version && !n.to_string_lossy().starts_with('.'));
        if is_old {
            let _ = fs::remove_dir_all(&path);
        }
    }
    Ok(dir)
}

/// The active version and its model files, if one is set and complete.
pub fn active_model(root: &Path) -> Option<(String, ModelFiles)> {
    let version = read_active(root)?;
    if !safe_component(&version) {
        return None;
    }
    let files = ModelFiles::from_dir(&root.join(&version)).ok()?;
    Some((version, files))
}

/// The active version's folder, else `root` itself (flat layout of Phase 1).
pub fn resolve_model_dir(root: &Path) -> PathBuf {
    match active_model(root) {
        Some((version, _)) => root.join(version),
        None => root.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_resolve_file_url_next_to_manifest() {
        assert_eq!(
            file_url("https://huggingface.co/x/y/resolve/main/manifest.json", "a.gguf"),
            "https://huggingface.co/x/y/resolve/main/a.gguf"
        );
    }
}
