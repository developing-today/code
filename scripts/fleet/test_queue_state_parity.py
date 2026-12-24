"""Tests for queue_state_parity.py.

Oracles: row delta equals D1 minus Turso for every table; the table union is
reported explicitly; all generated SQL is a SELECT over valid identifiers;
no-argument enforcement runs before secrets/network; fixture credentials never
appear in emitted output.
"""

import importlib.util
import io
import unittest
from datetime import datetime, timezone
from pathlib import Path

SCRIPT = Path(__file__).with_name("queue_state_parity.py")
SPEC = importlib.util.spec_from_file_location("queue_state_parity", SCRIPT)
parity = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(parity)


class CompareCountsTests(unittest.TestCase):
    def test_union_reports_equal_ahead_behind_and_missing_tables(self):
        actual = parity.compare_counts(
            {"checkpoints": 9, "events": 7, "tasks": 12},
            {"checkpoints": 9, "events": 10, "leases": 2, "tasks": 8},
        )
        self.assertEqual(
            actual,
            [
                {
                    "table": "checkpoints",
                    "d1_count": 9,
                    "turso_count": 9,
                    "delta": 0,
                    "status": "equal",
                },
                {
                    "table": "events",
                    "d1_count": 7,
                    "turso_count": 10,
                    "delta": -3,
                    "status": "turso-ahead",
                },
                {
                    "table": "leases",
                    "d1_count": None,
                    "turso_count": 2,
                    "delta": None,
                    "status": "turso-only",
                },
                {
                    "table": "tasks",
                    "d1_count": 12,
                    "turso_count": 8,
                    "delta": 4,
                    "status": "d1-ahead",
                },
            ],
        )

    def test_delta_sign_is_consistent_for_every_small_count_pair(self):
        for d1 in range(7):
            for turso in range(7):
                row = parity.compare_counts({"tasks": d1}, {"tasks": turso})[0]
                self.assertEqual(row["delta"], d1 - turso)
                self.assertEqual(
                    row["status"],
                    "equal"
                    if d1 == turso
                    else "d1-ahead"
                    if d1 > turso
                    else "turso-ahead",
                )


class CompareTaskIdsTests(unittest.TestCase):
    def test_primary_key_set_overlap_explains_count_delta(self):
        result = parity.compare_task_ids([1, 2, 3, 4], [1, 2, 3])
        self.assertEqual(
            result,
            {
                "d1_rows": 4,
                "turso_rows": 3,
                "common_ids": 3,
                "d1_only_ids": 1,
                "turso_only_ids": 0,
                "d1_only_task_statuses": {},
                "turso_only_task_statuses": {},
            },
        )
        self.assertEqual(
            result["d1_rows"] - result["turso_rows"],
            result["d1_only_ids"] - result["turso_only_ids"],
        )

    def test_duplicate_or_non_integer_primary_keys_are_rejected(self):
        with self.assertRaises(parity.ParityError):
            parity.compare_task_ids([1, 1], [1])
        with self.assertRaises(parity.ParityError):
            parity.compare_task_ids([1, "2"], [1])

    def test_task_identity_includes_status_counts_for_unshared_keys(self):
        actual = parity.compare_task_ids(
            [1, 2, 3],
            [2, 4],
            d1_only_statuses={"done": 1, "claimed": 1},
            turso_only_statuses={"failed": 1},
        )
        self.assertEqual(
            actual,
            {
                "d1_rows": 3,
                "turso_rows": 2,
                "common_ids": 1,
                "d1_only_ids": 2,
                "turso_only_ids": 1,
                "d1_only_task_statuses": {"done": 1, "claimed": 1},
                "turso_only_task_statuses": {"failed": 1},
            },
        )


