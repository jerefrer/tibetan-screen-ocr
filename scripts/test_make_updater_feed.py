"""Tests for scripts/make-updater-feed.py. Run: python3 -m unittest scripts/test_make_updater_feed.py"""

import importlib.util
import unittest
from pathlib import Path

_spec = importlib.util.spec_from_file_location("make_updater_feed", Path(__file__).with_name("make-updater-feed.py"))
feed = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(feed)

API = "https://api.github.com"
REPO = "owner/app"


def asset(asset_id, name):
    return {"id": asset_id, "name": name}


def build(assets, signatures):
    return feed.build_feed("0.4.0", "Notes", "2026-12-18T22:41:09.808Z", assets, signatures, API, REPO)


MAC = [asset(1, "App_0.4.0_universal.app.tar.gz"), asset(2, "App_0.4.0_universal.app.tar.gz.sig")]
WINDOWS = [asset(3, "App_0.4.0_x64-setup.exe"), asset(4, "App_0.4.0_x64-setup.exe.sig")]
LINUX = [
    asset(5, "App_0.4.0_amd64.deb"),
    asset(6, "App_0.4.0_amd64.deb.sig"),
    asset(7, "App_0.4.0_amd64.AppImage"),
    asset(8, "App_0.4.0_amd64.AppImage.sig"),
]
SIGS = {
    "App_0.4.0_universal.app.tar.gz.sig": "mac-sig",
    "App_0.4.0_x64-setup.exe.sig": "win-sig",
    "App_0.4.0_amd64.deb.sig": "deb-sig",
    "App_0.4.0_amd64.AppImage.sig": "appimage-sig",
}


class BuildFeedTest(unittest.TestCase):
    def test_should_serve_a_universal_app_to_both_mac_architectures(self):
        platforms = build(MAC, SIGS)["platforms"]
        mac = {"signature": "mac-sig", "url": f"{API}/repos/{REPO}/releases/assets/1"}
        expected_keys = ["darwin-aarch64", "darwin-x86_64", "darwin-universal"]
        expected_keys += [f"{k}-app" for k in expected_keys]
        self.assertEqual(platforms, {k: mac for k in expected_keys})

    def test_should_serve_the_nsis_installer_on_the_plain_windows_key(self):
        platforms = build(WINDOWS, SIGS)["platforms"]
        win = {"signature": "win-sig", "url": f"{API}/repos/{REPO}/releases/assets/3"}
        self.assertEqual(platforms, {"windows-x86_64": win, "windows-x86_64-nsis": win})

    def test_should_serve_the_appimage_on_the_plain_linux_key_when_a_deb_is_signed_too(self):
        platforms = build(LINUX, SIGS)["platforms"]
        self.assertEqual(platforms["linux-x86_64"]["url"], f"{API}/repos/{REPO}/releases/assets/7")
        self.assertEqual(platforms["linux-x86_64-appimage"], platforms["linux-x86_64"])
        self.assertEqual(platforms["linux-x86_64-deb"]["signature"], "deb-sig")

    def test_should_prefer_the_msi_on_the_plain_windows_key_when_both_are_signed(self):
        msi = [asset(9, "App_0.4.0_x64_en-US.msi"), asset(10, "App_0.4.0_x64_en-US.msi.sig")]
        platforms = build(WINDOWS + msi, {**SIGS, "App_0.4.0_x64_en-US.msi.sig": "msi-sig"})["platforms"]
        self.assertEqual(platforms["windows-x86_64"]["signature"], "msi-sig")
        self.assertEqual(platforms["windows-x86_64-nsis"]["signature"], "win-sig")

    def test_should_carry_the_version_notes_and_date(self):
        result = build(MAC, SIGS)
        self.assertEqual(
            (result["version"], result["notes"], result["pub_date"]),
            ("0.4.0", "Notes", "2026-12-18T22:41:09.808Z"),
        )

    def test_should_ignore_assets_that_are_not_signed(self):
        platforms = build(MAC + [asset(11, "App_0.4.0_universal.dmg")], SIGS)["platforms"]
        self.assertTrue(all(p["url"].endswith("/1") for p in platforms.values()))

    def test_should_fail_when_a_signature_has_no_signed_file(self):
        with self.assertRaises(SystemExit):
            build([asset(2, "App_0.4.0_universal.app.tar.gz.sig")], SIGS)

    def test_should_fail_when_a_signature_is_of_an_unknown_kind(self):
        with self.assertRaises(SystemExit):
            build([asset(12, "App_0.4.0_x64.zip"), asset(13, "App_0.4.0_x64.zip.sig")], {"App_0.4.0_x64.zip.sig": "s"})


if __name__ == "__main__":
    unittest.main()
