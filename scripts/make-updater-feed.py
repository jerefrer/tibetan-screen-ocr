#!/usr/bin/env python3
"""Write the updater feed (latest.json) of a GitHub release from its signed assets.

The release workflow builds each platform in its own job, side by side, with tauri-action's feed turned off
(`uploadUpdaterJson: false`): tauri-action updates the release's latest.json by reading it, adding its own
entries and uploading it again, so two jobs doing it at once could drop one side's entries. This script
writes the whole feed once, after every build, with the keys, URLs and notes tauri-action v1 writes:

- each signature fills `<os>-<arch>-<bundle>`; the first one per platform, in tauri-action's order
  (AppImage, then MSI, then NSIS, then the rest), also fills the plain `<os>-<arch>` key that updater
  plugins before 2.10 read;
- a universal Mac archive fills both Mac architectures and `darwin-universal`;
- each URL is the asset's API URL, which works for a draft before it is published.

Usage: scripts/make-updater-feed.py <owner/repo> <tag> > latest.json   (needs an authenticated `gh`)
"""

import json
import subprocess
import sys
from datetime import datetime, timezone

# (signature suffix, os, bundle), in tauri-action's priority order for the plain <os>-<arch> key.
SIGNATURE_KINDS = [
    (".AppImage.sig", "linux", "appimage"),
    (".msi.sig", "windows", "msi"),
    ("-setup.exe.sig", "windows", "nsis"),
    (".app.tar.gz.sig", "darwin", "app"),
    (".deb.sig", "linux", "deb"),
    (".rpm.sig", "linux", "rpm"),
]

ARCHES = {"amd64": "x86_64", "x86_64": "x86_64", "x64": "x86_64", "arm64": "aarch64", "aarch64": "aarch64",
          "universal": "universal"}

UNIVERSAL_MAC_ARCHES = ["aarch64", "x86_64", "universal"]


def signature_kind(name):
    """(priority, os, arch, bundle) of a signature file name, e.g. App_0.4.0_amd64.AppImage.sig."""
    for priority, (suffix, os_name, bundle) in enumerate(SIGNATURE_KINDS):
        if name.endswith(suffix):
            # Tauri names a bundle <product>_<version>_<arch><extension>; an MSI adds _<language>.
            stem = name[: -len(suffix)]
            for token in reversed(stem.split("_")):
                if token in ARCHES:
                    return priority, os_name, ARCHES[token], bundle
            sys.exit(f"no architecture in the signature name {name}")
    sys.exit(f"unknown kind of signature: {name}")


def build_feed(version, notes, pub_date, assets, signatures, api_url, repo):
    """The feed for `assets` ([{id, name}]), given the text of each `.sig` asset by name."""
    ids = {a["name"]: a["id"] for a in assets}
    signed = sorted((signature_kind(n), n) for n in ids if n.endswith(".sig"))
    platforms = {}
    for (_, os_name, arch, bundle), sig_name in signed:
        target = sig_name[: -len(".sig")]
        if target not in ids:
            sys.exit(f"{sig_name} has no {target} beside it")
        entry = {"signature": signatures[sig_name], "url": f"{api_url}/repos/{repo}/releases/assets/{ids[target]}"}
        arches = UNIVERSAL_MAC_ARCHES if (os_name, arch) == ("darwin", "universal") else [arch]
        for a in arches:
            platforms.setdefault(f"{os_name}-{a}", entry)
            platforms[f"{os_name}-{a}-{bundle}"] = entry
    return {"version": version, "notes": notes, "pub_date": pub_date, "platforms": platforms}


def gh_api(path, raw=False):
    args = ["gh", "api", path]
    if raw:
        args[2:2] = ["-H", "Accept: application/octet-stream"]
    return subprocess.run(args, check=True, capture_output=True, text=True).stdout


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__.split("Usage: ")[1])
    repo, tag = sys.argv[1], sys.argv[2]
    # Drafts are only in the list (not under releases/tags/<tag>), and only for a token that can push.
    releases = json.loads(gh_api(f"repos/{repo}/releases?per_page=100"))
    release = next((r for r in releases if r["tag_name"] == tag), None)
    if release is None:
        sys.exit(f"no release for {tag} in {repo}")
    assets = [{"id": a["id"], "name": a["name"]} for a in release["assets"]]
    signatures = {a["name"]: gh_api(f"repos/{repo}/releases/assets/{a['id']}", raw=True)
                  for a in assets if a["name"].endswith(".sig")}
    now = datetime.now(timezone.utc)
    pub_date = now.strftime("%Y-%m-%dT%H:%M:%S.") + f"{now.microsecond // 1000:03d}Z"
    feed = build_feed(tag.removeprefix("v"), release["body"] or "", pub_date, assets, signatures,
                      "https://api.github.com", repo)
    json.dump(feed, sys.stdout, indent=2, ensure_ascii=False)
    print()


if __name__ == "__main__":
    main()
