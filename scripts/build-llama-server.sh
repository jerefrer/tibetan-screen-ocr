#!/usr/bin/env bash
# Build the patched llama-server used as the OCR engine.
#
# Fetches llama.cpp at the pinned commit, applies the sequential image-position
# and parent-watch patches, builds a self-contained llama-server and copies it to
# src-tauri/binaries/llama-server-<target triple>, the sidecar name Tauri expects.
#
# On macOS the binary targets the app's minimum macOS (`minimumSystemVersion` in tauri.conf.json);
# otherwise CMake targets the build machine's version and the server will not start on older ones.
# `universal-apple-darwin` builds both Mac triples and joins them with lipo, for a universal app.
#
# Usage: scripts/build-llama-server.sh [target-triple]   (default: the Rust host triple)
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
pin_dir="$root/third_party/llama.cpp"
commit="$(tr -d '[:space:]' < "$pin_dir/llama.cpp-base-commit.txt")"
patches=(
  "$pin_dir/llama.cpp-sequential-image-pos-and-converter.patch"
  "$pin_dir/llama.cpp-parent-watch.patch"
)
src="$root/build/llama.cpp"

triple="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
if [ -z "$triple" ]; then
  echo "error: could not determine the target triple (is rustc installed?)" >&2
  exit 1
fi

out_dir="$root/src-tauri/binaries"
if [ "$triple" = universal-apple-darwin ]; then
  "$0" aarch64-apple-darwin
  "$0" x86_64-apple-darwin
  lipo -create -output "$out_dir/llama-server-universal-apple-darwin" \
    "$out_dir/llama-server-aarch64-apple-darwin" "$out_dir/llama-server-x86_64-apple-darwin"
  echo "Built $out_dir/llama-server-universal-apple-darwin ($(lipo -archs "$out_dir/llama-server-universal-apple-darwin"))"
  exit 0
fi

if [ ! -d "$src/.git" ]; then
  echo "Fetching llama.cpp $commit"
  mkdir -p "$src"
  git -C "$src" init -q
  git -C "$src" fetch -q --depth 1 https://github.com/ggml-org/llama.cpp "$commit"
  git -C "$src" checkout -q FETCH_HEAD
  for patch in "${patches[@]}"; do git -C "$src" apply "$patch"; done
else
  head="$(git -C "$src" rev-parse HEAD)"
  if [ "$head" != "$commit" ]; then
    echo "error: $src is not the pinned commit; delete it and rerun" >&2
    exit 1
  fi
  for patch in "${patches[@]}"; do
    if ! git -C "$src" apply --reverse --check "$patch" 2>/dev/null; then
      echo "error: $src does not have $(basename "$patch") applied; delete it and rerun" >&2
      exit 1
    fi
  done
fi

cmake_args=(
  -DCMAKE_BUILD_TYPE=Release
  -DBUILD_SHARED_LIBS=OFF
  -DLLAMA_OPENSSL=OFF
  -DLLAMA_USE_PREBUILT_UI=OFF
  -DLLAMA_BUILD_TESTS=OFF
  -DLLAMA_BUILD_EXAMPLES=OFF
  -DGGML_NATIVE=OFF
)
case "$triple" in
  *apple-darwin)
    min_macos="$(sed -n 's/.*"minimumSystemVersion": *"\([0-9.]*\)".*/\1/p' "$root/src-tauri/tauri.conf.json")"
    if [ -z "$min_macos" ]; then
      echo "error: no minimumSystemVersion in src-tauri/tauri.conf.json" >&2
      exit 1
    fi
    cmake_args+=(-DCMAKE_OSX_DEPLOYMENT_TARGET="$min_macos") ;;
esac
case "$triple" in
  # armv8.2-a+dotprod+fp16 is the baseline of every Apple Silicon chip (M1 and later).
  aarch64-apple-darwin)
    cmake_args+=(-DCMAKE_OSX_ARCHITECTURES=arm64 -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON
      -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16) ;;
  # Intel Macs run on the CPU: llama.cpp's Metal backend is built for Apple GPUs. SSE4.2, AVX, AVX2,
  # FMA, F16C and BMI2 are in every Intel Mac from 2013 on (Haswell), the oldest generation that can
  # run the app; they are set explicitly because a build on an Apple Silicon machine is a cross build.
  x86_64-apple-darwin)
    cmake_args+=(-DCMAKE_OSX_ARCHITECTURES=x86_64 -DGGML_METAL=OFF -DGGML_SSE42=ON -DGGML_AVX=ON
      -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON) ;;
  # Windows PCs run on the CPU, and many still in use predate AVX2: one CPU backend is built per
  # processor generation (from plain x86-64 to AVX-512) as a DLL, and the server loads the best one the
  # PC can run. That needs shared libraries, so llama.dll, ggml*.dll, mtmd.dll and the server's own
  # DLLs ship next to the exe. They share one C++ runtime, the DLL one: with a copy linked into each, a
  # file opened by one DLL and read by another fails the runtime's checks and kills the server. The
  # runtime's DLLs ship next to the server too (Microsoft's app-local deployment), so no Visual C++
  # redistributable is needed. OpenMP is off (MSVC's needs one more DLL); ggml's thread pool replaces it.
  x86_64-pc-windows-msvc)
    cmake_args=("${cmake_args[@]/-DBUILD_SHARED_LIBS=OFF/-DBUILD_SHARED_LIBS=ON}")
    cmake_args+=(-DGGML_METAL=OFF -DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DGGML_OPENMP=OFF
      -DCMAKE_POLICY_DEFAULT_CMP0091=NEW -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreadedDLL) ;;
  # Linux PCs run on the CPU too, with the same per-generation CPU backends as Windows, as shared
  # objects. They and the server's own libraries ship as bundle resources; the server finds the libraries
  # through its RPATH ($ORIGIN, for a server run where they are) or the LD_LIBRARY_PATH the app sets, and
  # the backends in its working directory (see EngineConfig::backend_dir). OpenMP is off so that no
  # libgomp is needed; ggml's thread pool replaces it.
  x86_64-unknown-linux-gnu)
    cmake_args=("${cmake_args[@]/-DBUILD_SHARED_LIBS=OFF/-DBUILD_SHARED_LIBS=ON}")
    cmake_args+=(-DGGML_METAL=OFF -DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DGGML_OPENMP=OFF
      -DCMAKE_BUILD_RPATH='$ORIGIN' -DCMAKE_SKIP_INSTALL_RPATH=ON) ;;
  *) cmake_args+=(-DGGML_METAL=OFF) ;;
