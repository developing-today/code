#!/usr/bin/env python3
"""Read-only row-count and task-identity comparison for fleet-queue D1/Turso.

Usage: queue_state_parity.py
Exact CLI contract: no flags or positionals; unexpected arguments are a
usage error before Fleet secret lookup, network access, or filesystem writes.
It resolves `cloudflare.api-token-day-to-day` and
`turso.fleet-queue-rw-token` by name through `fleet secrets`, captures both
values in memory, and issues only `SELECT` queries. Output is JSON counts,
deltas, task/lease key overlap, and aggregate buckets for D1-only nonterminal
task metadata; no task IDs, task contents, or credentials are emitted.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from collections.abc import Callable
from datetime import UTC, datetime
from urllib.error import HTTPError, URLError
from urllib.parse import urlparse
from urllib.request import Request, urlopen

D1_ACCOUNT_ID = "234b866b99ce2b142d7963d8d139cbfa"
D1_DATABASE_ID = "c17186b0-e27f-4b0b-9429-54c1ecf2f4fb"
D1_QUERY_URL = (
    "https://api.cloudflare.com/client/v4/accounts/"
    f"{D1_ACCOUNT_ID}/d1/database/{D1_DATABASE_ID}/query"
)
TURSO_DATABASE = "fleet-queue"
TURSO_ORG = "dezren39"
TURSO_PIPELINE_URL = (
    f"https://{TURSO_DATABASE}-{TURSO_ORG}.aws-us-east-1.turso.io/v2/pipeline"
)
D1_TOKEN_SECRET = "cloudflare.api-token-day-to-day"
TURSO_TOKEN_SECRET = "turso.fleet-queue-rw-token"
INTERNAL_TABLES = {"d1_migrations", "sqlite_sequence", "_cf_KV"}
COUNT_QUERY_CHUNK = 4
IDENTIFIER = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


class ParityError(RuntimeError):
    """A safe, value-free report failure."""


def compare_counts(
    d1_counts: dict[str, int], turso_counts: dict[str, int]
) -> list[dict[str, object]]:
    """Compare two table→row-count maps; the oracle is signed count delta."""
    out: list[dict[str, object]] = []
    for table in sorted(set(d1_counts) | set(turso_counts)):
        d1_count = d1_counts.get(table)
        turso_count = turso_counts.get(table)
        if d1_count is None:
            delta, status = None, "turso-only"
        elif turso_count is None:
            delta, status = None, "d1-only"
        else:
            delta = d1_count - turso_count
            status = (
                "equal" if delta == 0 else "d1-ahead" if delta > 0 else "turso-ahead"
            )
        out.append(
            {
                "table": table,
                "d1_count": d1_count,
                "turso_count": turso_count,
                "delta": delta,
                "status": status,
            }
        )
    return out


def compare_task_ids(
    d1_ids: list[int],
    turso_ids: list[int],
    d1_only_statuses: dict[str, int] | None = None,
    turso_only_statuses: dict[str, int] | None = None,
) -> dict[str, object]:
    """Compare task keys and source statuses; the oracle is exact key membership."""
    if any(type(value) is not int for value in (*d1_ids, *turso_ids)):
        raise ParityError("task ID query returned a non-integer primary key")
    d1_set, turso_set = set(d1_ids), set(turso_ids)
    if len(d1_set) != len(d1_ids) or len(turso_set) != len(turso_ids):
        raise ParityError("task ID query returned a duplicate primary key")
    return {
        "d1_rows": len(d1_set),
        "turso_rows": len(turso_set),
        "common_ids": len(d1_set & turso_set),
        "d1_only_ids": len(d1_set - turso_set),
        "turso_only_ids": len(turso_set - d1_set),
        "d1_only_task_statuses": d1_only_statuses or {},
        "turso_only_task_statuses": turso_only_statuses or {},
    }


def compare_lease_identity(
    d1_task_ids: list[int],
    turso_task_ids: list[int],
    d1_only_statuses: dict[str, int] | None = None,
    turso_only_statuses: dict[str, int] | None = None,
) -> dict[str, object]:
    """Compare lease task_id keys; the oracle is exact set membership."""
    if any(type(value) is not int for value in (*d1_task_ids, *turso_task_ids)):
        raise ParityError("lease query returned a non-integer task_id")
    d1, turso = set(d1_task_ids), set(turso_task_ids)
    if len(d1) != len(d1_task_ids) or len(turso) != len(turso_task_ids):
        raise ParityError("lease query returned a duplicate task_id")
    return {
        "table": "leases",
        "key": "task_id",
        "d1_rows": len(d1),
        "turso_rows": len(turso),
        "shared_keys": len(d1 & turso),
        "d1_only_keys": len(d1 - turso),
        "turso_only_keys": len(turso - d1),
        "d1_only_task_statuses": d1_only_statuses or {},
        "turso_only_task_statuses": turso_only_statuses or {},
        "values_compared": False,
    }


def compare_lane_identity(
    d1_lane_ids: list[str], turso_lane_ids: list[str]
) -> dict[str, object]:
    """Compare lane primary keys; the oracle is exact string-key membership."""
    if any(
        not isinstance(value, str) or not value
        for value in (*d1_lane_ids, *turso_lane_ids)
    ):
        raise ParityError("lane ID query returned an invalid primary key")
    d1, turso = set(d1_lane_ids), set(turso_lane_ids)
    if len(d1) != len(d1_lane_ids) or len(turso) != len(turso_lane_ids):
        raise ParityError("lane ID query returned a duplicate primary key")
    return {
        "table": "lanes",
        "key": "lane_id",
        "d1_rows": len(d1),
        "turso_rows": len(turso),
        "shared_keys": len(d1 & turso),
        "d1_only_keys": len(d1 - turso),
        "turso_only_keys": len(turso - d1),
        "values_compared": False,
    }


def status_query(task_ids: list[int]) -> str:
    """Build a SELECT for already-validated integer task keys."""
    if any(type(value) is not int or value < 0 for value in task_ids):
        raise ParityError("lease query returned an invalid task_id")
    if not task_ids:
        return ""
    return (
        "SELECT id AS task_id, status FROM tasks WHERE id IN ("
        + ",".join(str(value) for value in sorted(set(task_ids)))
        + ") ORDER BY id"
    )


def task_status_counts(
    task_ids: list[int], rows: list[dict[str, object]]
) -> dict[str, int]:
    """Count statuses for lease-only task keys; the oracle is key coverage."""
    expected = set(task_ids)
    found: set[int] = set()
    counts: dict[str, int] = {}
    for row in rows:
        task_id, status = row.get("task_id"), row.get("status")
        if type(task_id) is not int or task_id not in expected or task_id in found:
            raise ParityError("task status query returned an unexpected task key")
        found.add(task_id)
        label = (
            status
            if status
            in ("queued", "claimed", "parked", "blocked", "done", "failed", "cancelled")
            else "unknown"
        )
        counts[label] = counts.get(label, 0) + 1
    if found != expected:
        counts["missing"] = len(expected - found)
    return counts


def read_status_counts(
    ids: list[int], read: Callable[[str], list[dict[str, object]]]
) -> dict[str, int]:
    """Keep IN lists bounded and avoid queries for empty differences."""
    rows = []
    for i in range(0, len(ids), 500):
        rows.extend(read(status_query(ids[i : i + 500])))
    return task_status_counts(ids, rows)


def nonterminal_task_buckets(
    task_ids: list[int],
    rows: list[dict[str, object]],
    *,
    now: datetime | None = None,
) -> list[dict[str, object]]:
    """Count nonterminal task metadata without retaining or returning task IDs."""
    expected = set(task_ids)
    if any(type(task_id) is not int for task_id in task_ids) or len(expected) != len(
        task_ids
    ):
        raise ParityError("task bucket query received invalid or duplicate keys")
    found: set[int] = set()
    buckets: dict[tuple[str, str, str, str], int] = {}
    checked_at = now or datetime.now(UTC)
    terminal = {"done", "failed", "cancelled"}
    for row in rows:
        task_id = row.get("task_id")
        if type(task_id) is not int or task_id not in expected or task_id in found:
            raise ParityError("task bucket query returned an unexpected task key")
        found.add(task_id)
        status = row.get("status")
        status_label = (
            status
            if isinstance(status, str)
            and status in {"queued", "claimed", "parked", "blocked"}
            else "unknown"
        )
        if isinstance(status, str) and status in terminal:
            continue
        queue_value = row.get("queue")
        queue = (
            queue_value if isinstance(queue_value, str) and queue_value else "unknown"
        )
        priority_value = row.get("priority")
        priority = str(priority_value) if type(priority_value) is int else "unknown"
        age = "unknown"
        created_at = row.get("created_at")
        if isinstance(created_at, str):
            try:
                created = datetime.fromisoformat(created_at.replace("Z", "+00:00"))
                if created.tzinfo is None:
                    created = created.replace(tzinfo=UTC)
                age_seconds = (checked_at - created.astimezone(UTC)).total_seconds()
                age = (
                    "future"
                    if age_seconds < 0
                    else "0-1d"
                    if age_seconds < 86400
                    else "1-7d"
                    if age_seconds < 7 * 86400
                    else "7-30d"
                    if age_seconds < 30 * 86400
                    else "30d+"
                )
            except ValueError:
                pass
        key = (queue, priority, age, status_label)
        buckets[key] = buckets.get(key, 0) + 1
    for _task_id in expected - found:
        key = ("unknown", "unknown", "unknown", "missing")
        buckets[key] = buckets.get(key, 0) + 1
    return [
        {
            "queue": queue,
            "priority": priority if priority == "unknown" else int(priority),
            "creation_age": age,
            "status": status,
            "count": count,
        }
        for (queue, priority, age, status), count in sorted(buckets.items())
    ]


def nonterminal_task_bucket_query(task_ids: list[int]) -> str:
    """Build a bounded SELECT for previously validated task IDs."""
    if any(type(task_id) is not int or task_id < 0 for task_id in task_ids):
        raise ParityError("task bucket query received an invalid key")
    if not task_ids:
        return ""
    return (
        "SELECT id AS task_id, status, queue, priority, created_at FROM tasks WHERE id IN ("
        + ",".join(str(task_id) for task_id in sorted(set(task_ids)))
        + ") ORDER BY id"
    )


def read_nonterminal_task_buckets(
    task_ids: list[int], read: Callable[[str], list[dict[str, object]]]
) -> list[dict[str, object]]:
    """Keep task-key IN lists bounded and return aggregate metadata only."""
    rows: list[dict[str, object]] = []
    for offset in range(0, len(task_ids), 500):
        rows.extend(
            read(nonterminal_task_bucket_query(task_ids[offset : offset + 500]))
        )
    return nonterminal_task_buckets(task_ids, rows)


def application_tables(names: list[str]) -> list[str]:
    """Keep user tables, rejecting identifiers the count SQL cannot safely quote."""
    return sorted(
        name
        for name in set(names)
        if isinstance(name, str)
        and IDENTIFIER.fullmatch(name)
        and not name.startswith(("sqlite_", "__turso_internal_"))
        and name not in INTERNAL_TABLES
    )


def count_queries(names: list[str], chunk_size: int = COUNT_QUERY_CHUNK) -> list[str]:
    """Build bounded read-only count queries for trusted SQLite names.

    Cloudflare D1 limits compound SELECT terms more tightly than SQLite's
    default, so split the application table inventory into small unions.
    """
    tables = application_tables(names)
    if not tables:
        raise ParityError("database has no application tables to compare")
    if chunk_size < 1 or chunk_size > COUNT_QUERY_CHUNK:
        raise ParityError("count query chunk size is outside the safe bound")
    queries = []
    for offset in range(0, len(tables), chunk_size):
        group = tables[offset : offset + chunk_size]
        queries.append(
            " UNION ALL ".join(
                f"SELECT '{name}' AS table_name, COUNT(*) AS row_count FROM \"{name}\""
                for name in group
            )
        )
    return queries


def _d1_results(body: dict[str, object]) -> list[dict[str, object]]:
    if body.get("success") is not True:
        raise ParityError(
            "D1 query failed; check the D1 credential and database access"
        )
    result = body.get("result")
    if not isinstance(result, list) or not result or not isinstance(result[0], dict):
        raise ParityError("D1 query returned no result set")
    rows = result[0].get("results")
    if not isinstance(rows, list) or any(not isinstance(row, dict) for row in rows):
        raise ParityError("D1 query returned a malformed row set")
    return rows


def _turso_rows(body: dict[str, object]) -> list[list[object]]:
    results = body.get("results")
    if not isinstance(results, list) or not results or not isinstance(results[0], dict):
        raise ParityError("Turso query returned no result set")
    first = results[0]
    if first.get("type") == "error":
        raise ParityError(
            "Turso query failed; check the read-only credential and database access"
        )
    response = first.get("response")
    result = response.get("result") if isinstance(response, dict) else None
    rows = result.get("rows") if isinstance(result, dict) else None
    if not isinstance(rows, list):
        raise ParityError("Turso query returned a malformed row set")
    out: list[list[object]] = []
    for row in rows:
        if not isinstance(row, list):
            raise ParityError("Turso query returned a malformed row")
        out.append(
            [cell.get("value") if isinstance(cell, dict) else None for cell in row]
        )
    return out


def _post_json(url: str, token: str, payload: dict[str, object]) -> dict[str, object]:
    request = Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
        },
        method="POST",
    )
    try:
        with urlopen(request, timeout=30) as response:
            data = json.loads(response.read())
    except HTTPError as exc:
        raise ParityError(
            f"read-only query to {urlparse(url).hostname} returned HTTP {exc.code}"
        ) from None
    except (URLError, TimeoutError, json.JSONDecodeError):
        raise ParityError(
            f"read-only query to {urlparse(url).hostname} transport or JSON response failed"
        ) from None
    if not isinstance(data, dict):
        raise ParityError("read-only query returned a non-object response")
    return data


def _fetch_secret(name: str) -> str:
    """Resolve a named secret without putting its value in argv or logs."""
    try:
        result = subprocess.run(
            ["fleet", "secrets", "get", name],
            capture_output=True,
            check=False,
            text=True,
        )
    except OSError:
        raise ParityError(f"Fleet secret resolver is unavailable for {name}") from None
    value = result.stdout.strip()
    if result.returncode != 0 or not value:
        raise ParityError(f"required Fleet secret is unavailable: {name}")
    return value


def _read_d1(
    sql: str, token: str, post: Callable = _post_json
) -> list[dict[str, object]]:
    body = post(D1_QUERY_URL, token, {"sql": sql, "params": []})
    return _d1_results(body)


def _read_turso(
    sql: str, token: str, post: Callable = _post_json
) -> list[list[object]]:
    body = post(
        TURSO_PIPELINE_URL,
        token,
        {"requests": [{"type": "execute", "stmt": {"sql": sql}}, {"type": "close"}]},
    )
    return _turso_rows(body)


def _names_from_d1(rows: list[dict[str, object]]) -> list[str]:
    return application_tables(
        [row.get("name") for row in rows if isinstance(row.get("name"), str)]
    )


def _names_from_turso(rows: list[list[object]]) -> list[str]:
    return application_tables(
        [row[0] for row in rows if row and isinstance(row[0], str)]
    )


def _counts_from_d1(rows: list[dict[str, object]]) -> dict[str, int]:
    out: dict[str, int] = {}
    for row in rows:
        name, count = row.get("table_name"), row.get("row_count")
        if (
            isinstance(name, str)
            and isinstance(count, int)
            and not isinstance(count, bool)
        ):
            out[name] = count
        else:
            raise ParityError("D1 count query returned a malformed table/count row")
    return out


def _counts_from_turso(rows: list[list[object]]) -> dict[str, int]:
    out: dict[str, int] = {}
    for row in rows:
        if len(row) != 2 or not isinstance(row[0], str):
            raise ParityError("Turso count query returned a malformed table/count row")
        try:
            count = int(row[1])
        except (TypeError, ValueError):
            raise ParityError(
                "Turso count query returned a non-integer count"
            ) from None
        out[row[0]] = count
    return out


def _task_ids_from_d1(rows: list[dict[str, object]]) -> list[int]:
    ids = [row.get("id") for row in rows]
    if any(type(value) is not int for value in ids):
        raise ParityError("D1 task ID query returned a malformed primary key")
    return ids


def _task_ids_from_turso(rows: list[list[object]]) -> list[int]:
    ids: list[int] = []
    for row in rows:
        if len(row) != 1:
            raise ParityError("Turso task ID query returned a malformed row")
        try:
            ids.append(int(row[0]))
        except (TypeError, ValueError):
            raise ParityError(
                "Turso task ID query returned a malformed primary key"
            ) from None
    return ids


def compare_worker_identity(
    d1_worker_ids: list[str], turso_worker_ids: list[str]
) -> dict[str, object]:
    """Compare worker primary keys; the oracle is exact string-key membership."""
    if any(
        not isinstance(value, str) or not value
        for value in (*d1_worker_ids, *turso_worker_ids)
    ):
        raise ParityError("worker ID query returned an invalid primary key")
    d1, turso = set(d1_worker_ids), set(turso_worker_ids)
    if len(d1) != len(d1_worker_ids) or len(turso) != len(turso_worker_ids):
        raise ParityError("worker ID query returned a duplicate primary key")
    return {
        "table": "workers",
        "key": "worker_id",
        "d1_rows": len(d1),
        "turso_rows": len(turso),
        "shared_keys": len(d1 & turso),
        "d1_only_keys": len(d1 - turso),
        "turso_only_keys": len(turso - d1),
        "values_compared": False,
    }


def compare_worker_session_assignment_identity(
    d1_worker_ids: list[str], turso_worker_ids: list[str]
) -> dict[str, object]:
    """Compare worker-session assignment keys without comparing session values."""
    if any(
        not isinstance(value, str) or not value
        for value in (*d1_worker_ids, *turso_worker_ids)
    ):
        raise ParityError(
            "worker session assignment query returned an invalid primary key"
        )
    d1, turso = set(d1_worker_ids), set(turso_worker_ids)
    if len(d1) != len(d1_worker_ids) or len(turso) != len(turso_worker_ids):
        raise ParityError(
            "worker session assignment query returned a duplicate primary key"
        )
    return {
        "table": "worker_session_assignments",
        "key": "worker_id",
        "d1_rows": len(d1),
        "turso_rows": len(turso),
        "shared_keys": len(d1 & turso),
        "d1_only_keys": len(d1 - turso),
        "turso_only_keys": len(turso - d1),
        "values_compared": False,
    }


def _worker_ids_from_d1(rows: list[dict[str, object]]) -> list[str]:
    worker_ids = [row.get("worker_id") for row in rows]
    if any(not isinstance(value, str) or not value for value in worker_ids):
        raise ParityError("D1 worker ID query returned an invalid primary key")
    return worker_ids


def _worker_ids_from_turso(rows: list[list[object]]) -> list[str]:
    worker_ids: list[str] = []
    for row in rows:
        if len(row) != 1 or not isinstance(row[0], str) or not row[0]:
            raise ParityError("Turso worker ID query returned an invalid primary key")
        worker_ids.append(row[0])
    return worker_ids


def _lane_ids_from_d1(rows: list[dict[str, object]]) -> list[str]:
    lane_ids = [row.get("lane_id") for row in rows]
    if any(not isinstance(value, str) or not value for value in lane_ids):
        raise ParityError("D1 lane ID query returned an invalid primary key")
    return lane_ids


def _lane_ids_from_turso(rows: list[list[object]]) -> list[str]:
    lane_ids: list[str] = []
    for row in rows:
        if len(row) != 1 or not isinstance(row[0], str) or not row[0]:
            raise ParityError("Turso lane ID query returned an invalid primary key")
        lane_ids.append(row[0])
    return lane_ids


def _keys_from_d1(rows: list[dict[str, object]]) -> list[int]:
    keys = [row.get("key") for row in rows]
    if any(type(value) is not int for value in keys):
        raise ParityError("D1 key query returned a malformed integer key")
    return keys


def _keys_from_turso(rows: list[list[object]]) -> list[int]:
    keys: list[int] = []
    for row in rows:
        if len(row) != 1:
            raise ParityError("Turso key query returned a malformed row")
        try:
            keys.append(int(row[0]))
        except (TypeError, ValueError):
            raise ParityError(
                "Turso key query returned a malformed integer key"
            ) from None
    return keys


def _task_statuses_from_d1(rows: list[dict[str, object]]) -> list[dict[str, object]]:
    if any("task_id" not in row or "status" not in row for row in rows):
        raise ParityError("D1 task status query returned a malformed row")
    return rows


def _task_statuses_from_turso(rows: list[list[object]]) -> list[dict[str, object]]:
    if any(len(row) != 2 for row in rows):
        raise ParityError("Turso task status query returned a malformed row")
    out = []
    for task_id, status in rows:
        if type(task_id) is not int and not (
            isinstance(task_id, str) and re.fullmatch(r"[0-9]{1,19}", task_id)
        ):
            raise ParityError("Turso task status query returned a malformed key")
        parsed_id = int(task_id)
        out.append({"task_id": parsed_id, "status": status})
    return out


def _fetch_all_keys(
    table: str,
    column: str,
    read_fn: Callable[[str], list[int]],
    page_size: int = 5000,
) -> list[int]:
    if not IDENTIFIER.fullmatch(table) or not IDENTIFIER.fullmatch(column):
        raise ParityError("key query identifier is invalid")
    out: list[int] = []
    after = 0
    while True:
        where = f' WHERE "{column}" > {after}' if after else ""
        sql = (
            f'SELECT "{column}" AS key FROM "{table}"'
            f'{where} ORDER BY "{column}" LIMIT {page_size}'
        )
        page = read_fn(sql)
        if not page:
            break
        if out and page[0] <= out[-1]:
            raise ParityError("key query pagination did not advance")
        out.extend(page)
        if len(page) < page_size:
            break
        after = page[-1]
    return out


def compare_ledger_identity(
    d1_ledger_keys: list[int],
    turso_ledger_keys: list[int],
    d1_task_ids: list[int],
    turso_task_ids: list[int],
) -> dict[str, object]:
    """Compare repo_task_lane_ledger task_id keys against tasks primary keys."""
    for values in (d1_ledger_keys, turso_ledger_keys, d1_task_ids, turso_task_ids):
        if any(type(value) is not int for value in values):
            raise ParityError("key query returned a non-integer key")
    d1_ledger, turso_ledger = set(d1_ledger_keys), set(turso_ledger_keys)
    d1_tasks, turso_tasks = set(d1_task_ids), set(turso_task_ids)
    if (
        len(d1_ledger) != len(d1_ledger_keys)
        or len(turso_ledger) != len(turso_ledger_keys)
        or len(d1_tasks) != len(d1_task_ids)
        or len(turso_tasks) != len(turso_task_ids)
    ):
        raise ParityError("key query returned a duplicate key")
    d1_only = d1_ledger - turso_ledger
    turso_only = turso_ledger - d1_ledger
    return {
        "table": "repo_task_lane_ledger",
        "key": "task_id",
        "d1_rows": len(d1_ledger),
        "turso_rows": len(turso_ledger),
        "shared_keys": len(d1_ledger & turso_ledger),
        "d1_only_keys": len(d1_only),
        "turso_only_keys": len(turso_only),
        "d1_only_keys_on_d1_only_tasks": len(d1_only & (d1_tasks - turso_tasks)),
        "d1_only_keys_on_tasks_present_in_turso": len(d1_only & turso_tasks),
        "turso_only_keys_on_turso_only_tasks": len(
            turso_only & (turso_tasks - d1_tasks)
        ),
        "values_compared": False,
    }


def build_report(
    secret_get: Callable[[str], str] = _fetch_secret,
    post: Callable = _post_json,
    checked_at: str | None = None,
) -> dict[str, object]:
    """Read table lists and counts from D1 and the frozen Turso comparison DB."""
    d1_token = secret_get(D1_TOKEN_SECRET)
    turso_token = secret_get(TURSO_TOKEN_SECRET)

    schema_sql = "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name"
    d1_names = _names_from_d1(_read_d1(schema_sql, d1_token, post))
    turso_names_rows = _read_turso(schema_sql, turso_token, post)
    turso_names = _names_from_turso(turso_names_rows)

    d1_counts: dict[str, int] = {}
    for sql in count_queries(d1_names):
        d1_counts.update(_counts_from_d1(_read_d1(sql, d1_token, post)))
    turso_counts: dict[str, int] = {}
    for sql in count_queries(turso_names):
        turso_counts.update(_counts_from_turso(_read_turso(sql, turso_token, post)))
    comparison = compare_counts(d1_counts, turso_counts)
    summary: dict[str, int] = {}
    for item in comparison:
        status = str(item["status"])
        summary[status] = summary.get(status, 0) + 1

    # Compare only the stable INTEGER PRIMARY KEY for tasks. This shows
    # whether count deltas are extra/missing identities without fetching
    # payloads or claiming column-level parity.
    def d1_statuses(sql: str) -> list[dict[str, object]]:
        return _task_statuses_from_d1(_read_d1(sql, d1_token, post))

    def turso_statuses(sql: str) -> list[dict[str, object]]:
        return _task_statuses_from_turso(_read_turso(sql, turso_token, post))

    def d1_task_buckets(sql: str) -> list[dict[str, object]]:
        return _task_statuses_from_d1(_read_d1(sql, d1_token, post))

    if "repo_task_lane_ledger" in d1_names and "repo_task_lane_ledger" in turso_names:
        d1_task_ids = _fetch_all_keys(
            "tasks", "id", lambda sql: _keys_from_d1(_read_d1(sql, d1_token, post))
        )
        turso_task_ids = _fetch_all_keys(
            "tasks",
            "id",
            lambda sql: _keys_from_turso(_read_turso(sql, turso_token, post)),
        )
        d1_task_set, turso_task_set = set(d1_task_ids), set(turso_task_ids)

        task_identity = compare_task_ids(
            d1_task_ids,
            turso_task_ids,
            read_status_counts(sorted(d1_task_set - turso_task_set), d1_statuses),
            read_status_counts(sorted(turso_task_set - d1_task_set), turso_statuses),
        )
        d1_ledger_keys = _fetch_all_keys(
            "repo_task_lane_ledger",
            "task_id",
            lambda sql: _keys_from_d1(_read_d1(sql, d1_token, post)),
        )
        turso_ledger_keys = _fetch_all_keys(
            "repo_task_lane_ledger",
            "task_id",
            lambda sql: _keys_from_turso(_read_turso(sql, turso_token, post)),
        )
        ledger_identity = compare_ledger_identity(
            d1_ledger_keys, turso_ledger_keys, d1_task_ids, turso_task_ids
        )
    else:
        task_id_sql = "SELECT id FROM tasks ORDER BY id"
        d1_task_ids = _task_ids_from_d1(_read_d1(task_id_sql, d1_token, post))
        turso_task_ids = _task_ids_from_turso(
            _read_turso(task_id_sql, turso_token, post)
        )
        d1_task_set, turso_task_set = set(d1_task_ids), set(turso_task_ids)

        task_identity = compare_task_ids(
            d1_task_ids,
            turso_task_ids,
            read_status_counts(sorted(d1_task_set - turso_task_set), d1_statuses),
            read_status_counts(sorted(turso_task_set - d1_task_set), turso_statuses),
        )
        ledger_identity = None
    d1_only_nonterminal_task_buckets = read_nonterminal_task_buckets(
        sorted(d1_task_set - turso_task_set), d1_task_buckets
    )
    if "leases" in d1_names and "leases" in turso_names:
        d1_lease_ids = _fetch_all_keys(
            "leases",
            "task_id",
            lambda sql: _keys_from_d1(_read_d1(sql, d1_token, post)),
        )
        turso_lease_ids = _fetch_all_keys(
            "leases",
            "task_id",
            lambda sql: _keys_from_turso(_read_turso(sql, turso_token, post)),
        )
        d1_lease_set, turso_lease_set = set(d1_lease_ids), set(turso_lease_ids)
        d1_only_ids = sorted(d1_lease_set - turso_lease_set)
        turso_only_ids = sorted(turso_lease_set - d1_lease_set)

        lease_identity = compare_lease_identity(
            d1_lease_ids,
            turso_lease_ids,
            read_status_counts(d1_only_ids, d1_statuses),
            read_status_counts(turso_only_ids, turso_statuses),
        )
        # A stale Turso lease may reference a task already completed on D1.
        lease_identity["turso_only_task_statuses_on_d1"] = read_status_counts(
            turso_only_ids, d1_statuses
        )
    else:
        lease_identity = None
    if "lanes" in d1_names and "lanes" in turso_names:
        lane_id_sql = "SELECT lane_id FROM lanes ORDER BY lane_id"
        lane_identity = compare_lane_identity(
            _lane_ids_from_d1(_read_d1(lane_id_sql, d1_token, post)),
            _lane_ids_from_turso(_read_turso(lane_id_sql, turso_token, post)),
        )
    else:
        lane_identity = None
    if "workers" in d1_names and "workers" in turso_names:
        worker_id_sql = "SELECT worker_id FROM workers ORDER BY worker_id"
        worker_identity = compare_worker_identity(
            _worker_ids_from_d1(_read_d1(worker_id_sql, d1_token, post)),
            _worker_ids_from_turso(_read_turso(worker_id_sql, turso_token, post)),
        )
    else:
        worker_identity = None
    if (
        "worker_session_assignments" in d1_names
        and "worker_session_assignments" in turso_names
    ):
        assignment_worker_id_sql = (
            "SELECT worker_id FROM worker_session_assignments ORDER BY worker_id"
        )
        worker_session_assignment_identity = compare_worker_session_assignment_identity(
            _worker_ids_from_d1(_read_d1(assignment_worker_id_sql, d1_token, post)),
            _worker_ids_from_turso(
                _read_turso(assignment_worker_id_sql, turso_token, post)
            ),
        )
    else:
        worker_session_assignment_identity = None
    return {
        "checked_at": checked_at
        or datetime.now(UTC).isoformat().replace("+00:00", "Z"),
        "read_only": True,
        "d1_database_id": D1_DATABASE_ID,
        "turso_database": TURSO_DATABASE,
        "interpretation": "Counts plus task, lease, lane, worker and worker-session assignment key overlap only; neither proves row-content parity or authorizes copying or deleting rows.",
        "d1_tables": len(d1_names),
        "turso_tables": len(turso_names),
        "count_query_chunk": COUNT_QUERY_CHUNK,
        "comparison": comparison,
        "task_identity": task_identity,
        "d1_only_nonterminal_task_buckets": d1_only_nonterminal_task_buckets,
        "ledger_identity": ledger_identity,
        "lease_identity": lease_identity,
        "lane_identity": lane_identity,
        "worker_identity": worker_identity,
        "worker_session_assignment_identity": worker_session_assignment_identity,
        "summary": summary,
    }


def main(
    argv: list[str] | None = None,
    *,
    secret_get: Callable[[str], str] = _fetch_secret,
    post: Callable = _post_json,
    stdout=None,
    stderr=None,
) -> int:
    argv = sys.argv[1:] if argv is None else argv
    stdout = sys.stdout if stdout is None else stdout
    stderr = sys.stderr if stderr is None else stderr
    if argv:
        stderr.write("usage: queue_state_parity.py (no arguments)\n")
        return 2
    try:
        report = build_report(secret_get=secret_get, post=post)
    except ParityError as exc:
        stderr.write(f"queue_state_parity: {exc}\n")
        return 1
    stdout.write(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
