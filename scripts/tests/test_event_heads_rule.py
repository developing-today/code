import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from event_heads_rule import HEADS_CAP, author_latest, main, merge_event, plan_heads


def heads(n, author="peer"):
    return [{"id": f"h{i}", "author": author, "seq": i} for i in range(n)]


class T(unittest.TestCase):
    def test_under_cap_all_named(self):
        plan = plan_heads(heads(5), "me")
        self.assertEqual(len(plan["named"]), 5)
        self.assertEqual(plan["merge"], [])

    def test_cap_32(self):
        plan = plan_heads(heads(50), "me")
        self.assertEqual(len(plan["named"]), HEADS_CAP)
        self.assertEqual(len(plan["merge"]), 18)

    def test_author_latest_always_named(self):
        plan = plan_heads(heads(50) + [{"id": "mine", "author": "me", "seq": 0}], "me")
        self.assertIn("mine", plan["named"])
        self.assertEqual(len(plan["named"]), 32)

    def test_newest_named_oldest_merged(self):
        plan = plan_heads(heads(40), "me")
        self.assertIn("h39", plan["named"])
        self.assertEqual(plan["merge"][0], "h0")

    def test_merge_event(self):
        plan = plan_heads(heads(40), "me")
        event = merge_event(plan, "me")
        self.assertEqual(event["parents"], plan["merge"])
        self.assertIsNone(merge_event(plan_heads(heads(2), "me"), "me"))

    def test_author_latest(self):
        self.assertEqual(author_latest(heads(3, "me"), "me")["id"], "h2")
        self.assertIsNone(author_latest(heads(3), "me"))

    def test_validation_and_main(self):
        with self.assertRaises(ValueError):
            plan_heads([{"id": "a", "author": "x", "seq": 0}] * 2, "me")
        self.assertEqual(main(), 0)


if __name__ == "__main__":
    unittest.main()
