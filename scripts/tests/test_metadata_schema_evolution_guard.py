import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from metadata_schema_evolution_guard import (
    audit_evolution,
    audit_object,
    audit_parking_lot,
    reader_accepts,
)

OLD = {
    "version": 1,
    "fields": {"a": {}},
    "enums": {"k": {"values": ["x"], "open": True}},
}


class T(unittest.TestCase):
    def test_additive_ok(self):
        self.assertEqual(
            audit_evolution(
                OLD,
                {
                    "version": 2,
                    "fields": {"a": {}, "b": {}},
                    "enums": {"k": {"values": ["x", "y"], "open": True}},
                },
            ),
            [],
        )

    def test_remove_field(self):
        self.assertTrue(audit_evolution(OLD, {"version": 2, "fields": {}}))

    def test_optional_to_required(self):
        self.assertTrue(
            audit_evolution(OLD, {"version": 2, "fields": {"a": {"required": True}}})
        )

    def test_strict_enum_add(self):
        old = {
            "version": 1,
            "fields": {},
            "enums": {"k": {"values": ["x"], "open": False}},
        }
        self.assertTrue(
            audit_evolution(
                old,
                {
                    "version": 2,
                    "fields": {},
                    "enums": {"k": {"values": ["x", "y"], "open": False}},
                },
            )
        )

    def test_enum_value_removed(self):
        self.assertTrue(
            audit_evolution(
                OLD,
                {
                    "version": 2,
                    "fields": {"a": {}},
                    "enums": {"k": {"values": [], "open": True}},
                },
            )
        )

    def test_version_carried(self):
        self.assertEqual(audit_object({"schema_version": 1}), [])
        self.assertTrue(audit_object({}))

    def test_reader_prior(self):
        self.assertTrue(reader_accepts({1, 2, 3}, 1))
        self.assertFalse(reader_accepts({2}, 1))

    def test_parking_lot(self):
        self.assertEqual(
            audit_parking_lot(
                {"location": "doc", "items": [{"name": "x", "migration": "m"}]}
            ),
            [],
        )
        self.assertTrue(audit_parking_lot({"items": [{"name": "x"}]}))


if __name__ == "__main__":
    unittest.main()
