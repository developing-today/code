import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from private_rng_audit import hit_context, scan_text, scan_tree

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

    def test_detects_lcg_constants_decimal_and_hex(self):
        for text in (
            "next = U64.mul_wrap(state, 1103515245) + 12345",
            "next = state * 6364136223846793005 + 1",
            "next = state * 214013 + 2531011",
            "next = state * 0x41C64E6D + 12345",
        ):
            hits = scan_text(text)
            self.assertEqual([h[0] for h in hits], ["private_lcg"], text)

    def test_detects_splitmix_constants_decimal_and_hex(self):
        for text in (
            "z = state + 11400714819323198485",
            "z = U64.mul_wrap(z, 0xBF58476D1CE4E5B9)",
            "z = U64.mul_wrap(z, 0x94d049bb133111eb)",
        ):
            hits = scan_text(text)
            self.assertEqual([h[0] for h in hits], ["private_splitmix"], text)

    def test_similar_numbers_are_clean(self):
        # Neighbouring values and longer numbers containing a constant as a
        # substring are not steppers.
        text = "a = 1103515246\nb = 11103515245\nc = 2140130\nd = 0x41C64E6E"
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
            self.assertEqual(results[0][4], "production")

    def test_hit_context_separates_test_vectors_from_production(self):
        self.assertEqual(hit_context("game/Game.roc"), "production")
        self.assertEqual(hit_context("game/tests/Game.roc"), "test")
        self.assertEqual(hit_context("game/fixtures/Vector.roc"), "test")
        self.assertEqual(hit_context("game/Game_test.roc"), "test")
        self.assertEqual(hit_context("game/tests/Consumer.roc"), "test")
        # A directory merely containing "test" as a substring is production.
        self.assertEqual(hit_context("latest/Game.roc"), "production")

    def test_scan_tree_tags_test_context_hits(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "game" / "tests").mkdir(parents=True)
            (root / "game" / "tests" / "Vector.roc").write_text(
                "next = state * 1103515245 + 12345"
            )
            (root / "game" / "Game.roc").write_text(
                "next = state * 1103515245 + 12345"
            )
            results, _shared = scan_tree(root)
            contexts = {row[1]: row[4] for row in results}
            self.assertEqual(contexts["game/Game.roc"], "production")
            self.assertEqual(contexts["game/tests/Vector.roc"], "test")


if __name__ == "__main__":
    unittest.main()
