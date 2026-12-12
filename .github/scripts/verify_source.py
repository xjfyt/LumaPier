"""Validate a selected source run and verify downloaded packages before any local execution."""

import json
import os
from pathlib import Path
import re
import sys
from urllib.request import Request, urlopen
from zipfile import ZipFile

from lumapier_source import JOBS, check_android, check_windows, digest


def targets(text):
    # This opt-in device test is never implied by "all" or an Android package selection.
    if text.strip() == "android-x64-avd":
        return [{"id": "android-x64", "os": "ubuntu-24.04", "platform": "android", "avd": True}]
    jobs = [{"id": job["id"], "os": job.get("os", "ubuntu-24.04"), "platform": platform}
            for platform, rows in JOBS.items() for job in rows]
    if text.strip() in ("macos-ui", "macos-x64-ui", "macos-arm64-ui"):
        selected = text.strip().removesuffix("-ui")
        return [{**job, "macos_ui": True} for job in jobs if selected in (job["platform"], job["id"])]
    jobs += [{"id": "android-universal", "os": "ubuntu-24.04", "platform": "android"},
             {"id": "ios-arm64-unsigned", "os": "macos-26", "platform": "ios"}]
    names = set(re.split(r"[\s,]+", text.strip()))
    if "ios-arm64" in names:
        names.remove("ios-arm64")
        names.add("ios-arm64-unsigned")
    if names - {"all", "ios", *JOBS, *(job["id"] for job in jobs)}:
        raise SystemExit("Unknown package selection")
    return [job for job in jobs if names & {"all", job["platform"], job["id"]}]


def source_commit(run, repo):
    # Other platforms can still be building. Only fully uploaded, matching packages are used.
    if (run["repository"]["full_name"] != repo or run["head_repository"]["full_name"] != repo
            or run["head_branch"] != "master" or run["status"] not in ("in_progress", "completed")
            or run["event"] not in ("push", "workflow_dispatch")
            or run["path"] != ".github/workflows/lumapier-source.yml"
            or not re.fullmatch(r"[0-9a-f]{40}", run["head_sha"])):
        raise SystemExit("Expected a source build from this repository's master branch")
    return run["head_sha"]


def plan():
    if os.environ["GITHUB_EVENT_NAME"] == "push":
        config = Path(".github/lumapier-verify.txt").read_text(encoding="utf8")
        run_id, selected = config.strip().split(maxsplit=1)
    else:
        run_id, selected = os.environ["SOURCE_RUN"], os.environ["TARGETS"]
    if not re.fullmatch("[1-9][0-9]{0,19}", run_id):
        raise SystemExit("Expected a numeric run ID")
    jobs = targets(selected)
    repo = os.environ["GITHUB_REPOSITORY"]
    request = Request(f"https://api.github.com/repos/{repo}/actions/runs/{run_id}",
                      headers={"Authorization": "Bearer " + os.environ["GH_TOKEN"]})
    with urlopen(request, timeout=30) as response:
        commit = source_commit(json.load(response), repo)
    print(f"Checking {repo} source run {run_id} at {commit}")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf8") as output:
        print(f"run_id={run_id}\ncommit={commit}\njobs={json.dumps(jobs)}", file=output)


def verify_package(root, target, extensions):
    folder = root / f"LumaPier-{target}"
    commit = os.environ["SOURCE_COMMIT"]
    base = f"LumaPier-{target}-{commit[:12]}"
    files = [folder / "build.json", *(folder / (base + ext) for ext in extensions)]
    sums = folder / "SHA256SUMS"
    if set(folder.iterdir()) != {*files, sums} or any(
            p.is_symlink() or not p.is_file() or not p.stat().st_size for p in [*files, sums]):
        raise SystemExit(f"Unexpected or incomplete files for {target}")
    expected = sorted(f"{digest(p)}  {p.name}" for p in files)
    if sorted(sums.read_text(encoding="ascii").splitlines()) != expected:
        raise SystemExit(f"SHA-256 verification failed for {target}")
    meta = json.loads(files[0].read_text(encoding="utf8"))
    if (meta["commit"] != commit or meta["source"] != os.environ["GITHUB_REPOSITORY"]
            or meta["run"] != os.environ["SOURCE_RUN"] or meta["target"] != target
            or meta["distribution"] != "test" or not re.fullmatch(r"\d+\.\d+\.\d+", meta["engine_version"])):
        raise SystemExit(f"Build source mismatch for {target}")
    print(*expected, sep="\n")
    return meta["engine_version"], files[1:]


def check():
    target = os.environ["TARGET"]
    platform = target.split("-")[0]
    temp = Path(os.environ["RUNNER_TEMP"])
    root = temp / "packages"
    formats = {"windows": [".zip"], "linux": [".deb", ".rpm", "-suse.rpm"],
               "macos": [".zip", ".dmg"], "ios": [".ipa"], "android": [".apk"]}
    version, files = verify_package(root, target, formats[platform])
    if platform == "windows":
        other, _ = verify_package(root, target + "-installers", [".exe", ".msi"])
        if version != other:
            raise SystemExit("Installer version mismatch")
        with ZipFile(files[0]) as archive:
            archive.extractall(temp / "unpacked")
        check_windows(temp / "unpacked" / "rustdesk", target)
    elif platform == "linux":
        other, images = verify_package(root, target + "-appimage", [".AppImage"])
        with images[0].open("rb") as stream:
            header = stream.read(20)
        machine = 183 if target.endswith("arm64") else 62
        if (version != other or header[:4] != b"\x7fELF" or header[8:11] != b"AI\x02"
                or int.from_bytes(header[18:20], "little") != machine):
            raise SystemExit("AppImage format, architecture or version mismatch")
    elif platform == "android":
        check_android(files[0], target)
    with open(os.environ["GITHUB_ENV"], "a", encoding="utf8") as output:
        print(f"ENGINE_VERSION={version}", file=output)


if __name__ == "__main__":
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or os.environ["GITHUB_REF"] != "refs/heads/master":
        raise SystemExit("Package checks only run on GitHub-hosted runners on master")
    {"plan": plan, "check": check}[sys.argv[1]]()
