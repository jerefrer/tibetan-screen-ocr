#!/usr/bin/env bash
# Print the release notes of one version from CHANGELOG.md: the lines under its `## [x.y.z]` heading,
# up to the next version heading, without the blank lines around them.
#
# The release workflow passes them to tauri-action, which puts them in the GitHub release and in
# latest.json, where the app's update window reads them. Fails when the version has no notes, so a
# release cannot go out without them.
#
# Usage: scripts/release-notes.sh 0.3.0 [CHANGELOG.md]
set -euo pipefail

version="${1:?usage: $0 <version> [changelog]}"
changelog="${2:-$(dirname "$0")/../CHANGELOG.md}"

notes="$(awk -v heading="## [$version]" '
  index($0, "## [") == 1 { if (inside) exit; inside = (index($0, heading) == 1); next }
  inside { print }
' "$changelog" | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}')"

if [ -z "$notes" ]; then
  echo "error: no notes for version $version in $changelog" >&2
  exit 1
fi
printf '%s\n' "$notes"
