#!/usr/bin/env python3
"""Atlas D1 hot-cache tuning-round guard (#13107).

The measurement report renders from live counters (hits, skips,
revalidations per class and tenant; stale-serves expected zero;
Turso cost avoided labelled an estimate with method; D1 bytes
per tenant vs quota). The first tuning round re-sets TTL_B, the
heavy-query threshold and tier weights from measured hit/skip
ratios after the counter window, before/after recorded.
Pure decision core; live tuning stays with the umbrella.
"""

from __future__ import annotations
from dataclasses import dataclass


@dataclass(frozen=True)
class TuningRound:
    round_id: str
    counters_per_class_and_tenant: bool = True
    stale_serves_expected_zero: bool = True
    cost_avoided_labelled_estimate_with_method: bool = True
    d1_bytes_vs_quota_reported: bool = True
    counter_window_elapsed: bool = True
    ttl_threshold_weights_from_measured_ratios: bool = True
    before_after_values_recorded: bool = True
    report_renders_from_live_counters: bool = True


def validate(items) -> list:
    findings = []
    for it in items:
        if it.counters_per_class_and_tenant is not True:
            findings.append(
                f"{it.round_id}: hits/skips/revalidations are counted per class and tenant"
            )
        if it.stale_serves_expected_zero is not True:
            findings.append(
                f"{it.round_id}: stale-serves are tracked with expected value zero"
            )
        if it.cost_avoided_labelled_estimate_with_method is not True:
            findings.append(
                f"{it.round_id}: Turso cost avoided is labelled an estimate with its method"
            )
        if it.d1_bytes_vs_quota_reported is not True:
            findings.append(
                f"{it.round_id}: D1 write/storage bytes per tenant are reported vs quota"
            )
        if it.counter_window_elapsed is not True:
            findings.append(
                f"{it.round_id}: the counter window elapsed before tuning values move"
            )
        if it.ttl_threshold_weights_from_measured_ratios is not True:
            findings.append(
                f"{it.round_id}: TTL_B, heavy-query threshold and tier weights come from measured hit/skip ratios"
            )
        if it.before_after_values_recorded is not True:
            findings.append(
                f"{it.round_id}: before/after tuning values and driving measurements are recorded"
            )
        if it.report_renders_from_live_counters is not True:
            findings.append(
                f"{it.round_id}: the report renders from live counters, not fixtures"
            )
    return findings


def _self_check() -> None:
    assert validate([TuningRound("x1")]) == []
    assert validate([TuningRound("x2", counters_per_class_and_tenant=False)])
    print("atlas_hot_cache_tuning_guard self-check ok")


if __name__ == "__main__":
    _self_check()