class CompareLeaseIdentityTests(unittest.TestCase):
    def test_lease_key_delta_is_exact_set_membership(self):
        result = parity.compare_lease_identity([10, 20, 30], [20, 30, 40, 50])
        self.assertEqual(
            result,
            {
                "table": "leases",
                "key": "task_id",
                "d1_rows": 3,
                "turso_rows": 4,
                "shared_keys": 2,
                "d1_only_keys": 1,
                "turso_only_keys": 2,
                "d1_only_task_statuses": {},
                "turso_only_task_statuses": {},
                "values_compared": False,
            },
        )
        self.assertEqual(
            result["d1_rows"] - result["turso_rows"],
            result["d1_only_keys"] - result["turso_only_keys"],
        )

    def test_task_status_counts_cover_only_requested_lease_keys(self):
        actual = parity.task_status_counts(
            [10, 20, 30],
            [
                {"task_id": 10, "status": "done"},
                {"task_id": 20, "status": "failed"},
            ],
        )
        self.assertEqual(actual, {"done": 1, "failed": 1, "missing": 1})
        with self.assertRaises(parity.ParityError):
            parity.task_status_counts([10], [{"task_id": 11, "status": "done"}])

    def test_lease_status_reads_are_bounded_and_fail_closed(self):
        queries = []

        def read(sql):
            queries.append(sql)
            return []

        self.assertEqual(parity.read_status_counts([], read), {})
        self.assertEqual(queries, [])
        result = parity.read_status_counts(list(range(501)), read)
        self.assertEqual((len(queries), result), (2, {"missing": 501}))
        with self.assertRaises(parity.ParityError):
            parity._task_statuses_from_d1([{"task_id": 1}])
        for bad in (False, 1.5, "2.3"):
            with self.assertRaises(parity.ParityError):
                parity._task_statuses_from_turso([[bad, "claimed"]])
        self.assertEqual(
            parity.task_status_counts([1], [{"task_id": 1, "status": "unexpected"}]),
            {"unknown": 1},
        )

    def test_nonterminal_task_buckets_count_queue_priority_and_creation_age(self):
        now = datetime(2026, 12, 24, tzinfo=timezone.utc)
        actual = parity.nonterminal_task_buckets(
            [10, 20, 30, 40],
            [
                {
                    "task_id": 10,
                    "status": "queued",
                    "queue": "repo-health-code-pilot",
                    "priority": 15,
                    "created_at": "2026-12-23T00:00:00Z",
                },
                {
                    "task_id": 20,
                    "status": "claimed",
                    "queue": "repo-health-code-pilot",
                    "priority": 15,
                    "created_at": "2026-12-23T12:00:00+00:00",
                },
                {
                    "task_id": 30,
                    "status": "blocked",
                    "queue": "repo-health-nix-pilot",
                    "priority": 25,
                    "created_at": "2026-11-01T00:00:00Z",
                },
                {
                    "task_id": 40,
                    "status": "done",
                    "queue": "repo-health-code-pilot",
                    "priority": 15,
                    "created_at": "2026-12-23T00:00:00Z",
                },
            ],
            now=now,
        )
        self.assertEqual(
            actual,
            [
                {
                    "queue": "repo-health-code-pilot",
                    "priority": 15,
                    "creation_age": "0-1d",
                    "status": "claimed",
                    "count": 1,
                },
                {
                    "queue": "repo-health-code-pilot",
                    "priority": 15,
                    "creation_age": "1-7d",
                    "status": "queued",
                    "count": 1,
                },
                {
                    "queue": "repo-health-nix-pilot",
                    "priority": 25,
                    "creation_age": "30d+",
                    "status": "blocked",
                    "count": 1,
                },
            ],
        )
        self.assertNotIn("task_id", str(actual))

    def test_nonterminal_task_buckets_reject_unexpected_or_duplicate_keys(self):
        row = {
            "task_id": 10,
            "status": "claimed",
            "queue": "repo-health-code-pilot",
            "priority": 15,
            "created_at": "2026-12-23T00:00:00Z",
        }
        with self.assertRaises(parity.ParityError):
            parity.nonterminal_task_buckets([10], [row, row])
        with self.assertRaises(parity.ParityError):
            parity.nonterminal_task_buckets([10], [{**row, "task_id": 11}])

    def test_nonterminal_task_bucket_queries_are_bounded_and_read_only(self):
        query = parity.nonterminal_task_bucket_query(list(range(501)))
        self.assertTrue(query.startswith("SELECT "))
        self.assertEqual(query.count(","), 504)
        self.assertIn("queue, priority, created_at FROM tasks", query)
        self.assertEqual(parity.nonterminal_task_bucket_query([]), "")

    def test_duplicate_or_non_integer_lease_keys_are_rejected(self):
        with self.assertRaises(parity.ParityError):
            parity.compare_lease_identity([1, 1], [1])
        with self.assertRaises(parity.ParityError):
            parity.compare_lease_identity([1, "2"], [1])


