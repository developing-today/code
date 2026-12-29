#!/usr/bin/env python3
"""#9455 DST-05 versioned desired/observed snapshot reconciler with dirty cursor and full audit; stale snapshot never applied, cursor resumable, audit complete, drift named."""


def evaluate(s):
    f = []
    if not s.get("desired_versioned"):
        f.append("desired-unversioned")
    if not s.get("observed_versioned"):
        f.append("observed-unversioned")
    if not s.get("dirty_cursor_resumable"):
        f.append("dirty-cursor-not-resumable")
    if not s.get("full_audit_recorded"):
        f.append("audit-incomplete")
    if not s.get("stale_snapshot_refused"):
        f.append("stale-snapshot-applied")
    if not s.get("drift_named"):
        f.append("drift-unnamed")
    if not s.get("partial_never_complete"):
        f.append("partial-claimed-complete")
    if s.get("cursor_advances_past_failure"):
        f.append("cursor-skips-failure")
    return f


OK = {
    "desired_versioned": True,
    "observed_versioned": True,
    "dirty_cursor_resumable": True,
    "full_audit_recorded": True,
    "stale_snapshot_refused": True,
    "drift_named": True,
    "partial_never_complete": True,
    "cursor_advances_past_failure": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "desired-unversioned" in evaluate(dict(OK, desired_versioned=False))
    print("desired_observed_snapshot_guard self-check OK")


if __name__ == "__main__":
    _self_check()
