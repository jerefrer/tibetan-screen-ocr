//! The user's own feedback sounds: imported from a file the settings window reads, copied into the app's
//! data folder (so moving or deleting the original breaks nothing), and removed from there.
//!
//! A custom sound's id is `custom:<file name>`, for example `custom:My ding.m4a`. Only names this module
//! would have written are accepted, so an id can never point outside the folder.

use std::path::{Path, PathBuf};

/// The prefix of a custom sound's id, followed by its file name.
pub const CUSTOM_PREFIX: &str = "custom:";
/// The formats a custom sound's file name may have.
pub const EXTENSIONS: [&str; 6] = ["aif", "aiff", "caf", "m4a", "mp3", "wav"];
/// The formats imported on this OS: those its player plays (`afplay` on macOS; `PlaySound` on Windows
/// and `pw-play`, `paplay` or `aplay` on Linux, WAV only: `aplay` plays nothing else).
#[cfg(target_os = "macos")]
pub const IMPORTABLE: &[&str] = &EXTENSIONS;
#[cfg(not(target_os = "macos"))]
pub const IMPORTABLE: &[&str] = &["wav"];
/// Longest sound accepted, in seconds: feedback, not music.
pub const MAX_SECONDS: f64 = 5.0;
/// Largest file accepted. Five seconds of uncompressed 48 kHz stereo is under 1 MB; this leaves room for
/// higher sample rates.
pub const MAX_BYTES: usize = 5 * 1024 * 1024;
/// Longest file stem kept from the original name.
const MAX_STEM_CHARS: usize = 40;

/// Why an import was refused; the window shows it.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportError {
    UnsupportedFormat,
    TooLarge,
    TooLong { seconds: f64 },
    NotAudio,
    Io(String),
}

/// `file` as a custom sound's file name: a plain stem, one dot, an accepted lower-case extension.
pub fn is_custom_file_name(file: &str) -> bool {
    let Some((stem, ext)) = file.rsplit_once('.') else {
        return false;
    };
    is_plain_stem(stem) && EXTENSIONS.contains(&ext)
}

fn is_plain_stem(stem: &str) -> bool {
    !stem.is_empty()
        && !stem.starts_with(' ')
        && !stem.ends_with(' ')
        && stem.chars().count() <= MAX_STEM_CHARS
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_')
}

/// The file a custom id names inside `dir`, if the id is well formed (the file may not exist).
pub fn path_for(dir: &Path, id: &str) -> Option<PathBuf> {
    let file = id.strip_prefix(CUSTOM_PREFIX)?;
    is_custom_file_name(file).then(|| dir.join(file))
}

/// The label shown for a custom file name: its stem.
pub fn label_of(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

/// The original file name, made safe: the stem keeps letters, digits, spaces, `-` and `_` (other
/// characters become `-`), at most 40 characters; the extension is lower-cased and must be accepted.
pub fn safe_file_name(original: &str) -> Result<String, ImportError> {
    let base = original.rsplit(['/', '\\']).next().unwrap_or(original);
    let (stem, ext) = base.rsplit_once('.').ok_or(ImportError::UnsupportedFormat)?;
    let ext = ext.to_ascii_lowercase();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err(ImportError::UnsupportedFormat);
    }
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(MAX_STEM_CHARS)
        .collect();
    let cleaned = cleaned.trim_matches(|c: char| c == ' ' || c == '-');
    let stem = if cleaned.is_empty() { "Sound" } else { cleaned };
    Ok(format!("{stem}.{ext}"))
}

/// `file`, or `file` with " 2", " 3"… before the extension, whichever is free in `dir`.
fn free_file_name(dir: &Path, file: &str) -> String {
    if !dir.join(file).exists() {
        return file.to_string();
    }
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    (2..)
        .map(|n| {
            let suffix = format!(" {n}");
            let room = MAX_STEM_CHARS - suffix.len();
            let short: String = stem.chars().take(room).collect();
            format!("{}{suffix}.{ext}", short.trim_end())
        })
        .find(|name| !dir.join(name).exists())
        .expect("an unbounded range always finds a free name")
}

/// The duration of a PCM WAV file in seconds, from its header: the `data` chunk's size over the `fmt `
/// chunk's byte rate. `None` for anything else.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn parse_wav_duration(bytes: &[u8]) -> Option<f64> {
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let u32_at = |at: usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?)) };
    let (mut byte_rate, mut data) = (None, None);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = u32_at(at + 4)? as usize;
        match bytes.get(at..at + 4)? {
            b"fmt " => byte_rate = Some(u32_at(at + 16)?),
            b"data" => data = Some(size),
            _ => {}
        }
        // Chunks are padded to an even size.
        at = at.checked_add(8 + size + (size & 1))?;
    }
    match (byte_rate?, data?) {
        (0, _) => None,
        (rate, size) => Some(size as f64 / f64::from(rate)),
    }
}

