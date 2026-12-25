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

/// The app's folder in the OS's data and cache folders. A trial build sets `TSO_APP_DIR` when compiling, to
/// live beside the installed app without sharing its model and log.
pub(crate) const APP_DIR: &str = match option_env!("TSO_APP_DIR") {
    Some(dir) => dir,
    None => "tibetan-screen-ocr",
};
const ACTIVE_FILE: &str = "active.json";
const MANIFEST_FILE: &str = "manifest.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub files: Vec<ManifestFile>,
    /// Files that replace one of `files` on some processors. App versions before this field ignore it and
    /// download `files`, so those must suit every machine those versions run on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<Alternative>,
}

/// A file that replaces one of the manifest's `files` on processors without a given feature: an f16
/// vision encoder runs about six times slower on an x86 CPU without F16C than its Q8_0/F32 equivalent,
/// which is in turn a little slower where F16C exists.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Alternative {
    /// The name of the `files` entry it replaces.
    pub replaces: String,
    /// The feature whose absence selects it, as [`cpu_has`] names it.
    pub when_cpu_lacks: String,
    pub file: ManifestFile,
}

impl Manifest {
    /// The files this machine downloads: each alternative takes its file's place when `has` says the CPU
    /// lacks its feature (the first one that applies wins). The result lists no alternatives.
    pub fn for_cpu(&self, has: impl Fn(&str) -> bool) -> Manifest {
        let files = self
            .files
            .iter()
            .map(|f| {
                self.alternatives
                    .iter()
                    .find(|a| a.replaces == f.name && !has(&a.when_cpu_lacks))
                    .map_or_else(|| f.clone(), |a| a.file.clone())
            })
            .collect();
        Manifest {
            version: self.version.clone(),
            files,
            alternatives: Vec::new(),
        }
    }
}

/// Whether this machine's CPU has `feature`. Only `f16c` is known, and only x86 CPUs can lack it (Apple
/// Silicon converts f16 natively). An unknown feature counts as present, so a manifest written for a later
/// app version leaves this one on the listed files.
pub fn cpu_has(feature: &str) -> bool {
    match feature {
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        "f16c" => std::arch::is_x86_feature_detected!("f16c"),
        _ => true,
    }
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
    for a in &m.alternatives {
        let name = &a.file.name;
        if !safe_component(name) || *name == MANIFEST_FILE || seen.contains(name.as_str()) {
            return Err(ModelError::BadManifest(format!(
                "unsafe alternative file name {name:?}"
            )));
        }
        if !m.files.iter().any(|f| f.name == a.replaces) {
            return Err(ModelError::BadManifest(format!(
                "alternative {name:?} replaces {:?}, which the manifest does not list",
                a.replaces
            )));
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

/// Delete every model the app downloaded, with what paused downloads left behind. Files placed in `root` by
/// hand stay. Each version is first renamed, which Windows refuses while a file in it is open: a refusal
/// leaves that version whole and in use.
pub fn delete_downloaded(root: &Path) -> Result<(), ModelError> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let mut leftovers = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.file_type()?.is_dir() {
            continue;
        }
        if name.starts_with(".staging-") || name.starts_with(".old-") {
            leftovers.push(path);
        } else if path.join(MANIFEST_FILE).is_file() {
            let old = root.join(format!(".old-{name}"));
            if old.exists() {
                fs::remove_dir_all(&old)?;
                leftovers.retain(|p| *p != old);
            }
            fs::rename(&path, &old)?;
            leftovers.push(old);
        }
    }
    match fs::remove_file(root.join(ACTIVE_FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    for path in leftovers {
        match fs::remove_dir_all(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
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

    fn file(name: &str) -> ManifestFile {
        ManifestFile {
            name: name.into(),
            size: 1,
            sha256: "00".into(),
        }
    }

    fn manifest_with_f16c_alternative() -> Manifest {
        Manifest {
            version: "1.0.0".into(),
            files: vec![file("text.gguf"), file("mmproj-f16.gguf")],
            alternatives: vec![Alternative {
                replaces: "mmproj-f16.gguf".into(),
                when_cpu_lacks: "f16c".into(),
                file: file("mmproj-q8.gguf"),
            }],
        }
    }

    fn names(m: &Manifest) -> Vec<&str> {
        m.files.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn should_swap_in_the_alternative_when_the_cpu_lacks_its_feature() {
        let m = manifest_with_f16c_alternative();

        let chosen = m.for_cpu(|feature| feature != "f16c");

        assert_eq!(names(&chosen), ["text.gguf", "mmproj-q8.gguf"]);
    }

    #[test]
    fn should_keep_the_listed_files_when_the_cpu_has_the_feature() {
        let m = manifest_with_f16c_alternative();

        let chosen = m.for_cpu(|_| true);

        assert_eq!(names(&chosen), ["text.gguf", "mmproj-f16.gguf"]);
    }

    #[test]
    fn should_drop_the_alternatives_from_the_chosen_manifest() {
        let m = manifest_with_f16c_alternative();

        let chosen = m.for_cpu(|_| false);

        assert!(chosen.alternatives.is_empty());
    }

    #[test]
    fn should_treat_an_unknown_cpu_feature_as_present() {
        assert!(cpu_has("a-feature-this-app-does-not-know"));
    }

    #[test]
    fn should_read_a_manifest_without_alternatives() {
        let json = r#"{"version":"1.0.0","files":[{"name":"a.gguf","size":1,"sha256":"00"}]}"#;

        let m: Manifest = serde_json::from_str(json).unwrap();

        assert!(m.alternatives.is_empty());
    }

    #[test]
    fn should_reject_an_alternative_for_a_file_the_manifest_does_not_list() {
        let mut m = manifest_with_f16c_alternative();
        m.alternatives[0].replaces = "missing.gguf".into();

        assert!(matches!(validate(&m), Err(ModelError::BadManifest(_))));
    }

    #[test]
    fn should_reject_an_alternative_with_an_unsafe_name() {
        let mut m = manifest_with_f16c_alternative();
        m.alternatives[0].file.name = "../evil.gguf".into();

        assert!(matches!(validate(&m), Err(ModelError::BadManifest(_))));
    }

    #[test]
    fn should_resolve_file_url_next_to_manifest() {
        assert_eq!(
            file_url("https://huggingface.co/x/y/resolve/main/manifest.json", "a.gguf"),
            "https://huggingface.co/x/y/resolve/main/a.gguf"
        );
    }
}
