"""Exercise the local choice and the single-winner journal through the actual entry points."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from datetime import UTC, datetime
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from selection import Handoffs, installed_handlers
from test_selection import fixture

BOTH = "meeting-planner,focus-block"
HANDLERS = installed_handlers(BOTH)


class TicketTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "journal.sqlite3"
        self.file = Path(tmp.name) / "date.json"
        self.value = dict(fixture(), expires_at="2099-03-08T12:00:00Z")
        self.original = json.dumps(self.value)
        self.file.write_text(self.original)
        self.journal = Handoffs(self.path)

    def tearDown(self):
        self.assertEqual(self.file.read_text(), self.original)

    def cli(self, *args, status=0):
        command = [sys.executable, str(Path(__file__).with_name("planner.py")), *map(str, args)]
        result = subprocess.run(command, capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, status, result.stderr)
        if status:
            self.assertEqual(result.stdout, "")
        return result.stdout if status == 0 else result.stderr

    def rows(self):
        with closing(self.journal.connect()) as db:
            return db.execute("SELECT recipient, origin FROM date_drafts").fetchall()

    def test_real_cli_choices_and_missing_handler(self):
        source = ["--selection-file", self.file]
        for command in ("review", "draft"):
            self.assertIn("portable", self.cli(command, *source, "--handlers", "none"))
            options = self.cli(command, *source, "--handlers", BOTH)
            self.assertIn("Choose", options)
            self.assertIn("focus-block", options)
            self.assertNotIn("Local meeting draft", options)
            for invalid in ("none,meeting-planner", "unknown", "focus-block,focus-block", ""):
                self.cli(command, *source, "--handlers", invalid, status=2)
        self.assertIn("Focus time", self.cli("draft", *source, "--handlers", "focus-block"))
        self.assertEqual(json.loads(self.cli("portable", *source))["selection"], self.value["selection"])
        self.assertFalse(self.path.exists())

    def test_reopen_after_lost_reply_and_removed_recipient(self):
        issued = self.cli("review", "--issue", "--selection-file", self.file, "--journal", self.path)
        ticket = issued.splitlines()[0].removeprefix("Ticket: ")
        self.assertRegex(ticket, "^[0-9a-f]{32}$")
        self.assertEqual(self.path.stat().st_mode & 0o077, 0)
        local = ["--journal", self.path, "--ticket", ticket]
        selected = [*local, "--recipient", "focus-block", "--from-zone", "America/Chicago"]
        self.cli("draft", *selected, "--save", status=2)
        self.cli("draft", *local, "--handlers", BOTH, "--save", status=2)
        self.assertEqual(self.rows(), [(None, None)])
        self.cli("draft", *selected, "--handlers", BOTH, "--save")
        for command in (["--save", *selected], local):
            output = self.cli("draft", "--handlers", BOTH, *command)
            self.assertIn("Initial draft saved.", output)
            self.assertIn("2026-03-08 09:00-05:00", output)
            self.assertIn("Duration: 60", output)
        self.cli("draft", *local, "--recipient", "meeting-planner", "--save", status=2)
        self.cli("draft", *local, "--from-zone", "UTC", "--handlers", BOTH, status=2)
        self.cli("review", *local, "--revoke", status=2)
        self.assertEqual(self.rows(), [("focus-block", "America/Chicago")])

    def test_revoke_or_expire_after_preview(self):
        for reason in ("revoke", "expire"):
            ticket = self.journal.issue(self.value)
            args = ["--ticket", ticket, "--journal", self.path]
            self.assertIn("No draft was saved", self.cli("draft", *args))
            if reason == "revoke":
                for _ in range(2):
                    self.cli("review", *args, "--revoke")
                self.cli("draft", *args, "--recipient", "meeting-planner", "--save", status=2)
                self.assertEqual(self.rows(), [])
            else:
                class Clock(datetime):
                    @classmethod
                    def now(cls, tz=None):
                        return cls(2099, 3, 8, 12, tzinfo=UTC)
                with patch("selection.datetime", Clock), self.assertRaisesRegex(ValueError, "expired"):
                    self.journal.save(ticket, HANDLERS, "focus-block", "UTC")
                self.assertEqual(self.rows(), [(None, None)])

    def test_racing_clients_have_one_winner_per_ticket(self):
        # Oracle: all successes agree on one recipient, each other recipient loses,
        # and two separate offers of the same date have independent outcomes.
        for _ in range(2):
            ticket = self.journal.issue(self.value)

            def submit(choice):
                try:
                    Handoffs(self.path).save(ticket, HANDLERS, choice, "UTC")
                    return choice
                except ValueError as error:
                    self.assertIn("already saved", str(error))
                    return None

            with ThreadPoolExecutor(max_workers=8) as pool:
                receipts = list(pool.map(submit, BOTH.split(",") * 16))
            winner = self.journal.open(ticket, None, None)[1]
            self.assertEqual(receipts.count(winner), 16)
            self.assertEqual(receipts.count(None), 16)
            self.assertEqual(set(receipts), {winner, None})
        self.assertEqual(len(self.rows()), 2)
