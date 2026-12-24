import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from flock_gpu_qualification import *

LIMITS = DeviceLimits(1 << 20, 256, 256)
TIMING = {"host_prep": 1, "upload": 2, "gpu_exec": 3, "sync": 1, "readback": 2}


class T(unittest.TestCase):
    def test_two_buffer_plan_within_limits(self):
        plan = plan_buffers(10_000, LIMITS, 64)
        self.assertEqual(plan["result"], "single")
        self.assertEqual(plan["buffers"], 2)
        self.assertEqual(plan["buffer_bytes"], 10_000 * ENTITY_BYTES)

    def test_reduced_limit_chunks_or_cpu_fallback(self):
        chunked = plan_buffers(10_000, DeviceLimits(4096, 256, 256), 64)
        self.assertEqual(chunked["result"], "chunked")
        self.assertGreater(chunked["chunks"], 1)
        tiny = plan_buffers(10_000, DeviceLimits(1024, 256, 256), 64)
        self.assertEqual(tiny["result"], "cpu-fallback")

    def test_workgroup_and_grid_bounds(self):
        self.assertEqual(plan_buffers(100, LIMITS, 512)["result"], "refused")
        self.assertEqual(grid_cells(1000, 10)["cells"], 10_000)
        self.assertEqual(grid_cells(100_000, 1)["result"], "refused")

    def test_cpu_oracle_integer_fixed_step(self):
        out = cpu_oracle_step({2: (10, 10, 1, 1), 1: (0, 0, 3, -9)}, max_speed=4)
        self.assertEqual(out[1], (3, -4, 3, -4))
        self.assertEqual(out[2], (11, 11, 1, 1))

    def test_divergence_presentation_only_cpu_resume(self):
        oracle = cpu_oracle_step({1: (0, 0, 1, 1), 2: (5, 5, 1, 0)}, 4)
        same = compare_with_oracle(oracle, dict(oracle))
        self.assertEqual(same["result"], "identical")
        gpu = dict(oracle)
        gpu[2] = (99, 99, 0, 0)
        del gpu[1]
        bad = compare_with_oracle(oracle, gpu)
        self.assertEqual(bad["result"], "diverged")
        self.assertEqual(bad["missing"], [1])
        self.assertEqual(bad["diverged"], [2])
        self.assertEqual(bad["gpu_role"], "presentation-only")
        self.assertEqual(bad["resume_from"], "cpu-checkpoint")

    def test_resume_acknowledged_tick_no_duplicates(self):
        ledger = ResumeLedger()
        self.assertEqual(ledger.acknowledge(10, ["a1", "a2"]), "acknowledged")
        self.assertEqual(ledger.acknowledge(11, ["a2"]), "duplicate-action-refused")
        self.assertEqual(ledger.acknowledge(9, ["a3"]), "stale-ack-refused")
        plan = ledger.resume_plan(adapter_lost=True)
        self.assertEqual(plan["resume_tick"], 10)
        self.assertEqual(plan["path"], "cpu")
        self.assertEqual(plan["replay_actions"], [])

    def test_activation_gate_physical_and_timing(self):
        identical = {"result": "identical"}
        self.assertEqual(
            activation_gate("software", identical, TIMING)["result"], "not-recommended"
        )
        self.assertEqual(
            activation_gate("physical", {"result": "diverged"}, TIMING)["result"],
            "not-recommended",
        )
        incomplete = dict(TIMING)
        del incomplete["readback"]
        self.assertEqual(
            activation_gate("physical", identical, incomplete)["result"],
            "not-recommended",
        )
        ok = activation_gate("physical", identical, TIMING)
        self.assertEqual(ok["result"], "recommended")
        self.assertEqual(ok["total_ms"], 9)


if __name__ == "__main__":
    unittest.main()