/// The duration of an audio file in seconds, read the way this OS's player would; an error for a file it
/// cannot read.
pub fn sound_duration(path: &Path) -> Result<f64, String> {
    #[cfg(target_os = "macos")]
    {
        afinfo_duration(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        parse_wav_duration(&bytes).ok_or_else(|| "not a WAV file".to_string())
    }
}

/// The duration in `afinfo`'s output ("estimated duration: 0.188188 sec").
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn parse_afinfo_duration(output: &str) -> Option<f64> {
    output.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("estimated duration:")?;
        rest.trim().strip_suffix("sec")?.trim().parse().ok()
    })
}

/// The duration of an audio file in seconds, read by macOS's `afinfo`; an error for a file it cannot read.
#[cfg(target_os = "macos")]
pub fn afinfo_duration(path: &Path) -> Result<f64, String> {
    let out = std::process::Command::new("/usr/bin/afinfo")
        .arg(path)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    parse_afinfo_duration(&String::from_utf8_lossy(&out.stdout)).ok_or_else(|| "no duration".to_string())
}

/// Copy `bytes` (the file the user picked, named `original`) into `dir` under a safe, unused name, after
/// checking its format, size and duration with `duration`. Returns the new file name. Nothing is left in
/// `dir` when the import is refused.
pub fn import(
    dir: &Path,
    original: &str,
    bytes: &[u8],
    duration: impl Fn(&Path) -> Result<f64, String>,
) -> Result<String, ImportError> {
    let file = safe_file_name(original)?;
    if !IMPORTABLE.contains(&file.rsplit_once('.').map_or("", |(_, e)| e)) {
        return Err(ImportError::UnsupportedFormat);
    }
    if bytes.len() > MAX_BYTES {
        return Err(ImportError::TooLarge);
    }
    std::fs::create_dir_all(dir).map_err(|e| ImportError::Io(e.to_string()))?;
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    // A dot-file with the real extension: afinfo goes by the extension, and listings skip dot-files.
    let staging = dir.join(format!(".import-{}.{ext}", std::process::id()));
    std::fs::write(&staging, bytes).map_err(|e| ImportError::Io(e.to_string()))?;
    let checked = match duration(&staging) {
        Err(_) => Err(ImportError::NotAudio),
        Ok(s) if s.is_nan() || s <= 0.0 => Err(ImportError::NotAudio),
        Ok(s) if s > MAX_SECONDS => Err(ImportError::TooLong { seconds: s }),
        Ok(_) => Ok(()),
    };
    if let Err(e) = checked {
        let _ = std::fs::remove_file(&staging);
        return Err(e);
    }
    let name = free_file_name(dir, &file);
    std::fs::rename(&staging, dir.join(&name)).map_err(|e| {
        let _ = std::fs::remove_file(&staging);
        ImportError::Io(e.to_string())
    })?;
    Ok(name)
}

