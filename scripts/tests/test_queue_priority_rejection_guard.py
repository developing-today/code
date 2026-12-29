import sys, unittest

sys.path.insert(0, "scripts")
from queue_priority_rejection_guard import Admission, validate


def base(**kw):
    d = dict(task="task-1")
    d.update(kw)
    return Admission(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_in_range_rejected(self):
        self.assertTrue(
            any(
                "in-range priority 15 rejected" in x
                for x in validate([base(accepted=False)])
            )
        )

    def test_out_of_range_accepted(self):
        self.assertTrue(any("out-of-range" in x for x in validate([base(priority=99)])))

    def test_rejection_names_range(self):
        self.assertTrue(
            any(
                "name the accepted" in x
                for x in validate(
                    [base(priority=99, accepted=False, rejection_names_range=False)]
                )
            )
        )

    def test_silent_clamp(self):
        self.assertTrue(
            any(
                "silently clamped" in x for x in validate([base(silently_clamped=True)])
            )
        )

    def test_rejected_vanishes(self):
        self.assertTrue(
            any(
                "vanished" in x
                for x in validate(
                    [
                        base(
                            priority=99,
                            accepted=False,
                            task_visible_after_rejection=False,
                        )
                    ]
                )
            )
        )

    def test_not_repairable(self):
        self.assertTrue(
            any(
                "not repairable" in x
                for x in validate(
                    [
                        base(
                            priority=99,
                            accepted=False,
                            repairable_without_mutation=False,
                        )
                    ]
                )
            )
        )

    def test_server_scale_unreported(self):
        self.assertTrue(
            any(
                "stale server is undetectable" in x
                for x in validate([base(server_reports_scale=False)])
            )
        )


if __name__ == "__main__":
    unittest.main()
