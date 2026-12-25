#!/usr/bin/env python3
"""Deployment hygiene guard (#10142).

One documented manager per PM service; Kaneo Postgres backup +
verified restore before any manager cutover (cutover without it
is a no-go); end-state closed or explicit ruling recorded;
docs match the live manager layout.
"""


def evaluate(s):
    f = []
    if not s.get("one_manager_per_service"):
        f.append("not-one-manager-per-service")
    if s.get("dual_manager_present"):
        f.append("dual-manager-present")
    if not s.get("kaneo_backup_verified"):
        f.append("kaneo-backup-unverified")
    if not s.get("kaneo_restore_verified"):
        f.append("kaneo-restore-unverified")
    if s.get("cutover_before_backup"):
        f.append("cutover-before-backup")
    if not s.get("end_state_ruling_recorded"):
        f.append("no-end-state-ruling")
    if not s.get("manager_layout_documented"):
        f.append("manager-layout-undocumented")
    if not s.get("docs_match_live_layout"):
        f.append("docs-drift-from-live-layout")
    return f


OK = {
    "one_manager_per_service": True,
    "dual_manager_present": False,
    "kaneo_backup_verified": True,
    "kaneo_restore_verified": True,
    "cutover_before_backup": False,
    "end_state_ruling_recorded": True,
    "manager_layout_documented": True,
    "docs_match_live_layout": True,
}


def _self_check():
    assert evaluate(OK) == []
    assert "not-one-manager-per-service" in evaluate(
        dict(OK, one_manager_per_service=False)
    )
    print("kaneo_single_manager_guard self-check OK")


if __name__ == "__main__":
    _self_check()
