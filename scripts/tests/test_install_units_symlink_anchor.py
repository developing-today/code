"""Symlink-decoy regressions for janitor/reaper installers (#24251).

Invoking an installer through a symlink in a decoy tree must install
the real tree's payload and unit templates. If the script path cannot
be resolved, the installer must fail closed before creating anything.
"""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
INSTALLERS = [
    ("cargo-target-janitor", "cargo_target_janitor.py"),
    ("worktree-janitor", "worktree_janitor.py"),
    ("yard-reaper", "yard_reaper.py"),
]


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


class InstallUnitsSymlinkAnchorTests(unittest.TestCase):
    def run_installer(self, tool, payload, *, fail_readlink=False):
        tmp = Path(tempfile.mkdtemp(prefix=f"{tool}-anchor-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        real = tmp / "real"
        decoy = tmp / "decoy"
        home = tmp / "home"
        fake_bin = tmp / "fake-bin"
        source = ROOT / "infra" / tool / "systemd" / "install-units.sh"
        write(real / "systemd" / "install-units.sh", source.read_text(encoding="utf-8"))
        for tree, marker in ((real, "REAL"), (decoy, "DECOY")):
            write(tree / "bin" / payload, f"{marker} payload\n")
            if tool == "worktree-janitor":
                write(
                    tree / "bin" / "worktree_inventory.py",
                    f"{marker} inventory payload\n",
                )
                write(
                    tree / "systemd" / "worktree-inventory.service",
                    f"{marker} inventory service\n",
                )
                write(
                    tree / "systemd" / "worktree-inventory.timer",
                    f"{marker} inventory timer\n",
                )
            write(tree / "systemd" / f"{tool}.service", f"{marker} service\n")
            write(tree / "systemd" / f"{tool}.timer", f"{marker} timer\n")
        link = decoy / "systemd" / "install-units.sh"
        link.symlink_to(real / "systemd" / "install-units.sh")
        write(fake_bin / "systemctl", "#!/usr/bin/env bash\nexit 0\n")
        (fake_bin / "systemctl").chmod(0o755)
        if fail_readlink:
            write(fake_bin / "readlink", "#!/usr/bin/env bash\nexit 1\n")
            (fake_bin / "readlink").chmod(0o755)
        env = dict(os.environ)
        env["HOME"] = str(home)
        env["XDG_CONFIG_HOME"] = str(home / ".config")
        env["PATH"] = f"{fake_bin}:{env['PATH']}"
        result = subprocess.run(
            ["bash", str(link)], env=env, text=True, capture_output=True, timeout=30
        )
        return home, result

    def test_symlink_invocation_installs_real_tree(self):
        for tool, payload in INSTALLERS:
            with self.subTest(tool=tool):
                home, result = self.run_installer(tool, payload)
                self.assertEqual(result.returncode, 0, result.stderr)
                installed = home / ".local" / "bin" / tool
                unit_dir = home / ".config" / "systemd" / "user"
                self.assertEqual(
                    installed.read_text(encoding="utf-8"), "REAL payload\n"
                )
                if tool == "worktree-janitor":
                    self.assertEqual(
                        (home / ".local" / "bin" / "worktree-inventory").read_text(
                            encoding="utf-8"
                        ),
                        "REAL inventory payload\n",
                    )
                    self.assertEqual(
                        (unit_dir / "worktree-inventory.service").read_text(
                            encoding="utf-8"
                        ),
                        "REAL inventory service\n",
                    )
                    self.assertEqual(
                        (unit_dir / "worktree-inventory.timer").read_text(
                            encoding="utf-8"
                        ),
                        "REAL inventory timer\n",
                    )
                self.assertEqual(
                    (unit_dir / f"{tool}.service").read_text(encoding="utf-8"),
                    "REAL service\n",
                )
                self.assertEqual(
                    (unit_dir / f"{tool}.timer").read_text(encoding="utf-8"),
                    "REAL timer\n",
                )

    def test_unresolvable_script_path_fails_closed(self):
        for tool, payload in INSTALLERS:
            with self.subTest(tool=tool):
                home, result = self.run_installer(tool, payload, fail_readlink=True)
                self.assertEqual(result.returncode, 1)
                self.assertIn(f"{tool}: cannot resolve script path", result.stderr)
                self.assertFalse((home / ".local" / "bin" / tool).exists())

    def test_installers_resolve_before_anchoring(self):
        for tool, _payload in INSTALLERS:
            with self.subTest(tool=tool):
                text = (
                    ROOT / "infra" / tool / "systemd" / "install-units.sh"
                ).read_text(encoding="utf-8")
                self.assertIn('readlink -f -- "${BASH_SOURCE[0]}"', text)
                self.assertIn('dirname -- "$script_path"', text)
                self.assertIn("pwd -P", text)
                self.assertNotIn('dirname -- "${BASH_SOURCE[0]}"', text)


if __name__ == "__main__":
    unittest.main()
