#!/usr/bin/env python3
"""Fetch AUDIT-7 Lane 4 merged-PR census data through fleet gh.

Command line contract: no arguments. All repository names and census windows are
fixed below; reject any argument before invoking a subprocess or writing files.
"""

from __future__ import annotations

import concurrent.futures
import datetime as dt
import json
import subprocess
import sys
from pathlib import Path
from urllib.parse import quote

if len(sys.argv) != 1:
    raise SystemExit("usage: fetch-reconcile.py")

ROOT = Path(__file__).resolve().parents[4]
SUPPLEMENTS = Path(__file__).resolve().parents[1]
RAW = SUPPLEMENTS / "github-search"
SNAPSHOT_AT = dt.datetime.fromisoformat("2026-11-24T00:39:00+00:00")
CHECKED_AT = dt.datetime.now(dt.timezone.utc).replace(microsecond=0)
REPOS = {
    "developing-today/code": "code",
    "developing-today-forks/opencode": "opencode",
    "developing-today-forks/openchamber": "openchamber",
    "dezren39/fleet": "fleet",
}


def date_chunks(start: dt.date, end: dt.date, width: int):
    cursor = start
    while cursor <= end:
        stop = min(end, cursor + dt.timedelta(days=width - 1))
        yield cursor, stop
        cursor = stop + dt.timedelta(days=1)


def api(repo: str, start: dt.date, end: dt.date, page: int) -> dict:
    query = f"repo:{repo} is:pr is:merged merged:{start.isoformat()}..{end.isoformat()}"
    endpoint = (
        "search/issues?q="
        + quote(query, safe=":/+-")
        + f"&per_page=100&page={page}&sort=created&order=asc"
    )
    completed = subprocess.run(
        ["fleet", "gh", "api", endpoint],
        check=True,
        text=True,
        capture_output=True,
    )
    return json.loads(completed.stdout)


