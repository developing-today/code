import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from private_rng_audit import scan_text, scan_tree

PRIVATE = """next_rand : U64 -> U64
next_rand = |x| {
    a = U64.bitwise_xor(x, U64.shift_left(x, 13))
    b = U64.bitwise_xor(a, U64.shift_right(a, 7))
    U64.bitwise_xor(b, U64.shift_left(b, 17))
}
"""


class ScanTextTests(unittest.TestCase):
    def test_detects_unnamed_transition(self):
        hits = scan_text(PRIVATE)
        self.assertEqual([h[0] for h in hits], ["xorshift_transition"])

    def test_detects_named_definition(self):
        hits = scan_text("xorshift : U64 -> U64\nxorshift = |x| x + 1")
        self.assertEqual(
            [h[0] for h in hits], ["named_xorshift", "named_xorshift"]
        )  # signature + definition

    def test_shared_rng_is_clean(self):
        text = (
            "import rng.Rng\nnext = Rng.step(state)\ndraw = Rng.park_miller_draw(state)"
        )
        self.assertEqual(scan_text(text), [])

    def test_hash_xor_without_triple_is_clean(self):
        text = "h = U64.bitwise_xor(h, U64.shift_left(w, 13))"
        self.assertEqual(scan_text(text), [])


class ScanTreeTests(unittest.TestCase):
    def test_counts_shared_imports_and_private_copies(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "a").mkdir()
            (root / "a" / "Game.roc").write_text("import rng.Rng\nx = Rng.step(s)")
            (root / "b").mkdir()
            (root / "b" / "Game.roc").write_text(PRIVATE)
            (root / "b" / "README.md").write_text("xorshift = private")
            results, shared = scan_tree(root)
            self.assertEqual(shared, 1)
            self.assertEqual(len(results), 1)
            self.assertEqual(results[0][1], "b/Game.roc")


if __name__ == "__main__":
    unittest.main()
