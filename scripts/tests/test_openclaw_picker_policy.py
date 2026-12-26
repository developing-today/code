import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from openclaw_picker_policy import *
import openclaw_picker_policy as m


class T(unittest.TestCase):
    def test_render(self):
        self.assertEqual(m.render_picker(), m.POOLS)

    def test_small_present(self):
        self.assertIn("Small pool", m.render_picker())

    def test_hidden_default(self):
        self.assertNotIn("Copilot", m.render_picker())

    def test_hidden_shown(self):
        self.assertIn("Claude CLI", m.render_picker({"show_hidden_providers": True}))

    def test_suffix_flagged(self):
        self.assertTrue(
            m.check_picker(m.POOLS + ["Workhorse pool (OpenCode Route pool)"])
        )

    def test_missing_pool(self):
        self.assertTrue(any("missing" in f for f in m.check_picker(m.POOLS[:-1])))

    def test_support_union(self):
        self.assertEqual(
            m.support_line(
                [
                    {"efforts": ["medium"], "capabilities": ["a"]},
                    {"efforts": ["low", "medium"], "capabilities": ["a", "b"]},
                ]
            ),
            "Support: low, medium \u00b7 a, b",
        )

    def test_effort(self):
        self.assertEqual(
            m.check_effort("Small pool", "low", {"Small pool": ["low"]}), []
        )
        self.assertTrue(m.check_effort("Small pool", "high", {"Small pool": ["low"]}))


if __name__ == "__main__":
    unittest.main()
