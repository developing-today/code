import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from removal_visibility_policy import (
    HIDE_FLAG,
    audit,
    content_visible,
    validate_removal,
)


class T(unittest.TestCase):
    def test_no_removal_visible(self):
        self.assertTrue(content_visible(membership_void=True, removal=None))

    def test_void_alone_visible(self):
        self.assertTrue(content_visible(membership_void=True, removal={}))

    def test_flag_false_visible(self):
        self.assertTrue(
            content_visible(membership_void=True, removal={HIDE_FLAG: False})
        )

    def test_flag_true_hides(self):
        self.assertFalse(
            content_visible(membership_void=False, removal={HIDE_FLAG: True})
        )

    def test_non_bool_flag_invalid(self):
        self.assertTrue(validate_removal({HIDE_FLAG: "yes"}))

    def test_reason_without_flag_invalid(self):
        self.assertTrue(validate_removal({"hide_reason": "spam"}))

    def test_audit(self):
        r = audit(
            [
                {"id": "a", "membership_void": True, "removal": {}},
                {"id": "b", "removal": {HIDE_FLAG: True}},
            ]
        )
        self.assertEqual(r, {"visible": ["a"], "hidden": ["b"]})


if __name__ == "__main__":
    unittest.main()
