"""Contract tests for scripts/fleet/proxy-mux-acceptance.sh (#24248).

The harness shells out to `git` and `cargo`. These tests put recording
stubs for both on PATH, so they run hermetically: no repository, no Rust
toolchain. Each stub writes the git-redirection variables it can see, so
a caller's leaked GIT_DIR or GIT_WORK_TREE reaching either one fails the
test.
"""

from __future__ import annotations

import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "fleet" / "proxy-mux-acceptance.sh"
FAKE_SHA = "0123456789abcdef0123456789abcdef01234567"
REDIRECTION = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
)

GIT_STUB = """#!/usr/bin/env bash
set -euo pipefail
{ printf 'git'; for v in %(vars)s; do [ -n "${!v+x}" ] && printf ' %%s=%%s' "$v" "${!v}"; done; echo; } >>"$STUB_LOG"
case "$*" in
  "rev-parse --show-toplevel") printf '%%s\\n' "$STUB_ROOT" ;;
  "-C $STUB_ROOT rev-parse HEAD") printf '%%s\\n' "%(sha)s" ;;
  *) echo "unexpected git call: $*" >&2; exit 97 ;;
esac
"""

CARGO_STUB = """#!/usr/bin/env bash
set -euo pipefail
{ printf 'cargo'; for v in %(vars)s; do [ -n "${!v+x}" ] && printf ' %%s=%%s' "$v" "${!v}"; done; echo; } >>"$STUB_LOG"
for arg in "$@"; do
  if [ "$arg" = --list ]; then
    printf '%%s\\n' "${STUB_LISTING-proxy_mux_acceptance_probe: test}"
    exit 0
  fi
done
echo "probe ran: $*"
"""


def write_stub(directory: Path, name: str, body: str) -> None:
    path = directory / name
    path.write_text(body % {"vars": " ".join(REDIRECTION), "sha": FAKE_SHA})
    path.chmod(path.stat().st_mode | stat.S_IXUSR)


class ProxyMuxAcceptanceTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.tmp = Path(self._tmp.name)
        self.root = self.tmp / "repo"
        (self.root / "pkgs" / "fleet").mkdir(parents=True)
        (self.root / "pkgs" / "fleet" / "Cargo.toml").write_text("[workspace]\n")
        self.decoy = self.tmp / "decoy"
        self.decoy.mkdir()
        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        write_stub(self.bin, "git", GIT_STUB)
        write_stub(self.bin, "cargo", CARGO_STUB)
        self.log = self.tmp / "calls.log"
        self.log.touch()

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def run_harness(self, *args: str, leaked: bool = False, **extra: str):
        env = {
            key: value for key, value in os.environ.items() if key not in REDIRECTION
        }
        env.update(
            PATH=f"{self.bin}{os.pathsep}{env.get('PATH', '')}",
            STUB_LOG=str(self.log),
            STUB_ROOT=str(self.root),
        )
        if leaked:
            env.update(
                GIT_DIR=str(self.decoy / ".git"),
                GIT_WORK_TREE=str(self.decoy),
                GIT_INDEX_FILE=str(self.decoy / ".git" / "index"),
                GIT_COMMON_DIR=str(self.decoy / ".git"),
            )
        env.update(extra)
        return subprocess.run(
            ["bash", str(SCRIPT), *args],
            cwd=self.tmp,
            env=env,
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )

    def calls(self) -> list[str]:
        return self.log.read_text().splitlines()

    def test_help_exits_zero_without_running_anything(self) -> None:
        result = self.run_harness("--help")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Usage:", result.stdout)
        self.assertEqual(self.calls(), [])

    def test_usage_errors_exit_two(self) -> None:
        for args in (("--bogus",), ("extra",), ("--manifest",), ("--output",)):
            with self.subTest(args=args):
                result = self.run_harness(*args)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn("usage error", result.stderr)

    def test_list_prints_the_probe_name(self) -> None:
        result = self.run_harness("--list")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "proxy_mux_acceptance_probe\n")

    def test_a_missing_probe_fails_closed(self) -> None:
        result = self.run_harness("--list", STUB_LISTING="other_test: test")
        self.assertEqual(result.returncode, 1)
        self.assertIn("acceptance test missing", result.stderr)

    def test_run_stamps_the_real_tree_and_labels_live_thresholds(self) -> None:
        output = self.tmp / "out" / "report.txt"
        result = self.run_harness("--output", str(output))
        self.assertEqual(result.returncode, 0, result.stderr)
        report = output.read_text()
        self.assertIn(f"acceptance_sha={FAKE_SHA}\n", report)
        self.assertIn("live_proxy_pair=UNVERIFIED", report)
        self.assertIn("probe ran:", report)
        self.assertIn(str(self.root / "pkgs" / "fleet" / "Cargo.toml"), report)

    def test_leaked_git_redirection_never_reaches_git_or_cargo(self) -> None:
        result = self.run_harness(leaked=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"acceptance_sha={FAKE_SHA}", result.stdout)
        calls = self.calls()
        self.assertEqual(
            [call.split()[0] for call in calls], ["git", "cargo", "git", "cargo"]
        )
        for call in calls:
            self.assertEqual(call.split()[1:], [], f"leaked into {call}")


if __name__ == "__main__":
    unittest.main()
