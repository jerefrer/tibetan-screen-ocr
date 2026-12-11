use std::process::ExitCode;

fn main() -> ExitCode {
    ocr_core::cli::run(std::env::args_os())
}