class CompareWorkerIdentityTests(unittest.TestCase):
    def test_exact_worker_key_membership_accounts_for_row_counts(self):
        actual = parity.compare_worker_identity(["a", "b", "c"], ["b", "c", "d"])
        self.assertEqual(
            actual,
            {
                "table": "workers",
                "key": "worker_id",
                "d1_rows": 3,
                "turso_rows": 3,
                "shared_keys": 2,
                "d1_only_keys": 1,
                "turso_only_keys": 1,
                "values_compared": False,
            },
        )

    def test_worker_count_delta_equals_one_sided_key_delta(self):
        from itertools import combinations

        keys = ("a", "b", "c")
        subsets = [
            list(combo)
            for size in range(len(keys) + 1)
            for combo in combinations(keys, size)
        ]
        for d1_ids in subsets:
            for turso_ids in subsets:
                with self.subTest(d1=d1_ids, turso=turso_ids):
                    result = parity.compare_worker_identity(d1_ids, turso_ids)
                    self.assertEqual(
                        result["d1_rows"] - result["turso_rows"],
                        result["d1_only_keys"] - result["turso_only_keys"],
                    )

    def test_duplicate_or_invalid_worker_keys_are_rejected(self):
        with self.assertRaises(parity.ParityError):
            parity.compare_worker_identity(["a", "a"], ["a"])
        with self.assertRaises(parity.ParityError):
            parity.compare_worker_identity([""], [])

    def test_worker_key_parsers_require_nonempty_strings(self):
        self.assertEqual(parity._worker_ids_from_d1([{"worker_id": "a"}]), ["a"])
        self.assertEqual(parity._worker_ids_from_turso([["a"]]), ["a"])
        with self.assertRaises(parity.ParityError):
            parity._worker_ids_from_d1([{"worker_id": ""}])
        with self.assertRaises(parity.ParityError):
            parity._worker_ids_from_turso([[None]])


class CompareEventIdentityTests(unittest.TestCase):
    def test_event_key_delta_is_exact_set_membership(self):
        result = parity.compare_event_identity([10, 20, 30], [20, 30, 40])
        self.assertEqual(
            result,
            {
                "table": "events",
                "key": "id",
                "d1_rows": 3,
                "turso_rows": 3,
                "shared_keys": 2,
                "d1_only_keys": 1,
                "turso_only_keys": 1,
                "values_compared": False,
            },
        )

    def test_event_count_delta_equals_one_sided_key_delta_for_all_small_sets(self):
        from itertools import combinations

        keys = (1, 2, 3)
        subsets = [
            list(combo)
            for size in range(len(keys) + 1)
            for combo in combinations(keys, size)
        ]
        for d1_ids in subsets:
            for turso_ids in subsets:
                with self.subTest(d1=d1_ids, turso=turso_ids):
                    result = parity.compare_event_identity(d1_ids, turso_ids)
                    self.assertEqual(
                        result["d1_rows"] - result["turso_rows"],
                        result["d1_only_keys"] - result["turso_only_keys"],
                    )

    def test_duplicate_or_invalid_event_keys_are_rejected(self):
        with self.assertRaises(parity.ParityError):
            parity.compare_event_identity([1, 1], [1])
        with self.assertRaises(parity.ParityError):
            parity.compare_event_identity([1, "2"], [1])


class CompareLaneIdentityTests(unittest.TestCase):
    def test_exact_lane_key_membership_accounts_for_row_counts(self):
        actual = parity.compare_lane_identity(["a", "b", "c"], ["b", "c", "d"])
        self.assertEqual(
            actual,
            {
                "table": "lanes",
                "key": "lane_id",
                "d1_rows": 3,
                "turso_rows": 3,
                "shared_keys": 2,
                "d1_only_keys": 1,
                "turso_only_keys": 1,
                "values_compared": False,
            },
        )

    def test_duplicate_or_invalid_lane_keys_are_rejected(self):
        with self.assertRaises(parity.ParityError):
            parity.compare_lane_identity(["a", "a"], ["a"])
        with self.assertRaises(parity.ParityError):
            parity.compare_lane_identity([""], [])

    def test_d1_and_turso_lane_key_parsers_require_nonempty_strings(self):
        self.assertEqual(parity._lane_ids_from_d1([{"lane_id": "a"}]), ["a"])
        self.assertEqual(parity._lane_ids_from_turso([["a"]]), ["a"])
        with self.assertRaises(parity.ParityError):
            parity._lane_ids_from_d1([{"lane_id": ""}])
        with self.assertRaises(parity.ParityError):
            parity._lane_ids_from_turso([[None]])

    def test_count_sql_is_select_only_and_rejects_untrusted_identifiers(self):
        queries = parity.count_queries(["tasks", "repo_task_lane_ledger"])
        self.assertEqual(len(queries), 1)
        self.assertTrue(queries[0].startswith("SELECT "))
        self.assertTrue(
            all(
                part.strip().startswith("SELECT ")
                for part in queries[0].split("UNION ALL")
            )
        )
        with self.assertRaises(parity.ParityError):
            parity.count_queries(["tasks; DROP TABLE events"])

    def test_count_queries_keep_compound_selects_below_the_d1_limit(self):
        names = [f"table_{n}" for n in range(25)]
        queries = parity.count_queries(names)
        self.assertEqual(len(queries), 7)
        self.assertTrue(all(q.count("SELECT ") <= 4 for q in queries))
        self.assertEqual(sum(q.count("SELECT ") for q in queries), 25)


