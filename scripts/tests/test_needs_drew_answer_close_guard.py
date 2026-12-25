import sys, unittest

sys.path.insert(0, "scripts")
from needs_drew_answer_close_guard import AnswerClose, validate

S = dict(
    incident_key="needs-drew:q1",
    answered=True,
    close_attempted=True,
    close_succeeded=True,
    double_answer_idempotent=True,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([AnswerClose("q1", **S)]), [])

    def test_bad_key(self):
        self.assertTrue(
            any(
                "incident key" in x
                for x in validate(
                    [AnswerClose("q1", **{**S, "incident_key": "needs-drew:other"})]
                )
            )
        )

    def test_no_close_attempt(self):
        self.assertTrue(
            any(
                "attempt incident close" in x
                for x in validate(
                    [
                        AnswerClose(
                            "q1",
                            **{**S, "close_attempted": False, "close_succeeded": False},
                        )
                    ]
                )
            )
        )

    def test_close_failure_swallowed(self):
        self.assertTrue(
            any(
                "swallowed" in x
                for x in validate(
                    [AnswerClose("q1", **{**S, "close_succeeded": False})]
                )
            )
        )

    def test_close_failure_surfaced_ok(self):
        self.assertEqual(
            validate(
                [
                    AnswerClose(
                        "q1",
                        **{
                            **S,
                            "close_succeeded": False,
                            "close_failure_surfaced": True,
                        },
                    )
                ]
            ),
            [],
        )

    def test_double_answer(self):
        self.assertTrue(
            any(
                "idempotent" in x
                for x in validate(
                    [AnswerClose("q1", **{**S, "double_answer_idempotent": False})]
                )
            )
        )

    def test_cancel_gap(self):
        self.assertTrue(
            any(
                "cancel without answer" in x
                for x in validate(
                    [
                        AnswerClose(
                            "q1",
                            incident_key="needs-drew:q1",
                            cancelled_without_answer=True,
                        )
                    ]
                )
            )
        )

    def test_cancel_named_ok(self):
        self.assertEqual(
            validate(
                [
                    AnswerClose(
                        "q1",
                        incident_key="needs-drew:q1",
                        cancelled_without_answer=True,
                        cancel_path_named=True,
                    )
                ]
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
