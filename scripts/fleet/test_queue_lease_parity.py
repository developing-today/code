"""Tests for queue_lease_parity.py.

Oracle: task_id is the leases primary key, and equality of each stored field
decides row parity. Synthetic rows make the aggregate counts independently
decidable without reading or writing a live queue.
"""

import importlib.util
import io
from pathlib import Path
import unittest

SCRIPT = Path(__file__).with_name("queue_lease_parity.py")
SPEC = importlib.util.spec_from_file_location("queue_lease_parity", SCRIPT)
parity = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(parity)


def lease(
    task_id,
    worker_id="worker-a",
    lease_until="2030-01-01T00:00:00Z",
    heartbeat_at="2030-01-01T00:00:00Z",
):
    return {
        "task_id": task_id,
        "worker_id": worker_id,
        "lease_until": lease_until,
        "heartbeat_at": heartbeat_at,
    }


class LeaseParityTests(unittest.TestCase):
    def test_primary_key_overlap_and_each_field_mismatch_are_counted(self):
        actual = parity.compare_rows(
            [lease(1), lease(2, worker_id="worker-b"), lease(3)],
            [
                lease(1, lease_until="2030-01-02T00:00:00Z"),
                lease(2, worker_id="worker-c", heartbeat_at="2030-01-02T00:00:00Z"),
                lease(4),
            ],
        )
        self.assertEqual(
            actual,
            {
                "d1_row_count": 3,
                "turso_row_count": 3,
                "common_task_ids": 2,
                "d1_only_task_ids": 1,
                "turso_only_task_ids": 1,
                "field_mismatches": {
                    "worker_id": 1,
                    "lease_until": 1,
                    "heartbeat_at": 1,
                },
            },
        )

    def test_identical_rows_have_zero_mismatches(self):
        rows = [lease(7), lease(11, worker_id="worker-b")]
        self.assertEqual(
            parity.compare_rows(rows, rows),
            {
                "d1_row_count": 2,
                "turso_row_count": 2,
                "common_task_ids": 2,
                "d1_only_task_ids": 0,
                "turso_only_task_ids": 0,
                "field_mismatches": {
                    "worker_id": 0,
                    "lease_until": 0,
                    "heartbeat_at": 0,
                },
            },
        )

    def test_duplicate_or_malformed_primary_keys_fail_closed(self):
        with self.assertRaises(parity.LeaseParityError):
            parity.compare_rows([lease(1), lease(1)], [lease(1)])
        with self.assertRaises(parity.LeaseParityError):
            parity.compare_rows([lease(True)], [])

    def test_query_is_select_only_over_the_four_known_lease_columns(self):
        self.assertEqual(
            parity.LEASE_QUERY,
            "SELECT task_id, worker_id, lease_until, heartbeat_at FROM leases ORDER BY task_id",
        )
        self.assertTrue(parity.LEASE_QUERY.startswith("SELECT "))

    def test_unexpected_argument_fails_before_secret_or_network_access(self):
        calls = []

        def forbidden(*_args):
            calls.append("called")
            raise AssertionError("must not perform I/O")

        err = io.StringIO()
        code = parity.main(
            ["--write"], secret_get=forbidden, post=forbidden, stderr=err
        )
        self.assertEqual(code, 2)
        self.assertIn("usage:", err.getvalue())
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main(verbosity=2)
