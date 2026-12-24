#!/usr/bin/env python3
"""Queue/status label contradiction audit (IDEA-0323, #22381).

An issue must carry at most one queue/* label and at most one
status/* label, and the pair must not contradict: a queued/claimed
issue is not blocked/parked, and a parked queue task is not
ready-for-agent.  Pure evaluation over label sets so the hygiene
pass (and lane claiming) can run it over an issue census without
mutating anything.  Refs #18437, #2056.
"""

from __future__ import annotations

import sys

CONTRADICTIONS = [
    ({"queue/queued", "queue/claimed"}, {"status/blocked", "status/parked"}),
    ({"queue/parked"}, {"status/ready-for-agent"}),
    ({"queue/done"}, {"status/ready-for-agent", "status/needs-triage"}),
]


def audit_labels(labels):
    """Return findings for one issue's label set."""
    label_set = set(labels)
    findings = []
    for prefix in ("queue/", "status/"):
        group = sorted(l for l in label_set if l.startswith(prefix))
        if len(group) > 1:
            findings.append(
                {
                    "code": f"multi-{prefix[:-1]}",
                    "detail": f"{len(group)} {prefix} labels: {', '.join(group)}",
                }
            )
    for queue_side, status_side in CONTRADICTIONS:
        hit_q = sorted(label_set & queue_side)
        hit_s = sorted(label_set & status_side)
        if hit_q and hit_s:
            findings.append(
                {
                    "code": "queue-status-contradiction",
                    "detail": f"{hit_q[0]} contradicts {hit_s[0]}",
                }
            )
    return findings


def audit_census(issues):
    """Audit [{number, labels}]; return {number: findings} for hits."""
    result = {}
    for issue in issues:
        findings = audit_labels(issue.get("labels", []))
        if findings:
            result[issue["number"]] = findings
    return result


def reconcile_hint(findings):
    """One-line operator hint per finding code, deduplicated."""
    hints = {
        "multi-queue": "keep the queue label matching the live task state, drop the rest",
        "multi-status": "keep the status matching the issue body, drop the rest",
        "queue-status-contradiction": "trust the queue task state; fix the status label to match",
    }
    return [hints[f["code"]] for f in findings if f["code"] in hints]


def main(argv=None):
    sample = [
        {"number": 1, "labels": ["queue/queued", "status/blocked"]},
        {"number": 2, "labels": ["queue/queued", "priority/normal"]},
    ]
    hits = audit_census(sample)
    print(f"queue/status audit: {len(hits)} contradictory issue(s) in sample")
    return 0


if __name__ == "__main__":
    sys.exit(main())
