#!/usr/bin/env python3
"""Strict argument-contract regression tests for fleet operator scripts (#3352, #36764).

`allow_abbrev` defaults to True in argparse, so a mistyped or abbreviated
long flag (`--appl` for `--apply`) silently resolves to the mutating
option. The operator-script argument contract (#3352) requires unknown,
abbreviated and stray arguments to be a usage error before any network
call, file write, marker or GitHub action.

Two assertions:

- corpus: every `ArgumentParser` in `scripts/fleet/**/*.py` declares
  `allow_abbrev=False`, so a new parser cannot reintroduce the hole;
- behaviour: each side-effecting probe exits 2 with "unrecognized
  arguments" when handed an abbreviated flag, so parsing fails closed
  before the observe-only default can be turned into a write.
"""

from __future__ import annotations

import re
import subprocess
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent

# (script, abbreviated flag that a prefix-matching parser would accept)
ABBREVIATED_CASES = [
    ("ci-silence/check_silence.py", "--appl"),  # --apply
    ("queue-reconcile/check_coverage.py", "--impor"),  # --import
    ("op-bws-reconcile/op_bws_reconcile.py", "--appl"),  # --apply
    ("conductor-silence/check_conductor.py", "--appl"),  # --apply
    ("queue-transport-alert/check_transport.py", "--appl"),  # --apply
    ("ci-watch-reconcile/reconcile.py", "--appl"),  # --apply
    ("secrets-door-sync/sync.py", "--dry"),  # --dry-run
    ("tip-hygiene/check_tip.py", "--large"),  # --large-blob-mib
]


class ArgumentContractCorpusTests(unittest.TestCase):
    def test_every_fleet_parser_disables_abbreviation(self):
        offenders = []
        for path in sorted((HERE).rglob("*.py")):
            if path.name == "test_strict_arg_contract.py":
                continue
            text = path.read_text(encoding="utf-8")
            for match in re.finditer("ArgumentParser\\(", text):
                window = text[match.start() : match.start() + 400]
                if "allow_abbrev" not in window:
                    offenders.append(
                        f"{path.relative_to(REPO)}:{text.count(chr(10), 0, match.start()) + 1}"
                    )
        self.assertEqual(offenders, [], "ArgumentParser without allow_abbrev=False")


class AbbreviatedFlagTests(unittest.TestCase):
    def test_abbreviated_flag_exits_two_without_work(self):
        for rel, flag in ABBREVIATED_CASES:
            script = HERE / rel
            with self.subTest(script=rel, flag=flag):
                proc = subprocess.run(
                    [sys.executable, str(script), flag],
                    check=False,
                    capture_output=True,
                    text=True,
                    timeout=120,
                    cwd=str(REPO),
                )
                self.assertEqual(
                    proc.returncode,
                    2,
                    f"{rel} {flag} exited {proc.returncode}: {proc.stderr}",
                )
                self.assertIn("unrecognized arguments", proc.stderr)
                self.assertEqual(proc.stdout.strip(), "")

    def test_bridge_mailbox_subparser_rejects_abbreviated_flag(self):
        script = HERE / "bridge-mailbox.py"
        proc = subprocess.run(
            [sys.executable, str(script), "inbox", "--mess", "--agent", "test"],
            check=False,
            capture_output=True,
            text=True,
            timeout=60,
            cwd=str(REPO),
        )
        self.assertEqual(proc.returncode, 2, proc.stderr)
        self.assertIn("unrecognized arguments", proc.stderr)


if __name__ == "__main__":
    unittest.main()
