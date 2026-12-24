#!/usr/bin/env python3
"""Canonical-store cutover: replacement target, live cutover, laptop-off drill (#15008). Bounded guard slice, Lane KW."""


def audit(c):
    f = []
    if not c.get("replacement_target"):
        f.append("no replacement canonical-store target provisioned")
    if c.get("source") == c.get("replacement_target") and c.get("replacement_target"):
        f.append("replacement target equals source")
    if c.get("cutover_done") and not c.get("backup_verified"):
        f.append("cutover without verified backup")
    if c.get("cutover_done") and not c.get("rollback_plan"):
        f.append("cutover without rollback plan")
    if c.get("cutover_done") and c.get("row_count_source") != c.get("row_count_target"):
        f.append("row count mismatch after cutover")
    if c.get("laptop_off_drill_passed") and not c.get("cutover_done"):
        f.append("laptop-off drill claimed before cutover")
    if c.get("laptop_off_drill_passed") and c.get("laptop_was_on"):
        f.append("laptop-off drill ran with laptop on")
    if c.get("dual_write") and not c.get("ordering_key"):
        f.append("dual-write without ordering key")
    return f


def self_check():
    ok = {
        "replacement_target": "d1",
        "source": "turso",
        "cutover_done": True,
        "backup_verified": True,
        "rollback_plan": True,
        "row_count_source": 10,
        "row_count_target": 10,
        "laptop_off_drill_passed": True,
    }
    assert audit(ok) == []
    assert any("no replacement" in x for x in audit({}))
    assert any(
        "equals source" in x for x in audit({"replacement_target": "a", "source": "a"})
    )
    assert any("verified backup" in x for x in audit(dict(ok, backup_verified=False)))
    assert any("rollback" in x for x in audit(dict(ok, rollback_plan=False)))
    assert any("row count" in x for x in audit(dict(ok, row_count_target=9)))
    assert any("before cutover" in x for x in audit(dict(ok, cutover_done=False)))
    assert any("laptop on" in x for x in audit(dict(ok, laptop_was_on=True)))
    return True


if __name__ == "__main__":
    self_check()
    print("canonical_store_cutover_guard self-check OK")
