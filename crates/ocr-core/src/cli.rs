//! Command line: `tibetan-screen-ocr ocr [options] <image>...`.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;

use crate::engine::{Engine, EngineConfig, EngineError, ModelFiles, kill_live_servers, locate_server};
use crate::models::{models_root, resolve_model_dir};
use crate::preprocess::{PrepInfo, encode_png, prepare_bands};
use crate::text::{OutputOptions, clean_strips, format_output, without_repeated_line};

const APP_DIR: &str = "tibetan-screen-ocr";

#[derive(Parser)]
#[command(name = "tibetan-screen-ocr", version, about = "Local OCR for Tibetan text in images")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Read the Tibetan text in image files and print it.
    Ocr(OcrArgs),
}

#[derive(Args)]
struct OcrArgs {
    /// Print Extended Wylie instead of Tibetan Unicode.
    #[arg(long)]
    wylie: bool,
    /// Join each image's lines into one.
    #[arg(long)]
    join_lines: bool,
    /// Output format.
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// Folder holding the text model and the vision encoder (*mmproj*) .gguf files.
    #[arg(long, env = "TSO_MODEL_DIR")]
    model_dir: Option<PathBuf>,
    /// Text model file; overrides --model-dir.
    #[arg(long, requires = "mmproj")]
    model: Option<PathBuf>,
    /// Vision encoder file; overrides --model-dir.
    #[arg(long, requires = "model")]
    mmproj: Option<PathBuf>,
    /// Images to read (PNG).
    #[arg(required = true)]
    images: Vec<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Format {
    Text,
    Json,
}

/// One PNG per encoder strip with its number of ink lines, and the first strip's preprocessing report.
type Prepared = (Vec<(Vec<u8>, usize)>, PrepInfo);

#[derive(Serialize)]
struct FileResult {
    path: String,
    stem: String,
    text: Option<String>,
    error: Option<String>,
    seconds: f64,
    prep: Option<PrepInfo>,
}

#[derive(Serialize)]
struct JsonReport {
    load_seconds: f64,
    files: Vec<FileResult>,
}

pub fn run<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            return ExitCode::from(e.exit_code() as u8);
        }
    };
    match cli.command {
        Commands::Ocr(args) => ocr(args),
    }
}

fn app_dir(base: Option<PathBuf>) -> PathBuf {
    base.unwrap_or_else(std::env::temp_dir).join(APP_DIR)
}

/// Where the engine's log goes (shared by the CLI and the tray app).
pub fn log_path() -> PathBuf {
    app_dir(dirs::cache_dir()).join("llama-server.log")
}

fn model_files(args: &OcrArgs) -> Result<ModelFiles, String> {
    if let (Some(text), Some(mmproj)) = (&args.model, &args.mmproj) {
        return Ok(ModelFiles {
            text: text.clone(),
            mmproj: mmproj.clone(),
        });
    }
    let dir = args
        .model_dir
        .clone()
        .unwrap_or_else(|| resolve_model_dir(&models_root()));
    ModelFiles::from_dir(&dir).map_err(|e| e.to_string())
}

fn start_engine(args: &OcrArgs) -> Result<Engine, String> {
    let server = locate_server().map_err(|e| e.to_string())?;
    let model = model_files(args)?;
    Engine::start(EngineConfig::new(server, model, log_path())).map_err(|e| e.to_string())
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn ocr(args: OcrArgs) -> ExitCode {
    // Ctrl-C, SIGTERM (e.g. a script's timeout) or SIGHUP would otherwise leave the server running.
    let _ = ctrlc::set_handler(|| {
        kill_live_servers();
        std::process::exit(130);
    });
    let opts = OutputOptions {
        wylie: args.wylie,
        join_lines: args.join_lines,
    };
    // Decode and preprocess everything first: the engine starts only if there is something to read.
    let prepared: Vec<Result<Prepared, String>> = args
        .images
        .iter()
        .map(|p| {
            let img = image::open(p).map_err(|e| e.to_string())?;
            let bands = prepare_bands(&img);
            let info = bands[0].1.clone();
            Ok((bands.iter().map(|(out, i)| (encode_png(out), i.lines)).collect(), info))
        })
        .collect();

    let mut engine = None;
    let mut load_seconds = 0.0;
    if prepared.iter().any(Result::is_ok) {
        let started = Instant::now();
        match start_engine(&args) {
            Ok(e) => engine = Some(e),
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        }
        load_seconds = started.elapsed().as_secs_f64();
    }

    let mut failed = false;
    let mut printed_blocks = 0;
    let mut results = Vec::new();
    let stdout = std::io::stdout();
    for (path, prep) in args.images.iter().zip(prepared) {
        let started = Instant::now();
        let mut result = FileResult {
            path: path.display().to_string(),
            stem: stem_of(path),
            text: None,
            error: None,
            seconds: 0.0,
            prep: None,
        };
        match prep {
            Err(e) => result.error = Some(e),
            Ok((pngs, info)) => {
                result.prep = Some(info);
                let engine = engine.as_mut().expect("engine started when an image decoded");
                let read: Result<Vec<String>, EngineError> = pngs
                    .iter()
                    .map(|(png, lines)| {
                        let raw = engine.ocr_png(png)?;
                        Ok(without_repeated_line(&raw, *lines).to_owned())
                    })
                    .collect();
                match read {
                    Ok(raws) => result.text = clean_strips(&raws).map(|t| format_output(&t, opts)),
                    Err(e) => result.error = Some(format!("{e} (server log: {})", log_path().display())),
                }
            }
        }
        result.seconds = started.elapsed().as_secs_f64();
        if let Some(e) = &result.error {
            failed = true;
            eprintln!("{}: {e}", result.path);
        } else if result.text.is_none() {
            eprintln!("{}: no Tibetan text found", result.path);
        }
        if args.format == Format::Text
            && let Some(text) = &result.text
        {
            let mut out = stdout.lock();
            let sep = if printed_blocks > 0 { "\n" } else { "" };
            let _ = writeln!(out, "{sep}{text}");
            let _ = out.flush();
            printed_blocks += 1;
        }
        results.push(result);
    }
    drop(engine);

    if args.format == Format::Json {
        let report = JsonReport {
            load_seconds,
            files: results,
        };
        println!("{}", serde_json::to_string_pretty(&report).expect("report serializes"));
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
