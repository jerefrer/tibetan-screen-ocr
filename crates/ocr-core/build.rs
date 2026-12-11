// Exposes the target triple so a debug build can find src-tauri/binaries/llama-server-<triple>.
fn main() {
    let target = std::env::var("TARGET").expect("Cargo sets TARGET for build scripts");
    println!("cargo:rustc-env=TSO_TARGET_TRIPLE={target}");
}
