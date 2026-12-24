"""DCTCP harness tests (#25946)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "dctcp_harness.py"
spec = importlib.util.spec_from_file_location("dctcp_harness", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class DctcpHarnessTest(unittest.TestCase):
    def test_single_threshold_marking(self):
        self.assertFalse(mod.switch_marks(20, 20))
        self.assertTrue(mod.switch_marks(21, 20))
        self.assertFalse(mod.switch_marks(0, 20))

    def test_alpha_ewma_converges_to_fraction(self):
        sender = mod.Sender(cwnd=100.0)
        for _ in range(300):
            sender.on_window(marked=25, total=100)
        self.assertAlmostEqual(sender.alpha, 0.25, places=2)
        self.assertEqual(mod.alpha_fixed_point(0.25), 0.25)

    def test_proportional_window_reduction(self):
        sender = mod.Sender(cwnd=100.0, alpha=0.4)
        # alpha updates first: (15/16)*0.4 + (1/16)*1.0 = 0.4375
        sender.on_window(marked=100, total=100)
        self.assertAlmostEqual(sender.alpha, 0.4375)
        self.assertAlmostEqual(sender.cwnd, 100.0 * (1 - 0.4375 / 2))

    def test_unmarked_window_grows_by_one(self):
        sender = mod.Sender(cwnd=10.0)
        sender.on_window(marked=0, total=10)
        self.assertEqual(sender.cwnd, 11.0)
        self.assertEqual(sender.alpha, 0.0)

    def test_cwnd_floor_one(self):
        sender = mod.Sender(cwnd=1.0, alpha=1.0)
        sender.on_window(marked=10, total=10)
        self.assertGreaterEqual(sender.cwnd, 1.0)

    def test_ece_two_state_delayed_ack(self):
        receiver = mod.ReceiverEce(ack_every=2)
        self.assertIsNone(receiver.on_segment(True))
        self.assertTrue(receiver.on_segment(True))  # ACK with ECE
        self.assertIsNone(receiver.on_segment(False))
        self.assertFalse(receiver.on_segment(False))  # ECE cleared

    def test_incast_marks_and_converges(self):
        result = mod.simulate_incast(senders=16, threshold_k=20.0, windows=60)
        self.assertGreater(result.marked_total, 0)
        self.assertLess(result.cwnd_trace[-1], 40.0)
        self.assertTrue(all(0.0 <= a <= 1.0 for a in result.alpha_trace))

    def test_invalid_inputs_rejected(self):
        with self.assertRaises(ValueError):
            mod.Sender().on_window(marked=11, total=10)
        with self.assertRaises(ValueError):
            mod.switch_marks(1, -1)


if __name__ == "__main__":
    unittest.main()
