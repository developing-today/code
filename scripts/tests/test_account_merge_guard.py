import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from account_merge_guard import MergePlan, ObjectType, binding_target, validate_plan


def plan(**kw):
    base = dict(
        primary="acct-a",
        secondary="acct-b",
        objects=(
            ObjectType("role_set", "unique", "union"),
            ObjectType("identity_row", "unlimited"),
        ),
        tokens_reissued=True,
    )
    base.update(kw)
    return MergePlan(**base)


class T(unittest.TestCase):
    def test_sound_plan(self):
        self.assertEqual(validate_plan(plan(attribute_repoints=("picture",))), [])

    def test_unique_without_disposition_named(self):
        findings = validate_plan(plan(objects=(ObjectType("role_set", "unique"),)))
        self.assertTrue(any("merge-critical" in f for f in findings))

    def test_limited_without_disposition_named(self):
        findings = validate_plan(plan(objects=(ObjectType("seed_binding", "limited"),)))
        self.assertTrue(findings)

    def test_unknown_cardinality(self):
        self.assertTrue(validate_plan(plan(objects=(ObjectType("x", "sometimes"),))))

    def test_same_account_refused(self):
        self.assertTrue(validate_plan(plan(secondary="acct-a")))
        self.assertTrue(validate_plan(plan(primary=" ")))

    def test_history_rewrite_refused(self):
        findings = validate_plan(plan(history_rewritten=True))
        self.assertTrue(any("history" in f for f in findings))

    def test_tokens_must_reissue_and_attributes_one_by_one(self):
        self.assertTrue(validate_plan(plan(tokens_reissued=False)))
        self.assertTrue(validate_plan(plan(attribute_repoints=("*",))))
        self.assertTrue(validate_plan(plan(attribute_repoints=("picture", "picture"))))

    def test_single_binding_target(self):
        p = plan()
        self.assertEqual(binding_target(p, "acct-a")[0], "acct-a")
        self.assertEqual(binding_target(p, "acct-b")[0], "acct-a")
        self.assertIsNone(binding_target(p, "acct-c")[0])


if __name__ == "__main__":
    unittest.main()
