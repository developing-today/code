#!/usr/bin/env python3
"""Guard restic check diagnostics: failures must be classified, never silent (#19725)."""


def evaluate(run):
    f = []
    if run.get("check_output_suppressed"):
        f.append("restic check output suppressed; cause unrecorded")
    if run.get("check_exit") is None:
        f.append("restic check exit status not recorded")
    if run.get("credentials_in_log"):
        f.append("credentials present in diagnostic log")
    if run.get("check_exit") not in (None, 0):
        if run.get("classification") not in ("transient", "integrity"):
            f.append("failed check not classified transient vs integrity")
        if run.get("proceeded_to_next_backend"):
            f.append("proceeded to next backend after failed check")
        if run.get("success_marker_written"):
            f.append("success marker written despite failed check")
    if run.get("destructive_repair") and not run.get("evidence_recorded"):
        f.append("destructive repair/prune without recorded evidence")
    if run.get("snapshots_deleted"):
        f.append("snapshots deleted during diagnosis")
    return f


def self_check():
    assert evaluate({"check_exit": 0}) == []
    assert evaluate({"check_exit": 1, "check_output_suppressed": True})
    return True


if __name__ == "__main__":
    self_check()
    print("restic_check_diagnostic_guard self-check ok")
