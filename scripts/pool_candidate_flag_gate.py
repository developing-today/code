#!/usr/bin/env python3
"""Pool candidate flag gate (#6254).

Pure core for pool-composition flags: a candidate seat (e.g. a new
model in a pool family) is a hypothesis for the controlled-test
mechanism, never a direct config change. Admission to a controlled
test requires a quantified trade — intelligence delta over the seated
rung, a named door with price/context — and any missing measurement
(speed, cost) is a stated gap that blocks seating until measured.
"""
from __future__ import annotations

from dataclasses import dataclass

ADMIT_TEST = "admit-controlled-test"
BLOCKED_GAP = "blocked-measurement-gap"
REJECT = "reject-no-advantage"

MIN_II_DELTA = 2.0  # candidate must clear the seated rung by this much


@dataclass(frozen=True)
class Candidate:
    name: str
    family: str
    intelligence_index: float | None
    seated_rung_ii: float | None
    door: str | None               # catalog/route door, e.g. "opencode-go"
    price_in_per_m: float | None
    price_out_per_m: float | None
    context_tokens: int | None
    speed_tps: float | None        # measured output speed
    cost_per_task: float | None    # measured $/task


def evaluate(c: Candidate) -> tuple[str, list[str]]:
    findings: list[str] = []
    if c.intelligence_index is None or c.seated_rung_ii is None:
        findings.append("intelligence index or seated-rung baseline unmeasured")
    elif c.intelligence_index - c.seated_rung_ii < MIN_II_DELTA:
        return REJECT, [
            f"II delta {c.intelligence_index - c.seated_rung_ii:+.2f} "
            f"below +{MIN_II_DELTA} over seated rung"
        ]
    if not c.door:
        findings.append("no named door")
    if c.price_in_per_m is None or c.price_out_per_m is None:
        findings.append("door pricing unrecorded")
    if not c.context_tokens:
        findings.append("context window unrecorded")
    if c.speed_tps is None:
        findings.append("output speed unmeasured")
    if c.cost_per_task is None:
        findings.append("cost per task unmeasured")
    if findings:
        return BLOCKED_GAP, findings
    return ADMIT_TEST, ["quantified trade complete; controlled test only, no direct seating"]


def main() -> int:
    hy4 = Candidate("hy4", "flash", 34.6, 28.6, "opencode-go", 0.834, 2.501,
                    1_048_576, None, None)
    verdict, findings = evaluate(hy4)
    assert verdict == BLOCKED_GAP and len(findings) == 2
    measured = Candidate("hy4", "flash", 34.6, 28.6, "opencode-go", 0.834,
                         2.501, 1_048_576, 93.5, 0.42)
    assert evaluate(measured)[0] == ADMIT_TEST
    weak = Candidate("x", "flash", 29.0, 28.6, "opencode-go", 1.0, 2.0,
                     1000, 50.0, 0.1)
    assert evaluate(weak)[0] == REJECT
    print("pool_candidate_flag_gate self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
