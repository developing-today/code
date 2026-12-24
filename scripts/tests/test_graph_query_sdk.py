import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import unittest, copy
from graph_query_sdk import *


class T(unittest.TestCase):
    def test_journal(self):
        j = []
        journal_append(j, {"a": 1})
        journal_append(j, {"a": 2})
        self.assertTrue(journal_verify(j)["ok"])

    def test_tamper(self):
        j = []
        journal_append(j, {"a": 1})
        journal_append(j, {"a": 2})
        k = copy.deepcopy(j)
        k[0]["payload"]["a"] = 9
        self.assertEqual(journal_verify(k)["broken_at"], 0)

    def test_sub_fields(self):
        s = {"kind": "note", "fields": ["title"]}
        self.assertTrue(subscription_matches(s, {"kind": "note", "changed": ["title"]}))
        self.assertFalse(subscription_matches(s, {"kind": "note", "changed": ["body"]}))

    def test_sub_delete_label(self):
        s = {"kind": "note", "label": "work"}
        self.assertTrue(
            subscription_matches(s, {"kind": "note", "label": "work", "op": "delete"})
        )
        self.assertFalse(
            subscription_matches(s, {"kind": "note", "label": "home", "op": "delete"})
        )

    def test_plan(self):
        self.assertEqual(
            validate_plan({"root_kind": "note", "depth": 2, "limit": 10}), []
        )
        self.assertTrue(validate_plan({"root_kind": "note", "limit": 99999}))
        self.assertTrue(validate_plan({"depth": 99}))

    def test_roc_name(self):
        self.assertEqual(roc_type_name("user-profile_v2"), "UserProfileV2")
        with self.assertRaises(ValueError):
            roc_type_name("123")

    def test_self(self):
        self.assertTrue(self_check()["ok"])


if __name__ == "__main__":
    unittest.main()
