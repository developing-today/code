"""Oracle: production SQLite claim predicates select work target and fitting window.
In-memory only; no broker, credentials, or live claims. Uses production expressions,
not a second hand-written repo/budget selection algorithm.
"""

import itertools
import json
import pathlib
import re
import sqlite3
import unittest

_SRC_DIR = pathlib.Path(__file__).resolve().parents[1] / "src/turso_queue"
# Production expressions live across the claim module split: the budget
# gate in claim.rs, IMPLEMENTATION_REPO_SQL in claim_filter.rs.
SRC = (_SRC_DIR / "claim.rs").read_text() + (_SRC_DIR / "claim_filter.rs").read_text()


def constant(name):
    raw = re.search(r"const " + name + r': &str = "(.*?)";', SRC, re.S).group(1)
    return re.sub(r"\\\n\s*", "", raw).replace('\\"', '"')


def budget_gate():
    body = re.search(r'fn budget_gate_sql\(\).*?format!\("(.*?)"\)', SRC, re.S).group(1)
    return body.replace("{REQUIRED_BUDGET_EXPR}", constant("REQUIRED_BUDGET_EXPR"))


class ImplementationRepoSQL(unittest.TestCase):
    def test_target_and_budget_matrix(self):
        # Model: an explicitly declared target overrides tracking, and a declared
        # requirement fits iff the claimant provides at least that much time.
        db = sqlite3.connect(":memory:")
        db.execute(
            "CREATE TABLE tasks(queue TEXT, payload TEXT, required_budget_minutes INTEGER)"
        )
        subject = constant("IMPLEMENTATION_REPO_SQL")
        self.assertIn("{IMPLEMENTATION_REPO_SQL} = ?", SRC)
        for target, requirement, remaining in itertools.product(
            [None, "developing-today/code", "developing-today/kaneo"],
            [None, 45, 180],
            [None, 30, 45, 179, 180, 240],
        ):
            payload = {"repo": "developing-today/code"}
            if target is not None:
                payload["implementation_repo"] = target
            if requirement is not None:
                payload["required_budget_minutes"] = requirement
            db.execute("DELETE FROM tasks")
            db.execute(
                "INSERT INTO tasks VALUES(?,?,NULL)",
                ("repo-health-code-pilot", json.dumps(payload)),
            )
            for repo in ["code", "kaneo"]:
                actual = db.execute(
                    "SELECT COUNT(*) FROM tasks WHERE ("
                    + subject
                    + " = ? OR "
                    + subject
                    + " LIKE '%/' || ?) AND "
                    + budget_gate(),
                    (repo, repo, remaining),
                ).fetchone()[0]
                expected = (target or "developing-today/code").endswith(
                    "/" + repo
                ) and (
                    requirement is None
                    or (remaining is not None and remaining >= requirement)
                )
                self.assertEqual(
                    actual, int(expected), (target, requirement, remaining, repo)
                )
                negated = db.execute(
                    "SELECT COUNT(*) FROM tasks WHERE NOT ("
                    + subject
                    + " = ? OR "
                    + subject
                    + " LIKE '%/' || ?) AND "
                    + budget_gate(),
                    (repo, repo, remaining),
                ).fetchone()[0]
                expected_not = not (target or "developing-today/code").endswith(
                    "/" + repo
                ) and (
                    requirement is None
                    or (remaining is not None and remaining >= requirement)
                )
                self.assertEqual(
                    negated, int(expected_not), (target, requirement, remaining, repo)
                )

    def test_park_requirement_overrides_packet_requirement(self):
        db = sqlite3.connect(":memory:")
        db.execute("CREATE TABLE tasks(payload TEXT, required_budget_minutes INTEGER)")
        db.execute(
            "INSERT INTO tasks VALUES(?,180)", ('{"required_budget_minutes":45}',)
        )
        for window, matches in [(45, 0), (179, 0), (180, 1)]:
            self.assertEqual(
                db.execute(
                    "SELECT COUNT(*) FROM tasks WHERE " + budget_gate(), (window,)
                ).fetchone()[0],
                matches,
            )

    def test_idle_claim_counts_use_existing_status_index_without_changing_counts(self):
        lifecycle = (_SRC_DIR / "lifecycle_budget.rs").read_text()
        pattern = r'fn no_claim_counts_sql\(scope_sql: &str\) -> String \{\s*format!\(\s*"(.*?)"\s*\)'
        raw = re.search(pattern, lifecycle, re.S).group(1)
        optimized = re.sub(r"\\\n\s*", "", raw).format(
            PARKED_TERM_EXCLUSION=constant("PARKED_TERM_EXCLUSION"),
            scope_sql="",
        )
        guard = "status IN ('queued', 'parked') AND "
        self.assertEqual(optimized.count(guard), 1)
        control = optimized.replace(guard, "", 1)

        hosted = (
            _SRC_DIR.parents[3] / "hosted-worker/src/libsql-queue-store.ts"
        ).read_text()
        status_index = re.search(
            r"\x60(CREATE INDEX IF NOT EXISTS tasks_status_lease\s+ON tasks\(status, lease_until\))\x60",
            hosted,
        ).group(1)

        with sqlite3.connect(":memory:") as db:
            db.execute(
                "CREATE TABLE tasks(status TEXT, attempts INTEGER, max_attempts INTEGER, "
                "not_before TEXT, wait_kind TEXT, ready_condition TEXT, payload TEXT, "
                "queue TEXT, lease_until TEXT)"
            )
            db.execute(status_index)
            db.executemany(
                "INSERT INTO tasks VALUES('done', 0, 1, NULL, NULL, NULL, ?, ?, NULL)",
                [('{"task":1}', "one")] * 27000,
            )
            now = "2026-12-27T18:00:00Z"
            past = "2026-12-27T17:00:00Z"
            future = "2026-12-27T19:00:00Z"
            rows = [
                ("queued", 0, None, None, None, '{"task":1}', "one"),
                ("queued", 0, future, None, None, '{"task":1}', "one"),
                ("queued", 1, future, None, None, '{"task":1}', "one"),
                ("queued", 0, now, None, None, '{"task":1}', "one"),
                ("queued", 0, None, None, None, '{"task":1}', "two"),
                ("queued", 0, None, None, None, "{}", "one"),
                ("queued", 0, None, None, None, "", "one"),
                ("queued", 0, None, None, None, None, "one"),
                ("parked", 0, past, None, None, '{"task":1}', "one"),
                ("parked", 0, now, None, None, '{"task":1}', "one"),
                ("parked", 0, future, "capacity", None, '{"task":1}', "one"),
                (
                    "parked",
                    0,
                    past,
                    None,
                    '{"kind":"task_terminal"}',
                    '{"task":1}',
                    "one",
                ),
                ("parked", 0, future, None, None, '{"task":1}', "one"),
                ("claimed", 0, None, None, None, '{"task":1}', "one"),
                (None, 0, None, None, None, '{"task":1}', "one"),
            ]
            db.executemany("INSERT INTO tasks VALUES(?,?,1,?,?,?,?,?,NULL)", rows)
            baseline = db.execute(control, (now, now)).fetchone()
            self.assertEqual(baseline, (5, 1, 1, 3))
            self.assertEqual(db.execute(optimized, (now, now)).fetchone(), baseline)
            for scope, expected in [("one", (4, 1, 1, 3)), ("empty", (0, 0, 0, 0))]:
                args = (now, now, scope)
                self.assertEqual(
                    db.execute(control + " AND queue = ?", args).fetchone(), expected
                )
                self.assertEqual(
                    db.execute(optimized + " AND queue = ?", args).fetchone(), expected
                )

            def plan(sql):
                return " ".join(
                    r[3] for r in db.execute("EXPLAIN QUERY PLAN " + sql, (now, now))
                )

            self.assertIn("SCAN tasks", plan(control))
            self.assertIn(
                "SEARCH tasks USING INDEX tasks_status_lease (status=?)",
                plan(optimized),
            )


if __name__ == "__main__":
    unittest.main()
