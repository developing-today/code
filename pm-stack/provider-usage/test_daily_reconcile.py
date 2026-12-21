#!/usr/bin/env python3
"""Fixture tests for daily_reconcile.py (#1270 daily wiring).

Oracle: the dated entry appended to the reconciliation log must state
exactly what the diff found — the planted mismatch as a finding naming
the winning source, an explicit no-drift result when the legs agree,
and a FAILURE entry (exit 2) when the plan store is missing. The log
is append-only across runs, and an undeclared argument is a usage
error that writes nothing (operator script argument contract, #3352).
"""

import json, subprocess, sys, tempfile
from pathlib import Path

TOOL = Path(__file__).parent / "daily_reconcile.py"
DATE = "2026-12-02"


def run(store, tracker_text, measured, extra=()):
    d = Path(tempfile.mkdtemp())
    sp, tp, mp, lp = (
        d / "plans.json",
        d / "registry.md",
        d / "snap.json",
        d / "reconciliation-log.md",
    )
    if store is not None:
        sp.write_text(json.dumps(store))
    tp.write_text(tracker_text)
    mp.write_text(json.dumps(measured))
    r = subprocess.run(
        [
            sys.executable,
            str(TOOL),
            "--store",
            str(sp),
            "--tracker",
            str(tp),
            "--measured",
            str(mp),
            "--log",
            str(lp),
            "--date",
            DATE,
            *extra,
        ],
        capture_output=True,
        text=True,
    )
    return r, lp


def tracker(rows):
    return "```plan-facts\n" + json.dumps({"rows": rows}) + "\n```\n"


STORE = {
    "plans": [
        {
            "id": "go-personal",
            "providerID": "opencode-go",
            "plan": "go",
            "fee": {"amount": 10, "period": "monthly"},
            "quotas": [
                {
                    "name": "monthly",
                    "limit": 100,
                    "windowHours": 720,
                    "resetRule": "calendar",
                }
            ],
            "status": "active",
        }
    ]
}
ROW_OK = {
    "plan": "go-personal",
    "provider": "opencode-go",
    "fee_amount": 10,
    "fee_period": "month",
    "window": 720,
    "limit": 100,
    "reset": "calendar",
    "status": "active",
}

# 1. agreeing legs -> exit 0 and an explicit dated no-drift entry
r, lp = run(STORE, tracker([ROW_OK]), {"providers": {}})
log = lp.read_text()
assert r.returncode == 0, r.stderr
assert f"## {DATE} — plan reconciliation (#1270)" in log, log
assert "Result: no-drift" in log, log
assert "Legs: plan-store 1 / tracker 1 / measured 0" in log, log

# 2. PLANTED MISMATCH through the daily path: tracker fee 20 vs store
# fee 10 -> the dated entry carries exactly that finding, store wins.
r, lp = run(STORE, tracker([ROW_OK | {"fee_amount": 20}]), {"providers": {}})
log = lp.read_text()
assert r.returncode == 0, r.stderr
assert "Result: findings (1)" in log, log
assert "fee_amount" in log and "plan-store=10" in log and "tracker=20" in log, log
assert "winner: plan-store" in log, log

# 3. missing store -> FAILURE entry appended, exit 2 (non-silent)
r, lp = run(None, tracker([ROW_OK]), {"providers": {}})
log = lp.read_text()
assert r.returncode == 2, (r.returncode, r.stdout, r.stderr)
assert "Result: FAILURE" in log and "plan store missing" in log, log

# 4. append-only: a second run on the same log adds a second entry and
# keeps the first.
r, lp = run(STORE, tracker([ROW_OK]), {"providers": {}})
first = lp.read_text()
assert first.count("## 20") == 1, first
r2 = subprocess.run(
    [
        sys.executable,
        str(TOOL),
        "--store",
        str(lp.parent / "plans.json"),
        "--tracker",
        str(lp.parent / "registry.md"),
        "--measured",
        str(lp.parent / "snap.json"),
        "--log",
        str(lp),
        "--date",
        DATE,
    ],
    capture_output=True,
    text=True,
)
log = lp.read_text()
assert r2.returncode == 0, r2.stderr
assert log.startswith(first) and log.count("## 20") == 2, log

# 5. strict argument contract: an undeclared argument is a usage error
# and no log entry is written.
r, lp = run(STORE, tracker([ROW_OK]), {"providers": {}}, extra=("--bogus",))
assert r.returncode != 0, r.stdout
assert not lp.exists(), lp.read_text()

print("all daily reconcile fixture tests pass")