esac

build="$src/build-$triple"
cmake -S "$src" -B "$build" "${cmake_args[@]}"
# A bare -j starts a compile per file at once: with the 20-odd CPU variants of the Linux build that
# exhausts a runner's memory, so Linux gets one job per core.
jobs=""
case "$triple" in *linux*) jobs="$(nproc)" ;; esac
cmake --build "$build" --config Release --target llama-server -j $jobs

exe=""
case "$triple" in *windows*) exe=".exe" ;; esac
mkdir -p "$out_dir"
built="$build/bin/llama-server$exe"
[ -f "$built" ] || built="$build/bin/Release/llama-server$exe"

# The binary ships inside the app: it may link only against system libraries.
case "$triple" in
  *apple-darwin)
    stray="$(otool -L "$built" | tail -n +2 | awk '{print $1}' | grep -v -e '^/usr/lib/' -e '^/System/Library/' || true)"
    if [ -n "$stray" ]; then
      echo "error: llama-server links against non-system libraries:" >&2
      echo "$stray" >&2
      exit 1
    fi
    ;;
  x86_64-unknown-linux-gnu)
    # Besides the system's own libraries, the server may need only the shared objects built with it.
    stray="$(ldd "$built" | awk '/=>/ {print $3}' | grep -v -e '^/lib' -e '^/usr/lib' -e "^$(dirname "$built")/" || true)"
    if [ -n "$stray" ]; then
      echo "error: llama-server links against libraries outside the system and the build:" >&2
      echo "$stray" >&2
      exit 1
    fi
    ;;
esac

cp "$built" "$out_dir/llama-server-$triple$exe"
echo "Built $out_dir/llama-server-$triple$exe"
case "$triple" in
  *windows*)
    # tauri.windows.conf.json bundles these next to the sidecar, where Windows and ggml look for them.
    bin="$(dirname "$built")"
    cp "$bin"/*.dll "$out_dir/"
    # The C++ runtime DLLs, from the redistributable folder of the Visual Studio that built the server.
    vswhere="$(cygpath "${PROGRAMFILES:-C:\Program Files} (x86)")/Microsoft Visual Studio/Installer/vswhere.exe"
    vs="$(cygpath "$("$vswhere" -latest -property installationPath | tr -d '\r')")"
    crt="$(ls -d "$vs"/VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT | sort -V | tail -n 1)"
    cp "$crt"/*.dll "$out_dir/"
    echo "with $(cd "$bin" && echo *.dll) and, from $crt, $(cd "$crt" && echo *.dll)"
    # Every runtime DLL the server needs must ship with it; DLL names are plain text in import tables.
    needed="$(grep -a -i -o -h -E '(vcruntime|msvcp|concrt|vcomp)[0-9_a-z]*\.dll' "$built" "$bin"/*.dll | tr 'A-Z' 'a-z' | sort -u)"
    for dll in $needed; do
      if [ ! -f "$out_dir/$dll" ]; then
        echo "error: llama-server needs $dll, which is not in $crt" >&2
        exit 1
      fi
    done
    ;;
esac
case "$triple" in
  x86_64-unknown-linux-gnu)
    # tauri.linux.conf.json bundles these as resources: the CPU backends (plain .so files the server loads
    # from its working directory) and the libraries it links against, each under the name it asks for
    # (its soname, e.g. libggml-base.so.1), not the versioned file that name points to.
    bin="$(dirname "$built")"
    rm -f "$out_dir"/*.so "$out_dir"/*.so.*
    for lib in "$bin"/*.so.*; do
      [ -e "$lib" ] || continue
      soname="$(readelf -d "$lib" | sed -n 's/.*Library soname: \[\(.*\)\]/\1/p')"
      cp -L "$lib" "$out_dir/${soname:-$(basename "$lib")}"
    done
    for lib in "$bin"/*.so; do
      [ -L "$lib" ] || cp "$lib" "$out_dir/"
    done
    echo "with $(cd "$out_dir" && echo *.so*)"
    # Every library the server needs must be found next to it now.
    if ldd "$out_dir/llama-server-$triple" | grep 'not found'; then
      echo "error: llama-server needs a library that is not in $out_dir" >&2
      exit 1
    fi
    ;;
esac
