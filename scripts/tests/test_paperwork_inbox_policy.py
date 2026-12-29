import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import paperwork_inbox_policy as pi


class PaperworkInboxTest(unittest.TestCase):
    def setUp(self):
        self.box = pi.Inbox()
        self.a = self.box.import_doc("receipt.txt", b"same")
        self.b = self.box.import_doc("receipt.txt", b"same")
        self.c = self.box.import_doc("receipt.txt", b"different")

    def test_byte_identical_duplicates_shown(self):
        self.assertEqual(self.box.duplicate_groups(), [[self.a, self.b]])

    def test_same_named_distinct_stay_separate(self):
        self.assertNotEqual(
            self.box.docs[self.a]["hash"], self.box.docs[self.c]["hash"]
        )
        self.assertEqual(len(self.box.docs), 3)

    def test_filing_requires_confirmation(self):
        r = self.box.file(self.a, "filed/receipt.txt")
        self.assertEqual(r["refusal"], "unconfirmed")
        self.box.confirm(self.a, "Receipt", "tax")
        self.assertTrue(self.box.file(self.a, "filed/receipt.txt")["ok"])

    def test_undo_filing_reversible(self):
        self.box.confirm(self.a, "Receipt", "tax")
        self.box.file(self.a, "filed/receipt.txt")
        self.assertTrue(self.box.undo_filing(self.a)["ok"])
        self.assertIsNone(self.box.docs[self.a]["filed_to"])

    def test_never_overwrites_original(self):
        self.box.confirm(self.a, "Receipt", "tax")
        r = self.box.file(self.a, "receipt.txt", existing_paths={"receipt.txt"})
        self.assertEqual(r["refusal"], "would-overwrite-original")

    def test_interrupted_import_recovers_pending(self):
        pending = self.box.import_doc("manual.txt", b"partial", complete=False)
        self.assertEqual(self.box.recover_interrupted(), [pending])
        self.box.confirm(pending, "Manual", "docs")
        self.assertEqual(
            self.box.file(pending, "filed/manual.txt")["refusal"], "import-incomplete"
        )

    def test_denied_no_preview_no_count_and_export_verifies(self):
        secret = self.box.import_doc("secret.txt", b"s", denied=True)
        self.box.confirm(secret, "Secret receipt", "tax")
        self.box.confirm(self.a, "Receipt", "tax")
        self.box.file(self.a, "filed/receipt.txt")
        hits = self.box.shared_search("secret")
        self.assertEqual(hits["count"], 0)
        self.assertEqual(hits["previews"], [])
        manifest = self.box.export_manifest()
        self.assertNotIn(secret, [m["id"] for m in manifest])
        filed = [m for m in manifest if m["id"] == self.a]
        self.assertEqual(
            pi.Inbox.verify_manifest(filed, {"filed/receipt.txt": b"same"}), []
        )
        self.assertTrue(
            pi.Inbox.verify_manifest(filed, {"filed/receipt.txt": b"tampered"})
        )


if __name__ == "__main__":
    unittest.main()
