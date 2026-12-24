#!/usr/bin/env python3
"""OwnerReport v2 privacy aggregation core (#22039, IDEA-0649).

Pure core for the privacy-capability-gated OwnerReport v2 aggregates:
k-anonymity cell suppression over platform/tier mix cells, capability
pre-flight shortfall histograms gated on distinct participants,
6-vector QuotaCap cost attribution that must reconcile to the window
total, and an OTLP low-cardinality label guard.  A cell below k is
suppressed (never rounded or merged silently); a shortfall bucket
with too few distinct participants is refused for the whole window.
Host wiring (world_owner_report.rs, PPM/DAP export) stays with the
umbrella.
"""

from dataclasses import dataclass

COST_VECTORS = (
    "cpu_fuel",
    "peak_memory",
    "storage_bytes",
    "journal_append_rate",
    "blob_egress",
    "query_fanout",
)
MAX_LABEL_VALUES = 32
_FORBIDDEN_LABELS = {
    "world_id",
    "participant_id",
    "user_id",
    "session_id",
    "app_hash",
    "identity_id",
}


class OwnerReportError(ValueError):
    """Malformed or privacy-unsafe OwnerReport v2 input."""


@dataclass(frozen=True)
class Cell:
    key: tuple
    participants: int
    value: float


def suppress_cells(cells, k):
    """Split cells into (published, suppressed_keys) under k-anonymity.

    A cell publishes only with at least k distinct participants; the
    suppressed keys are named so the report can disclose the count of
    suppressed cells without disclosing their values.
    """
    if not isinstance(k, int) or isinstance(k, bool) or k < 2:
        raise OwnerReportError("k must be an integer >= 2")
    published, suppressed = [], []
    seen = set()
    for cell in cells:
        if cell.key in seen:
            raise OwnerReportError(f"duplicate cell key {cell.key!r}")
        seen.add(cell.key)
        if cell.participants < 0 or cell.value < 0:
            raise OwnerReportError("negative cell count/value")
        if cell.participants >= k:
            published.append(cell)
        else:
            suppressed.append(cell.key)
    return tuple(published), tuple(sorted(suppressed, key=repr))


def shortfall_histogram(records, *, min_participants):
    """Bucket pre-flight shortfalls by capability.

    records: iterable of (participant, capability, shortfall>0).  The
    whole window is refused (OwnerReportError) when any capability
    bucket rests on fewer than min_participants distinct
    participants, so a rare capability cannot fingerprint its users.
    Returns {capability: (distinct_participants, total_shortfall)}.
    """
    if min_participants < 1:
        raise OwnerReportError("min_participants must be >= 1")
    buckets = {}
    for participant, capability, shortfall in records:
        if not capability or shortfall <= 0:
            raise OwnerReportError("shortfall records need capability and >0")
        people, total = buckets.get(capability, (set(), 0))
        people.add(participant)
        buckets[capability] = (people, total + shortfall)
    for capability, (people, _total) in buckets.items():
        if len(people) < min_participants:
            raise OwnerReportError(
                f"capability {capability!r} below distinct-participant floor"
            )
    return {
        cap: (len(people), total) for cap, (people, total) in sorted(buckets.items())
    }


def attribute_costs(window_total, attributions):
    """Reconcile 6-vector cost attribution against the window total.

    window_total and each attribution value are dicts over exactly
    COST_VECTORS.  Attribution must sum to the window total per
    vector (no silent leakage or double counting); returns per-owner
    share fractions per vector.
    """

    def check(vec, what):
        if set(vec) != set(COST_VECTORS):
            raise OwnerReportError(f"{what} must span exactly the 6 vectors")
        if any(v < 0 for v in vec.values()):
            raise OwnerReportError(f"{what} has a negative component")

    check(window_total, "window_total")
    for owner, vec in attributions.items():
        check(vec, f"attribution {owner!r}")
    for name in COST_VECTORS:
        summed = sum(vec[name] for vec in attributions.values())
        if summed != window_total[name]:
            raise OwnerReportError(
                f"{name} attribution {summed} != window {window_total[name]}"
            )
    return {
        owner: {
            name: (vec[name] / window_total[name] if window_total[name] else 0.0)
            for name in COST_VECTORS
        }
        for owner, vec in sorted(attributions.items())
    }


def check_otlp_labels(labels):
    """Guard OTLP export labels: low cardinality, no identity labels.

    labels: {label_name: iterable of observed values}.  Identity-like
    label names are refused outright; any label with more than
    MAX_LABEL_VALUES distinct values is refused as high-cardinality.
    Returns {label: distinct_count}.
    """
    out = {}
    for name, values in labels.items():
        if name in _FORBIDDEN_LABELS:
            raise OwnerReportError(f"identity label {name!r} must not export")
        distinct = len(set(values))
        if distinct > MAX_LABEL_VALUES:
            raise OwnerReportError(
                f"label {name!r} cardinality {distinct} > {MAX_LABEL_VALUES}"
            )
        out[name] = distinct
    return out


def _demo():
    cells = [Cell(("linux", "full"), 40, 12.0), Cell(("wasm", "lite"), 3, 1.0)]
    published, suppressed = suppress_cells(cells, k=5)
    assert len(published) == 1 and suppressed == (("wasm", "lite"),)
    print("owner_report_v2 ok")


if __name__ == "__main__":
    _demo()
