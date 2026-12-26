"""Reject observer and temporary desktop builds before packaging."""

from pathlib import Path
import sys


def check(path):
    binary = Path(path).read_bytes()
    # Rust can embed UTF-8, while GetEnvironmentVariableW in a statically
    # linked Windows capture or codec object uses a wide literal.
    for flag in ("LUMAPIER_OFFICE_TRACE", "LUMAPIER_LAB_", "LP_LAB_"):
        if any(flag.encode(encoding) in binary for encoding in ("utf-8", "utf-16-le")):
            raise SystemExit(
                "检测到测试构建标记，请使用独立构建目录，以默认功能重新构建桌面客户端。"
            )


if __name__ == "__main__":
    check(sys.argv[1])
