import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from metadata_stamp_store_binding_guard import validate


class T(unittest.TestCase):
    def test_0_ok(self):
        got = validate(
            {
                "store_kind": "durable",
                "store_id": "s1",
                "tenant_id": "t",
                "epoch": 3,
                "acked": True,
                "write_digest": "a",
                "readback_digest": "a",
                "restart_survived": True,
            }
        )
        exp = []
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_1_kind(self):
        got = validate({"store_id": "s", "tenant_id": "t", "epoch": 1})
        exp = ["not durable"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_2_store(self):
        got = validate({"store_kind": "durable", "tenant_id": "t", "epoch": 1})
        exp = ["unbound"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_3_tenant(self):
        got = validate({"store_kind": "durable", "store_id": "s", "epoch": 1})
        exp = ["tenant"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_4_epoch(self):
        got = validate({"store_kind": "durable", "store_id": "s", "tenant_id": "t"})
        exp = ["epoch"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_5_digest(self):
        got = validate(
            {
                "store_kind": "durable",
                "store_id": "s",
                "tenant_id": "t",
                "epoch": 1,
                "acked": True,
                "write_digest": "a",
                "readback_digest": "b",
            }
        )
        exp = ["readback"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_6_early(self):
        got = validate(
            {
                "store_kind": "durable",
                "store_id": "s",
                "tenant_id": "t",
                "epoch": 1,
                "acked_before_durable": True,
            }
        )
        exp = ["before durable"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_7_fallback(self):
        got = validate(
            {
                "store_kind": "durable",
                "store_id": "s",
                "tenant_id": "t",
                "epoch": 1,
                "ephemeral_fallback": True,
            }
        )
        exp = ["ephemeral"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)


if __name__ == "__main__":
    unittest.main()
