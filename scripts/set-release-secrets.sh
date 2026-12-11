#!/usr/bin/env bash
# Set the GitHub Actions secrets the release workflow needs (run once, from your own Mac).
#
# Usage: scripts/set-release-secrets.sh <cert.p12> <AuthKey_XXXX.p8> <key-id> <issuer-id>
#
# Needs the GitHub CLI logged in with access to the repository. Values are passed to `gh secret set`
# on stdin and are never printed. The Tauri updater key and its password are read from
# ~/.tauri/tibetan-screen-ocr.key and ~/.tauri/tibetan-screen-ocr.key.password.
set -euo pipefail

if [ "$#" -ne 4 ]; then
  echo "usage: $0 <cert.p12> <AuthKey_XXXX.p8> <key-id> <issuer-id>" >&2
  exit 2
fi
p12="$1"
p8="$2"
key_id="$3"
issuer="$4"

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"  # gh targets the repository of the current directory
tauri_key="$HOME/.tauri/tibetan-screen-ocr.key"
tauri_key_password="$HOME/.tauri/tibetan-screen-ocr.key.password"

for f in "$p12" "$p8" "$tauri_key" "$tauri_key_password" "$root/src-tauri/tauri.conf.json"; do
  [ -f "$f" ] || { echo "error: $f not found" >&2; exit 1; }
done

identity="$(sed -n 's/.*"signingIdentity": *"\([^"]*\)".*/\1/p' "$root/src-tauri/tauri.conf.json")"
[ -n "$identity" ] || { echo "error: no signingIdentity in tauri.conf.json" >&2; exit 1; }

IFS= read -r -s -p "Password of $(basename "$p12"): " p12_password
echo

set_secret() {
  gh secret set "$1" > /dev/null
  echo "set $1"
}

base64 < "$p12" | tr -d '\n' | set_secret APPLE_CERTIFICATE
printf '%s' "$p12_password" | set_secret APPLE_CERTIFICATE_PASSWORD
printf '%s' "$identity" | set_secret APPLE_SIGNING_IDENTITY
printf '%s' "$issuer" | set_secret APPLE_API_ISSUER
printf '%s' "$key_id" | set_secret APPLE_API_KEY
set_secret APPLE_API_KEY_P8 < "$p8"
set_secret TAURI_SIGNING_PRIVATE_KEY < "$tauri_key"
tr -d '\r\n' < "$tauri_key_password" | set_secret TAURI_SIGNING_PRIVATE_KEY_PASSWORD

unset p12_password
echo "Done: eight secrets set."
