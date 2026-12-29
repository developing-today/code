import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from group_size_tiers import (
    churn_warning,
    classify_size,
    main,
    status_surface,
    tier_crossing,
)


class T(unittest.TestCase):
    def test_standard(self):
        self.assertEqual(classify_size(95), ("standard", "none", 96))

    def test_growing(self):
        self.assertEqual(classify_size(96)[0], "growing")

    def test_large(self):
        self.assertEqual(classify_size(128)[0], "large")

    def test_very_large(self):
        self.assertEqual(classify_size(1000), ("very-large", "critical", None))

    def test_surfaces_agree(self):
        cli = status_surface(200, surface="cli")
        web = status_surface(200, surface="web")
        self.assertEqual(
            {k: v for k, v in cli.items() if k != "surface"},
            {k: v for k, v in web.items() if k != "surface"},
        )

    def test_churn(self):
        self.assertIsNone(churn_warning(100, 2, 2))
        self.assertEqual(churn_warning(100, 20, 10)["code"], "re-add-churn")
        self.assertIn(
            "re-add-churn", [w["code"] for w in status_surface(100, 20, 10)["warnings"]]
        )

    def test_crossing_and_main(self):
        self.assertEqual(tier_crossing(90, 130), ["growing", "large"])
        self.assertEqual(tier_crossing(130, 90), ["growing", "large"])
        with self.assertRaises(ValueError):
            classify_size(-1)
        self.assertEqual(main(), 0)


if __name__ == "__main__":
    unittest.main()
