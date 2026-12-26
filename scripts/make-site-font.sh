#!/bin/sh
# Reduce Jomolhari to the Tibetan characters of the website: ui/fonts/jomolhari.woff2 -> site/fonts/jomolhari.woff2.
# Run it after changing the Tibetan text in site/. Needs uv (https://docs.astral.sh/uv/).
set -eu
cd "$(dirname "$0")/.."
uv run --no-project --with 'fonttools[woff]' python - <<'PY'
import subprocess
import sys

text = "".join(open(f"site/{f}", encoding="utf-8").read() for f in ("index.html", "site.js"))
chars = sorted({c for c in text if "\u0f00" <= c <= "\u0fff"} | set(" \u00a0"))
subprocess.run(
    [sys.executable, "-m", "fontTools.subset", "ui/fonts/jomolhari.woff2", f"--text={''.join(chars)}",
     "--layout-features=*", "--flavor=woff2", "--output-file=site/fonts/jomolhari.woff2"],
    check=True,
)
print(len(chars), "characters")
PY
ls -l site/fonts/jomolhari.woff2
