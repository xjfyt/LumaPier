"""Verify pinned GitHub builds and stage a LumaPier beta. Publication requires a matching tag."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
from zipfile import ZipFile

REPO = "xjfyt/lumapier"
BRANCH = "master"
WORKFLOWS = {
    "native": "lumapier-source.yml", "launcher": "lumapier-windows.yml",
    "all": "lumapier-verify.yml", "android-x64-avd": "lumapier-verify.yml", "macos-ui": "lumapier-verify.yml",
}
MANIFEST = Path(".github/lumapier-release.json")
NOTES = Path("docs/08-progress/03-beta9.md")
TITLE = "光渡 LumaPier 客户端"


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", "repos/" + REPO + path]))


def run_info(key, definition):
    number = definition["id"]
    sha = definition["commit"]
    require(isinstance(number, int) and number > 0 and re.fullmatch("[0-9a-f]{40}", sha), "Invalid build selector")
    run = api(f"/actions/runs/{number}")
    if key in ("all", "macos-ui", "android-x64-avd"):
        require(run["event"] == "push", "Package checks must use the tracked build selection")
    require(run["repository"]["full_name"] == run["head_repository"]["full_name"] == REPO
            and run["head_branch"] == BRANCH and run["head_sha"] == sha
            and run["event"] in ("push", "workflow_dispatch") and run["conclusion"] == "success"
            and run["path"] == ".github/workflows/" + WORKFLOWS[key], f"Check failed for {key} run {number}")
    subprocess.run(["git", "merge-base", "--is-ancestor", sha, "HEAD"], check=True)
    print(f"PASS  {key} run {number} at {sha}")
    return run


def fetch(folder, definition):
    number = definition["id"]
    artifacts = api(f"/actions/runs/{number}/artifacts?per_page=100")["artifacts"]
    for name, pinned in definition["artifacts"].items():
        require(re.fullmatch(r"LumaPier-[a-zA-Z0-9-]+", name) and re.fullmatch("sha256:[a-f0-9]{64}", pinned),
                "Invalid artifact selector")
        found = [a for a in artifacts if a["name"] == name and not a["expired"]]
        require(len(found) == 1 and found[0]["digest"] == pinned, f"Missing or changed artifact {name}")
        item = found[0]
        require(item["workflow_run"]["head_sha"] == definition["commit"], "Unexpected artifact revision")
        archive = folder.parent / (name + ".zip")
        with archive.open("xb") as output:
            subprocess.run(["gh", "api", f"/repos/{REPO}/actions/artifacts/{item['id']}/zip"],
                           stdout=output, check=True)
        require(archive.stat().st_size == item["size_in_bytes"] and "sha256:" + digest(archive) == pinned,
                f"GitHub ZIP verification failed for {name}")
        destination = folder / name
        destination.mkdir()
        with ZipFile(archive) as z:
            for member in z.infolist():
                require(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]*", member.filename)
                        and 0 < member.file_size < 1024 ** 3, "Unexpected artifact path or size")
                with z.open(member) as src, (destination / member.filename).open("xb") as out:
                    shutil.copyfileobj(src, out)
        print(f"PASS  {name} outer digest and size")


def validate_sources(runs):
    for key in ("all", "android-x64-avd", "macos-ui"):
        selected = subprocess.check_output(["git", "show",
            runs[key]["commit"] + ":.github/lumapier-verify.txt"], text=True).split()
        require(selected == [str(runs["native"]["id"]), key], f"Mismatched verification for {key}")
    subprocess.run(["git", "diff", "--quiet", runs["launcher"]["commit"], "HEAD",
                    "--", "tools/lumapier-windows", "LICENCE", ".github/workflows/lumapier-windows.yml"], check=True)
    subprocess.run(["git", "diff", "--quiet", runs["native"]["commit"], "HEAD", "--", ".",
                    ":(exclude)docs", ":(exclude)README.md", ":(exclude)AGENTS.md", ":(exclude).github/pull_request_template.md",
                    ":(exclude)tools/lumapier-windows", ":(exclude)tools/check-docs.ps1",
                    ":(exclude)tools/github-release.py", ":(exclude).github/lumapier-verify.txt",
                    ":(exclude).github/lumapier-release.json", ":(exclude).github/workflows/lumapier-release.yml"], check=True)


def package(source, output, runs):
    sys.path.insert(0, str(Path(".github/scripts").resolve()))
    from verify_source import verify_package
    native = runs["native"]
    os.environ.update(SOURCE_COMMIT=native["commit"], SOURCE_RUN=str(native["id"]))
    formats = {
        **{f"windows-{arch}": [".zip"] for arch in ("x64", "arm64")},
        **{f"windows-{arch}-installers": [".exe", ".msi"] for arch in ("x64", "arm64")},
        **{f"linux-{arch}": [".deb", ".rpm", "-suse.rpm"] for arch in ("x64", "arm64")},
        **{f"linux-{arch}-appimage": [".AppImage"] for arch in ("x64", "arm64")},
        **{f"macos-{arch}": [".zip", ".dmg"] for arch in ("x64", "arm64")},
        **{f"android-{arch}": [".apk"] for arch in ("arm64", "armv7", "x64", "universal")},
        "ios-arm64-unsigned": [".ipa"],
    }
    launcher = "LumaPier-Launcher-Windows-x64"
    require(set(native["artifacts"]) == {"LumaPier-" + key for key in formats}
            and set(runs["launcher"]["artifacts"]) == {launcher}, "Check release targets")
    require({p.name for p in source.iterdir()} == {launcher, *native["artifacts"]}, "Unexpected input")
    for target, extensions in formats.items():
        engine, files = verify_package(source, target, extensions)
        require(engine == "1.5.5", "Unexpected RustDesk version")
        for path in files:
            shutil.copyfile(path, output / path.name)
    bundle = source / launcher / "LumaPier-Windows-x64.zip"
    sidecar = bundle.with_suffix(".zip.sha256")
    require(set(bundle.parent.iterdir()) == {bundle, sidecar}
            and sidecar.read_text(encoding="ascii").strip() == f"{digest(bundle)}  {bundle.name}",
            "Check launcher package and checksum")
    with ZipFile(bundle) as archive:
        files = [p.filename for p in archive.infolist() if not p.is_dir()]
        require(len(files) == len(set(files)) == 107 and archive.testzip() is None
                and {p.split("/")[0] for p in files} == {"LumaPier.exe", "runtime", "LICENCE", "README.md"}
                and "runtime/rustdesk.exe" in files and all(".." not in p.split("/") for p in files),
                "Unexpected launcher contents")
    for path in (bundle, sidecar):
        shutil.copyfile(path, output / path.name)


def stage(work, plan):
    runs = plan["runs"]
    require(set(runs) == WORKFLOWS.keys(), "Unexpected or missing workflow")
    source, output = work / "artifacts", work / "release"
    source.mkdir()
    output.mkdir()
    for key, definition in runs.items():
        run_info(key, definition)
    validate_sources(runs)
    for definition in runs.values():
        if "artifacts" in definition:
            fetch(source, definition)
    package(source, output, runs)
    files = sorted(p.name for p in output.iterdir())
    require(len(files) == 25, "Incorrect release asset count")
    build = {"repository": REPO, "version": plan["version"], "revision": os.environ["GITHUB_SHA"],
             "distribution": "prerelease", "runs": runs, "assets": files}
    (output / "BUILDINFO.json").write_text(json.dumps(build, indent=2, sort_keys=True) + "\n", encoding="utf8")
    notes = NOTES.read_text(encoding="utf8")
    require(plan["version"] in notes and "## 一、" in notes and "## 二、" in notes, "Check release notes")
    prefix = f"https://github.com/{REPO}/releases/download/{plan['version']}/"
    links = set(re.findall(r"\]\(" + re.escape(prefix) + r"([^\s)]+)\)", notes))
    require(links == {*files, "BUILDINFO.json", "SHA256SUMS"}, "Check the download links in the release notes")
    (output / "RELEASE.zh-CN.md").write_text(notes, encoding="utf8")
    lines = [f"{digest(p)}  {p.name}\n" for p in sorted(output.iterdir())]
    (output / "SHA256SUMS").write_text("".join(lines), encoding="ascii")
    print(f"PASS  {len(lines) + 1} release attachments, including provenance and checksums")


def publish(output, tag):
    require(os.environ["GITHUB_REF"] == "refs/tags/" + tag, "Only publish the reviewed tag")
    subprocess.run(["git", "merge-base", "--is-ancestor", "HEAD", "origin/" + BRANCH], check=True)
    subprocess.run(["sha256sum", "--strict", "--check", "SHA256SUMS"], cwd=output, check=True)
    files = {p.name: p for p in output.iterdir()}
    expected = {name: ("sha256:" + digest(p), p.stat().st_size) for name, p in files.items()}
    title = f"{TITLE} {tag} · 预发行版"
    notes = files["RELEASE.zh-CN.md"]
    gh = ["gh", "release"]

    def matches():
        return [r for r in api("/releases?per_page=100") if r["tag_name"] == tag]

    existing = matches()
    if not existing:
        require(subprocess.check_output(["git", "rev-parse", f"refs/tags/{tag}^{{commit}}"],
                                        text=True).strip() == os.environ["GITHUB_SHA"], "Tag changed")
        request = {"tag_name": tag, "target_commitish": os.environ["GITHUB_SHA"], "name": title,
                   "body": notes.read_text(encoding="utf8"), "draft": True, "prerelease": True,
                   "make_latest": "false"}
        draft = json.loads(subprocess.check_output(
            ["gh", "api", "--method", "POST", f"repos/{REPO}/releases", "--input", "-"],
            input=json.dumps(request).encode()))
        require(draft["tag_name"] == tag and draft["draft"] and draft["prerelease"], "Unexpected draft")
        # GitHub may return the new draft before the list used by gh release upload can see it.
        for delay in (1, 2, 4, 8, 15):
            time.sleep(delay)
            existing = matches()
            if existing:
                break
        require(len(existing) == 1 and existing[0]["id"] == draft["id"],
                "New draft not visible yet or ID changed. Verify the existing draft before retrying.")
    require(len(existing) == 1, "Cannot identify the release")
    release = existing[0]
    require(release["prerelease"] and release["name"] == title
            and release["body"].replace("\r\n", "\n").strip() == notes.read_text(encoding="utf8").strip(),
            "Release notes or type differ. Do not overwrite an existing release.")

    def uploaded():
        rows = api(f"/releases/{release['id']}/assets?per_page=100")
        require(all(a["state"] == "uploaded" for a in rows),
                "Incomplete upload. Review the failed draft attachment before retrying.")
        result = {a["name"]: (a.get("digest"), a["size"]) for a in rows}
        require(len(result) == len(rows) and result.items() <= expected.items(),
                "Unexpected release asset, size or digest")
        return result

    present = uploaded()
    if release["draft"]:
        missing = [path for name, path in sorted(files.items()) if name not in present]
        if missing:
            subprocess.run([*gh, "upload", tag, *missing], check=True)
        require(uploaded() == expected, "Incomplete draft")
        subprocess.run([*gh, "edit", tag, "--draft=false", "--prerelease", "--latest=false"], check=True)
    final = api("/releases/tags/" + tag)
    require(final["id"] == release["id"] and final["prerelease"] and not final["draft"]
            and uploaded() == expected, "Published version does not match draft")
    print(f"PASS  {final['html_url']} with all {len(expected)} verified attachments")


def main():
    plan = json.loads(MANIFEST.read_text(encoding="utf8"))
    tag = plan["version"]
    require(re.fullmatch(r"v\d+\.\d+\.\d+-beta\.\d+", tag), "Expected a beta version")
    require(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted" and os.environ["GITHUB_REPOSITORY"] == REPO
            and os.environ["GITHUB_REF"] in ("refs/heads/" + BRANCH, "refs/tags/" + tag)
            and subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == os.environ["GITHUB_SHA"],
            "Expected a GitHub-hosted build from this repository")
    work = Path(os.environ["RUNNER_TEMP"]) / "lumapier-release"
    if sys.argv[1:] == ["stage"]:
        work.mkdir()
        stage(work, plan)
    elif sys.argv[1:] == ["publish"]:
        publish(work / "release", tag)
    else:
        raise SystemExit("Expected stage or publish")


if __name__ == "__main__":
    main()
