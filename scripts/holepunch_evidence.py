#!/usr/bin/env python3
"""Holepunch evidence labelling gate (code#795 slice).

P3.7 asks for real-network holepunch and n0 QAD results.  The record
on #795 already holds an emulated (Linux netfilter) C2 matrix, and
the recurring failure mode is that emulated evidence gets quoted as
if it were a real-network result.  This pure core classifies result
records and decides what claim each one may support: emulated runs
never count toward the real-network claim, a direct path is required
(relay fallback is a different result), and a record without a QAD
label is incomplete evidence, not a pass.  Running the phone/VM legs
stays with the umbrella.
"""
from __future__ import annotations

from dataclasses import dataclass

VENUES = ("emulated", "real-network")
OUTCOMES = ("direct", "relay", "failed")


@dataclass(frozen=True)
class Result:
    name: str
    venue: str
    outcome: str
    qad_label: str | None = None
    nat_pair: str = ""

    def __post_init__(self) -> None:
        if not self.name:
            raise ValueError("result needs a name")
        if self.venue not in VENUES:
            raise ValueError(f"{self.name}: venue must be one of {VENUES}")
        if self.outcome not in OUTCOMES:
            raise ValueError(f"{self.name}: outcome must be one of {OUTCOMES}")


def classify(result: Result) -> dict:
    """Return the claim one result record may support."""
    complete = bool(result.qad_label)
    real_direct = result.venue == "real-network" and result.outcome == "direct"
    if not complete:
        claim = "incomplete-evidence"
    elif real_direct:
        claim = "real-network-holepunch"
    elif result.venue == "emulated" and result.outcome == "direct":
        claim = "emulated-only"
    elif result.outcome == "relay":
        claim = "relay-fallback-only"
    else:
        claim = "no-path"
    return {
        "name": result.name,
        "claim": claim,
        "complete": complete,
        # The one hard rule: emulated evidence is never promoted.
        "counts_toward_real_network": claim == "real-network-holepunch",
    }


def summarize(results: list[Result]) -> dict:
    verdicts = [classify(r) for r in results]
    return {
        "results": len(verdicts),
        "real_network_proven": any(
            v["counts_toward_real_network"] for v in verdicts
        ),
        "emulated_only": [v["name"] for v in verdicts if v["claim"] == "emulated-only"],
        "incomplete": [
            v["name"] for v in verdicts if v["claim"] == "incomplete-evidence"
        ],
        "relay_only": [
            v["name"] for v in verdicts if v["claim"] == "relay-fallback-only"
        ],
    }
