#!/usr/bin/env python3
"""Pool-flag controlled-test admission gate (#1409, mechanism #1342).

A pool flag (e.g. add a model to summit) earns a config change only
through a controlled test batch plus the steward's PR path. Pure offline
decision: evidence completeness, probe success rate, completion parity
against the incumbent lead, pool-window budget headroom, and recorded
steward approval. Missing evidence fails closed; no config is touched.
"""

import sys

MIN_PROBE_RATE = 0.85
MIN_PROBE_N = 20
PARITY_EPSILON = 0.02


def _num(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def evaluate(flag, test):
    """Return (adopt: bool, reasons: list[str]). Fails closed."""
    reasons = []
    if not isinstance(flag, dict) or not isinstance(test, dict):
        return False, ["flag and test records are required"]
    if not _num(flag.get("aa_score")):
        reasons.append("missing quantified benchmark (AA score)")
    ok, total = flag.get("probe_successes"), flag.get("probe_total")
    if not (isinstance(ok, int) and isinstance(total, int) and total > 0):
        reasons.append("missing measured probe record")
    elif total < MIN_PROBE_N:
        reasons.append(f"probe sample too small: n={total} < {MIN_PROBE_N}")
    elif ok / total < MIN_PROBE_RATE:
        reasons.append(f"probe success {ok}/{total} below {MIN_PROBE_RATE}")
    if not _num(flag.get("cost_per_task")) or flag["cost_per_task"] <= 0:
        reasons.append("missing cost per task")
    cand, lead = test.get("candidate_completion"), test.get("lead_completion")
    if not (_num(cand) and _num(lead)):
        reasons.append("controlled test batch not run (no completion rates)")
    elif cand < lead - PARITY_EPSILON:
        reasons.append(f"completion {cand:.2f} not at parity with lead {lead:.2f}")
    if not _num(test.get("wall_clock_per_task")):
        reasons.append("wall-clock per completed task not recorded")
    headroom = test.get("window_headroom_pct")
    if not _num(headroom) or headroom <= 0:
        reasons.append("pool window has no budget headroom")
    if test.get("steward_approved") is not True:
        reasons.append("steward PR path approval not recorded")
    return (not reasons), reasons


def demo():
    flag = {
        "model": "opencode-go/kimi-k3.1-pro",
        "aa_score": 55,
        "probe_successes": 53,
        "probe_total": 57,
        "cost_per_task": 2.11,
    }
    test = {
        "candidate_completion": 0.91,
        "lead_completion": 0.92,
        "wall_clock_per_task": 640,
        "window_headroom_pct": 34.67,
        "steward_approved": True,
    }
    return flag, test


def main(argv):
    if argv == ["--self-check"]:
        adopt, reasons = evaluate(*demo())
        assert adopt and reasons == []
        print("pool_flag_test_gate self-check ok")
        return 0
    print(__doc__)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
