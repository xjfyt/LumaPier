"""Validate a selected source run and verify downloaded packages before any local execution."""

import json
import os
from pathlib import Path
import re
import sys
from urllib.request import Request, urlopen
from zipfile import ZipFile

from lumapier_source import JOBS, check_android, check_windows, check_windows_installers, digest

# Old desktop artifacts remain verifiable without enabling any new desktop builds.
VERIFY_JOBS = {
    "windows": [{"id": "windows-x64", "os": "windows-2022"}, {"id": "windows-arm64", "os": "windows-11-arm"}],
    "macos": [{"id": "macos-x64", "os": "macos-26-intel"}, {"id": "macos-arm64", "os": "macos-26"}],
    "linux": [{"id": "linux-x64", "os": "ubuntu-22.04"}, {"id": "linux-arm64", "os": "ubuntu-22.04-arm"}],
    **JOBS,
}
EXTRA_TESTS = {
    "windows_ui": ("-ui", ("windows", "windows-x64", "windows-arm64")),
    "avd": ("-avd", ("android-x64", "android-universal")),
    "macos_ui": ("-ui", ("macos", "macos-x64", "macos-arm64")),
    "linux_formats": ("-formats", ("linux", "linux-x64", "linux-arm64")),
}


def targets(text):
    jobs = [{"id": job["id"], "os": job.get("os", "ubuntu-24.04"), "platform": platform}
            for platform, rows in VERIFY_JOBS.items() for job in rows]
    jobs += [{"id": "android-universal", "os": "ubuntu-24.04", "platform": "android"},
             {"id": "ios-arm64-unsigned", "os": "macos-26", "platform": "ios"}]
    # Keep "all" and regular platform selections independent of the extended smoke tests.
    mode = text.strip()
    if mode == "mobile":
        jobs = [job for job in jobs if job["platform"] in ("android", "ios")]
    if mode in ("full", "mobile"):
        for job in jobs:
            job.update({flag: True for flag, (_, allowed) in EXTRA_TESTS.items() if job["id"] in allowed})
        return jobs
    for flag, (suffix, allowed) in EXTRA_TESTS.items():
        if mode.endswith(suffix) and (selected := mode.removesuffix(suffix)) in allowed:
            return [{**job, flag: True} for job in jobs if selected in (job["platform"], job["id"])]
    names = set(re.split(r"[\s,]+", mode))
    if "ios-arm64" in names:
        names.remove("ios-arm64")
        names.add("ios-arm64-unsigned")
    if names - {"all", "ios", *VERIFY_JOBS, *(job["id"] for job in jobs)}:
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


def get_json(url):
    request = Request(url, headers={"Authorization": "Bearer " + os.environ["GH_TOKEN"]})
    with urlopen(request, timeout=30) as response:
        return json.load(response)


def check_artifacts(data, jobs, run_id, commit):
    expected = {"LumaPier-" + job["id"] for job in jobs}
    for job in jobs:
        suffix = {"windows": "-installers", "linux": "-appimage"}.get(job["platform"])
        if suffix:
            expected.add("LumaPier-" + job["id"] + suffix)
    items = [item for item in data["artifacts"] if item["name"].startswith("LumaPier-")]
    missing = sorted(expected - {item["name"] for item in items})
    if missing:
        raise SystemExit("Missing packages: " + ", ".join(missing))
    if data["total_count"] != len(data["artifacts"]) or len(items) != len(expected):
        raise SystemExit("Partial artifact list, duplicate or unexpected native package")
    for item in items:
        source = item["workflow_run"]
        if (source["id"] != int(run_id) or source["head_sha"] != commit
                or item["expired"] is not False or item["size_in_bytes"] <= 0
                or not re.fullmatch("sha256:[0-9a-f]{64}", item.get("digest") or "")):
            raise SystemExit(f"Invalid or expired artifact: {item['name']}")
        print(item["name"], item["id"], item["digest"])


def plan():
    if os.environ["GITHUB_EVENT_NAME"] == "push":
        config = Path(".github/lumapier-verify.txt").read_text(encoding="utf8")
        run_id, selected = config.strip().split(maxsplit=1)
    else:
        run_id, selected = os.environ["SOURCE_RUN"], os.environ.get("TARGETS") or "mobile"
    if not re.fullmatch("[1-9][0-9]{0,19}", run_id):
        raise SystemExit("Expected a numeric run ID")
    jobs = targets(selected)
    repo = os.environ["GITHUB_REPOSITORY"]
    url = f"https://api.github.com/repos/{repo}/actions/runs/{run_id}"
    run = get_json(url)
    commit = source_commit(run, repo)
    full = selected.strip() in ("full", "mobile")
    if full:
        if run["status"] != "completed" or run["conclusion"] != "success":
            raise SystemExit("Full verification requires a successful, completed source build")
        check_artifacts(get_json(url + "/artifacts?per_page=100"), jobs, run_id, commit)
    for job in jobs:
        if full:
            job["label"] = f"{selected.strip().title()} {run_id} / {job['id']}"
        else:
            suffix = next((s for flag, (s, _) in EXTRA_TESTS.items() if job.get(flag)), "")
            job["label"] = f"Verify {job['id']}{suffix}"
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
    # Shared by the pre-execution smoke test and the final release staging job.
    if target in ("windows-x64", "windows-arm64"):
        check_windows(files[1], target)
    elif target in ("windows-x64-installers", "windows-arm64-installers"):
        check_windows_installers(files[1:], target)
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
