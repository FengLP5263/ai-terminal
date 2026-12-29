"""Keep the manual preview mapped to current suites and check its text samples."""
import importlib.util
import json
from pathlib import Path
import shutil
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("preview_project", ROOT / "scripts/preview_project.py")
preview = importlib.util.module_from_spec(spec)
spec.loader.exec_module(preview)


class PreviewProjectTests(unittest.TestCase):
    def test_failed_second_update_keeps_the_complete_pending_build(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            build = root / "build"
            build.mkdir()
            for name in preview.BUNDLE:
                (build / name).write_bytes(b"active")
            active, _ = preview.stage_build(root, build, None)
            (root / "preview-host").write_text("123 bin-a", encoding="ascii")
            for name in preview.BUNDLE:
                (build / name).write_bytes(b"pending")
            pending, _ = preview.stage_build(root, build, 123)
            (build / preview.BUNDLE[0]).write_bytes(b"partial")
            (build / preview.BUNDLE[1]).unlink()
            with self.assertRaises(FileNotFoundError):
                preview.stage_build(root, build, 123)
            for name in preview.BUNDLE:
                self.assertEqual((active / name).read_bytes(), b"active")
                self.assertEqual((pending / name).read_bytes(), b"pending")

    def test_update_stages_only_changed_builds_and_preserves_the_active_profile(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            build = root / "build"
            build.mkdir()
            for name in preview.BUNDLE:
                (build / name).write_bytes(b"initial")
            preview.write(root / "data/sessions.json", "preserved")
            a, changed = preview.stage_build(root, build, None)
            self.assertTrue(changed)
            (root / "preview-host").write_text("123 bin-a", encoding="ascii")
            self.assertEqual(preview.stage_build(root, build, 123), (a, False))
            (build / "ai-terminal.exe").write_bytes(b"updated build")
            with self.assertRaises(RuntimeError):
                preview.stage_build(root, build, 456)
            b, changed = preview.stage_build(root, build, 123)
            self.assertTrue(changed)
            self.assertNotEqual(a, b)
            self.assertEqual((a / "ai-terminal.exe").read_bytes(), b"initial")
            self.assertEqual((b / "ai-terminal.exe").read_bytes(), b"updated build")
            self.assertEqual((root / "data/sessions.json").read_text(encoding="utf-8"), "preserved")

    def test_catalog_covers_every_top_level_suite_and_native_probe(self):
        cases = preview.scenario_catalog()
        self.assertEqual(len(cases), len({case["id"] for case in cases}))

    def test_case_index_reads_test_names_from_current_source(self):
        self.assertIn("test_catalog_rejects_new_unlisted_probe", preview.test_names(Path(__file__)))
        self.assertIn("selecting_a_folder_match_reveals_its_contents_in_the_tree",
                      preview.test_names(ROOT / "tests/project_ui.rs"))

    def test_catalog_rejects_new_unlisted_probe(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            preview.write(root / "tests/fixtures/preview/scenarios.json", "[]")
            preview.write(root / "examples/new_probe.rs", "")
            with self.assertRaisesRegex(ValueError, "examples/new_probe.rs"):
                preview.scenario_catalog(root)

    def test_git_preview_has_linear_runs_merges_and_a_second_page(self):
        git = shutil.which("git")
        self.assertIsNotNone(git, "Git is required to generate the preview")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            project = root / "project"
            preview.create_text(project, preview.scenario_catalog())
            preview.create_git_cases(root, project, git)
            diff = preview.run([git, "diff", "--", "src/example.ts"], cwd=project).stdout
            self.assertIn('const text = "项目名称";', diff)
            self.assertIn('const text = "编辑器样例";', diff)
            path = "git-samples/差异块.txt"
            staged = preview.run([git, "diff", "--cached", "--", path], cwd=project).stdout
            pending = preview.run([git, "diff", "--", path], cwd=project).stdout
            self.assertIn("+原生冒烟测试", staged)
            self.assertNotIn("+统计行覆盖率", staged)
            self.assertIn("+统计行覆盖率", pending)
            self.assertIn("-旧入口", pending)
            parents = preview.run(
                [git, "log", "--topo-order", "--format=%P", "HEAD"], cwd=project,
            ).stdout.splitlines()
            self.assertEqual(74, len(parents))
            self.assertEqual([1] * 8, [len(line.split()) for line in parents[:8]])
            merges = [index for index, line in enumerate(parents) if len(line.split()) == 2]
            self.assertEqual([8, 48], merges)
            self.assertGreater(len(parents[50:]), 0)

    def test_workspaces_and_markdown_samples_are_generated_from_the_catalog(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            project = root / "project"
            preview.create_text(project, preview.scenario_catalog())
            preview.create_workspace(root, project)
            self.assertTrue((root / "data/.ai-terminal-preview").is_file())
            readme = (project / "README.md").read_text(encoding="utf-8")
            self.assertIn("👩🏽‍💻", readme)
            self.assertIn("images/透明图.png", readme)
            self.assertIn("docs/中文 空格/链接目标.md", readme)
            self.assertTrue((project / "docs/中文 空格/链接目标.md").is_file())
            self.assertEqual([], list((project / "docs/空目录").iterdir()))
            self.assertTrue((project / "large/分页示例.txt").stat().st_size > 2 * 1024 * 1024)
            workspace = json.loads((root / "data/sessions.json").read_text(encoding="utf-8"))
            grouped = {member for group in workspace["groups"] for member in group["members"]}
            plain_shells = {s["agent"] for s in workspace["sessions"]
                            if s["id"] not in grouped and s["id"] not in workspace["session_avatars"]}
            self.assertTrue({"Cmd", "Shell"}.issubset(plain_shells))
            self.assertTrue(set(workspace["session_avatars"]) - grouped)
            self.assertIn("examples/project_files_probe.rs", (project / "覆盖清单.md").read_text(encoding="utf-8"))
            self.assertIn("search_returns_folders_including_empty_and_ignored_directories",
                          (project / "回归测试索引.md").read_text(encoding="utf-8"))
