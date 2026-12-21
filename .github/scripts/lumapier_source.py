"""Select source jobs and verify their build outputs. Uses only the Python standard library."""

import hashlib
import json
import mmap
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
from zipfile import ZIP_DEFLATED, ZipFile

# The target/toolchain pairs follow flutter-build.yml. Dispatch values never enter a shell.
JOBS = {
    "windows": [
        {"id": "windows-x64", "os": "windows-2022", "arch": "x86_64", "target": "x86_64-pc-windows-msvc",
         "flutter-arch": "x64", "vcpkg-triplet": "x64-windows-static", "build-args": "--vram"},
        {"id": "windows-arm64", "os": "windows-11-arm", "arch": "aarch64", "target": "aarch64-pc-windows-msvc",
         "flutter-arch": "arm64", "vcpkg-triplet": "arm64-windows-static", "build-args": ""},
    ],
    "macos": [
        {"id": "macos-x64", "os": "macos-26-intel", "arch": "x86_64", "target": "x86_64-apple-darwin",
         "vcpkg-triplet": "x64-osx", "extra-build-args": ""},
        {"id": "macos-arm64", "os": "macos-26", "arch": "aarch64", "target": "aarch64-apple-darwin",
         "vcpkg-triplet": "arm64-osx", "extra-build-args": "--screencapturekit"},
    ],
    "linux": [
        {"id": "linux-x64", "os": "ubuntu-22.04", "arch": "x86_64", "target": "x86_64-unknown-linux-gnu",
         "vcpkg-triplet": "x64-linux", "deb_arch": "amd64", "distro": "ubuntu18.04"},
        {"id": "linux-arm64", "os": "ubuntu-22.04-arm", "arch": "aarch64", "target": "aarch64-unknown-linux-gnu",
         "vcpkg-triplet": "arm64-linux", "deb_arch": "arm64", "distro": "ubuntu18.04"},
    ],
    "android": [
        {"id": "android-arm64", "target": "aarch64-linux-android", "abi": "arm64-v8a", "script": "arm64",
         "ndk": "aarch64-linux-android", "flutter": "android-arm64", "machine": 183},
        {"id": "android-armv7", "target": "armv7-linux-androideabi", "abi": "armeabi-v7a", "script": "arm",
         "ndk": "arm-linux-androideabi", "flutter": "android-arm", "machine": 40},
        {"id": "android-x64", "target": "x86_64-linux-android", "abi": "x86_64", "script": "x64",
         "ndk": "x86_64-linux-android", "flutter": "android-x64", "machine": 62},
    ],
}


def plan(text):
    selected = set(re.split(r"[\s,]+", text.strip()))
    ios = {"ios", "ios-arm64", "ios-arm64-unsigned"}
    supported = {"all", *ios, "android-universal", *JOBS}
    supported.update(job["id"] for jobs in JOBS.values() for job in jobs)
    if not selected or selected - supported:
        raise SystemExit("Unsupported target. See docs/06-build/02-source.md")
    universal = bool({"android", "all", "android-universal"} & selected)
    if universal:
        selected.add("android")
    result = {"universal": universal, "ios": bool({"all", *ios} & selected)}
    for platform, jobs in JOBS.items():
        result[platform] = [j for j in jobs if {"all", platform, j["id"]} & selected]
    return result


def check_pe(stream, target, name):
    machine = 0xAA64 if target.removesuffix("-installers").endswith("arm64") else 0x8664
    header = stream.read(64)
    if len(header) != 64 or header[:2] != b"MZ":
        raise SystemExit(f"Invalid Windows executable: {name}")
    stream.seek(struct.unpack_from("<I", header, 60)[0])
    if stream.read(6) != b"PE\0\0" + struct.pack("<H", machine):
        raise SystemExit(f"Wrong PE architecture in {name}")


def windows_zip(root, output):
    # Keep the CI staging name private. Users should extract a single LumaPier directory.
    with ZipFile(output, "w", compression=ZIP_DEFLATED) as archive:
        for path in sorted(root.rglob("*")):
            archive.write(path, Path("LumaPier") / path.relative_to(root))
    return output


def check_windows(path, target):
    with ZipFile(path) as archive:
        names = archive.namelist()
        if (len(names) != len(set(n.casefold() for n in names))
                or any(not n.startswith("LumaPier/") or ".." in n.split("/") or "\\" in n for n in names)
                or any(n.casefold() == "lumapier/rustdesk.exe" for n in names)):
            raise SystemExit("Unexpected Windows archive layout")
        for name in ["LumaPier.exe", "librustdesk.dll", "flutter_windows.dll"]:
            entry = "LumaPier/" + name
            if entry not in names:
                raise SystemExit(f"Missing {entry}")
            with archive.open(entry) as stream:
                check_pe(stream, target, name)


