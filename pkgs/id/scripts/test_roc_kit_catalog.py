"""Exercise discovery through the same CLI that app developers use."""
import json
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
TOOL = ROOT / "scripts/roc-kit.py"


class Catalog(unittest.TestCase):
    def search(self, *args, status=0):
        result = subprocess.run([sys.executable, str(TOOL), "list", *args],
                                text=True, capture_output=True)
        self.assertEqual(result.returncode, status, result.stderr)
        return result

    def test_qualified_members(self):
        # Oracle: each spelling reaches the same package and only the requested method.
        for query in ("History.undo", "runtime.History.undo", "id-runtime.History.undo", "Runtime UNDO"):
            output = self.search(query).stdout
            self.assertIn("import runtime.History", output)
            self.assertIn("undo : ", output)
            self.assertNotIn("redo : ", output)
        rows = json.loads(self.search("--json", "kit.Panel.records").stdout)
        self.assertEqual([row["package"] for row in rows], ["id-app-kit"])
        self.assertTrue(rows[0]["bundled"])
        self.assertIn("text : Data -> Str", rows[0]["signatures"])

    def test_sim_bitboard_export(self):
        # Oracle: the portable catalog exposes the new package and its checked bit operations.
        rows = json.loads(self.search("--json", "sim.BitBoard.set").stdout)
        self.assertEqual([(row["package"], row["module"]) for row in rows], [("id-sim", "BitBoard")])
        self.assertTrue(rows[0]["bundled"])
        self.assertIn("set : Bits, U64 -> Try(Bits, [Outside])", rows[0]["signatures"])

    def test_repository_scope(self):
        # Oracle: a legacy module is discoverable only by explicit opt-in.
        self.search("Qr.to_svg", status=1)
        rows = json.loads(self.search("--all", "--json").stdout)
        by_key = {(row["package"], row["module"]): row for row in rows}
        self.assertEqual(len(rows), len(by_key))
        qr = by_key["id-qr", "Qr"]
        self.assertFalse(qr["bundled"])
        self.assertTrue(any(sig.startswith("to_svg :") for sig in qr["signatures"]))
        self.assertFalse(any(sig.startswith("format_bits :") for sig in qr["signatures"]))
        self.assertEqual(by_key["id-feed-reader", "App"]["path"], "packages/id-feed-reader/main.roc")
        self.assertIn(("id-runtime", "Agenda"), by_key)
        self.assertIn(("id-calendar-recurrence", "Agenda"), by_key)
        sprites = ROOT / "packages/id-sprites"
        if (sprites / "package.roc").is_file():
            self.assertIn(("id-sprites", "Sprites"), by_key)
            gallery = by_key["id-sprites", "Gallery"]
            if not (sprites / "Gallery.roc").exists():
                self.assertIn("ensure-gallery.sh", gallery["summary"])
                self.assertEqual(gallery["signatures"], [])
                self.assertIn("ensure-gallery.sh", self.search("--all", "sprites.Gallery").stdout)
                self.assertFalse((sprites / "Gallery.roc").exists())
        for row in rows:
            self.assertTrue((ROOT / row["path"]).is_file(), row)
        self.assertIn("source only", self.search("--all", "Qr.to_svg").stdout)

    def test_typo_hint_keeps_stdout_machine_readable(self):
        # Oracle: stderr carries human hints independently of the JSON protocol.
        result = self.search("--json", "Histroy", status=1)
        self.assertEqual(json.loads(result.stdout), [])
        self.assertIn("History", result.stderr)
        self.assertIn("--all", result.stderr)


if __name__ == "__main__":
    unittest.main()
