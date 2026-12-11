#!/usr/bin/env bash
# Build the patched llama-server used as the OCR engine.
#
# Fetches llama.cpp at the pinned commit, applies the sequential image-position
# patch, builds a self-contained llama-server and copies it to
# src-tauri/binaries/llama-server-<target triple>, the sidecar name Tauri expects.
#
# Usage: scripts/build-llama-server.sh [target-triple]   (default: the Rust host triple)
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
pin_dir="$root/third_party/llama.cpp"
commit="$(tr -d '[:space:]' < "$pin_dir/llama.cpp-base-commit.txt")"
patch="$pin_dir/llama.cpp-sequential-image-pos-and-converter.patch"
src="$root/build/llama.cpp"

triple="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
if [ -z "$triple" ]; then
  echo "error: could not determine the target triple (is rustc installed?)" >&2
  exit 1
fi

if [ ! -d "$src/.git" ]; then
  echo "Fetching llama.cpp $commit"
  mkdir -p "$src"
  git -C "$src" init -q
  git -C "$src" fetch -q --depth 1 https://github.com/ggml-org/llama.cpp "$commit"
  git -C "$src" checkout -q FETCH_HEAD
  git -C "$src" apply "$patch"
else
  head="$(git -C "$src" rev-parse HEAD)"
  if [ "$head" != "$commit" ] || ! git -C "$src" apply --reverse --check "$patch" 2>/dev/null; then
    echo "error: $src is not the pinned commit with the patch applied; delete it and rerun" >&2
    exit 1
  fi
fi

cmake_args=(
  -DCMAKE_BUILD_TYPE=Release
  -DBUILD_SHARED_LIBS=OFF
  -DLLAMA_OPENSSL=OFF
  -DLLAMA_USE_PREBUILT_UI=OFF
  -DLLAMA_BUILD_TESTS=OFF
  -DLLAMA_BUILD_EXAMPLES=OFF
)
case "$triple" in
  aarch64-apple-darwin) cmake_args+=(-DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON) ;;
  *) cmake_args+=(-DGGML_METAL=OFF) ;;
esac

build="$src/build-$triple"
cmake -S "$src" -B "$build" "${cmake_args[@]}"
cmake --build "$build" --config Release --target llama-server -j

exe=""
case "$triple" in *windows*) exe=".exe" ;; esac
out_dir="$root/src-tauri/binaries"
mkdir -p "$out_dir"
built="$build/bin/llama-server$exe"
[ -f "$built" ] || built="$build/bin/Release/llama-server$exe"
cp "$built" "$out_dir/llama-server-$triple$exe"
echo "Built $out_dir/llama-server-$triple$exe"
