"""Opt-in smoke test for a verified macOS ZIP on a disposable GitHub runner."""

from contextlib import ExitStack
import os
from pathlib import Path
import platform
import socket
import subprocess
import sys
import tempfile


PROBE = """
import socket, sys
if len(sys.argv) != 5:
    sys.exit(1)
for index, port in enumerate(sys.argv[1:]):
    family, host = (socket.AF_INET, "127.0.0.1") if index < 2 else (socket.AF_INET6, "::1")
    kind = socket.SOCK_STREAM if index % 2 == 0 else socket.SOCK_DGRAM
    try:
        with socket.socket(family, kind) as sock:
            sock.settimeout(2)
            if kind == socket.SOCK_STREAM:
                sock.connect((host, int(port)))
            else:
                sock.sendto(b"", (host, int(port)))
    except PermissionError:
        continue
    sys.exit(1)
"""

WINDOW = """
import AppKit
import CoreGraphics
import Darwin

guard let pid = Int32(CommandLine.arguments.last ?? "") else { exit(1) }
func visible() -> Bool {
    guard let app = NSRunningApplication(processIdentifier: pid), app.isFinishedLaunching,
          let windows = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID)
              as? [[String: Any]] else { return false }
    return windows.contains { window in
        guard (window[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value == pid,
              (window[kCGWindowLayer as String] as? NSNumber)?.intValue == 0,
              let bounds = window[kCGWindowBounds as String] as? [String: NSNumber]
        else { return false }
        return (bounds["Width"]?.intValue ?? 0) >= 480 && (bounds["Height"]?.intValue ?? 0) >= 320
    }
}
for _ in 0..<45 {
    if kill(pid, 0) != 0 { exit(1) }
    if visible() {
        sleep(3)
        exit(visible() ? 0 : 1)
    }
    sleep(1)
}
exit(1)
"""


def smoke():
    arch = {"macos-arm64": "arm64", "macos-x64": "x86_64"}.get(os.environ.get("TARGET"))
    if (sys.platform != "darwin" or platform.machine() != arch or os.environ.get("MACOS_UI") != "true"
            or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"
            or os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("GITHUB_REF") != "refs/heads/master"):
        raise SystemExit("Expected an explicit native macOS UI check on a hosted runner")
    binary = Path(sys.argv[1]).resolve(strict=True)
    temp = Path(os.environ["RUNNER_TEMP"]).resolve(strict=True)
    if not binary.is_relative_to(temp) or binary.name != "RustDesk":
        raise SystemExit("Expected the extracted macOS executable")
    sandbox = ["/usr/bin/sandbox-exec", "-p", "(version 1)(allow default)(deny network*)"]
    if not os.access(sandbox[0], os.X_OK):
        raise SystemExit("No per-process network sandbox is available")
    with tempfile.TemporaryDirectory(dir=temp) as home:
        env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": home, "CFFIXED_USER_HOME": home,
               "TMPDIR": home + "/", "LANG": "en_US.UTF-8"}
        options = dict(env=env, cwd=home, stdin=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        # Only our own loopback sockets are used. Connection refusal alone cannot prove isolation.
        with ExitStack() as stack:
            ports = []
            for family, host in ((socket.AF_INET, "127.0.0.1"), (socket.AF_INET6, "::1")):
                for kind in (socket.SOCK_STREAM, socket.SOCK_DGRAM):
                    sock = stack.enter_context(socket.socket(family, kind))
                    sock.bind((host, 0))
                    if kind == socket.SOCK_STREAM:
                        sock.listen()
                    ports.append(str(sock.getsockname()[1]))
            if subprocess.run([*sandbox, sys.executable, "-IS", "-c", PROBE, *ports],
                              stdout=subprocess.DEVNULL, timeout=15, **options).returncode:
                raise SystemExit("Could not confirm TCP and UDP isolation. Application not started.")
        print("Verified network denial for the macOS test process.", flush=True)
        command = [*sandbox, str(binary)]
        version = subprocess.run([*command, "--version"], stdout=subprocess.PIPE, timeout=25, **options)
        if version.returncode or os.environ["ENGINE_VERSION"].encode() not in version.stdout.splitlines():
            raise SystemExit("The sandboxed macOS version check failed")
        print("Checked macOS " + os.environ["ENGINE_VERSION"] + ".", flush=True)
        with subprocess.Popen([*command, "--no-server"], stdout=subprocess.DEVNULL, **options) as client:
            try:
                result = subprocess.run(["/usr/bin/xcrun", "swift", "-", str(client.pid)],
                                        input=WINDOW, text=True, timeout=120)
                if result.returncode or client.poll() is not None:
                    raise SystemExit("Could not confirm a visible window owned by the offline client")
                print("The offline macOS application window remained visible for three seconds.")
            finally:
                if client.poll() is None:
                    client.terminate()
                    try:
                        client.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        client.kill()


if __name__ == "__main__":
    smoke()
