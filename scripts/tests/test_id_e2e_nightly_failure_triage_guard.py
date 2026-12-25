import sys, unittest

sys.path.insert(0, "scripts")
from id_e2e_nightly_failure_triage_guard import NightlyFailure, validate


def base(**kw):
    d = dict(
        run_id=1,
        head_sha="abc",
        failure_class="compile",
        owner="felix",
        track_issue=30724,
        rerun_same_head=False,
        fix_merged=True,
        closing_success_head="def",
        closing_success_newer=True,
        consecutive_failures=1,
        escalated=False,
    )
    d.update(kw)
    return NightlyFailure(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_no_head(self):
        self.assertTrue(any("head SHA" in x for x in validate([base(head_sha="")])))

    def test_unclassified(self):
        self.assertTrue(
            any("classified" in x for x in validate([base(failure_class="")]))
        )

    def test_no_owner(self):
        self.assertTrue(any("owner" in x for x in validate([base(owner="")])))

    def test_no_track(self):
        self.assertTrue(
            any("tracking issue" in x for x in validate([base(track_issue=0)]))
        )

    def test_rerun_no_fix(self):
        self.assertTrue(
            any(
                "rerun" in x
                for x in validate([base(rerun_same_head=True, fix_merged=False)])
            )
        )

    def test_stale_success(self):
        self.assertTrue(
            any(
                "newer head" in x for x in validate([base(closing_success_newer=False)])
            )
        )

    def test_consecutive(self):
        self.assertTrue(
            any("escalation" in x for x in validate([base(consecutive_failures=3)]))
        )


if __name__ == "__main__":
    unittest.main()
