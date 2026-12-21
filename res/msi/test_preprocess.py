"""Exercise MSI generation in a disposable directory, without executing a client."""

from pathlib import Path
import runpy
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET


class MsiPreprocessTest(unittest.TestCase):
    def setUp(self):
        source = Path(__file__).resolve().parent
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.msi = self.root / "res" / "msi"
        self.package = self.msi / "Package"
        self.resources = self.package / "Resources"
        self.dist = self.root / "程序 files"
        self.dist.mkdir()
        (self.dist / "data & assets.txt").write_text("test", encoding="utf-8")
        shutil.copytree(source / "Package", self.package,
                        ignore=shutil.ignore_patterns("bin", "obj", "Resources"))
        shutil.copy(source / "preprocess.py", self.msi)
        shutil.copy(source.parent / "icon.ico", self.msi.parent)
        shutil.copy(source.parents[1] / "LICENCE", self.root)

    def generate(self, name, *options):
        script = str(self.msi / "preprocess.py")
        exe = self.dist / (name + ".exe")
        exe.touch()
        args = [script, "--app-name", name, "--revision-version", "0",
                "--arp", "-d", str(self.dist), *options]
        with patch.object(sys, "argv", args), patch(
            "subprocess.check_output", side_effect=["1.5.5", "2026-01-01 00:00"]
        ) as read:
            runpy.run_path(script, run_name="__main__")
            self.assertEqual(read.call_args_list[0].args[0], [str(exe), "--version"])
        return ET.parse(self.resources / "Package.wxl").getroot()

    def test_chinese_product_and_rebuild(self):
        language = self.generate("LumaPier")
        self.assertEqual(language.get("Culture"), "zh-cn")
        strings = {entry.get("Id"): entry.get("Value") for entry in language}
        self.assertEqual(strings["ProductLanguage"], "2052")
        self.assertEqual(strings["SC_Client"], "LumaPier")
        self.assertEqual(strings["SC_Uninstall"], "卸载 LumaPier")
        self.assertIn("GNU AFFERO GENERAL PUBLIC LICENSE",
                      (self.resources / "License.rtf").read_text(encoding="ascii"))
        arp = ET.parse(self.package / "Fragments" / "AddRemoveProperties.wxs")
        self.assertEqual(arp.find(".//{*}Property[@Id='ARPHELPLINK']").get("Value"),
                         "https://github.com/xjfyt/LumaPier/issues")
        components = self.package / "Components" / "RustDesk.wxs"
        first = components.read_bytes()
        self.generate("LumaPier")
        self.assertEqual(first, components.read_bytes())
        self.assertEqual(len(ET.parse(components).findall(".//{*}File")), 2)
        variables = (self.package / "Includes.wxi").read_text(encoding="utf-8")
        self.assertEqual(variables.count('Manufacturer="LumaPier"'), 1)
        self.assertIn('ProductLower="lumapier"', variables)

    def test_custom_template_remains_english(self):
        language = self.generate("RDAPPNAM", "--template")
        self.assertEqual(language.get("Culture"), "en-us")
        self.assertEqual(language.find("{*}String[@Id='SC_Client']").get("Value"), "RDAPPNAM")
        components = ET.parse(self.package / "Components" / "RustDesk.wxs")
        self.assertEqual(components.find(".//{*}File[@Id='App.exe']").get("DiskId"), "2")


if __name__ == "__main__":
    unittest.main()