/// The custom file names in `dir`, sorted case-insensitively.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_custom_file_name(n) && dir.join(n).is_file())
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Delete the custom sound `id`. A malformed id is refused; an already missing file is not an error.
pub fn remove(dir: &Path, id: &str) -> Result<(), String> {
    let path = path_for(dir, id).ok_or_else(|| format!("not a custom sound: {id}"))?;
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Decode `%XX` escapes (the window sends the file name `encodeURIComponent`-encoded in a header).
/// Invalid escapes are kept as they are; invalid UTF-8 becomes U+FFFD.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok_duration(seconds: f64) -> impl Fn(&Path) -> Result<f64, String> {
        move |_| Ok(seconds)
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn should_keep_a_readable_stem_and_lowercase_extension_when_making_a_safe_name() {
        assert_eq!(safe_file_name("My ding.WAV").unwrap(), "My ding.wav");
        assert_eq!(
            safe_file_name("/Users/me/Sounds/son réussi.m4a").unwrap(),
            "son réussi.m4a"
        );
        assert_eq!(safe_file_name("a/../b.mp3").unwrap(), "b.mp3");
        assert_eq!(safe_file_name("we!rd (1).aiff").unwrap(), "we-rd -1.aiff");
        assert_eq!(safe_file_name("...wav").unwrap(), "Sound.wav");
        assert_eq!(
            safe_file_name(&format!("{}.caf", "x".repeat(60))).unwrap(),
            format!("{}.caf", "x".repeat(40))
        );
    }

    #[test]
    fn should_refuse_unsupported_formats_when_making_a_safe_name() {
        for name in ["song.flac", "notes.txt", "noextension", "archive.wav.zip"] {
            assert_eq!(safe_file_name(name), Err(ImportError::UnsupportedFormat), "{name}");
        }
    }

    #[test]
    fn should_accept_only_names_this_module_writes_when_checking_custom_ids() {
        let dir = Path::new("/sounds");
        assert_eq!(path_for(dir, "custom:My ding.wav"), Some(dir.join("My ding.wav")));
        for id in [
            "custom:",
            "custom:.wav",
            "custom:../x.wav",
            "custom:a/b.wav",
            "custom:x.WAV",
            "custom:x.txt",
            "custom: x.wav",
            "custom:.import-1.wav",
            "My ding.wav",
            "app:pop",
        ] {
            assert_eq!(path_for(dir, id), None, "{id}");
        }
    }

    #[test]
    fn should_copy_the_file_under_its_safe_name_when_import_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let name = import(dir.path(), "Ding!.WAV", b"RIFF....", ok_duration(0.4)).unwrap();
        assert_eq!(name, "Ding.wav");
        assert_eq!(std::fs::read(dir.path().join(&name)).unwrap(), b"RIFF....");
        assert_eq!(files_in(dir.path()), vec!["Ding.wav"]);
    }

    #[test]
    fn should_number_the_copy_when_the_name_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let first = import(dir.path(), "ding.wav", b"1", ok_duration(0.4)).unwrap();
        let second = import(dir.path(), "ding.wav", b"2", ok_duration(0.4)).unwrap();
        let third = import(dir.path(), "ding.wav", b"3", ok_duration(0.4)).unwrap();
        assert_eq!(
            (first.as_str(), second.as_str(), third.as_str()),
            ("ding.wav", "ding 2.wav", "ding 3.wav")
        );
        assert!(is_custom_file_name(&second));
    }

    #[test]
    fn should_refuse_and_leave_nothing_behind_when_the_sound_is_too_long_or_not_audio() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            import(dir.path(), "long.wav", b"x", ok_duration(6.5)),
            Err(ImportError::TooLong { seconds: 6.5 })
        );
        assert_eq!(
            import(dir.path(), "fake.wav", b"x", |_| Err("not audio".to_string())),
            Err(ImportError::NotAudio)
        );
        assert_eq!(
            import(dir.path(), "empty.wav", b"x", ok_duration(0.0)),
            Err(ImportError::NotAudio)
        );
        assert!(files_in(dir.path()).is_empty());
    }

    #[test]
    fn should_refuse_a_file_over_the_size_limit_when_importing() {
        let dir = tempfile::tempdir().unwrap();
        let big = vec![0u8; MAX_BYTES + 1];
        assert_eq!(
            import(dir.path(), "big.wav", &big, ok_duration(1.0)),
            Err(ImportError::TooLarge)
        );
    }

    #[test]
    fn should_list_only_custom_sounds_sorted_when_listing() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["b.wav", "A.m4a", ".import-9.wav", "notes.txt", "c.WAV"] {
            std::fs::write(dir.path().join(f), b"x").unwrap();
        }
        assert_eq!(list(dir.path()), vec!["A.m4a", "b.wav"]);
        assert!(list(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn should_delete_the_file_and_refuse_malformed_ids_when_removing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ding.wav"), b"x").unwrap();
        remove(dir.path(), "custom:ding.wav").unwrap();
        assert!(!dir.path().join("ding.wav").exists());
        assert!(remove(dir.path(), "custom:ding.wav").is_ok());
        assert!(remove(dir.path(), "custom:../ding.wav").is_err());
        assert!(remove(dir.path(), "app:pop").is_err());
    }

    #[test]
    fn should_read_the_duration_from_a_wav_header() {
        let drop = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("sounds/drop4.wav")).unwrap();
        // 54488 data bytes at 192000 bytes per second (48 kHz, stereo, 16 bits), after a LIST chunk.
        let seconds = parse_wav_duration(&drop).unwrap();
        assert!((seconds - 54488.0 / 192000.0).abs() < 1e-9, "{seconds}");
    }

    #[test]
    fn should_find_no_wav_duration_when_header_is_wrong_or_cut() {
        let drop = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("sounds/drop4.wav")).unwrap();
        assert_eq!(parse_wav_duration(b"not a sound"), None);
        assert_eq!(parse_wav_duration(&drop[..20]), None);
        let mut no_rate = drop.clone();
        no_rate[28..32].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(parse_wav_duration(&no_rate), None);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn should_refuse_formats_the_player_cannot_play_when_not_on_macos() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            import(dir.path(), "ding.m4a", b"x", ok_duration(0.4)),
            Err(ImportError::UnsupportedFormat)
        );
    }

    #[test]
    fn should_read_the_duration_from_afinfo_output() {
        let out = "File:           pop.wav\nFile type ID:   WAVE\n\
                   estimated duration: 0.188188 sec\naudio bytes: 36132\n";
        assert_eq!(parse_afinfo_duration(out), Some(0.188188));
        assert_eq!(parse_afinfo_duration("File: x\n"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn should_measure_a_real_sound_with_afinfo_when_running_on_macos() {
        let drop = Path::new(env!("CARGO_MANIFEST_DIR")).join("sounds/drop2.wav");
        let seconds = afinfo_duration(&drop).unwrap();
        assert!(seconds > 0.1 && seconds < 0.5, "{seconds}");
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("fake.wav");
        std::fs::write(&text, b"not a sound").unwrap();
        assert!(afinfo_duration(&text).is_err());
    }

    #[test]
    fn should_decode_percent_escapes_when_reading_the_file_name_header() {
        assert_eq!(percent_decode("son%20r%C3%A9ussi.m4a"), "son réussi.m4a");
        assert_eq!(percent_decode("plain.wav"), "plain.wav");
        assert_eq!(percent_decode("bad%2"), "bad%2");
        assert_eq!(percent_decode("bad%zz.wav"), "bad%zz.wav");
    }
}
