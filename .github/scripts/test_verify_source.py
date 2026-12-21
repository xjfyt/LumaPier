"""Offline regression tests for the native package check plan."""

from contextlib import redirect_stdout
from io import StringIO
import json
import os
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import lumapier_source
import verify_source


class WindowsPackage(unittest.TestCase):
    @staticmethod
    def pe(machine):
        return b"MZ" + bytes(58) + struct.pack("<I", 64) + b"PE\0\0" + struct.pack("<H", machine)

    def test_native_zip_brand_and_architecture(self):
        with TemporaryDirectory() as folder:
            root = Path(folder) / "rustdesk"
            root.mkdir()
            output = Path(folder) / "native.zip"
            for name in ("LumaPier.exe", "librustdesk.dll", "flutter_windows.dll"):
                (root / name).write_bytes(self.pe(0x8664))
            lumapier_source.windows_zip(root, output)
            lumapier_source.check_windows(output, "windows-x64")
            with self.assertRaisesRegex(SystemExit, "architecture"):
                lumapier_source.check_windows(output, "windows-arm64")
            (root / "rustdesk.exe").write_bytes(self.pe(0x8664))
            lumapier_source.windows_zip(root, output)
            with self.assertRaisesRegex(SystemExit, "layout"):
                lumapier_source.check_windows(output, "windows-x64")

    def test_setup_must_embed_exact_standalone_msi(self):
        with TemporaryDirectory() as folder:
            exe = Path(folder) / "setup.exe"
            msi = Path(folder) / "app.msi"
            target = "windows-arm64-installers"
            payload = bytes.fromhex("d0 cf 11 e0 a1 b1 1a e1") + b"sample"
            msi.write_bytes(payload)
            exe.write_bytes(self.pe(0xAA64) + payload + b"padding")
            lumapier_source.check_windows_installers([msi, exe], target)
            with self.assertRaisesRegex(SystemExit, "architecture"):
                lumapier_source.check_windows_installers([exe, msi], "windows-x64-installers")
            with self.assertRaisesRegex(SystemExit, "one Windows setup"):
                lumapier_source.check_windows_installers([exe], target)
            for wrong in (b"portable", payload[:-1] + b"x"):
                exe.write_bytes(self.pe(0xAA64) + wrong)
                with self.assertRaisesRegex(SystemExit, "matching MSI"):
                    lumapier_source.check_windows_installers([exe, msi], target)
            msi.write_bytes(b"not an MSI")
            with self.assertRaisesRegex(SystemExit, "compound"):
                lumapier_source.check_windows_installers([exe, msi], target)


