"""Verify the legacy launcher forwards to the current desktop development script."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class StartupForwardingTests(unittest.TestCase):
    @unittest.skipUnless(shutil.which("pwsh") or shutil.which("powershell"), "PowerShell required")
    def test_forwards_development_options_and_accepts_legacy_no_browser(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            entry = root / "start.ps1"
            shutil.copyfile(Path(__file__).resolve().parents[1] / entry.name, entry)
            (root / "migration").mkdir()
            (root / "migration/run-dev.ps1").write_text(
                "param([switch]$Build,[switch]$Check,[string]$SmokeOutput)\n"
                "ConvertTo-Json -Compress @($Build.IsPresent,$Check.IsPresent,$SmokeOutput)\n",
                encoding="utf-8-sig",
            )
            result = subprocess.run(
                [shutil.which("pwsh") or shutil.which("powershell"), "-NoProfile",
                 "-ExecutionPolicy", "Bypass", "-File", str(entry), "-NoBrowser",
                 "-Build", "-Check", "-SmokeOutput", "smoke output"],
                capture_output=True, text=True, check=True, timeout=30,
            )
            self.assertEqual(json.loads(result.stdout), [True, True, "smoke output"])
