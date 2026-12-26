import sys, unittest

sys.path.insert(0, "scripts")
from http_421_422_retry_guard import Attempt, decide, validate


def base(**kw):
    d = dict(client="h2-client")
    d.update(kw)
    return Attempt(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_421_same_connection_retry(self):
        self.assertTrue(
            any(
                "fresh connection" in x
                for x in validate([base(fresh_connection=False)])
            )
        )

    def test_421_retry_bound(self):
        self.assertTrue(any("bound" in x for x in validate([base(retry_count=5)])))

    def test_421_as_validation(self):
        self.assertTrue(
            any(
                "never processed" in x
                for x in validate([base(retried=False, surfaced_as="validation")])
            )
        )

    def test_422_retried_unchanged(self):
        self.assertTrue(
            any(
                "not retryable" in x
                for x in validate([base(status=422, surfaced_as="validation")])
            )
        )

    def test_422_changed_request_may_retry(self):
        self.assertEqual(
            validate(
                [base(status=422, surfaced_as="validation", request_changed=True)]
            ),
            [],
        )

    def test_422_collapsed_into_400(self):
        self.assertTrue(
            any(
                "distinct" in x
                for x in validate(
                    [base(status=422, retried=False, surfaced_as="bad-request")]
                )
            )
        )

    def test_decide(self):
        self.assertEqual(decide(421, 0), "retry-fresh")
        self.assertEqual(decide(421, 2), "surface-other")
        self.assertEqual(decide(422, 0), "surface-validation")
        self.assertEqual(decide(400, 0), "surface-bad-request")


if __name__ == "__main__":
    unittest.main()
