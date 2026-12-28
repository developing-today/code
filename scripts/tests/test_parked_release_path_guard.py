import sys, unittest

sys.path.insert(0, "scripts")
import parked_release_path_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_no_path(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    "release_paths": {**g.GOOD["release_paths"], "event_seen": "none"},
                }
            ),
            ["no-release-path-event_seen"],
        )

    def test_person_answer(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    "release_paths": {
                        **g.GOOD["release_paths"],
                        "person_answer": "revalidator-enabled",
                    },
                }
            ),
            ["person-answer-not-wake-owned"],
        )

    def test_observe_indefinite(self):
        self.assertEqual(
            g.validate({**g.GOOD, "revalidator_mode": "observe-only"}),
            [
                "revalidator-observe-only-indefinite",
                "excluded-parks-without-automatic-release",
            ],
        )

    def test_no_oracle(self):
        self.assertEqual(
            g.validate({**g.GOOD, "satisfied_park_oracle": False}),
            ["satisfied-park-release-oracle-missing"],
        )

    def test_unbounded(self):
        self.assertEqual(
            g.validate({**g.GOOD, "would_release_age_bounded": False}),
            ["would-release-records-unbounded"],
        )

    def test_paths_missing(self):
        self.assertEqual(
            g.validate({k: v for k, v in g.GOOD.items() if k != "release_paths"}),
            [
                "release-paths-missing",
                "no-release-path-task_terminal",
                "no-release-path-task_status",
                "no-release-path-event_seen",
                "person-answer-not-wake-owned",
            ],
        )

    def test_observe_expiry_ok_but_excluded(self):
        self.assertEqual(
            g.validate({**g.GOOD, "revalidator_mode": "observe-only-with-expiry"}),
            ["excluded-parks-without-automatic-release"],
        )


if __name__ == "__main__":
    unittest.main()
