#!/usr/bin/env python3
"""Hermetic behavioral tests of the extracted gh credential-cache daemon leg.

Oracle (#26144): the gate keeps a daemon only when its local status line
reads UP and does not report a dead mint path. A daemon that answers status
but cannot mint (`mint=dead`, e.g. spawned under a rotated-out egress-proxy
credential) is killed and respawned on the current session env. An older
daemon whose line carries no mint field keeps the UP-only gate, and a line
reporting a merely failing or untested mint path is left alone. The kill
stays argv0-verified. Every operation is a recorded fake: no real daemon,
signal, network or sleep.
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "muse" / "init-ensure.sh"

FAKES = r"""
record() { printf '%s\n' "$*" >>"$TRACE"; }
pgrep() { printf '%s\n' $PIDS; [ -n "$PIDS" ]; }
kill() { record "kill $*"; return 0; }
flock() { record flock; return 0; }
setsid() { record "spawn $*"; }
"""

UP = "127.0.0.1:4802\tUP\tentries=2 kinds:[secret=2] hits=5 misses=3 min_ttl=40s uptime=90s"


class GhCacheGateTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        source = SCRIPT.read_text()
        start = source.index("# --- gh credential-cache daemon")
        end = source.index("# --- fleet binary links", start)
        cls.block = source[start:end]

    def run_leg(self, status, status_rc=0, pids="4242", argv0=None):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fleet = root / "fleet"
            fleet.write_text(
                "#!/usr/bin/env bash\n"
                '[ "$1 $2" = "gh cache-status" ] || exit 9\n'
                'printf "%s\\n" "$STATUS_OUT"\n'
                'exit "$STATUS_RC"\n'
            )
            fleet.chmod(0o755)
            for pid in pids.split():
                (root / "proc" / pid).mkdir(parents=True)
                head = argv0 if argv0 is not None else str(fleet)
                (root / "proc" / pid / "cmdline").write_bytes(
                    head.encode() + b"\0gh\0cache-serve\0"
                )
            trace = root / "trace"
            trace.touch()
            env = dict(
                os.environ,
                TRACE=str(trace),
                STATUS_OUT=status,
                STATUS_RC=str(status_rc),
                PIDS=pids,
            )
            block = self.block.replace("/home/hatch", str(root)).replace(
                "/proc/", f"{root}/proc/"
            )
            result = subprocess.run(
                [
                    "bash",
                    "-c",
                    f"set -u\nFLEET_BIN_OK={fleet}\n" + FAKES + block + "\nwait\n",
                ],
                env=env,
                capture_output=True,
                text=True,
                timeout=15,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            lines = trace.read_text().splitlines()
            return [line.replace(str(fleet), "FLEET") for line in lines]

    def assert_kept(self, trace):
        self.assertEqual(trace, [], "a serving daemon is left alone")

    def assert_respawned(self, trace, killed=True):
        expected = ["flock"]
        if killed:
            expected.append("kill -9 4242")
        expected.append("spawn nohup FLEET gh cache-serve")
        self.assertEqual(trace, expected)

    def test_up_with_a_live_mint_path_is_kept(self):
        self.assert_kept(self.run_leg(UP + " mint=ok"))

    def test_up_with_a_dead_mint_path_is_killed_and_respawned(self):
        self.assert_respawned(self.run_leg(UP + " mint=dead"))

    def test_failing_and_untested_mint_paths_are_kept(self):
        for word in ("failing", "untested"):
            with self.subTest(word=word):
                self.assert_kept(self.run_leg(UP + f" mint={word}"))

    def test_older_daemon_without_mint_field_keeps_the_up_gate(self):
        self.assert_kept(self.run_leg(UP))

    def test_no_answer_respawns(self):
        self.assert_respawned(
            self.run_leg("127.0.0.1:4802\tDOWN\tconnection refused", status_rc=3)
        )
        self.assert_respawned(self.run_leg("", status_rc=3, pids=""), killed=False)

    def test_another_tier_cannot_vouch_for_the_local_daemon(self):
        status = "\n".join(
            [
                "127.0.0.1:4802\tUP\tentries=0 uptime=5s mint=dead",
                "https://cf.example.workers.dev\tUP\tentries=1 uptime=9s mint=ok",
            ]
        )
        self.assert_respawned(self.run_leg(status))

    def test_dead_mint_never_kills_an_unrelated_process(self):
        trace = self.run_leg(UP + " mint=dead", argv0="/usr/bin/other")
        self.assertEqual(trace, ["flock", "spawn nohup FLEET gh cache-serve"])


if __name__ == "__main__":
    unittest.main()
