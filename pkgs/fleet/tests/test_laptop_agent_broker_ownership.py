#!/usr/bin/env python3
"""Oracle: the laptop-agent client never owns broker lifecycle (code#21932).

Hermetic: socket construction/connect and process-spawn surfaces are mocked;
filesystem mutations use a temporary directory. No daemon, secrets or network.
"""

import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]


def load_client():
    spec = importlib.util.spec_from_file_location(
        "laptop_agent_legacy", ROOT / "laptop-agent-legacy.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class BrokerOwnershipTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.client = load_client()
        self.client.OFFSET_DIR = self.dir
        self.client.BROKER_PID = self.dir / "broker.pid"
        self.client.BROKER_SOCK = self.dir / "broker.sock"

    def tearDown(self):
        self.tmp.cleanup()

    def test_deadline_restart_never_kills_or_unlinks_shared_broker(self):
        self.client.BROKER_PID.write_text("12345")
        self.client.BROKER_SOCK.write_text("shared fleet broker socket")
        with patch.object(self.client.os, "kill") as kill:
            self.client._restart_broker()
        kill.assert_not_called()
        self.assertEqual(
            self.client.BROKER_SOCK.read_text(), "shared fleet broker socket"
        )
        self.assertEqual(self.client.BROKER_PID.read_text(), "12345")

    def test_deadline_restart_is_safe_without_any_pid_or_socket(self):
        with patch.object(self.client.os, "kill") as kill:
            self.client._restart_broker()
        kill.assert_not_called()
        self.assertFalse(self.client.BROKER_SOCK.exists())

    def test_connect_failure_never_spawns_a_broker(self):
        sock = Mock()
        sock.connect.side_effect = OSError("connection refused")
        with patch.object(self.client.socket, "socket", return_value=sock), patch(
            "subprocess.Popen"
        ) as spawn:
            self.assertIsNone(
                self.client._broker_roundtrip("GET", "/health", None)
            )
        spawn.assert_not_called()
        self.assertEqual(sock.connect.call_count, 1)

    def test_connect_failure_leaves_existing_socket_and_pidfile_untouched(self):
        self.client.BROKER_PID.write_text("23456")
        self.client.BROKER_SOCK.write_text("socket path owned elsewhere")
        sock = Mock()
        sock.connect.side_effect = OSError("connection refused")
        with patch.object(self.client.socket, "socket", return_value=sock), patch(
            "subprocess.Popen"
        ) as spawn:
            self.assertIsNone(
                self.client._broker_roundtrip("GET", "/health", None)
            )
        spawn.assert_not_called()
        self.assertEqual(self.client.BROKER_PID.read_text(), "23456")
        self.assertEqual(
            self.client.BROKER_SOCK.read_text(), "socket path owned elsewhere"
        )


if __name__ == "__main__":
    unittest.main()
