//! The OCR engine: a patched `llama-server` started on demand, bound to 127.0.0.1 with a per-launch
//! API key, and the client that sends it one image at a time.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};
use ureq::Agent;

/// Context size validated by the spike; also the DRY penalty window.
pub const CONTEXT_SIZE: u32 = 8192;
const PROMPT_TEXT: &str = "Extract all Tibetan text. Preserve line breaks.";
const FALLBACK_MEDIA_MARKER: &str = "<__media__>";
const LOG_TAIL_LINES: usize = 20;
const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Move `path` to `<name>.1` (replacing an older one) when it is larger than `max_bytes`.
/// A missing file is fine.
pub fn rotate_log(path: &Path, max_bytes: u64) -> std::io::Result<()> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > max_bytes => {
            let mut rotated = path.as_os_str().to_owned();
            rotated.push(".1");
            std::fs::rename(path, rotated)
        }
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("OCR server not found; run scripts/build-llama-server.sh or set TSO_LLAMA_SERVER (tried: {})", list_paths(.0))]
    ServerNotFound(Vec<PathBuf>),
    #[error("{0}")]
    Model(String),
    #[error("could not start the OCR server: {0}")]
    Spawn(std::io::Error),
    #[error("the OCR server exited ({status}); last log lines:\n{log_tail}")]
    ExitedEarly { status: String, log_tail: String },
    #[error("the OCR server did not become ready in time; last log lines:\n{log_tail}")]
    HealthTimeout { log_tail: String },
    #[error("OCR request failed: {0}")]
    Http(String),
    #[error("unexpected answer from the OCR server: {0}")]
    BadResponse(String),
}

