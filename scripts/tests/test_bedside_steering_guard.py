import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_steering_guard import SteeringRequest, validate


def req(**kw):
    base = dict(
        request_id="r1",
        target_kind="item",
        target_id="item-1",
        target_revision=3,
        rationale="reprioritize",
        idempotency_key="k1",
        callback_signed_scoped=True,
        deadline_set=True,
    )
    base.update(kw)
    return SteeringRequest(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([req()]), [])

    def test_general_needs_no_target(self):
        self.assertEqual(
            validate([req(target_kind="general", target_id="", target_revision=0)]), []
        )

    def test_contextual_needs_versioned_target(self):
        self.assertTrue(validate([req(target_id="")]))
        self.assertTrue(validate([req(target_revision=0)]))

    def test_rationale_and_allowed_context(self):
        self.assertTrue(validate([req(rationale=" ")]))
        self.assertTrue(validate([req(context_allowed=False)]))

    def test_manual_export_honest_mode(self):
        self.assertEqual(
            validate(
                [
                    req(
                        mode="manual-export",
                        idempotency_key="",
                        callback_signed_scoped=False,
                        deadline_set=False,
                    )
                ]
            ),
            [],
        )
        self.assertTrue(validate([req(mode="queued-ish")]))

    def test_no_shadow_queue(self):
        self.assertTrue(validate([req(shadow_queue=True)]))

    def test_idempotent_signed_deadline(self):
        self.assertTrue(validate([req(idempotency_key="")]))
        self.assertTrue(validate([req(callback_signed_scoped=False)]))
        self.assertTrue(validate([req(deadline_set=False)]))

    def test_duplicate_idempotency_key(self):
        self.assertTrue(validate([req(), req(request_id="r2")]))


if __name__ == "__main__":
    unittest.main()
