#!/usr/bin/env python3
"""Downtime-window demonstration error-record guard (#13262).

New angle vs downtime_window_demo.py (no-lookahead replay): the
published accuracy record must carry predicted and realized windows,
start/end/overlap errors derived from them (not asserted), an as-of
moment before the episode, and a link into the accuracy ledger.
"""

from __future__ import annotations


def _overlap(a: tuple, b: tuple) -> float:
    return max(0.0, min(a[1], b[1]) - max(a[0], b[0]))


def validate(record: dict) -> list[str]:
    findings = []
    pred = record.get("predicted_window")
    real = record.get("realized_window")
    if not pred or len(pred) != 2 or pred[1] <= pred[0]:
        findings.append("predicted window missing or empty")
        pred = None
    if not real or len(real) != 2 or real[1] <= real[0]:
        findings.append("realized window missing or empty")
        real = None
    if not record.get("episode"):
        findings.append("historical episode not named")
    as_of = record.get("as_of")
    if as_of is None:
        findings.append("as-of moment not recorded")
    elif real and as_of >= real[0]:
        findings.append("as-of is not before the episode (lookahead)")
    if pred and real:
        errors = record.get("errors") or {}
        expected = {
            "start": pred[0] - real[0],
            "end": pred[1] - real[1],
            "overlap": _overlap(tuple(pred), tuple(real)),
        }
        for key, want in expected.items():
            if errors.get(key) is None:
                findings.append(f"error field {key} missing")
            elif abs(errors[key] - want) > 1e-9:
                findings.append(f"error field {key} does not match the windows")
        if record.get("claimed_hit") and expected["overlap"] == 0:
            findings.append("hit claimed with zero overlap")
    if not record.get("accuracy_ledger_link"):
        findings.append("accuracy ledger link missing")
    if not record.get("predictor_version"):
        findings.append("predictor version not recorded")
    return findings


def _good() -> dict:
    return {
        "episode": "sunday-evening-reopening",
        "as_of": 0.0,
        "predicted_window": [10.0, 20.0],
        "realized_window": [12.0, 22.0],
        "errors": {"start": -2.0, "end": -2.0, "overlap": 8.0},
        "claimed_hit": True,
        "accuracy_ledger_link": "#9572",
        "predictor_version": "c4.1",
    }


def main() -> int:
    assert validate(_good()) == []
    bad = _good()
    bad["as_of"] = 15.0
    assert any("lookahead" in f for f in validate(bad))
    print("downtime_window_error_record_guard self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
