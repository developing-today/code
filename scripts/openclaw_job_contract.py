#!/usr/bin/env python3
"""OpenClaw job-packet and comparison contract (#2171).

This is the pure contract half of the OpenClaw rollout: it validates
the packet sent to OpenClaw, validates the result packet that counts
as done, gates job-class rollout in the directed order, and compares
completed OpenClaw runs with matched OpenCode baselines.  It does not
contact a gateway or claim that any agent is live.
"""

from __future__ import annotations

import sys
from collections import defaultdict

JOB_CLASSES = ("read_only_investigation", "design_review", "small_implementation")
OUTCOMES = ("accepted", "needed_rework", "failed")
KNOWN_AGENTS = ("opencode", "claude", "codex", "agy")


def _nonempty_string(value: object) -> bool:
    return isinstance(value, str) and bool(value.strip())


def _nonempty_string_list(value: object) -> bool:
    return (
        isinstance(value, list)
        and bool(value)
        and all(_nonempty_string(item) for item in value)
    )


def validate_job_packet(packet: dict) -> list[str]:
    """Return findings for a proposed OpenClaw job packet."""
    findings: list[str] = []
    if not _nonempty_string(packet.get("job_id")):
        findings.append("job_id is required")
    job_class = packet.get("job_class")
    if job_class not in JOB_CLASSES:
        findings.append(f"job_class must be one of {JOB_CLASSES}")
    if not _nonempty_string(packet.get("scope")):
        findings.append("scope is required")
    if not _nonempty_string(packet.get("repo")):
        findings.append("repo is required")
    if job_class == "small_implementation" and not _nonempty_string(
        packet.get("worktree")
    ):
        findings.append("small_implementation requires an isolated worktree")
    if not _nonempty_string_list(packet.get("evidence_links")):
        findings.append("evidence_links must be a non-empty list of links")
    if not _nonempty_string_list(packet.get("definition_of_done")):
        findings.append("definition_of_done must be a non-empty list")
    agent = packet.get("agent")
    if agent is not None and agent not in KNOWN_AGENTS:
        findings.append(f"agent must be one of {KNOWN_AGENTS} when named")
    return findings


def validate_result_packet(result: dict, packet: dict | None = None) -> list[str]:
    """A result without outcome/artifacts/tokens/wall-time is not done."""
    findings: list[str] = []
    if not _nonempty_string(result.get("job_id")):
        findings.append("job_id is required")
    if packet is not None and result.get("job_id") != packet.get("job_id"):
        findings.append("result job_id does not match the job packet")
    outcome = result.get("outcome")
    if outcome not in OUTCOMES:
        findings.append(f"outcome must be one of {OUTCOMES}")
    artifacts = result.get("artifacts")
    if not isinstance(artifacts, list) or not all(
        _nonempty_string(item) for item in artifacts
    ):
        findings.append("artifacts must be a list of PR/branch/file references")
    elif outcome in ("accepted", "needed_rework") and not artifacts:
        findings.append(f"{outcome} result requires at least one artifact")
    tokens = result.get("tokens_used")
    if not isinstance(tokens, int) or isinstance(tokens, bool) or tokens < 0:
        findings.append("tokens_used must be a non-negative integer")
    wall_time = result.get("wall_time_seconds")
    if (
        not isinstance(wall_time, (int, float))
        or isinstance(wall_time, bool)
        or wall_time <= 0
    ):
        findings.append("wall_time_seconds must be positive")
    return findings


def rollout_decision(
    job_class: str,
    reviewed_classes: set[str],
    *,
    grow_volume: bool = False,
    review_accepted_rate: float | None = None,
) -> dict:
    """Gate classes in order; volume grows only after a favourable review."""
    if job_class not in JOB_CLASSES:
        return {"allowed": False, "reason": "unknown job class"}
    index = JOB_CLASSES.index(job_class)
    missing = [name for name in JOB_CLASSES[:index] if name not in reviewed_classes]
    if missing:
        return {"allowed": False, "reason": f"review earlier classes first: {missing}"}
    if grow_volume and (review_accepted_rate is None or review_accepted_rate < 0.8):
        return {
            "allowed": False,
            "reason": "volume growth requires a reviewed accepted rate of at least 0.8",
        }
    return {"allowed": True, "reason": "class is in rollout order"}


def _summarise(results: list[dict]) -> dict:
    accepted = sum(1 for item in results if item["outcome"] == "accepted")
    return {
        "count": len(results),
        "accepted_rate": accepted / len(results) if results else 0.0,
        "avg_tokens": (
            sum(item["tokens_used"] for item in results) / len(results)
            if results
            else 0.0
        ),
        "avg_wall_time_seconds": (
            sum(item["wall_time_seconds"] for item in results) / len(results)
            if results
            else 0.0
        ),
    }


def compare_runs(openclaw: list[dict], opencode: list[dict]) -> dict:
    """Compare only complete packets, matched by job class.

    A recommendation is ready only after the first five complete
    OpenClaw jobs and a same-class OpenCode baseline for every class
    represented.  Incomplete packets are counted, never averaged in.
    """
    complete: list[dict] = []
    incomplete = 0
    for result in openclaw:
        if validate_result_packet(result) or result.get("job_class") not in JOB_CLASSES:
            incomplete += 1
        else:
            complete.append(result)

    by_class: dict[str, list[dict]] = defaultdict(list)
    baseline_by_class: dict[str, list[dict]] = defaultdict(list)
    for result in complete:
        by_class[result["job_class"]].append(result)
    for result in opencode:
        if (
            not validate_result_packet(result)
            and result.get("job_class") in JOB_CLASSES
        ):
            baseline_by_class[result["job_class"]].append(result)

    classes: dict[str, dict] = {}
    for job_class in sorted(by_class):
        mine = _summarise(by_class[job_class])
        baseline = _summarise(baseline_by_class.get(job_class, []))
        recommend = bool(
            baseline["count"]
            and mine["accepted_rate"] >= baseline["accepted_rate"]
            and mine["avg_tokens"] <= baseline["avg_tokens"]
            and mine["avg_wall_time_seconds"] <= baseline["avg_wall_time_seconds"]
        )
        classes[job_class] = {
            "openclaw": mine,
            "opencode": baseline,
            "recommend_openclaw_default": recommend,
        }

    ready = len(complete) >= 5 and all(
        classes[name]["opencode"]["count"] > 0 for name in classes
    )
    return {
        "complete_openclaw_jobs": len(complete),
        "incomplete_openclaw_jobs": incomplete,
        "recommendation_ready": ready,
        "classes": classes,
    }


def main() -> int:
    packet = {
        "job_id": "job-1",
        "job_class": "read_only_investigation",
        "scope": "inspect the failing workflow",
        "repo": "developing-today/code",
        "evidence_links": ["https://example.invalid/run/1"],
        "definition_of_done": ["name the root cause with evidence"],
        "agent": "opencode",
    }
    assert validate_job_packet(packet) == []
    result = {
        "job_id": "job-1",
        "job_class": "read_only_investigation",
        "outcome": "accepted",
        "artifacts": ["issuecomment-1"],
        "tokens_used": 100,
        "wall_time_seconds": 12.5,
    }
    assert validate_result_packet(result, packet) == []
    assert compare_runs([result] * 5, [result])["recommendation_ready"]
    print("openclaw_job_contract self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
