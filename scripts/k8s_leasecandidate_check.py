#!/usr/bin/env python3
"""LeaseCandidate coordinated leader election checklist (#26573).

KEP-4355 (coordination.k8s.io/v1beta1) upgrade-readiness checks as
an executable evaluator: OldestEmulationVersion tie-breaking,
pingTime/renewTime liveness, graceful yield on preferredHolder.
Beta API: every verdict names the version it was checked against.
"""

API_VERSION = "coordination.k8s.io/v1beta1"


def _ver(v):
    return tuple(int(x) for x in v.lstrip("v").split("."))


def elect(candidates):
    """Oldest emulation version wins ties: during upgrade the
    oldest candidate leads so newer binaries cannot fence it out.
    Remaining ties break by name for determinism."""
    if not candidates:
        return None
    return sorted(candidates, key=lambda c: (_ver(c["emulation_version"]), c["name"]))[
        0
    ]["name"]


def liveness(candidate, *, now, ping_window, renew_window):
    """pingTime proves the candidate is reachable; renewTime proves
    the holder is renewing. Both must be fresh within their windows."""
    ping_age = now - candidate["ping_time"]
    renew_age = now - candidate["renew_time"]
    if ping_age < 0 or renew_age < 0:
        return False, "timestamps in the future (clock skew)"
    if ping_age > ping_window:
        return False, "pingTime stale: candidate unreachable"
    if renew_age > renew_window:
        return False, "renewTime stale: holder not renewing"
    return True, "ok"


def yield_decision(*, holder, preferred_holder, candidate_ready):
    """Graceful yield: holder steps down only for a named preferred
    holder that is ready; never into a vacuum."""
    if preferred_holder is None or preferred_holder == holder:
        return False, "no preferred holder change"
    if not candidate_ready:
        return False, "preferred holder not ready; holding to avoid vacuum"
    return True, f"yield {holder} -> {preferred_holder}"


def checklist(
    candidates, *, holder, preferred_holder, now, ping_window=30, renew_window=30
):
    winner = elect(candidates)
    findings = []
    for c in candidates:
        ok, why = liveness(
            c, now=now, ping_window=ping_window, renew_window=renew_window
        )
        if not ok:
            findings.append(f"{c['name']}: {why}")
    ready = preferred_holder is not None and not any(
        f.startswith(preferred_holder + ":") for f in findings
    )
    do_yield, why = yield_decision(
        holder=holder, preferred_holder=preferred_holder, candidate_ready=ready
    )
    return {
        "api_version": API_VERSION,
        "elected": winner,
        "yield": do_yield,
        "yield_reason": why,
        "findings": findings,
    }
