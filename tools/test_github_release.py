"""Offline release checks. Do not call GitHub or depend on archived artifacts."""

import importlib.util
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("release", Path(__file__).with_name("github-release.py"))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class ReleaseChecks(unittest.TestCase):
    def test_manifest_and_notes(self):
        release.release_inputs(json.loads(release.MANIFEST.read_text(encoding="utf8")))
        with self.assertRaises(SystemExit):
            release.release_notes("v0.1.0")
        with TemporaryDirectory() as folder, patch.object(release, "NOTES", Path(folder) / "03-beta9.md"):
            note = "# v0.1.0-beta.10\n\n## 一、使用\n\n## 二、验证\n"
            with self.assertRaises(SystemExit):
                release.release_notes("v0.1.0-beta.10")
            (Path(folder) / "05-beta10.md").write_text(note, encoding="utf8")
            self.assertEqual(release.release_notes("v0.1.0-beta.10"), note)
            (Path(folder) / "06-beta10.md").write_text(note, encoding="utf8")
            with self.assertRaises(SystemExit):
                release.release_notes("v0.1.0-beta.10")

    def test_reject_other_artifact_source(self):
        name, digest = "LumaPier-test", "sha256:" + "1" * 64
        build = {"id": 7, "commit": "a" * 40, "artifacts": {name: digest}}
        item = {"name": name, "expired": False, "digest": digest,
                "workflow_run": {"id": 8, "head_sha": build["commit"]}}
        with patch.object(release, "api", return_value={"artifacts": [item]}), self.assertRaises(SystemExit):
            release.fetch(None, build)
        item["workflow_run"]["id"] = 7
        item["created_at"] = "2026-01-02T00:00:00Z"
        with patch.object(release, "api", return_value={"artifacts": [item]}), self.assertRaises(SystemExit):
            release.fetch(None, build, "2026-01-01T00:00:00Z")

    def test_full_and_historical_runs_are_not_interchangeable(self):
        build = {"id": 7, "commit": "a" * 40, "artifacts": {}}
        check = {"id": 8, "commit": "b" * 40}
        runs = {"native": build, "launcher": build}
        legacy = {**runs, **{key: check for key in release.LEGACY_CHECKS}}
        current = {**runs, "full": check}
        with patch.object(release, "release_notes", return_value="notes"):
            for version, expected, wrong in (("v0.1.0-beta.9", legacy, current), ("v0.1.0-beta.10", current, legacy)):
                release.release_inputs({"version": version, "runs": expected})
                for bad in (wrong, runs, {**legacy, **current}):
                    with self.assertRaises(SystemExit):
                        release.release_inputs({"version": version, "runs": bad})
        with patch.object(release, "api", return_value={"event": "workflow_dispatch"}), self.assertRaises(SystemExit):
            release.run_info("full", check)

    def test_only_the_two_issue_templates_are_outside_native_checks(self):
        native = {"id": 7, "commit": "a" * 40}
        check = {"id": 8, "commit": "b" * 40}
        with patch.object(release.subprocess, "check_output", return_value="7 full"), \
                patch.object(release, "validate_full"), patch.object(release.subprocess, "run") as git:
            release.validate_sources({"native": native, "full": check, "launcher": check})
        command = next(args[0] for args, _ in git.call_args_list if native["commit"] in args[0])
        templates = {".github/ISSUE_TEMPLATE/bug_report.yaml", ".github/ISSUE_TEMPLATE/config.yml"}
        self.assertEqual({arg for arg in command if "ISSUE_TEMPLATE" in arg}, {":(exclude)" + p for p in templates})
        paths = release.subprocess.check_output(["git", "ls-files", *command[command.index("--"):]], text=True)
        self.assertTrue({"src/server.rs", ".github/workflows/lumapier-source.yml",
                         ".github/scripts/lumapier_source.py"} <= set(paths.splitlines()))

    def test_all_full_jobs_must_pass_for_the_selected_build(self):
        native = {"id": 7, "commit": "a" * 40}
        full = {"id": 8, "commit": "b" * 40}
        rows = ["plan"] + ["Full 7 / " + target for target in (
            "windows-x64", "windows-arm64", "macos-x64", "macos-arm64", "linux-x64", "linux-arm64",
            "android-armv7", "android-arm64", "android-x64", "android-universal", "ios-arm64-unsigned")]
        jobs = [{"name": name, "status": "completed", "conclusion": "success",
                 "steps": [{"name": release.WINDOWS_CHECK, "conclusion": "success"}] if "windows-" in name else [],
                 "run_id": 8, "head_sha": full["commit"]} for name in rows]
        data = {"total_count": len(rows), "jobs": jobs}
        with patch.object(release, "api", return_value=data), patch.object(release.subprocess, "run"):
            release.validate_full(native, full)
            for steps in ([], [{"name": release.WINDOWS_CHECK, "conclusion": "skipped"}]):
                data["jobs"] = [jobs[0], {**jobs[1], "steps": steps}, *jobs[2:]]
                with self.assertRaises(SystemExit):
                    release.validate_full(native, full)
            for change in ({"name": "Full 6 / ios-arm64-unsigned"}, {"conclusion": "skipped"}, {"run_id": 7}):
                data["jobs"] = jobs[:-1] + [{**jobs[-1], **change}]
                with self.assertRaises(SystemExit):
                    release.validate_full(native, full)
            data["jobs"] = jobs[:-1]
            with self.assertRaises(SystemExit):
                release.validate_full(native, full)
        with patch.object(release.subprocess, "check_output", return_value="6 full"), self.assertRaises(SystemExit):
            release.validate_sources({"native": native, "full": full})


if __name__ == "__main__":
    unittest.main()
