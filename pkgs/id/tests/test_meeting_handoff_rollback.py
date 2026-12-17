"""Synthetic rollback witness for the local typed-date handoff journal."""

from contextlib import closing
import json
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
import unittest

from selection import Handoffs, LOCAL_DATE_DESTINATIONS
from test_selection import fixture


class HandoffRollbackTest(unittest.TestCase):
    def test_failed_update_leaves_same_ticket_retryable(self):
        with TemporaryDirectory() as scratch:
            path = Path(scratch) / "journal.sqlite3"
            source = Path(scratch) / "date.json"
            offer = dict(fixture(), expires_at="2099-03-08T12:00:00Z")
            encoded = json.dumps(offer, ensure_ascii=False).encode()
            source.write_bytes(encoded)
            journal = Handoffs(path)
            ticket = journal.issue(json.loads(source.read_bytes()))
            handlers = LOCAL_DATE_DESTINATIONS["both"]
            recipient = "meeting-planner-utc"

            # FAIL does not undo earlier changes in the statement. The
            # surrounding transaction must undo the unacknowledged receipt.
            with closing(journal.connect()) as db, db:
                db.execute("""
                    CREATE TRIGGER fail_after_receipt
                    AFTER UPDATE OF recipient ON date_drafts
                    BEGIN SELECT RAISE(FAIL, 'synthetic receipt failure'); END
                """)
            with self.assertRaisesRegex(sqlite3.IntegrityError, "synthetic receipt failure"):
                journal.save(ticket, handlers, recipient, "UTC")

            fresh = Handoffs(path)
            value, choice, origin, saved = fresh.open(ticket, None, None)
            self.assertEqual((value, choice, origin, saved), (offer, None, "UTC", False))
            with closing(fresh.connect()) as db, db:
                db.execute("DROP TRIGGER fail_after_receipt")

            _, _, first = fresh.save(ticket, handlers, recipient, "UTC")
            self.assertEqual(first.recipient, recipient)
            _, _, retry = Handoffs(path).save(ticket, handlers, recipient, "UTC")
            self.assertEqual(retry, first)
            self.assertEqual(Handoffs(path).open(ticket, None, None), (offer, recipient, "UTC", True))
            with closing(fresh.connect()) as db:
                rows = db.execute("SELECT ticket, recipient, origin FROM date_drafts").fetchall()
            self.assertEqual(rows, [(ticket, recipient, "UTC")])
            self.assertEqual(source.read_bytes(), encoded)


if __name__ == "__main__":
    unittest.main()
