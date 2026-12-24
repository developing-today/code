import sys, unittest

sys.path.insert(0, "scripts")
from h2_window_reset_budget import (
    ConnectionBudget,
    FlowControlError,
    audit,
    INITIAL_WINDOW,
)


class T(unittest.TestCase):
    def test_data_charges_connection_window(self):
        c = ConnectionBudget()
        c.open_stream(1)
        c.open_stream(3)
        c.charge_data(1, 1000)
        c.charge_data(3, 500)
        self.assertEqual(c.conn_window, INITIAL_WINDOW - 1500)

    def test_padding_charged(self):
        c = ConnectionBudget()
        c.open_stream(1)
        c.charge_data(1, 10, padding=90)
        self.assertEqual(c.conn_window, INITIAL_WINDOW - 100)

    def test_connection_window_enforced_across_streams(self):
        c = ConnectionBudget()
        c.open_stream(1)
        c.open_stream(3)
        c.window_update(1, 100000)
        c.window_update(3, 100000)
        c.charge_data(1, INITIAL_WINDOW)
        with self.assertRaises(FlowControlError):
            c.charge_data(3, 1)

    def test_stream_window_enforced(self):
        c = ConnectionBudget()
        c.open_stream(1)
        c.window_update(0, 100000)
        with self.assertRaises(FlowControlError):
            c.charge_data(1, INITIAL_WINDOW + 1)

    def test_both_reset_origins_count(self):
        c = ConnectionBudget(reset_budget=3)
        self.assertFalse(c.record_reset("client"))
        self.assertFalse(c.record_reset("server"))
        self.assertFalse(c.record_reset("server"))
        self.assertTrue(c.record_reset("client"))

    def test_terminated_refuses_data(self):
        c = ConnectionBudget(reset_budget=0)
        c.open_stream(1)
        c.record_reset("server")
        with self.assertRaises(FlowControlError):
            c.charge_data(1, 1)

    def test_window_update_overflow_and_zero(self):
        c = ConnectionBudget()
        with self.assertRaises(FlowControlError):
            c.window_update(0, 0)
        with self.assertRaises(FlowControlError):
            c.window_update(0, 2**31 - 1)

    def test_audit_flags_event_after_termination(self):
        ev = [("open", 1), ("reset", "client"), ("reset", "server"), ("data", 1, 5)]
        f = audit(ev, reset_budget=1)
        self.assertIn("reset-budget-exceeded:terminate", f)
        self.assertIn("event-after-termination", f)


if __name__ == "__main__":
    unittest.main()
