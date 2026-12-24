#!/usr/bin/env python3
"""Cron conversion / retirement cycle-check guard (#17079, C2-S4).

Conversions happen one at a time; a job retires only after its
replacement has run one full old period with every item the old job
would have noticed present in the event log and drained. Keep /
keep-as-backstop / to-C3 rows are not changed by a conversion slice.
"""
from __future__ import annotations

from dataclasses import dataclass

DISPOSITIONS = {"keep", "keep_as_backstop", "to_c3", "convert", "retire"}
_UNTOUCHED = {"keep", "keep_as_backstop", "to_c3"}


@dataclass(frozen=True)
class Conversion:
    job: str
    disposition: str
    old_period_hours: float
    replacement_ran_hours: float
    items_old_would_notice: frozenset[str]
    items_in_event_log: frozenset[str]
    items_drained: frozenset[str]
    inert_config_proven_empty: bool = False


def cycle_check(conversion: Conversion) -> list[str]:
    findings: list[str] = []
    if conversion.disposition not in DISPOSITIONS:
        return [f"unknown disposition {conversion.disposition!r}"]
    if conversion.disposition in _UNTOUCHED:
        return findings  # not this slice's rows to change
    if conversion.disposition == "retire" and \
            conversion.inert_config_proven_empty:
        return findings  # inert sweep: empty config is the proof
    if conversion.replacement_ran_hours < conversion.old_period_hours:
        findings.append("replacement has not run one full old period")
    missed = conversion.items_old_would_notice - conversion.items_in_event_log
    if missed:
        findings.append(f"items missing from event log: {sorted(missed)}")
    undrained = (conversion.items_old_would_notice
                 & conversion.items_in_event_log) - conversion.items_drained
    if undrained:
        findings.append(f"items logged but not drained: {sorted(undrained)}")
    return findings


def plan(conversions: list[Conversion],
         in_flight: str | None) -> list[str]:
    """One conversion at a time; every out-of-repo job dispositioned."""
    findings: list[str] = []
    active = [c for c in conversions if c.disposition in {"convert", "retire"}]
    if in_flight and any(c.job != in_flight for c in active):
        findings.append("another conversion is in flight; one at a time")
    if len(active) > 1 and not in_flight:
        findings.append("plan starts more than one conversion at once")
    for conversion in conversions:
        if conversion.disposition not in DISPOSITIONS:
            findings.append(f"{conversion.job} has no D8 disposition")
    return findings


def self_check() -> None:
    items = frozenset({"a", "b"})
    good = Conversion("pm-git-sync", "convert", 24, 25, items, items, items)
    assert cycle_check(good) == []
    short = Conversion("pm-git-sync", "convert", 24, 3, items, items, items)
    assert cycle_check(short)
    assert plan([good], None) == []


if __name__ == "__main__":
    self_check()
    print("cron_conversion_cycle_guard self-check ok")
