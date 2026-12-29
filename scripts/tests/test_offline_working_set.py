import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from offline_working_set import *


def ws(**kw):
    return WorkingSet(
        members=[
            Member("a", 100, "Alpha", True, True, True),
            Member("b", 100, "Secret", False, True, True),
            Member("c", 100, "Gamma", True, False, False),
            Member("d", 100, "Delta", True, True, True),
        ],
        byte_budget=kw.get("byte_budget", 250),
        item_budget=kw.get("item_budget", 10),
        expires_at=2000,
    )


class T(unittest.TestCase):
    def test_classification(self):
        plan = plan_readiness(ws(), 1000)
        self.assertEqual(
            {r["id"]: r["state"] for r in plan["rows"]},
            {"a": "ready", "b": "denied", "c": "missing", "d": "over-budget"},
        )
        self.assertEqual(plan["ready"], 1)

    def test_denied_leaks_nothing(self):
        denied = next(
            r for r in plan_readiness(ws(), 1000)["rows"] if r["state"] == "denied"
        )
        self.assertEqual(set(denied), {"id", "state"})

    def test_item_budget(self):
        plan = plan_readiness(ws(byte_budget=10000, item_budget=1), 1000)
        states = {r["id"]: r["state"] for r in plan["rows"]}
        self.assertEqual(states["c"], "over-budget")

    def test_budgets_must_be_positive_integers(self):
        for field in ("byte_budget", "item_budget"):
            for invalid in (0, -1, False, True, 0.5, None, "1"):
                with self.subTest(field=field, invalid=invalid):
                    with self.assertRaisesRegex(WorkingSetError, "positive integers"):
                        ws(**{field: invalid})
        changed = ws()
        changed.byte_budget = True
        with self.assertRaisesRegex(WorkingSetError, "positive integers"):
            plan_readiness(changed, 1000)

    def test_authorized_size_must_be_a_nonnegative_integer(self):
        for invalid in (-1, False, True, 0.5, None, "1"):
            with self.subTest(invalid=invalid):
                w = WorkingSet([Member("opaque", invalid)], 1, 1, 2000)
                with self.assertRaisesRegex(WorkingSetError, "nonnegative integer"):
                    plan_readiness(w, 1000)

    def test_denied_metadata_is_ignored_and_zero_bytes_is_valid(self):
        w = WorkingSet(
            [Member("denied", None, authorized=False), Member("empty", 0)], 1, 1, 2000
        )
        plan = plan_readiness(w, 1000)
        self.assertEqual(plan["rows"][0], {"id": "denied", "state": "denied"})
        self.assertEqual(plan["rows"][1]["state"], "missing")
        self.assertEqual((plan["used_bytes"], plan["used_items"]), (0, 1))

    def test_expiry(self):
        plan = plan_readiness(ws(), 2000)
        self.assertTrue(plan["expired"])
        self.assertEqual(plan["rows"][0]["state"], "missing")

    def test_readiness_requires_integer_epoch_timestamps(self):
        for value in (None, True, "2000", 2000.5, float("nan")):
            with self.subTest(value=value):
                w = ws()
                with self.assertRaisesRegex(WorkingSetError, "integer epoch seconds"):
                    plan_readiness(w, value)
                w.expires_at = value
                with self.assertRaisesRegex(WorkingSetError, "integer epoch seconds"):
                    plan_readiness(w, 1000)

    def test_only_explicit_flags_can_make_a_member_ready(self):
        w = WorkingSet(
            [
                Member(
                    "unknown",
                    None,
                    authorized="false",
                    present_locally=True,
                    verified=True,
                ),
                Member("missing", 1, present_locally="false", verified=True),
                Member("unverified", 1, present_locally=True, verified=1),
                Member("ready", 1, present_locally=True, verified=True),
            ],
            byte_budget=10,
            item_budget=4,
            expires_at=2000,
        )
        for value in (w, apply_eviction(w, [])):
            plan = plan_readiness(value, 1000)
            self.assertEqual(plan["rows"][0], {"id": "unknown", "state": "denied"})
            self.assertEqual(
                [row["state"] for row in plan["rows"]],
                ["denied", "missing", "missing", "ready"],
            )
            self.assertEqual((plan["used_items"], plan["ready"]), (3, 1))

    def test_eviction_deterministic(self):
        evicted = apply_eviction(ws(), ["a"])
        self.assertEqual(plan_readiness(evicted, 1000)["rows"][0]["state"], "missing")
        self.assertEqual(plan_readiness(ws(), 1000)["rows"][0]["state"], "ready")

    def test_unverified_not_ready(self):
        w = WorkingSet([Member("x", 10, "X", True, True, False)], 100, 5, 2000)
        self.assertEqual(plan_readiness(w, 1000)["rows"][0]["state"], "missing")

    def test_reconnect_no_unsolicited_effects(self):
        rec = Reconciler(pending_drafts={"a": "edit"})
        self.assertEqual(rec.reconnect()["merged_drafts"], ["a"])
        self.assertEqual(rec.reconnect()["external_effects"], [])
        self.assertFalse(rec.run_authorized_action("send", authorized=False))
        self.assertTrue(rec.run_authorized_action("send", authorized=True))
        self.assertEqual(rec.effects, ["send"])


if __name__ == "__main__":
    unittest.main()