class PackagePlan(unittest.TestCase):
    def test_mobile_build_and_historical_verification_are_separate(self):
        plan = lumapier_source.plan("mobile")
        self.assertEqual(plan, lumapier_source.plan("all"))
        self.assertEqual(set(plan), {"android", "ios", "universal"})
        self.assertEqual(len(plan["android"]), 3)
        self.assertTrue(plan["ios"] and plan["universal"])
        self.assertEqual(lumapier_source.plan("ios")["android"], [])
        self.assertEqual(len(lumapier_source.plan("android-arm64")["android"]), 1)
        for target in ("android,windows", "linux", "macos-x64", "windows-x64", "mobile,full"):
            with self.assertRaises(SystemExit):
                lumapier_source.plan(target)
        for target, files in (("windows-x64", []), ("linux-arm64", ["a.apk"]), ("android-arm64", ["a.exe"]),
                              ("ios-arm64-unsigned", ["a.apk"]), ("android-x64", ["a.apk", "b.apk"])):
            with self.assertRaises(SystemExit):
                lumapier_source.package(target, files)
        jobs = verify_source.targets("mobile")
        self.assertEqual(jobs, [j for j in verify_source.targets("full") if j["platform"] in ("android", "ios")])
        self.assertEqual(len(jobs), 5)
        self.assertEqual({j["id"] for j in jobs if j.get("avd")}, {"android-x64", "android-universal"})

    def test_selection(self):
        regular = verify_source.targets("all")
        full = verify_source.targets("full")
        self.assertEqual(len(full), 11)
        self.assertEqual([job["id"] for job in regular], [job["id"] for job in full])
        for flag, targets, suffix in (
            ("windows_ui", {"windows-arm64", "windows-x64"}, "-ui"),
            ("macos_ui", {"macos-arm64", "macos-x64"}, "-ui"),
            ("linux_formats", {"linux-arm64", "linux-x64"}, "-formats"),
            ("avd", {"android-x64", "android-universal"}, "-avd"),
        ):
            self.assertEqual({job["id"] for job in full if job.get(flag)}, targets)
            self.assertFalse(any(job.get(flag) for job in regular))
            for target in targets:
                self.assertEqual(verify_source.targets(target + suffix), [j for j in full if j["id"] == target])
        self.assertEqual(lumapier_source.plan("ios"), lumapier_source.plan("ios-arm64-unsigned"))
        for invalid in ("full linux", "all,macos-ui", "android-arm64-avd"):
            with self.assertRaises(SystemExit):
                verify_source.targets(invalid)

    def test_mobile_verification_defaults_to_the_exact_five_artifacts(self):
        repo = {"full_name": "example/client"}
        run = {"repository": repo, "head_repository": repo, "head_sha": "a" * 40, "head_branch": "master",
               "event": "push", "path": ".github/workflows/lumapier-source.yml", "status": "completed",
               "conclusion": "success"}
        names = ["android-arm64", "android-armv7", "android-x64", "android-universal", "ios-arm64-unsigned"]
        items = [{"name": "LumaPier-" + name, "id": i, "workflow_run": {"id": 7, "head_sha": "a" * 40},
                  "size_in_bytes": 1, "digest": "sha256:" + "b" * 64, "expired": False}
                 for i, name in enumerate(names, 1)]
        with TemporaryDirectory() as folder, redirect_stdout(StringIO()):
            output = Path(folder) / "outputs.txt"
            with patch.dict(os.environ, GITHUB_EVENT_NAME="workflow_dispatch", SOURCE_RUN="7", TARGETS="",
                            GITHUB_OUTPUT=str(output), GITHUB_REPOSITORY=repo["full_name"]):
                for packages in (items, items[:-1], items + [{**items[0], "name": "LumaPier-windows-x64"}]):
                    payload = {"total_count": len(packages), "artifacts": packages}
                    with patch.object(verify_source, "get_json", side_effect=[run, payload]):
                        if packages == items:
                            verify_source.plan()
                        else:
                            with self.assertRaises(SystemExit):
                                verify_source.plan()
            records = dict(line.split("=", 1) for line in output.read_text(encoding="utf8").splitlines())
            jobs = json.loads(records["jobs"])
            self.assertEqual({j["label"] for j in jobs}, {"Mobile 7 / " + name for name in names})

    def test_full_requires_success(self):
        repo = {"full_name": "example/client"}
        run = {"repository": repo, "head_repository": repo, "head_sha": "a" * 40, "head_branch": "master",
               "event": "push", "path": ".github/workflows/lumapier-source.yml"}
        with patch.dict(os.environ, GITHUB_EVENT_NAME="workflow_dispatch", SOURCE_RUN="7", TARGETS="full",
                        GITHUB_REPOSITORY=repo["full_name"]):
            for target, status, conclusion in (("full", "in_progress", None), ("full", "completed", "failure"),
                                                ("mobile", "in_progress", None), ("mobile", "completed", "failure")):
                os.environ["TARGETS"] = target
                run.update(status=status, conclusion=conclusion)
                with patch.object(verify_source, "get_json", side_effect=[run]), self.assertRaises(SystemExit):
                    verify_source.plan()

    def test_complete_source_and_missing_or_expired_package(self):
        jobs = verify_source.targets("all")
        names = [job["id"] for job in jobs] + [
            "windows-x64-installers", "windows-arm64-installers", "linux-x64-appimage", "linux-arm64-appimage"]
        items = [{"name": "LumaPier-" + name, "id": i, "workflow_run": {"id": 7, "head_sha": "a" * 40},
                  "size_in_bytes": 1, "digest": "sha256:" + "b" * 64, "expired": False}
                 for i, name in enumerate(names, 1)]

        def check(data):
            payload = {"total_count": len(data), "artifacts": data}
            verify_source.check_artifacts(payload, jobs, "7", "a" * 40)

        with redirect_stdout(StringIO()):
            check(items)
            for bad in (items[:-1], items + [items[0]], [dict(items[0], expired=True)] + items[1:]):
                with self.assertRaises(SystemExit):
                    check(bad)


if __name__ == "__main__":
    unittest.main()
