#!/usr/bin/env python3
"""OTel intervalprocessor adoption policy checker (#25790).

intervalprocessor downsamples high-frequency monotonic cumulative sums and
histograms to a coarser export interval (e.g. 10-15s scrapes -> 60s DPM
windows). ``pass_through`` metric types (gauges by default) bypass the
downsampling so instantaneous spikes survive. This checker audits a pipeline
config dict and estimates datapoints-per-minute before/after.
"""

from __future__ import annotations

# Only monotonic cumulative sums and histograms can be safely downsampled by
# keeping the latest point per interval; delta temporality would lose counts.
DOWNSAMPLABLE = {"sum", "histogram", "exponential_histogram"}
DEFAULT_PASS_THROUGH = {"gauge"}


def _positive(cfg, key):
    v = cfg.get(key)
    if isinstance(v, bool) or not isinstance(v, (int, float)) or v <= 0:
        raise ValueError(f"{key} must be a positive number, got {v!r}")
    return float(v)


def audit(cfg):
    """cfg keys: interval_s, source_interval_s, pass_through (list),
    metric_types (list of {type, temporality, monotonic, series}),
    processors (list of processor names in pipeline order)."""
    findings = []
    interval = _positive(cfg, "interval_s")
    source = _positive(cfg, "source_interval_s")
    if interval < source:
        findings.append(
            (
                "error",
                f"interval {interval}s < source interval {source}s: "
                "intervalprocessor cannot upsample",
            )
        )
    if interval == source:
        findings.append(
            (
                "warning",
                "interval equals source interval: no downsampling, "
                "processor is dead weight",
            )
        )
    pass_through = set(cfg.get("pass_through", DEFAULT_PASS_THROUGH))
    if "gauge" not in pass_through:
        findings.append(
            (
                "warning",
                "gauge not in pass_through: instantaneous gauge "
                "spikes will be flattened to one point per interval",
            )
        )
    processors = cfg.get("processors", [])
    if "memory_limiter" not in processors:
        findings.append(
            (
                "warning",
                "no memory_limiter alongside intervalprocessor: "
                "buffered datapoints are unbounded under backpressure",
            )
        )
    elif (
        processors.index("memory_limiter") > processors.index("interval")
        if "interval" in processors
        else False
    ):
        findings.append(
            ("warning", "memory_limiter should run before intervalprocessor")
        )
    for m in cfg.get("metric_types", []):
        t = m.get("type")
        if t in pass_through:
            continue
        if t not in DOWNSAMPLABLE:
            findings.append(
                (
                    "error",
                    f"{t} is not downsamplable and not in "
                    "pass_through; its points would be dropped",
                )
            )
        if m.get("temporality") == "delta":
            findings.append(
                (
                    "error",
                    f"{t} with delta temporality: keeping only the "
                    "latest point per interval loses counts; convert "
                    "to cumulative first",
                )
            )
        if t == "sum" and not m.get("monotonic", True):
            findings.append(
                (
                    "warning",
                    "non-monotonic sum downsampled: intermediate "
                    "peaks/troughs within the interval are lost",
                )
            )
    return findings


def dpm_estimate(cfg):
    """(before, after) datapoints per minute across declared metric types."""
    interval = _positive(cfg, "interval_s")
    source = _positive(cfg, "source_interval_s")
    pass_through = set(cfg.get("pass_through", DEFAULT_PASS_THROUGH))
    before = after = 0.0
    for m in cfg.get("metric_types", []):
        series = m.get("series", 0)
        if (
            isinstance(series, bool)
            or not isinstance(series, (int, float))
            or series < 0
        ):
            raise ValueError(f"series must be non-negative, got {series!r}")
        before += series * 60.0 / source
        rate = 60.0 / source if m.get("type") in pass_through else 60.0 / interval
        after += series * rate
    return before, after


def _self_check():
    cfg = {
        "interval_s": 60,
        "source_interval_s": 15,
        "pass_through": ["gauge"],
        "processors": ["memory_limiter", "interval", "batch"],
        "metric_types": [
            {
                "type": "sum",
                "temporality": "cumulative",
                "monotonic": True,
                "series": 400,
            },
            {"type": "gauge", "series": 100},
        ],
    }
    assert audit(cfg) == []
    before, after = dpm_estimate(cfg)
    assert before == 2000.0 and after == 800.0, (before, after)
    print("otel_intervalprocessor_policy self-check ok")


if __name__ == "__main__":
    _self_check()
