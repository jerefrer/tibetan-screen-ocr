#!/usr/bin/env bash
# Install the app from its .deb as a user would, then check where the files landed, that the installed
# server starts the way the app starts it (from the resource folder, with it on LD_LIBRARY_PATH) and
# answers, and that the app is still running 20 s after it starts, with no model (first-run window) and
# with one (tray only), under a virtual X server and a session bus. Placeholder model files are enough:
# the engine only starts on the first capture. Run scripts/check-linux-server.sh first: it leaves the
# tiny model.
#
# Usage: scripts/check-linux-install.sh <package.deb>
set -uo pipefail

deb="$(realpath "$1")"
tmp="${RUNNER_TEMP:-${TMPDIR:-/tmp}}"
sudo apt-get install -y "$deb"
pkg="$(dpkg-deb -f "$deb" Package)"
dpkg -L "$pkg"

server="$(dpkg -L "$pkg" | grep -m1 '/llama-server$')"
res="$(dirname "$(dpkg -L "$pkg" | grep -m1 'libggml-base\.so')")"
app="$(dpkg -L "$pkg" | grep '^/usr/bin/' | grep -v '/llama-server$' | head -n 1)"
echo "server: $server, resources: $res, app: $app"
ls -l "$res"
failed=0

# The server as the app starts it: working directory and library path set to the resources.
log="$tmp/installed-server.log"
(cd "$res" && LD_LIBRARY_PATH="$res" exec "$server" -m "$tmp/tiny.gguf" --host 127.0.0.1 --port 8094 -c 256 -t 2 > "$log" 2>&1) &
pid=$!
ok=0
for _ in $(seq 150); do
  kill -0 "$pid" 2> /dev/null || break
  if curl -fs --max-time 5 http://127.0.0.1:8094/health > /dev/null 2>&1; then ok=1; break; fi
  sleep 2
done
kill "$pid" 2> /dev/null
echo "--- installed server log"; cat "$log"
if [ "$ok" != 1 ]; then echo "::error::the installed server did not become ready"; failed=1; fi
# The server does not log its backend choice (as on Windows), but without a CPU backend it cannot load a
# model: answering /health is the proof that it found them in the resource folder.

models="$HOME/.local/share/tibetan-screen-ocr/models"
for case in "no model" "model"; do
  if [ "$case" = model ]; then
    mkdir -p "$models"
    echo x > "$models/placeholder-Q4_K_M.gguf"
    echo x > "$models/placeholder-mmproj-f16.gguf"
  fi
  out="$tmp/smoke-out.txt"
  dbus-run-session -- xvfb-run -a "$app" > "$out" 2>&1 &
  pid=$!
  sleep 20
  if kill -0 "$pid" 2> /dev/null; then
    echo "$case: still running after 20 s"
    pkill -f "$app"
    kill "$pid" 2> /dev/null
    sleep 2
  else
    wait "$pid"
    echo "::error::$case: the app exited with code $?"
    failed=1
  fi
  echo "--- output"; cat "$out"
done
echo "--- app.log"; cat "$HOME/.cache/tibetan-screen-ocr/app.log" 2> /dev/null
exit "$failed"
