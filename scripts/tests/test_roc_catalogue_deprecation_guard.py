import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_catalogue_deprecation_guard import check_catalogue

ROWS = [
    {"package": "id-rng", "status": "active"},
    {
        "package": "old-rng",
        "status": "deprecated",
        "replacement": "id-rng",
        "sunset_day": 200,
    },
]


class T(unittest.TestCase):
    def test_good_clean(self):
        self.assertEqual(check_catalogue(ROWS, 100), [])

    def test_without_replacement(self):
        self.assertIn(
            "deprecated-without-replacement:old-rng",
            check_catalogue([dict(ROWS[1], replacement=None)], 100),
        )

    def test_without_sunset(self):
        self.assertIn(
            "deprecated-without-sunset:old-rng",
            check_catalogue([ROWS[0], dict(ROWS[1], sunset_day=None)], 100),
        )

    def test_sunset_passed_recommended(self):
        rows = [ROWS[0], dict(ROWS[1], recommended=True)]
        self.assertIn(
            "sunset-passed-still-recommended:old-rng", check_catalogue(rows, 300)
        )

    def test_deprecated_recommended(self):
        rows = [ROWS[0], dict(ROWS[1], recommended=True)]
        self.assertIn(
            "deprecated-still-recommended:old-rng", check_catalogue(rows, 100)
        )

    def test_replacement_missing_and_self(self):
        self.assertIn(
            "replacement-missing:old-rng:nope",
            check_catalogue([dict(ROWS[1], replacement="nope")], 100),
        )
        self.assertIn(
            "self-replacement:old-rng",
            check_catalogue([dict(ROWS[1], replacement="old-rng")], 100),
        )

    def test_replacement_deprecated(self):
        rows = ROWS + [
            {
                "package": "older",
                "status": "deprecated",
                "replacement": "old-rng",
                "sunset_day": 200,
            }
        ]
        self.assertIn(
            "replacement-deprecated:older:old-rng", check_catalogue(rows, 100)
        )

    def test_duplicate_and_unknown(self):
        f = check_catalogue(ROWS + ROWS[:1] + [{"package": "x", "status": "gone"}], 100)
        self.assertIn("duplicate-package:id-rng", f)
        self.assertIn("unknown-status:x:gone", f)


if __name__ == "__main__":
    unittest.main()
