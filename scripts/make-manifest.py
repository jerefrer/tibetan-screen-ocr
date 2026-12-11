#!/usr/bin/env python3
"""Print the model manifest for a folder of .gguf files: make-manifest.py <dir> <version>."""

import hashlib
import json
import sys
from pathlib import Path


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    folder, version = Path(sys.argv[1]), sys.argv[2]
    ggufs = sorted(folder.glob("*.gguf"), key=lambda p: ("mmproj" in p.name, p.name))  # mmproj last
    if not ggufs:
        print(f"no .gguf files in {folder}", file=sys.stderr)
        return 1
    files = [{"name": p.name, "size": p.stat().st_size, "sha256": sha256(p)} for p in ggufs]
    print(json.dumps({"version": version, "files": files}, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
