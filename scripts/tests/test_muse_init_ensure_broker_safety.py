#!/usr/bin/env python3
"""Hermetic behavioral tests of the extracted secrets-broker supervisor leg.

Oracle: UNKNOWN, serving, refreshing, young, or child-busy brokers are inert.
Only explicit idle health permits stopping an old broker; socket removal and
spawn require ALL matching PIDs proved absent or zombie. ps failure/empty output
is not exit evidence. The generated matrix checks these invariants against
recorded fake operations, never a real broker, signal, network, or sleep.
"""

import itertools
import os
import socket
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "muse" / "init-ensure.sh"
IDLE = '{"serving":false,"refreshing":false}'

FAKES = r"""
record() { printf '%s\n' "$*" >>"$TRACE"; }
pgrep() {
  if [ "$1" = -P ]; then [ "$CHILD" = 1 ]; return; fi
  [ "$PGREP_ERROR" = 0 ] || return 2
  local found=1
  if [ "$(cat "$STATE")" != absent ]; then echo 101; found=0; fi
  if [ "$OTHER" = 1 ]; then echo 202; found=0; fi
  return "$found"
}
curl() {
  local body="$TCP_BODY" rc="$TCP_RC"
  if [[ "$*" == *--unix-socket* ]]; then body="$UDS_BODY"; rc="$UDS_RC"; fi
  printf '%s' "$body"
  return "$rc"
}
ps() {
  if [[ "$*" == *etimes=* ]]; then echo "$AGE"; return; fi
  [ "$PS_MODE" != error ] || { echo Z; return 1; }
  [ "$PS_MODE" != empty ] || return 0
  if [[ "$*" == *' -p 202' ]]; then echo S; return; fi
  if [ "$(cat "$STATE")" = zombie ]; then echo ' Z '; else echo S; fi
}
kill() {
  if [ "$1" = -0 ]; then
    [ "$2" = 202 ] && return 0
    [ "$(cat "$STATE")" != absent ]; return
  fi
  record "kill $*"
  if [ "$EXIT_ON" = term ] || { [ "$EXIT_ON" = kill ] && [ "$1" = -9 ]; }; then
    printf '%s' "$AFTER_EXIT" >"$STATE"
  fi
  return 0
}
sleep() { record sleep; }
rm() { record "rm $*"; }
flock() {
  record flock
  if [ "$ARRIVE_AT_LOCK" = 1 ]; then printf live >"$STATE"; fi
  return 0
}
setsid() { record spawn; }
"""


class SecretsBrokerSafetyTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        source = SCRIPT.read_text()
        start = source.index("# --- Sandbox-local secrets broker")
        end = source.index("# --- gh credential-cache daemon", start)
        cls.block = source[start:end]

    def run_leg(self, **overrides):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / ".config/secrets-broker").mkdir(parents=True)
            (root / ".cache/secrets-broker").mkdir(parents=True)
            (root / ".config/secrets-broker/token").write_text("fake")
            state = root / "state"
            state.write_text(overrides.pop("initial", "live"))
            trace = root / "trace"
            trace.touch()
            env = dict(
                os.environ,
                STATE=str(state),
                TRACE=str(trace),
                UDS_BODY=IDLE,
                TCP_BODY=IDLE,
                UDS_RC="0",
                TCP_RC="0",
                AGE="1000",
                CHILD="0",
                OTHER="0",
                PS_MODE="normal",
                EXIT_ON="term",
                AFTER_EXIT="absent",
                PGREP_ERROR="0",
                ARRIVE_AT_LOCK="0",
            )
            present = overrides.pop("socket_present", False)
            expect_log = overrides.pop("expect_log", False)
            env.update({key: str(value) for key, value in overrides.items()})
            sock = socket.socket(socket.AF_UNIX)
            try:
                if present:
                    sock.bind(str(root / ".config/secrets-broker/broker.sock"))
                block = self.block.replace("/home/hatch", str(root))
                result = subprocess.run(
                    [
                        "bash",
                        "-c",
                        "set -u\nFLEET_BIN_OK=fake\n" + FAKES + block + "\nwait\n",
                    ],
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                if expect_log:
                    self.assertIn(
                        "keeping socket and skipping respawn",
                        (root / ".cache/secrets-broker/broker.log").read_text(),
                    )
                return trace.read_text().splitlines()
            finally:
                sock.close()

    def test_unknown_health_matrix_is_inert_even_without_socket(self):
        unknown = [
            "",
            '{"serving":false,"refreshing":false',
            "not json",
            '{"serving":false,"refreshing":"false"}',
            '{"refreshing":false}',
            "[]",
            "null",
            IDLE + " trailing",
            '{"serving":0,"refreshing":false}',
        ]
        for body, present in itertools.product(unknown, [False, True]):
            with self.subTest(body=body, socket_present=present):
                self.assertEqual(
                    self.run_leg(UDS_BODY=body, TCP_BODY=body, socket_present=present),
                    [],
                )

    def test_failed_curl_discards_even_complete_or_partial_output(self):
        for body in [IDLE, IDLE[:-1]]:
            with self.subTest(body=body):
                self.assertEqual(
                    self.run_leg(UDS_BODY=body, TCP_BODY=body, UDS_RC=28, TCP_RC=18), []
                )

    def test_positive_health_on_either_leg_wins(self):
        for flag, leg, present in itertools.product(
            ["serving", "refreshing"], ["UDS_BODY", "TCP_BODY"], [False, True]
        ):
            body = '{"serving":false,"refreshing":false}'.replace(
                f'"{flag}":false', f'"{flag}":true'
            )
            with self.subTest(flag=flag, leg=leg, present=present):
                self.assertEqual(
                    self.run_leg(**{leg: body, "socket_present": present}), []
                )

    def test_young_or_child_busy_broker_is_inert(self):
        for overrides in [{"AGE": 899}, {"CHILD": 1}]:
            with self.subTest(**overrides):
                self.assertEqual(self.run_leg(**overrides), [])

    def test_idle_whitespace_json_and_one_unknown_leg_can_restart(self):
        for leg in ["UDS_BODY", "TCP_BODY"]:
            with self.subTest(leg=leg):
                events = self.run_leg(
                    **{
                        leg: '{ "serving" : false, "refreshing" : false }',
                        ("TCP_BODY" if leg == "UDS_BODY" else "UDS_BODY"): "",
                    }
                )
                self.assertEqual(events[0], "kill 101")
                self.assertTrue(events[1].startswith("rm -f "), events)
                self.assertEqual(events[2:], ["flock", "spawn"])

    def test_ps_failure_or_empty_does_not_prove_exit(self):
        for mode in ["error", "empty", "normal"]:
            with self.subTest(mode=mode):
                events = self.run_leg(PS_MODE=mode, EXIT_ON="never", expect_log=True)
                self.assertEqual(events.count("sleep"), 20)
                self.assertIn("kill -9 101", events)
                self.assertFalse(
                    any(e.startswith("rm ") or e == "spawn" for e in events)
                )

    def test_pid_absence_is_exit_evidence_even_when_ps_is_unavailable(self):
        for mode in ["error", "empty"]:
            with self.subTest(mode=mode):
                events = self.run_leg(PS_MODE=mode)
                self.assertEqual(events[0], "kill 101")
                self.assertTrue(events[1].startswith("rm -f "), events)
                self.assertEqual(events[2:], ["flock", "spawn"])

    def test_term_kill_and_zombie_exit_allow_recovery(self):
        for exit_on, after in itertools.product(["term", "kill"], ["absent", "zombie"]):
            with self.subTest(exit_on=exit_on, after=after):
                events = self.run_leg(EXIT_ON=exit_on, AFTER_EXIT=after)
                self.assertEqual("kill -9 101" in events, exit_on == "kill")
                self.assertEqual(events.count("sleep"), 15 if exit_on == "kill" else 0)
                self.assertTrue(any(e.startswith("rm ") for e in events))
                self.assertEqual(events[-2:], ["flock", "spawn"])

    def test_remaining_live_pid_preserves_socket_and_blocks_spawn(self):
        for after in ["absent", "zombie"]:
            with self.subTest(after=after):
                self.assertEqual(self.run_leg(OTHER=1, AFTER_EXIT=after), ["kill 101"])

    def test_absent_broker_can_spawn_but_pgrep_error_blocks_it(self):
        self.assertEqual(self.run_leg(initial="absent"), ["flock", "spawn"])
        self.assertEqual(self.run_leg(initial="absent", PGREP_ERROR=1), [])

    def test_broker_arriving_at_spawn_lock_blocks_spawn(self):
        self.assertEqual(self.run_leg(initial="absent", ARRIVE_AT_LOCK=1), ["flock"])


if __name__ == "__main__":
    unittest.main()