def check_windows_installers(files, target):
    if len(files) != 2 or {p.suffix for p in files} != {".exe", ".msi"}:
        raise SystemExit("Expected one Windows setup EXE and one MSI")
    exe, msi = sorted(files, key=lambda p: p.suffix)
    with exe.open("rb") as setup, msi.open("rb") as package:
        check_pe(setup, target, exe.name)
        if package.read(8) != bytes.fromhex("d0 cf 11 e0 a1 b1 1a e1"):
            raise SystemExit("Expected an MSI compound file")
        # The native setup embeds the exact standalone MSI as an uncompressed resource.
        with mmap.mmap(setup.fileno(), 0, access=mmap.ACCESS_READ) as binary, \
                mmap.mmap(package.fileno(), 0, access=mmap.ACCESS_READ) as payload:
            if binary.find(payload) == -1:
                raise SystemExit("Windows setup does not contain the matching MSI")


def check_android(path, target):
    with ZipFile(path) as archive:
        expected = {j["abi"]: j["machine"] for j in JOBS["android"]
                    if target in ("android-universal", j["id"])}
        actual = {n.split("/")[1] for n in archive.namelist() if n.endswith("/librustdesk.so")}
        if actual != set(expected) or not expected:
            raise SystemExit(f"Expected {sorted(expected)}, got {sorted(actual)}")
        for abi, machine in expected.items():
            for lib in ["librustdesk", "libflutter", "libapp", "libc++_shared"]:
                name = f"lib/{abi}/{lib}.so"
                with archive.open(name) as library:
                    header = library.read(20)
                if header[:4] != b"\x7fELF" or int.from_bytes(header[18:20], "little") != machine:
                    raise SystemExit(f"Wrong ELF architecture in {name}")


def digest(path):
    sha = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(block)
    return sha.hexdigest()


def package(target, files):
    commit = os.environ["GITHUB_SHA"]
    if subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() != commit:
        raise SystemExit("Checked out revision differs from the workflow revision")
    root = Path("source-artifacts") / target
    root.mkdir(parents=True)
    if target in ("windows-x64", "windows-arm64"):
        files = [windows_zip(Path("rustdesk"), Path("windows-build.zip"))]
        check_windows(files[0], target)
    if target in ("windows-x64-installers", "windows-arm64-installers"):
        check_windows_installers([Path(name) for name in files], target)
    if not files:
        raise SystemExit(f"No files provided for {target}")
    for name in files:
        src = Path(name)
        if src.is_symlink() or not src.is_file() or not src.stat().st_size:
            raise SystemExit(f"Invalid build output: {src}")
        if src.suffix == ".apk":
            check_android(src, target)
        if src.suffix in (".zip", ".ipa", ".apk"):
            with ZipFile(src) as archive:
                if archive.testzip() is not None or not archive.namelist():
                    raise SystemExit(f"Archive verification failed: {src}")
        ext = "-suse.rpm" if src.name.endswith("-suse.rpm") else src.suffix
        output = root / f"LumaPier-{target}-{commit[:12]}{ext}"
        if output.exists():
            raise SystemExit(f"Duplicate output: {output}")
        shutil.copyfile(src, output)
    metadata = {
        "source": os.environ["GITHUB_REPOSITORY"], "commit": commit, "target": target,
        "engine_version": os.environ["VERSION"], "run": os.environ["GITHUB_RUN_ID"],
        "attempt": os.environ["GITHUB_RUN_ATTEMPT"], "distribution": "test",
    }
    (root / "build.json").write_text(json.dumps(metadata, indent=2) + "\n", encoding="utf8")
    sums = "".join(f"{digest(p)}  {p.name}\n" for p in sorted(root.iterdir()))
    (root / "SHA256SUMS").write_bytes(sums.encode("ascii"))
    print(sums)


if __name__ == "__main__":
    if sys.argv[1:] == ["plan"]:
        targets = os.environ.get("TARGETS") or Path(".github/lumapier-targets.txt").read_text(encoding="utf8")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf8") as output:
            for key, value in plan(targets).items():
                print(f"{key}={json.dumps(value, separators=(',', ':'))}", file=output)
    else:
        package(sys.argv[1], sys.argv[2:])