class ParsingTests(unittest.TestCase):
    def test_d1_rows_parse_counts(self):
        self.assertEqual(
            parity._counts_from_d1([{"table_name": "tasks", "row_count": 42}]),
            {"tasks": 42},
        )

    def test_turso_hrana_rows_parse_counts(self):
        body = {
            "results": [
                {
                    "type": "ok",
                    "response": {
                        "result": {
                            "rows": [
                                [
                                    {"type": "text", "value": "tasks"},
                                    {"type": "integer", "value": "42"},
                                ]
                            ]
                        }
                    },
                }
            ]
        }
        rows = parity._turso_rows(body)
        self.assertEqual(parity._counts_from_turso(rows), {"tasks": 42})

    def test_schema_filters_internal_tables_and_invalid_names(self):
        self.assertEqual(
            parity.application_tables(
                [
                    "tasks",
                    "sqlite_sequence",
                    "d1_migrations",
                    "_cf_KV",
                    "__turso_internal_meta",
                    "bad;drop",
                ]
            ),
            ["tasks"],
        )


class MainTests(unittest.TestCase):
    def test_report_explains_lane_ledger_count_delta_with_task_keys(self):
        secrets = {
            parity.D1_TOKEN_SECRET: "D1-PRIVATE-TOKEN",
            parity.TURSO_TOKEN_SECRET: "TURSO-PRIVATE-TOKEN",
        }
        tables = [
            "events",
            "lanes",
            "leases",
            "repo_task_lane_ledger",
            "tasks",
            "workers",
        ]
        lane_ids = {"d1": ["lane-a", "lane-b"], "turso": ["lane-b"]}
        worker_ids = {"d1": ["worker-a", "worker-b"], "turso": ["worker-b", "worker-c"]}
        d1_keys = {
            "events": [100, 101, 102],
            "leases": [4, 6],
            "repo_task_lane_ledger": [1, 2, 4, 6],
            "tasks": [1, 2, 4, 6],
        }
        turso_keys = {
            "events": [101, 102, 103],
            "leases": [3, 5, 6],
            "repo_task_lane_ledger": [1, 2, 3],
            "tasks": [1, 2, 3],
        }
        counts = {
            "events": 3,
            "lanes": 2,
            "leases": 2,
            "repo_task_lane_ledger": 4,
            "tasks": 4,
            "workers": 2,
        }

        def secret_get(name):
            return secrets[name]

        def d1_response(rows):
            return {"success": True, "result": [{"results": rows}]}

        def turso_response(rows):
            return {
                "results": [
                    {
                        "type": "ok",
                        "response": {
                            "result": {
                                "rows": [
                                    [
                                        {"type": "integer", "value": str(value)}
                                        for value in row
                                    ]
                                    for row in rows
                                ]
                            }
                        },
                    }
                ]
            }

        def post(url, token, payload):
            sql = payload.get("sql") or payload["requests"][0]["stmt"]["sql"]
            self.assertTrue(sql.startswith("SELECT "))
            is_d1 = url == parity.D1_QUERY_URL
            if "sqlite_master" in sql:
                if is_d1:
                    return d1_response([{"name": table} for table in tables])
                return turso_response([[table] for table in tables])
            if "SELECT lane_id" in sql:
                keys = lane_ids["d1" if is_d1 else "turso"]
                if is_d1:
                    return d1_response([{"lane_id": key} for key in keys])
                return turso_response([[key] for key in keys])
            if "SELECT worker_id" in sql:
                keys = worker_ids["d1" if is_d1 else "turso"]
                if is_d1:
                    return d1_response([{"worker_id": key} for key in keys])
                return turso_response([[key] for key in keys])
            if "AS key" in sql:
                table = next(table for table in tables if table in sql)
                keys = (d1_keys if is_d1 else turso_keys)[table]
                after = 0
                marker = " > "
                if marker in sql:
                    after = int(sql.split(marker, 1)[1].split()[0])
                page = [key for key in keys if key > after][:5000]
                if is_d1:
                    return d1_response([{"key": key} for key in page])
                return turso_response([[key] for key in page])
            if "AS task_id" in sql:
                table_ids = d1_keys["tasks"] if is_d1 else turso_keys["tasks"]
                requested = {
                    int(value)
                    for value in sql.split("IN (", 1)[1].split(")", 1)[0].split(",")
                }
                rows = [
                    (task_id, "done" if task_id % 2 == 0 else "parked")
                    for task_id in table_ids
                    if task_id in requested
                ]
                if is_d1:
                    if "queue, priority, created_at" in sql:
                        return d1_response(
                            [
                                {
                                    "task_id": task_id,
                                    "status": status,
                                    "queue": "repo-health-code-pilot",
                                    "priority": 15,
                                    "created_at": "2026-12-23T00:00:00Z",
                                }
                                for task_id, status in rows
                            ]
                        )
                    return d1_response(
                        [
                            {"task_id": task_id, "status": status}
                            for task_id, status in rows
                        ]
                    )
                return turso_response([[task_id, status] for task_id, status in rows])
            if is_d1:
                return d1_response(
                    [
                        {"table_name": table, "row_count": counts[table]}
                        for table in tables
                    ]
                )
            return turso_response([[table, counts[table]] for table in tables])

        report = parity.build_report(
            secret_get=secret_get,
            post=post,
            checked_at="2026-12-14T05:00:00Z",
        )
        self.assertEqual(
            report["lane_identity"],
            {
                "table": "lanes",
                "key": "lane_id",
                "d1_rows": 2,
                "turso_rows": 1,
                "shared_keys": 1,
                "d1_only_keys": 1,
                "turso_only_keys": 0,
                "values_compared": False,
            },
        )
        self.assertEqual(
            report["worker_identity"],
            {
                "table": "workers",
                "key": "worker_id",
                "d1_rows": 2,
                "turso_rows": 2,
                "shared_keys": 1,
                "d1_only_keys": 1,
                "turso_only_keys": 1,
                "values_compared": False,
            },
        )
        self.assertEqual(
            report["event_identity"],
            {
                "table": "events",
                "key": "id",
                "d1_rows": 3,
                "turso_rows": 3,
                "shared_keys": 2,
                "d1_only_keys": 1,
                "turso_only_keys": 1,
                "values_compared": False,
            },
        )
        self.assertEqual(
            report["ledger_identity"],
            {
                "table": "repo_task_lane_ledger",
                "key": "task_id",
                "d1_rows": 4,
                "turso_rows": 3,
                "shared_keys": 2,
                "d1_only_keys": 2,
                "turso_only_keys": 1,
                "d1_only_keys_on_d1_only_tasks": 2,
                "d1_only_keys_on_tasks_present_in_turso": 0,
                "turso_only_keys_on_turso_only_tasks": 1,
                "values_compared": False,
            },
        )
        self.assertEqual(
            report["lease_identity"],
            {
                "table": "leases",
                "key": "task_id",
                "d1_rows": 2,
                "turso_rows": 3,
                "shared_keys": 1,
                "d1_only_keys": 1,
                "turso_only_keys": 2,
                "d1_only_task_statuses": {"done": 1},
                "turso_only_task_statuses": {"parked": 1, "missing": 1},
                "turso_only_task_statuses_on_d1": {"missing": 2},
                "values_compared": False,
            },
        )

    def test_unexpected_argument_is_rejected_before_secret_or_network(self):
        calls = []

        def forbidden(*_args):
            calls.append("called")
            raise AssertionError("must not perform IO")

        err = io.StringIO()
        code = parity.main(
            ["--force"], secret_get=forbidden, post=forbidden, stderr=err
        )
        self.assertEqual(code, 2)
        self.assertIn("usage:", err.getvalue())
        self.assertEqual(calls, [])

    def test_report_uses_read_only_queries_and_never_emits_credentials(self):
        secrets = {
            parity.D1_TOKEN_SECRET: "D1-PRIVATE-TOKEN",
            parity.TURSO_TOKEN_SECRET: "TURSO-PRIVATE-TOKEN",
        }
        calls = []
        d1_tables = ["events", "tasks"]
        turso_tables = ["events", "leases", "tasks"]

        def secret_get(name):
            return secrets[name]

        def post(url, token, payload):
            calls.append((url, token, payload))
            sql = payload.get("sql") or payload["requests"][0]["stmt"]["sql"]
            self.assertTrue(sql.startswith("SELECT "))
            if "sqlite_master" in sql:
                names = d1_tables if url == parity.D1_QUERY_URL else turso_tables
                if url == parity.D1_QUERY_URL:
                    return {
                        "success": True,
                        "result": [{"results": [{"name": n} for n in names]}],
                    }
                return {
                    "results": [
                        {
                            "type": "ok",
                            "response": {
                                "result": {
                                    "rows": [
                                        [{"type": "text", "value": n}] for n in names
                                    ]
                                }
                            },
                        }
                    ]
                }
            if sql == "SELECT id FROM tasks ORDER BY id":
                if url == parity.D1_QUERY_URL:
                    return {
                        "success": True,
                        "result": [{"results": [{"id": 1}, {"id": 2}]}],
                    }
                return {
                    "results": [
                        {
                            "type": "ok",
                            "response": {
                                "result": {
                                    "rows": [
                                        [{"type": "integer", "value": "1"}],
                                        [{"type": "integer", "value": "3"}],
                                    ]
                                }
                            },
                        }
                    ]
                }
            if " AS task_id, status, queue, priority, created_at FROM tasks" in sql:
                return {
                    "success": True,
                    "result": [
                        {
                            "results": [
                                {
                                    "task_id": 2,
                                    "status": "done",
                                    "queue": "repo-health-code-pilot",
                                    "priority": 15,
                                    "created_at": "2026-12-23T00:00:00Z",
                                }
                            ]
                        }
                    ],
                }
            if " AS task_id, status FROM tasks WHERE id IN (" in sql:
                if url == parity.D1_QUERY_URL:
                    return {
                        "success": True,
                        "result": [{"results": [{"task_id": 2, "status": "done"}]}],
                    }
                return {
                    "results": [
                        {
                            "type": "ok",
                            "response": {
                                "result": {
                                    "rows": [
                                        [
                                            {"type": "integer", "value": "3"},
                                            {"type": "text", "value": "queued"},
                                        ]
                                    ]
                                }
                            },
                        }
                    ]
                }
            if 'SELECT "id" AS key FROM "events"' in sql:
                event_ids = [10, 11] if url == parity.D1_QUERY_URL else [11, 12]
                if url == parity.D1_QUERY_URL:
                    return {
                        "success": True,
                        "result": [{"results": [{"key": key} for key in event_ids]}],
                    }
                return {
                    "results": [
                        {
                            "type": "ok",
                            "response": {
                                "result": {
                                    "rows": [
                                        [{"type": "integer", "value": str(key)}]
                                        for key in event_ids
                                    ]
                                }
                            },
                        }
                    ]
                }
            if url == parity.D1_QUERY_URL:
                return {
                    "success": True,
                    "result": [
                        {
                            "results": [
                                {"table_name": "events", "row_count": 7},
                                {"table_name": "tasks", "row_count": 12},
                            ]
                        }
                    ],
                }
            return {
                "results": [
                    {
                        "type": "ok",
                        "response": {
                            "result": {
                                "rows": [
                                    [
                                        {"type": "text", "value": "events"},
                                        {"type": "integer", "value": "10"},
                                    ],
                                    [
                                        {"type": "text", "value": "leases"},
                                        {"type": "integer", "value": "2"},
                                    ],
                                    [
                                        {"type": "text", "value": "tasks"},
                                        {"type": "integer", "value": "8"},
                                    ],
                                ]
                            }
                        },
                    }
                ]
            }

        out = io.StringIO()
        code = parity.main([], secret_get=secret_get, post=post, stdout=out)
        self.assertEqual(code, 0)
        text = out.getvalue()
        self.assertNotIn("D1-PRIVATE-TOKEN", text)
        self.assertNotIn("TURSO-PRIVATE-TOKEN", text)
        report = __import__("json").loads(text)
        self.assertTrue(report["read_only"])
        self.assertEqual(
            report["summary"], {"d1-ahead": 1, "turso-ahead": 1, "turso-only": 1}
        )
        self.assertEqual(
            report["task_identity"],
            {
                "d1_rows": 2,
                "turso_rows": 2,
                "common_ids": 1,
                "d1_only_ids": 1,
                "turso_only_ids": 1,
                "d1_only_task_statuses": {"done": 1},
                "turso_only_task_statuses": {"queued": 1},
            },
        )
        self.assertEqual(report["d1_only_nonterminal_task_buckets"], [])
        self.assertEqual(
            report["event_identity"],
            {
                "table": "events",
                "key": "id",
                "d1_rows": 2,
                "turso_rows": 2,
                "shared_keys": 1,
                "d1_only_keys": 1,
                "turso_only_keys": 1,
                "values_compared": False,
            },
        )
        self.assertEqual(
            [
                call[2]["sql"]
                for call in calls
                if call[0] == parity.D1_QUERY_URL
                and "AS task_id, status, queue" in call[2]["sql"]
            ],
            [
                "SELECT id AS task_id, status, queue, priority, created_at FROM tasks WHERE id IN (2) ORDER BY id"
            ],
        )
        self.assertTrue(all(c[1] in secrets.values() for c in calls))
        self.assertEqual(len(calls), 11)