fn list_paths(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The two GGUF files the engine needs.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelFiles {
    pub text: PathBuf,
    pub mmproj: PathBuf,
}

impl ModelFiles {
    /// Find the text model and the vision encoder (`*mmproj*`) among the `.gguf` files of `dir`.
    pub fn from_dir(dir: &Path) -> Result<ModelFiles, EngineError> {
        let entries = std::fs::read_dir(dir)
            .map_err(|e| EngineError::Model(format!("cannot read the model folder {}: {e}", dir.display())))?;
        let mut ggufs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gguf")))
            .collect();
        ggufs.sort();
        let is_mmproj = |p: &PathBuf| p.file_name().is_some_and(|n| n.to_string_lossy().contains("mmproj"));
        let (mmprojs, texts): (Vec<PathBuf>, Vec<PathBuf>) = ggufs.into_iter().partition(is_mmproj);
        let names = |v: &[PathBuf]| {
            v.iter()
                .filter_map(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        match (texts.as_slice(), mmprojs.as_slice()) {
            ([text], [mmproj]) => Ok(ModelFiles {
                text: text.clone(),
                mmproj: mmproj.clone(),
            }),
            _ => Err(EngineError::Model(format!(
                "the model folder {} must hold exactly one text model and one *mmproj* .gguf file \
                 (found text models: {:?}, vision encoders: {:?})",
                dir.display(),
                names(&texts),
                names(&mmprojs)
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub server: PathBuf,
    pub model: ModelFiles,
    pub gpu_layers: u32,
    pub log_path: PathBuf,
    pub health_timeout: Duration,
    pub request_timeout: Duration,
    /// Where the server's shared libraries and CPU backends are, when that is not next to the server (a
    /// Linux package puts the sidecar in `/usr/bin` and its resources elsewhere). The server starts there:
    /// ggml looks for its backends in its own folder, then in the working directory.
    pub backend_dir: Option<PathBuf>,
}

impl EngineConfig {
    pub fn new(server: PathBuf, model: ModelFiles, log_path: PathBuf) -> EngineConfig {
        EngineConfig {
            server,
            model,
            gpu_layers: default_gpu_layers(),
            log_path,
            health_timeout: Duration::from_secs(60),
            request_timeout: Duration::from_secs(120),
            backend_dir: None,
        }
    }
}

/// `TSO_GPU_LAYERS` if set, else all layers on Apple Silicon (Metal) and none elsewhere.
pub fn default_gpu_layers() -> u32 {
    if let Some(n) = std::env::var("TSO_GPU_LAYERS").ok().and_then(|v| v.trim().parse().ok()) {
        return n;
    }
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        99
    } else {
        0
    }
}

/// First candidate that is a file.
pub fn locate_server_in(candidates: &[PathBuf]) -> Result<PathBuf, EngineError> {
    candidates
        .iter()
        .find(|p| p.is_file())
        .cloned()
        .ok_or_else(|| EngineError::ServerNotFound(candidates.to_vec()))
}

/// Where the server may be, in order of preference; only `TSO_LLAMA_SERVER` when it is set.
pub fn server_candidates() -> Vec<PathBuf> {
    let exe = std::env::consts::EXE_SUFFIX;
    // An explicit choice is the only candidate, so a wrong path is reported instead of silently replaced.
    if let Some(p) = std::env::var_os("TSO_LLAMA_SERVER") {
        return vec![PathBuf::from(p)];
    }
    let mut candidates = Vec::new();
    // Tauri bundles put sidecars next to the app executable, without the triple suffix.
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join(format!("llama-server{exe}")));
    }
    if cfg!(debug_assertions) {
        let triple = env!("TSO_TARGET_TRIPLE");
        candidates.push(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../src-tauri/binaries/llama-server-{triple}{exe}")),
        );
    }
    candidates
}

pub fn locate_server() -> Result<PathBuf, EngineError> {
    locate_server_in(&server_candidates())
}

/// Command-line arguments for `llama-server`.
/// The key travels in a file, not as an argument: arguments show in `ps` to every user of the machine.
pub fn server_args(cfg: &EngineConfig, port: u16, api_key_file: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "-m".into(),
        cfg.model.text.clone().into(),
        "--mmproj".into(),
        cfg.model.mmproj.clone().into(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string().into(),
        "--api-key-file".into(),
        api_key_file.into(),
        "-np".into(),
        "1".into(),
        "-c".into(),
        CONTEXT_SIZE.to_string().into(),
        "-ngl".into(),
        cfg.gpu_layers.to_string().into(),
        "--no-warmup".into(),
    ];
    if cfg.gpu_layers == 0 {
        args.push("--no-mmproj-offload".into());
    }
    args
}

/// Names among `keys` that llama.cpp would read as its own settings (`LLAMA_ARG_*`, `LLAMA_API_KEY`...).
pub fn inherited_llama_vars<I: IntoIterator<Item = OsString>>(keys: I) -> Vec<OsString> {
    keys.into_iter()
        .filter(|k| k.to_string_lossy().starts_with("LLAMA_"))
        .collect()
}

/// The server process, isolated from the user's own llama.cpp settings: inherited `LLAMA_*` variables
/// are removed (an `LLAMA_API_KEY` would add a second, known key) and the user-level `config.ini` is
/// looked up in the app's folder instead of `~/.config/llama.cpp` (`%APPDATA%` on Windows).
pub fn server_command(cfg: &EngineConfig, port: u16, api_key_file: &Path) -> Command {
    let mut cmd = Command::new(&cfg.server);
    cmd.args(server_args(cfg, port, api_key_file))
        .env("MTMD_SEQUENTIAL_IMAGE_POS", "1");
    for key in inherited_llama_vars(std::env::vars_os().map(|(k, _)| k)) {
        cmd.env_remove(key);
    }
    // The patched server polls this and exits when its parent is gone (see
    // third_party/llama.cpp/llama.cpp-parent-watch.patch).
    cmd.env("TSO_PARENT_PID", std::process::id().to_string());
    if let Some(app_dir) = cfg.log_path.parent() {
        cmd.env(if cfg!(windows) { "APPDATA" } else { "XDG_CONFIG_HOME" }, app_dir);
    }
    if let Some(dir) = &cfg.backend_dir {
        cmd.current_dir(dir);
        // The server's own shared libraries (libllama, libggml) are looked up beside the server first, then
        // here: a packaged sidecar sits in another folder than its resources.
        #[cfg(target_os = "linux")]
        {
            let mut paths = vec![dir.clone()];
            paths.extend(
                std::env::var_os("LD_LIBRARY_PATH")
                    .iter()
                    .flat_map(std::env::split_paths),
            );
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("LD_LIBRARY_PATH", joined);
            }
        }
    }
    // A console program started by a GUI app would open a console window of its own.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Windows has no parent-death signal, and the patched server's parent watch is Unix-only: put the server
/// in a job object that kills its processes when closed. Its one handle is never closed, so the system
/// closes it when this process ends, however it ends.
#[cfg(windows)]
fn end_with_this_process(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    // The job's handle, as an address: one job for every server this process starts.
    static JOB: OnceLock<usize> = OnceLock::new();
    let job = *JOB.get_or_init(|| {
        // SAFETY: an unnamed job with default security, and a zeroed limits structure with one flag set.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return 0;
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            job as usize
        }
    });
    if job != 0 {
        // SAFETY: both handles are live: the job's is never closed, the child's is held by `child`.
        unsafe {
            AssignProcessToJobObject(job as _, child.as_raw_handle() as _);
        }
    }
}

/// Request body for `/completion`, with the decoding settings the spike validated.
pub fn completion_body(media_marker: &str, png: &[u8]) -> Value {
    json!({
        "prompt": {
            "prompt_string": format!("<|begin_of_sentence|>User: {media_marker}{PROMPT_TEXT}\nAssistant:\n"),
            "multimodal_data": [base64::engine::general_purpose::STANDARD.encode(png)],
        },
        "temperature": 0.0,
        "n_predict": 2048,
        "cache_prompt": false,
        "dry_multiplier": 0.8,
        "dry_base": 1.75,
        "dry_allowed_length": 12,
        "dry_penalty_last_n": CONTEXT_SIZE,
        "dry_sequence_breakers": ["\u{0001}"],
    })
}

/// PIDs of the servers this process started and has not stopped yet.
static LIVE_SERVERS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Kill every server this process started. For signal handlers: a process ended by a signal does not
/// run destructors, and the server would otherwise keep its memory and port.
pub fn kill_live_servers() {
    let pids = LIVE_SERVERS.lock().map(|v| v.clone()).unwrap_or_default();
    for pid in pids {
        let pid = pid.to_string();
        let _ = if cfg!(windows) {
            Command::new("taskkill").args(["/F", "/T", "/PID", &pid]).status()
        } else {
            Command::new("kill").args(["-9", &pid]).status()
        };
    }
}

/// A running engine. Dropping it stops the server.
pub struct Engine {
    child: Child,
    port: u16,
    api_key: String,
    /// Read by the server at startup; owned here so it is removed when the engine stops.
    _key_file: tempfile::TempPath,
    media_marker: String,
    agent: Agent,
}

fn free_loopback_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

fn random_key() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the OS random source is available");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Write `key` to a new private file (mode 0600 on Unix) for `--api-key-file`: llama.cpp reads one key per
/// line and skips empty lines and lines starting with `#`. The file is removed when the result is dropped.
fn write_key_file(key: &str) -> std::io::Result<tempfile::TempPath> {
    use std::io::Write;
    let mut file = tempfile::Builder::new().prefix("tso-key-").tempfile()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file().set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    writeln!(file, "{key}")?;
    Ok(file.into_temp_path())
}

fn log_tail(path: &Path) -> String {
    let Ok(file) = File::open(path) else {
        return format!("(no log at {})", path.display());
    };
    let lines: Vec<String> = BufReader::new(file).lines().map_while(Result::ok).collect();
    let tail = lines[lines.len().saturating_sub(LOG_TAIL_LINES)..].join("\n");
    format!("{tail}\n(full log: {})", path.display())
}

fn agent(timeout: Duration) -> Agent {
    Agent::config_builder()
        .proxy(None) // loopback only: never route through an HTTP proxy from the environment
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .build()
        .into()
}

impl Engine {
    pub fn start(cfg: EngineConfig) -> Result<Engine, EngineError> {
        if let Some(dir) = cfg.log_path.parent() {
            std::fs::create_dir_all(dir).map_err(EngineError::Spawn)?;
        }
        // A log that cannot be rotated only grows; it must not keep the engine from starting.
        let _ = rotate_log(&cfg.log_path, MAX_LOG_BYTES);
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&cfg.log_path)
            .map_err(EngineError::Spawn)?;
        let port = free_loopback_port().map_err(EngineError::Spawn)?;
        let api_key = random_key();
        let key_file = write_key_file(&api_key).map_err(EngineError::Spawn)?;
        let child = server_command(&cfg, port, &key_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .map_err(EngineError::Spawn)?;
        #[cfg(windows)]
        end_with_this_process(&child);
        if let Ok(mut live) = LIVE_SERVERS.lock() {
            live.push(child.id());
        }
        let mut engine = Engine {
            child,
            port,
            api_key,
            _key_file: key_file,
            media_marker: FALLBACK_MEDIA_MARKER.to_owned(),
            agent: agent(cfg.request_timeout),
        };
        engine.wait_until_ready(&cfg)?;
        engine.media_marker = engine.read_media_marker()?;
        Ok(engine)
    }

    fn wait_until_ready(&mut self, cfg: &EngineConfig) -> Result<(), EngineError> {
        let probe = agent(Duration::from_secs(2));
        let deadline = Instant::now() + cfg.health_timeout;
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Err(EngineError::ExitedEarly {
                    status: status.to_string(),
                    log_tail: log_tail(&cfg.log_path),
                });
            }
            if let Ok(resp) = probe.get(format!("{}/health", self.base_url())).call()
                && resp.status() == 200
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(EngineError::HealthTimeout {
                    log_tail: log_tail(&cfg.log_path),
                });
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn read_media_marker(&self) -> Result<String, EngineError> {
        let mut resp = self
            .agent
            .get(format!("{}/props", self.base_url()))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .call()
            .map_err(|e| EngineError::Http(e.to_string()))?;
        if resp.status() != 200 {
            return Err(EngineError::Http(format!("/props answered {}", resp.status())));
        }
        let props: Value = resp
            .body_mut()
            .read_json()
            .map_err(|e| EngineError::BadResponse(e.to_string()))?;
        Ok(props["media_marker"]
            .as_str()
            .unwrap_or(FALLBACK_MEDIA_MARKER)
            .to_owned())
    }

    /// OCR one PNG; returns the model's raw answer.
    pub fn ocr_png(&mut self, png: &[u8]) -> Result<String, EngineError> {
        if let Ok(Some(status)) = self.child.try_wait() {
            return Err(EngineError::Http(format!(
                "the OCR server is no longer running ({status})"
            )));
        }
        let mut resp = self
            .agent
            .post(format!("{}/completion", self.base_url()))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .send_json(completion_body(&self.media_marker, png))
            .map_err(|e| EngineError::Http(e.to_string()))?;
        let status = resp.status();
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| EngineError::Http(e.to_string()))?;
        if status != 200 {
            return Err(EngineError::Http(format!("server answered {status}: {body}")));
        }
        let value: Value = serde_json::from_str(&body).map_err(|e| EngineError::BadResponse(e.to_string()))?;
        value["content"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| EngineError::BadResponse(format!("no `content` in {body}")))
    }

    /// False once the server process has exited.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn stop(self) {}
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Ok(mut live) = LIVE_SERVERS.lock() {
            live.retain(|&pid| pid != self.child.id());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    fn cfg(gpu_layers: u32) -> EngineConfig {
        EngineConfig {
            server: PathBuf::from("/bin/llama-server"),
            model: ModelFiles {
                text: PathBuf::from("/m/text.gguf"),
                mmproj: PathBuf::from("/m/mmproj.gguf"),
            },
            gpu_layers,
            log_path: PathBuf::from("/tmp/log"),
            health_timeout: Duration::from_secs(1),
            request_timeout: Duration::from_secs(1),
            backend_dir: None,
        }
    }

    /// The value following `flag` in `args`.
    fn value_of<'a>(args: &'a [OsString], flag: &str) -> Option<&'a OsString> {
        args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1))
    }

    #[test]
    fn should_start_the_server_in_the_backend_dir_when_one_is_set() {
        let mut c = cfg(99);
        assert_eq!(server_command(&c, 1, Path::new("k")).get_current_dir(), None);
        c.backend_dir = Some(PathBuf::from("/opt/app/lib"));
        let cmd = server_command(&c, 1, Path::new("k"));
        assert_eq!(cmd.get_current_dir(), Some(Path::new("/opt/app/lib")));
    }

    #[test]
    fn should_bind_server_to_loopback_only() {
        let args = server_args(&cfg(99), 8091, Path::new("k"));
        assert_eq!(value_of(&args, "--host").unwrap(), "127.0.0.1");
        assert!(!args.iter().any(|a| a == "0.0.0.0"));
    }

    #[test]
    fn should_pass_the_key_file_when_starting_the_server() {
        let args = server_args(&cfg(99), 8091, Path::new("/run/key"));
        assert_eq!(value_of(&args, "--api-key-file").unwrap(), "/run/key");
        assert!(!args.iter().any(|a| a == "--api-key"));
    }

    #[test]
    fn should_not_put_the_key_on_the_command_line_when_starting_the_server() {
        let key_file = write_key_file("s3cr3t-key").unwrap();
        let cmd = server_command(&cfg(99), 8091, &key_file);
        assert!(!cmd.get_args().any(|a| a.to_string_lossy().contains("s3cr3t-key")));
    }

    #[test]
    fn should_write_the_key_on_its_own_line_when_writing_the_key_file() {
        let key_file = write_key_file("abc").unwrap();
        assert_eq!(std::fs::read_to_string(&key_file).unwrap(), "abc\n");
    }

    #[cfg(unix)]
    #[test]
    fn should_make_the_key_file_private_when_writing_it() {
        use std::os::unix::fs::PermissionsExt;
        let key_file = write_key_file("abc").unwrap();
        let mode = std::fs::metadata(&key_file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn should_remove_the_key_file_when_it_is_dropped() {
        let key_file = write_key_file("abc").unwrap();
        let path = key_file.to_path_buf();
        drop(key_file);
        assert!(!path.exists());
    }

    #[test]
    fn should_pass_port_and_single_slot_when_building_server_args() {
        let args = server_args(&cfg(99), 8091, Path::new("k"));
        assert_eq!(value_of(&args, "--port").unwrap(), "8091");
        assert_eq!(value_of(&args, "-np").unwrap(), "1");
        assert_eq!(value_of(&args, "-c").unwrap(), "8192");
        assert!(args.iter().any(|a| a == "--no-warmup"));
    }

    #[test]
    fn should_disable_mmproj_offload_only_without_gpu() {
        let cpu = server_args(&cfg(0), 1, Path::new("k"));
        assert!(cpu.iter().any(|a| a == "--no-mmproj-offload"));
        assert_eq!(value_of(&cpu, "-ngl").unwrap(), "0");
        let gpu = server_args(&cfg(99), 1, Path::new("k"));
        assert!(!gpu.iter().any(|a| a == "--no-mmproj-offload"));
        assert_eq!(value_of(&gpu, "-ngl").unwrap(), "99");
    }

    #[test]
    fn should_keep_paths_with_spaces_as_single_arguments() {
        let mut c = cfg(99);
        c.model.text = PathBuf::from("/tmp/Application Support/ས་བོན/m.gguf");
        c.model.mmproj = PathBuf::from("/tmp/Application Support/ས་བོན/mmproj.gguf");
        let args = server_args(&c, 1, Path::new("k"));
        assert_eq!(value_of(&args, "-m").unwrap(), "/tmp/Application Support/ས་བོན/m.gguf");
        assert_eq!(
            value_of(&args, "--mmproj").unwrap(),
            "/tmp/Application Support/ས་བོན/mmproj.gguf"
        );
    }

    #[test]
    fn should_build_prompt_with_media_marker() {
        let body = completion_body("<__abc__>", b"x");
        assert_eq!(
            body["prompt"]["prompt_string"],
            "<|begin_of_sentence|>User: <__abc__>Extract all Tibetan text. Preserve line breaks.\nAssistant:\n"
        );
    }

    #[test]
    fn should_send_png_as_base64() {
        assert_eq!(completion_body("m", b"x")["prompt"]["multimodal_data"][0], "eA==");
    }

    #[test]
    fn should_use_spike_decoding_settings() {
        let b = completion_body("m", b"x");
        assert_eq!(b["temperature"], 0.0);
        assert_eq!(b["n_predict"], 2048);
        assert_eq!(b["cache_prompt"], false);
        assert_eq!(b["dry_multiplier"], 0.8);
        assert_eq!(b["dry_base"], 1.75);
        assert_eq!(b["dry_allowed_length"], 12);
        assert_eq!(b["dry_penalty_last_n"], 8192);
        assert_eq!(b["dry_sequence_breakers"], json!(["\u{0001}"]));
    }

    fn touch(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, b"").unwrap();
        p
    }

    #[test]
    fn should_find_text_and_mmproj_in_model_dir() {
        let dir = tempfile::tempdir().unwrap();
        let text = touch(dir.path(), "a-Q4_K_M.gguf");
        let mmproj = touch(dir.path(), "a-mmproj-f16.gguf");
        touch(dir.path(), "NOTICE");
        assert_eq!(ModelFiles::from_dir(dir.path()).unwrap(), ModelFiles { text, mmproj });
    }

    #[test]
    fn should_refuse_model_dir_with_two_text_models() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "a-Q4_K_M.gguf");
        touch(dir.path(), "a-Q8_0.gguf");
        touch(dir.path(), "a-mmproj-f16.gguf");
        let Err(EngineError::Model(msg)) = ModelFiles::from_dir(dir.path()) else {
            panic!("expected a model error")
        };
        assert!(msg.contains("a-Q4_K_M.gguf") && msg.contains("a-Q8_0.gguf"), "{msg}");
    }

    #[test]
    fn should_refuse_model_dir_without_mmproj() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "a-Q4_K_M.gguf");
        assert!(matches!(ModelFiles::from_dir(dir.path()), Err(EngineError::Model(_))));
    }

    #[test]
    fn should_refuse_missing_model_dir() {
        assert!(matches!(
            ModelFiles::from_dir(Path::new("/nonexistent/models")),
            Err(EngineError::Model(_))
        ));
    }

    #[test]
    fn should_list_tried_paths_when_server_missing() {
        let (a, b) = (PathBuf::from("/nonexistent/a"), PathBuf::from("/nonexistent/b"));
        let Err(EngineError::ServerNotFound(tried)) = locate_server_in(&[a.clone(), b.clone()]) else {
            panic!("expected ServerNotFound")
        };
        assert_eq!(tried, vec![a, b]);
    }

    #[test]
    fn should_pick_first_existing_server_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let b = touch(dir.path(), "b");
        let candidates = [dir.path().join("a"), b.clone(), dir.path().join("c")];
        assert_eq!(locate_server_in(&candidates).unwrap(), b);
    }

    #[test]
    fn should_skip_directories_when_locating_server() {
        let dir = tempfile::tempdir().unwrap();
        assert!(locate_server_in(&[dir.path().to_path_buf()]).is_err());
    }

    #[test]
    fn should_strip_inherited_llama_variables() {
        let keys = [
            "LLAMA_API_KEY",
            "LLAMA_ARG_HOST",
            "PATH",
            "HOME",
            "MTMD_SEQUENTIAL_IMAGE_POS",
        ]
        .map(OsString::from);
        assert_eq!(
            inherited_llama_vars(keys),
            vec![OsString::from("LLAMA_API_KEY"), OsString::from("LLAMA_ARG_HOST")]
        );
    }

    #[test]
    fn should_point_server_config_lookup_at_app_folder() {
        let c = cfg(99);
        let cmd = server_command(&c, 1, Path::new("k"));
        let envs: Vec<_> = cmd.get_envs().collect();
        let config_var = if cfg!(windows) { "APPDATA" } else { "XDG_CONFIG_HOME" };
        let expected = c.log_path.parent().unwrap().as_os_str();
        assert!(envs.contains(&(OsStr::new(config_var), Some(expected))), "{envs:?}");
        assert!(
            envs.contains(&(OsStr::new("MTMD_SEQUENTIAL_IMAGE_POS"), Some(OsStr::new("1")))),
            "{envs:?}"
        );
    }

    #[test]
    fn should_pass_parent_pid_when_building_server_command() {
        let cmd = server_command(&cfg(99), 8091, Path::new("k"));
        let envs: Vec<_> = cmd.get_envs().collect();
        let pid = std::process::id().to_string();
        assert!(
            envs.contains(&(OsStr::new("TSO_PARENT_PID"), Some(OsStr::new(&pid)))),
            "{envs:?}"
        );
    }

    #[test]
    fn should_rotate_log_when_larger_than_limit() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("engine.log");
        std::fs::write(&log, vec![b'a'; 100]).unwrap();
        rotate_log(&log, 50).unwrap();
        assert!(!log.exists());
        assert_eq!(std::fs::read(dir.path().join("engine.log.1")).unwrap().len(), 100);
    }

    #[test]
    fn should_keep_log_when_smaller_than_limit() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("engine.log");
        std::fs::write(&log, b"abc").unwrap();
        rotate_log(&log, 50).unwrap();
        assert!(log.exists());
        rotate_log(&dir.path().join("missing.log"), 50).unwrap();
    }
}
