import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from event_drain_cursor_guard import DrainPass, validate


def drain(**kw):
    base = dict(pass_id="p1")
    base.update(kw)
    return DrainPass(**base)


class T(unittest.TestCase):
    def test_sound_drain(self):
        self.assertEqual(validate([drain()]), [])

    def test_cursor_forward_only(self):
        self.assertTrue(validate([drain(cursor_after=99)]))

    def test_never_past_high_water(self):
        self.assertTrue(validate([drain(cursor_after=141, last_fully_handled=141)]))

    def test_failed_resumes_last_handled(self):
        self.assertEqual(
            validate([drain(failed=True, cursor_after=120, last_fully_handled=120)]), []
        )
        self.assertTrue(
            validate([drain(failed=True, cursor_after=140, last_fully_handled=120)])
        )

    def test_completed_reaches_high_water(self):
        self.assertTrue(validate([drain(cursor_after=120, last_fully_handled=120)]))

    def test_dedupe_key_shapes(self):
        self.assertEqual(
            validate(
                [
                    drain(
                        dedupe_keys=(
                            "gh:developing-today/code#1",
                            "ci:developing-today/code:42",
                            "mention:123",
                        )
                    )
                ]
            ),
            [],
        )
        self.assertTrue(validate([drain(dedupe_keys=("issue-1",))]))

    def test_no_twin_tasks(self):
        key = "gh:developing-today/code#1"
        self.assertTrue(validate([drain(dedupe_keys=(key, key))]))

    def test_triage_aggregator_route(self):
        self.assertTrue(validate([drain(triage_via_aggregator_route=False)]))
        self.assertEqual(
            validate([drain(kind="ci_run", triage_via_aggregator_route=False)]), []
        )


if __name__ == "__main__":
    unittest.main()
