import sys, unittest

sys.path.insert(0, "scripts")
from queue_cutover_secret_gate_guard import SecretGate, validate


def base(**kw):
    d = dict(
        workflow="cutover",
        missing_secret="TURSO_FLEET_QUEUE_RW_TOKEN",
        secret_value_present=False,
        provisioning_owner="drewry",
        reported_blocked=True,
        evidence_certified=False,
        fresh_unblocked_success=False,
        blocked_age_hours=10.0,
        escalated=False,
    )
    d.update(kw)
    return SecretGate(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_not_blocked(self):
        self.assertTrue(
            any("blocked" in x for x in validate([base(reported_blocked=False)]))
        )

    def test_value_leak(self):
        self.assertTrue(
            any(
                "never appear" in x for x in validate([base(secret_value_present=True)])
            )
        )

    def test_no_owner(self):
        self.assertTrue(
            any(
                "provisioning owner" in x
                for x in validate([base(provisioning_owner="")])
            )
        )

    def test_certified_missing(self):
        self.assertTrue(
            any(
                "cannot be certified" in x
                for x in validate(
                    [base(evidence_certified=True, fresh_unblocked_success=True)]
                )
            )
        )

    def test_certified_no_fresh(self):
        self.assertTrue(
            any(
                "fresh unblocked" in x
                for x in validate([base(missing_secret="", evidence_certified=True)])
            )
        )

    def test_old_block(self):
        self.assertTrue(
            any("escalation" in x for x in validate([base(blocked_age_hours=100.0)]))
        )

    def test_no_workflow(self):
        self.assertTrue(
            any("workflow name" in x for x in validate([base(workflow="")]))
        )


if __name__ == "__main__":
    unittest.main()
