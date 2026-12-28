"""Exercise coverage reporting with small, offline LLVM summaries."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts import rust_coverage as coverage


def entry(name, hits, count):
    return {"filename": str(name), "summary": {"lines": {"covered": hits, "count": count}}}


def report(*entries):
    return {"data": [{"files": list(entries)}]}


class RustCoverageTests(unittest.TestCase):
    def test_counts_instrumented_app_lines_including_uncovered_files(self):
        files = coverage.source_lines(report(
            entry(coverage.ROOT / "src/lib.rs", 1, 1),
            entry("src/app/update_ui.rs", 0, 7),
            entry("tests/check.rs", 90, 90),
            entry("vendor/other/src/lib.rs", 30, 30),
            entry("src/../examples/probe.rs", 5, 5),
            entry("src/data.txt", 10, 10),
        ))
        percent, markdown = coverage.summary(files)
        self.assertEqual(percent, "12.5")
        self.assertEqual(set(files), {"src/lib.rs", "src/app/update_ui.rs"})
        self.assertIn("1 of 8", markdown)
        self.assertNotIn(str(coverage.ROOT), markdown)

    def test_missing_empty_or_invalid_data_cannot_produce_a_badge(self):
        for data in (report(), report(entry("src/lib.rs", 0, 0)), report(entry("src/lib.rs", 2, 1))):
            with self.subTest(data=data), self.assertRaises(ValueError):
                coverage.source_lines(data)

    def test_only_successful_measurements_set_the_workflow_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            outputs = root / "outputs"
            summary = root / "step.md"
            env = {"GITHUB_OUTPUT": str(outputs), "GITHUB_STEP_SUMMARY": str(summary)}

            def measure(args, **kwargs):
                path = Path(args[args.index("--output-path") + 1])
                path.write_text(json.dumps(report(entry(root / "src/main.rs", 2, 3))), encoding="utf-8")

            with patch.object(coverage, "ROOT", root), patch.dict(os.environ, env):
                with patch.object(subprocess, "run", side_effect=measure), patch("builtins.print"):
                    coverage.main()
                self.assertEqual(outputs.read_text(encoding="utf-8"), "percent=66.7\n")
                self.assertIn("66.7%", summary.read_text(encoding="utf-8"))
                outputs.write_text("", encoding="utf-8")
                with patch.object(subprocess, "run", side_effect=subprocess.CalledProcessError(1, "cargo")):
                    with self.assertRaises(subprocess.CalledProcessError):
                        coverage.main()
                self.assertEqual(outputs.read_text(encoding="utf-8"), "")
