import sys, unittest

sys.path.insert(0, "scripts")
from nix_content_store_benchmark_guard import ContentStoreBench, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([ContentStoreBench("x")]), [])

    def test_bad_0_measured_before_commit(self):
        self.assertTrue(
            validate([ContentStoreBench("x", measured_before_commit=False)])
        )

    def test_bad_1_space_measured(self):
        self.assertTrue(validate([ContentStoreBench("x", space_measured=False)]))

    def test_bad_2_eval_overhead_measured(self):
        self.assertTrue(
            validate([ContentStoreBench("x", eval_overhead_measured=False)])
        )

    def test_bad_3_flake_behaviour_measured(self):
        self.assertTrue(
            validate([ContentStoreBench("x", flake_behaviour_measured=False)])
        )

    def test_bad_4_matrix_complete(self):
        self.assertTrue(validate([ContentStoreBench("x", matrix_complete=False)]))

    def test_bad_5_wash_kept_for_option_value(self):
        self.assertTrue(
            validate([ContentStoreBench("x", wash_kept_for_option_value=False)])
        )

    def test_bad_6_prune_per_consumer(self):
        self.assertTrue(validate([ContentStoreBench("x", prune_per_consumer=False)]))


if __name__ == "__main__":
    unittest.main()