def fetch_bucket(repo: str, start: dt.date, end: dt.date, bucket: str):
    previous = None
    union = {}
    pass_stats = []
    for scan in range(1, 5):
        first = api(repo, start, end, 1)
        count = int(first.get("total_count", 0))
        if count > 1000:
            if start == end:
                raise RuntimeError(f"search limit exceeded for {repo} {start}: {count}")
            middle = start + (end - start) // 2
            return fetch_bucket(repo, start, middle, bucket + "a") + fetch_bucket(
                repo, middle + dt.timedelta(days=1), end, bucket + "b"
            )
        pages = [first]
        for page in range(2, (count + 99) // 100 + 1):
            pages.append(api(repo, start, end, page))
        scanned = {}
        for page, data in enumerate(pages, 1):
            path = RAW / repo.replace("/", "__") / f"{bucket}-pass{scan}-p{page}.json"
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")
            for item in data.get("items", []):
                scanned[int(item["number"])] = item
        pass_stats.append(
            {
                "pass": scan,
                "reported_total": count,
                "unique_rows": len(scanned),
                "duplicates": sum(len(page.get("items", [])) for page in pages)
                - len(scanned),
            }
        )
        union.update(scanned)
        if (
            previous is not None
            and set(previous) == set(scanned)
            and len(scanned) == count
        ):
            break
        previous = scanned
    stats_path = RAW / repo.replace("/", "__") / f"{bucket}-readbacks.json"
    stats_path.write_text(
        json.dumps(
            {
                "repo": repo,
                "start": start.isoformat(),
                "end": end.isoformat(),
                "passes": pass_stats,
                "union_unique_rows": len(union),
                "stable": len(pass_stats) >= 2
                and pass_stats[-1]["unique_rows"] == pass_stats[-1]["reported_total"]
                and set(previous or {}) == set(union),
            },
            indent=2,
            sort_keys=True,
        )
        + "\n"
    )
    return list(union.values())


jobs = []
for repo in REPOS:
    for start, end in date_chunks(dt.date(2026, 10, 23), dt.date(2026, 11, 23), 6):
        jobs.append((repo, start, end, f"snapshot-{start}-{end}"))
    for start, end in date_chunks(dt.date(2026, 11, 24), CHECKED_AT.date(), 2):
        jobs.append((repo, start, end, f"frontier-{start}-{end}"))

RAW.mkdir(parents=True, exist_ok=True)
results = {}
with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
    futures = {
        pool.submit(fetch_bucket, repo, start, end, bucket): (repo, start, end, bucket)
        for repo, start, end, bucket in jobs
    }
    for future in concurrent.futures.as_completed(futures):
        key = futures[future]
        results[key] = future.result()

snapshots = {}
for repo, name in REPOS.items():
    if name == "fleet":
        ledger = json.loads(
            (
                ROOT
                / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/ledger-fleet.json"
            ).read_text()
        )
        snapshots[repo] = {int(row["number"]) for row in ledger}
    else:
        packet_dir = (
            ROOT
            / "doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/packets"
        )
        snapshots[repo] = set()
        for packet in sorted(packet_dir.glob(f"{repo.replace('/', '-')}-b[0-9]*.json")):
            data = json.loads(packet.read_text())
            snapshots[repo].update(
                int(n) for n in data["payload"]["slice"]["pr_numbers"]
            )

current = {}
frontier = {}
for repo in REPOS:
    all_rows = [
        row for (r, _, _, _), rows in results.items() if r == repo for row in rows
    ]
    by_number = {int(row["number"]): row for row in all_rows}
    if len(by_number) != len(all_rows):
        raise RuntimeError(f"duplicate search result rows for {repo}")
    current[repo] = by_number
    snapshot_window_missing = sorted(
        number
        for number, row in by_number.items()
        if dt.datetime.fromisoformat(row["closed_at"].replace("Z", "+00:00"))
        <= SNAPSHOT_AT
        and number not in snapshots[repo]
    )
    post_snapshot_missing = sorted(
        number
        for number, row in by_number.items()
        if dt.datetime.fromisoformat(row["closed_at"].replace("Z", "+00:00"))
        > SNAPSHOT_AT
        and dt.datetime.fromisoformat(row["closed_at"].replace("Z", "+00:00"))
        <= CHECKED_AT
        and number not in snapshots[repo]
    )
    frontier[repo] = sorted(set(snapshot_window_missing) | set(post_snapshot_missing))

summary = {
    "snapshot_at": SNAPSHOT_AT.isoformat().replace("+00:00", "Z"),
    "checked_at": CHECKED_AT.isoformat().replace("+00:00", "Z"),
    "main_sha": subprocess.run(
        ["git", "rev-parse", "HEAD"], check=True, text=True, capture_output=True
    ).stdout.strip(),
    "repos": {},
}
for repo in REPOS:
    snapshot_rows = [
        row
        for row in current[repo].values()
        if dt.datetime.fromisoformat(row["closed_at"].replace("Z", "+00:00"))
        <= SNAPSHOT_AT
    ]
    live_outcomes = {}
    missing_labels = []
    for number in snapshots[repo]:
        row = current[repo].get(number)
        labels = [label["name"] for label in (row or {}).get("labels", [])]
        outcomes = sorted(name for name in labels if name.startswith("audit:"))
        if len(outcomes) == 1:
            live_outcomes[outcomes[0]] = live_outcomes.get(outcomes[0], 0) + 1
        else:
            missing_labels.append(
                {
                    "number": number,
                    "labels": outcomes,
                    "found_in_snapshot_query": row is not None,
                }
            )
    summary["repos"][repo] = {
        "frozen_unique_ids": len(snapshots[repo]),
        "merged_by_snapshot_search": len({int(row["number"]) for row in snapshot_rows}),
        "snapshot_ids_missing_from_search": sorted(
            snapshots[repo] - set(current[repo])
        ),
        "frozen_window_unbatched_ids": sorted(
            number
            for number, row in current[repo].items()
            if dt.datetime.fromisoformat(row["closed_at"].replace("Z", "+00:00"))
            <= SNAPSHOT_AT
            and number not in snapshots[repo]
        ),
        "post_snapshot_unbatched_ids": sorted(
            number
            for number, row in current[repo].items()
            if dt.datetime.fromisoformat(row["closed_at"].replace("Z", "+00:00"))
            > SNAPSHOT_AT
            and dt.datetime.fromisoformat(row["closed_at"].replace("Z", "+00:00"))
            <= CHECKED_AT
            and number not in snapshots[repo]
        ),
        "frontier_ids": frontier[repo],
        "frontier_count": len(frontier[repo]),
        "frozen_live_outcome_label_counts": live_outcomes,
        "frozen_prs_without_exactly_one_live_outcome_label": sorted(
            missing_labels, key=lambda row: row["number"]
        ),
    }

(SUPPLEMENTS / "frontier-summary.json").write_text(
    json.dumps(summary, indent=2, sort_keys=True) + "\n"
)
print(
    json.dumps(
        {
            "snapshot_at": summary["snapshot_at"],
            "checked_at": summary["checked_at"],
            "main_sha": summary["main_sha"],
            "repos": {
                repo: {
                    "frozen_unique_ids": row["frozen_unique_ids"],
                    "merged_by_snapshot_search": row["merged_by_snapshot_search"],
                    "frozen_window_unbatched_count": len(
                        row["frozen_window_unbatched_ids"]
                    ),
                    "post_snapshot_unbatched_count": len(
                        row["post_snapshot_unbatched_ids"]
                    ),
                    "frontier_count": row["frontier_count"],
                    "frontier_first": row["frontier_ids"][:5],
                    "frontier_last": row["frontier_ids"][-5:],
                    "without_exactly_one_live_outcome": len(
                        row["frozen_prs_without_exactly_one_live_outcome_label"]
                    ),
                }
                for repo, row in summary["repos"].items()
            },
        },
        indent=2,
    )
)
