"""Oracle-backed tests for the managed Muse Atlas MCP settings merge."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("atlas-mcp-settings.py")


class AtlasSettingsTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.settings = self.root / "settings.json"
        self.server = self.root / "server.json"
        self.managed = {
            "command": "/nix/store/test-mcpx/bin/mcpx",
            "args": ["serve"],
            "env": {
                "MCPX_CONFIG": "/nix/store/test-config.json",
                "MCPX_DAEMON_ENDPOINT": "\${MCPX_DAEMON_ENDPOINT}",
                "MCPX_SURFACE_BINDING": "muse",
            },
        }
        self.server.write_text(json.dumps(self.managed))

    def run_script(self, *args, expected=0):
        result = subprocess.run(
            [sys.executable, str(SCRIPT), *args],
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, expected, result.stderr)
        return result

    def invoke(self, mode, *extra, expected=0):
        return self.run_script(
            "--settings",
            str(self.settings),
            "--server-json",
            str(self.server),
            "--mode",
            mode,
            *extra,
            expected=expected,
        )

    def test_enable_preserves_existing_muse_settings_and_binds_only_endpoint(self):
        original = {
            "theme": "dark",
            "mcpServers": {"other": {"command": "other-server"}},
        }
        self.settings.write_text(json.dumps(original))
        self.invoke("enable")
        saved = json.loads(self.settings.read_text())
        self.assertEqual(saved["theme"], "dark")
        self.assertEqual(saved["mcpServers"]["other"], {"command": "other-server"})
        self.assertEqual(saved["mcpServers"]["mcpx-atlas"], self.managed)
        self.assertNotIn("token", self.settings.read_text().lower())

    def test_disable_removes_only_managed_entry(self):
        self.settings.write_text(
            json.dumps(
                {
                    "theme": "dark",
                    "mcpServers": {
                        "other": {"command": "other-server"},
                        "mcpx-atlas": self.managed,
                    },
                }
            )
        )
        self.invoke("disable")
        saved = json.loads(self.settings.read_text())
        self.assertEqual(
            saved,
            {
                "theme": "dark",
                "mcpServers": {"other": {"command": "other-server"}},
            },
        )

    def test_refuses_to_replace_unmanaged_entry(self):
        original = {"mcpServers": {"mcpx-atlas": {"command": "user-server"}}}
        self.settings.write_text(json.dumps(original))
        self.invoke("enable", expected=1)
        self.assertEqual(json.loads(self.settings.read_text()), original)

    def test_unknown_argument_fails_before_touching_settings(self):
        self.invoke("enable", "--unexpected", expected=2)
        self.assertFalse(self.settings.exists())


if __name__ == "__main__":
    unittest.main()
