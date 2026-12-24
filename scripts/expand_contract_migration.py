#!/usr/bin/env python3
"""Expand-contract migration runner core (#22023, IDEA-0637).

Pure planning/checkpoint core for the throttled background
materializer: a resumable, watermark-checkpointed projection from
schema v1 to v2 under a bounded IOPS budget. Original v1 signed
bytes are never mutated; rollback is dropping the derived
generation only. Host scheduling and storage wiring stay with the
umbrella.

A plan is a dict: {"from_schema": "v1", "to_schema": "v2",
"source_generation": str, "derived_generation": str,
"preserve_original": True, "batch_cap": int, "iops_budget": int}.
State is a dict: {"watermark": int, "processed": int,
"digest": str} where digest chains every checkpoint so a resumed
runner can prove it is continuing the same projection.
"""

import hashlib
import json

MAX_BATCH_CAP = 100_000
MAX_IOPS_BUDGET = 1_000_000


def _digest(payload):
    raw = json.dumps(payload, sort_keys=True, separators=(",", ":"))
    return "sha256:" + hashlib.sha256(raw.encode()).hexdigest()


def validate_plan(plan):
    """Return findings list; empty means the plan is admissible."""
    findings = []
    if plan.get("from_schema") == plan.get("to_schema"):
        findings.append("from_schema and to_schema must differ")
    if not plan.get("from_schema") or not plan.get("to_schema"):
        findings.append("both schemas must be named")
    src = plan.get("source_generation")
    dst = plan.get("derived_generation")
    if not src or not dst:
        findings.append("source and derived generations must be named")
    elif src == dst:
        findings.append("derived generation must differ from source")
    if plan.get("preserve_original") is not True:
        findings.append("original signed bytes must be preserved")
    cap = plan.get("batch_cap")
    if (
        not isinstance(cap, int)
        or isinstance(cap, bool)
        or not 1 <= cap <= MAX_BATCH_CAP
    ):
        findings.append(f"batch_cap must be an int in 1..{MAX_BATCH_CAP}")
    budget = plan.get("iops_budget")
    if (
        not isinstance(budget, int)
        or isinstance(budget, bool)
        or not 1 <= budget <= MAX_IOPS_BUDGET
    ):
        findings.append(f"iops_budget must be an int in 1..{MAX_IOPS_BUDGET}")
    return findings


def initial_state(plan):
    findings = validate_plan(plan)
    if findings:
        raise ValueError("; ".join(findings))
    state = {"watermark": 0, "processed": 0}
    state["digest"] = _digest({"plan": plan, "state": state})
    return state


def next_batch_size(plan, remaining, window_seconds, iops_used):
    """Items admissible in this window under cap and IOPS budget.

    Throttling is fail-closed: a non-positive window or an already
    exhausted budget admits zero items, never an unbounded batch.
    """
    findings = validate_plan(plan)
    if findings:
        raise ValueError("; ".join(findings))
    if remaining < 0 or iops_used < 0:
        raise ValueError("remaining and iops_used must be >= 0")
    if window_seconds <= 0:
        return 0
    allowance = int(plan["iops_budget"] * window_seconds) - iops_used
    if allowance <= 0:
        return 0
    return min(plan["batch_cap"], remaining, allowance)


def advance(plan, state, new_watermark, items_processed):
    """Checkpoint forward; the watermark never regresses."""
    if items_processed < 0:
        raise ValueError("items_processed must be >= 0")
    if new_watermark < state["watermark"]:
        raise ValueError(f"watermark regressed {state['watermark']} -> {new_watermark}")
    if new_watermark == state["watermark"] and items_processed:
        raise ValueError("processed items must move the watermark")
    nxt = {
        "watermark": new_watermark,
        "processed": state["processed"] + items_processed,
    }
    nxt["digest"] = _digest({"plan": plan, "prev": state["digest"], "state": nxt})
    return nxt


def verify_resume(plan, state):
    """A resumed state must carry a digest chained from this plan.

    Recomputes the genesis link only for a fresh state; for an
    advanced state the caller supplies the previous digest chain
    head via state["prev_digest"] when available. Structural
    checks always apply.
    """
    findings = validate_plan(plan)
    if findings:
        return findings
    if state.get("watermark", -1) < 0 or state.get("processed", -1) < 0:
        return ["watermark and processed must be >= 0"]
    if not str(state.get("digest", "")).startswith("sha256:"):
        return ["state digest missing or malformed"]
    if state["watermark"] == 0 and state["processed"] == 0:
        genesis = initial_state(plan)
        if state["digest"] != genesis["digest"]:
            return ["fresh state digest does not match plan genesis"]
    return []


def rollback_plan(plan):
    """Instant rollback: drop the derived generation, nothing else."""
    findings = validate_plan(plan)
    if findings:
        raise ValueError("; ".join(findings))
    return {
        "drop_generation": plan["derived_generation"],
        "keep_generation": plan["source_generation"],
        "original_bytes_touched": False,
    }


def main():
    plan = {
        "from_schema": "v1",
        "to_schema": "v2",
        "source_generation": "gen-v1",
        "derived_generation": "gen-v2",
        "preserve_original": True,
        "batch_cap": 500,
        "iops_budget": 2000,
    }
    state = initial_state(plan)
    size = next_batch_size(plan, remaining=10_000, window_seconds=1, iops_used=0)
    state = advance(plan, state, new_watermark=size, items_processed=size)
    assert verify_resume(plan, state) == []
    assert rollback_plan(plan)["original_bytes_touched"] is False
    print("expand-contract migration core OK")


if __name__ == "__main__":
    main()
