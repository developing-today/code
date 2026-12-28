import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from typed_cap_profile_version_guard import check_profiles

GOOD = {
    "app": "cards",
    "schema_version": 2,
    "previous_version": 1,
    "caps": [{"name": "net", "kind": "bool"}],
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_profiles([GOOD], ["net"]), [])

    def test_version_window(self):
        self.assertIn(
            "version-below-minimum:cards:0",
            check_profiles(
                [dict(GOOD, schema_version=0, previous_version=None)], ["net"]
            ),
        )
        self.assertIn(
            "version-above-supported:cards:9",
            check_profiles([dict(GOOD, schema_version=9)], ["net"]),
        )

    def test_version_unparsable(self):
        self.assertIn(
            "version-unparsable:cards",
            check_profiles([dict(GOOD, schema_version="2")], ["net"]),
        )

    def test_downgrade(self):
        self.assertIn(
            "profile-downgrade:cards:2->1",
            check_profiles([dict(GOOD, schema_version=1, previous_version=2)], ["net"]),
        )

    def test_duplicate_cap(self):
        self.assertIn(
            "duplicate-cap:cards:net",
            check_profiles([dict(GOOD, caps=GOOD["caps"] * 2)], ["net"]),
        )

    def test_unknown_cap(self):
        self.assertIn("unknown-cap:cards:net", check_profiles([GOOD], ["fs"]))

    def test_untyped_cap(self):
        self.assertIn(
            "untyped-cap:cards:net",
            check_profiles([dict(GOOD, caps=[{"name": "net"}])], ["net"]),
        )

    def test_empty_profile(self):
        self.assertIn(
            "empty-profile:cards", check_profiles([dict(GOOD, caps=[])], ["net"])
        )


if __name__ == "__main__":
    unittest.main()
