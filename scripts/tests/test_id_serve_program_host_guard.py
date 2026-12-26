import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import id_serve_program_host_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(guard.GOOD), [])

    def test_rule_0_programs_as_websites(self):
        record = dict(guard.GOOD)
        record["programs_as_websites"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_1_listener_bindings_declared(self):
        record = dict(guard.GOOD)
        record["listener_bindings_declared"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_2_dynamic_publication(self):
        record = dict(guard.GOOD)
        record["dynamic_publication"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_3_file_core_preserved(self):
        record = dict(guard.GOOD)
        record["file_core_preserved"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_4_packaging_dependency_met(self):
        record = dict(guard.GOOD)
        record["packaging_dependency_met"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_5_inventory_updated(self):
        record = dict(guard.GOOD)
        record["inventory_updated"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_6_hosted_gate_named(self):
        record = dict(guard.GOOD)
        record["hosted_gate_named"] = ""
        self.assertTrue(guard.validate(record))

    def test_rule_7_tests_at_named_layer(self):
        record = dict(guard.GOOD)
        record["tests_at_named_layer"] = False
        self.assertTrue(guard.validate(record))


if __name__ == "__main__":
    unittest.main()
