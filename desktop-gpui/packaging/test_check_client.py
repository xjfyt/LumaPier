"""Exercise the desktop preflight with both native and Rust literals."""

from pathlib import Path
import tempfile
import unittest

from check_client import check


class ClientPreflight(unittest.TestCase):
    def test_default_binary(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "LumaPier"
            path.write_bytes(b"\x7fELF\x00LUMAPIER_PUBLIC_PROFILE\x00\xff")
            check(path)

    def test_instrumented_binary(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "LumaPier.exe"
            for name in ("LUMAPIER_OFFICE_TRACE", "LUMAPIER_LAB_VIEWER", "LP_LAB_CPU"):
                for encoding in ("utf-8", "utf-16-le"):
                    with self.subTest(name=name, encoding=encoding):
                        path.write_bytes(b"MZ\x00\xff" + name.encode(encoding) + b"\x00\x00")
                        with self.assertRaises(SystemExit):
                            check(path)


if __name__ == "__main__":
    unittest.main()
