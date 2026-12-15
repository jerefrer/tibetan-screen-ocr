#!/usr/bin/env bash
# Check a freshly built Linux llama-server before it is bundled: list the libraries each file needs, run
# it on a tiny public model natively, then under Intel SDE as a Sandy Bridge (AVX, no AVX2) and a
# Nehalem (no AVX), each of which should load its own CPU backend (checked when the server's log names it). The OCR model stays private: the tiny
# model runs the whole path. Leaves the model at $RUNNER_TEMP/tiny.gguf for later checks.
# The server runs from its own folder, as the app starts it: ggml looks for the backends there.
#
# Usage: scripts/check-linux-server.sh [llama-server]   (default: the x86_64 build in src-tauri/binaries)
set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
server="$(realpath "${1:-$root/src-tauri/binaries/llama-server-x86_64-unknown-linux-gnu}")"
dir="$(dirname "$server")"
tmp="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
model="$tmp/tiny.gguf"

curl -fsSL --retry 3 -o "$model" "https://huggingface.co/ggml-org/models/resolve/main/tinyllamas/stories260K.gguf"
sde_version="10.13.1-2026-07-28"
curl -fsSL --retry 3 -o "$tmp/sde.tar.xz" "https://downloadmirror.intel.com/924984/sde-external-$sde_version-lin.tar.xz"
tar -C "$tmp" -xf "$tmp/sde.tar.xz"
sde="$tmp/sde-external-$sde_version-lin/sde64"

ls -l "$dir"
for f in "$server" "$dir"/*.so*; do
  echo "$(basename "$f"): $(readelf -d "$f" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p' | tr '\n' ' ')"
done
ldd "$server"

# Start the server (with the SDE prefix words in "$@"), ask it for a few tokens, check the backend it
# loaded. Usage: check <port> <expected backend, or empty> [sde and its flags...]
check() {
  local port="$1" backend="$2"
  shift 2
  local log="$tmp/llama-server-$port.log" ok=0 text="" pid
  (cd "$dir" && exec "$@" "$server" -m "$model" --host 127.0.0.1 --port "$port" -c 256 -t 2 > "$log" 2>&1) &
  pid=$!
  for _ in $(seq 300); do
    kill -0 "$pid" 2> /dev/null || break
    if curl -fs --max-time 5 "http://127.0.0.1:$port/health" > /dev/null 2>&1; then
      ok=1
      break
    fi
    sleep 2
  done
  if [ "$ok" = 1 ]; then
    text="$(curl -fs --max-time 600 "http://127.0.0.1:$port/completion" -H 'Content-Type: application/json' \
      -d '{"prompt":"Once upon a time","n_predict":8}' | python3 -c 'import json,sys; print(json.load(sys.stdin)["content"])')"
  fi
  # Under SDE the server is a child of sde64 and outlives it.
  kill "$pid" 2> /dev/null
  pkill -f "$server" 2> /dev/null
  sleep 1
  echo "--- server log ($port)"
  cat "$log"
  if [ "$ok" != 1 ]; then
    echo "::error::the server never became ready or exited early (port $port)"
    return 1
  fi
  if [ -z "$text" ]; then
    echo "::error::the server answered with no text"
    return 1
  fi
  local loaded
  loaded="$(sed -n 's/.*loaded CPU backend from \(.*\)$/\1/p' "$log" | head -n 1)"
  if [ -n "$loaded" ]; then
    loaded="$(basename "$loaded" .so)"
    loaded="${loaded#lib}"
    echo "answered \"$text\" with $loaded"
    if [ -n "$backend" ] && [ "$loaded" != "$backend" ]; then
      echo "::error::expected $backend, loaded $loaded"
      return 1
    fi
  else
    echo "answered \"$text\""
  fi
}

# Only llama.cpp's own files are checked by SDE: the system libraries pick their fast paths from what
# the kernel reports about the real processor, which SDE does not change.
checked=()
for f in "$server" "$dir"/libggml* "$dir"/libllama* "$dir"/libmtmd*; do
  [ -e "$f" ] && checked+=(-chip_check_image "$(realpath "$f")")
done

failed=0
check 8091 "" || failed=1
check 8092 ggml-cpu-sandybridge "$sde" -snb "${checked[@]}" -- || failed=1
check 8093 ggml-cpu-sse42 "$sde" -nhm "${checked[@]}" -- || failed=1
exit "$failed"