class ClassificationReceiptTests(unittest.TestCase):
    def test_receipt_classifies_every_measured_table_without_claiming_cause(self):
        receipt = (
            SCRIPT.parents[2]
            / "doc/evidence/2026-12-13_fleet-queue-d1-turso-classification.md"
        ).read_text()
        measured = __import__("json").loads(
            (
                SCRIPT.parents[2]
                / "doc/evidence/2026-12-13_fleet-queue-d1-turso-counts.json"
            ).read_text()
        )
        rows = [line for line in receipt.splitlines() if line.startswith("| `")]
        classified = {line.split("|", 2)[1].strip(" `") for line in rows}
        measured_names = {row["table"] for row in measured["comparison"]}
        self.assertEqual(classified, measured_names)
        self.assertEqual(len(rows), len(measured_names))
        by_name = {row["table"]: row for row in measured["comparison"]}
        for line in rows:
            cells = [cell.strip() for cell in line.strip("|").split("|")]
            table = cells[0].strip(" `")
            counts = cells[1].replace(",", "")
            expected = by_name[table]
            d1_count, turso_count = counts.split("/")
            self.assertEqual(int(d1_count), expected["d1_count"])
            if expected["turso_count"] is None:
                self.assertEqual(turso_count.strip(), "—")
            else:
                self.assertEqual(int(turso_count), expected["turso_count"])
            self.assertIn(expected["status"], cells[2].lower())
        self.assertIn("Count-delta cause remains unresolved", receipt)
        self.assertIn("does **not** explain any numeric delta", receipt)

    def test_task_identity_receipt_matches_the_measured_count_delta(self):
        root = SCRIPT.parents[2]
        snapshot = __import__("json").loads(
            (
                root / "doc/evidence/2026-12-13_fleet-queue-d1-turso-key-snapshot.json"
            ).read_text()
        )
        receipt = (
            root / "doc/evidence/2026-12-13_fleet-queue-task-id-cutover.md"
        ).read_text()
        task_counts = next(
            row for row in snapshot["comparison"] if row["table"] == "tasks"
        )
        identity = snapshot["task_identity"]
        self.assertEqual(snapshot["checked_at"], "2026-12-13T06:29:28.682784Z")
        self.assertEqual(identity["d1_rows"], task_counts["d1_count"])
        self.assertEqual(identity["turso_rows"], task_counts["turso_count"])
        self.assertEqual(
            identity["d1_rows"] - identity["turso_rows"],
            identity["d1_only_ids"] - identity["turso_only_ids"],
        )
        self.assertEqual(identity["common_ids"], 21183)
        self.assertEqual(identity["d1_only_ids"], 4467)
        self.assertEqual(identity["turso_only_ids"], 0)
        self.assertIn("not row-content parity", receipt)


if __name__ == "__main__":
    unittest.main()
