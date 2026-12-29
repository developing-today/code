import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from world_bench_plan import default_plan, validate_plan


class T(unittest.TestCase):
    def test_default_valid(self):
        self.assertEqual(validate_plan(default_plan()), [])

    def test_missing_axis(self):
        p = default_plan()
        del p["axes"]["id_pcap_v1"]
        self.assertTrue(validate_plan(p))

    def test_arch_coverage(self):
        p = default_plan()
        p["axes"]["strictv1_nan"]["arches"] = ["x86_64"]
        self.assertTrue(validate_plan(p))

    def test_concurrency_pin(self):
        p = default_plan()
        p["axes"]["memo_singleflight"]["concurrent_users"] = 10
        self.assertTrue(validate_plan(p))

    def test_journal_size_pin(self):
        p = default_plan()
        p["axes"]["l3_checkpoint"]["journal_events"] = 1000
        self.assertTrue(validate_plan(p))

    def test_repro_pins_required(self):
        p = default_plan()
        del p["seed"]
        self.assertTrue(validate_plan(p))

    def test_repetitions_floor(self):
        p = default_plan()
        p["repetitions"] = 1
        self.assertTrue(validate_plan(p))


if __name__ == "__main__":
    unittest.main()
