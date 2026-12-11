"""Tests for the bench scorer. Run: python3 -m unittest bench/test_score.py"""

import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "bench"))

import score  # noqa: E402


def baseline() -> dict:
    return json.loads((ROOT / "bench/baseline.json").read_text())


class ScoreTest(unittest.TestCase):
    def test_should_ignore_whitespace_and_normalize_tsheg_when_scoring(self):
        self.assertEqual(score.cer("ཀ་ ཁ\n", "ཀ༌ཁ"), 0)

    def test_should_cap_cer_at_one(self):
        self.assertEqual(score.cer("ཀཀཀཀཀ", "ཁ"), 1.0)

    def test_should_map_variants_to_categories(self):
        self.assertEqual(score.category("jomolhari__prose3"), "prose")
        self.assertEqual(score.category("kailasa__tinted-mantra"), "mantra")
        self.assertEqual(score.category("chogyal__small15px"), "small15px")

    def test_should_exclude_dark_inverted_and_random_from_core(self):
        rows = {"a__prose1": 0.1, "a__dark-inverted": 1.0, "a__random3": 1.0, "a__random3-retina2x": 1.0}
        self.assertAlmostEqual(score.summarize(rows)["cer_core"], 0.1)

    def test_should_count_prose_under_font_family(self):
        rows = {"monlam-dutsa1__prose1": 0.2, "jomolhari__prose1": 0.0}
        s = score.summarize(rows)
        self.assertAlmostEqual(s["by_cat"]["umed"], 0.2)
        self.assertAlmostEqual(s["by_cat"]["uchen"], 0.0)

    def test_should_pass_gate_on_spike_baseline(self):
        spike = json.loads((ROOT / "spike/results/score_out3.json").read_text())["llama_Q4_K_M_seq_ngl99_mmf16"]
        self.assertEqual(score.gate(score.summarize(spike["per_image"]), baseline()), [])

    def test_should_fail_gate_when_mean_above_threshold(self):
        b = baseline()
        failures = score.gate({"cer_core": 0.046, "by_cat": dict(b["by_cat"])}, b)
        self.assertEqual(len(failures), 1)
        self.assertIn("4.6%", failures[0])

    def test_should_fail_gate_when_category_regresses_more_than_one_point(self):
        b = baseline()
        worse = dict(b["by_cat"], mantra=b["by_cat"]["mantra"] + 0.011)
        failures = score.gate({"cer_core": b["cer_core"], "by_cat": worse}, b)
        self.assertEqual(len(failures), 1)
        self.assertIn("mantra", failures[0])
        slightly = dict(b["by_cat"], mantra=b["by_cat"]["mantra"] + 0.009)
        self.assertEqual(score.gate({"cer_core": b["cer_core"], "by_cat": slightly}, b), [])

    def test_should_score_failed_file_as_full_error(self):
        rows, missing = score.rows_from_report(
            {"files": [{"stem": "a__prose1", "text": None, "error": "boom"}]}, {"a__prose1": "ཀ"}, ["a__prose1"]
        )
        self.assertEqual(rows, {"a__prose1": 1.0})
        self.assertEqual(missing, [])

    def test_should_report_stems_missing_from_results(self):
        _, missing = score.rows_from_report({"files": []}, {"a__prose1": "ཀ"}, ["a__prose1"])
        self.assertEqual(missing, ["a__prose1"])


if __name__ == "__main__":
    unittest.main()
