#!/usr/bin/env python3
"""Backlog derived-view guard (#5007, pm stack -> Supabase phase 4).

Backlog state is derived from Supabase + GitHub; the backlog-*.md
files become a generated view, hand edits stop being the source of
truth, consumers keep reading the same markdown shape, and the flip
happens only after the derived view matches the hand-maintained
files, P0/P1 preconditions are verified, and a regeneration diff
against live state is empty. The file path keeps working until the
DB path is verified; the flip is reversible, never big-bang.
"""


def evaluate(snap):
    f = []
    if snap.get("backlog_source") != "derived-from-db-and-github":
        f.append("backlog-not-derived")
    if not snap.get("markdown_is_generated_view"):
        f.append("markdown-not-a-view")
    if snap.get("hand_edits_source_of_truth"):
        f.append("hand-edits-still-source-of-truth")
    if not snap.get("consumer_shape_unchanged"):
        f.append("consumer-shape-changed")
    if snap.get("flipped"):
        if not snap.get("p0_backup_legs_verified"):
            f.append("flip-without-p0-backup-legs")
        if not snap.get("p1_schema_vetted"):
            f.append("flip-without-p1-schema-vetted")
        if not snap.get("derived_matches_hand_maintained"):
            f.append("flip-before-derived-matches")
        if not snap.get("regeneration_diff_empty"):
            f.append("flip-with-nonempty-regeneration-diff")
        if not snap.get("flip_reversible"):
            f.append("flip-not-reversible")
        if snap.get("hand_edit_after_flip"):
            f.append("hand-edit-after-flip")
    if snap.get("file_path_retired") and not snap.get("db_path_verified"):
        f.append("file-path-retired-early")
    if snap.get("big_bang_cutover"):
        f.append("big-bang-cutover")
    return f


def _self_check():
    ok = {
        "backlog_source": "derived-from-db-and-github",
        "markdown_is_generated_view": True,
        "hand_edits_source_of_truth": False,
        "consumer_shape_unchanged": True,
        "flipped": True,
        "p0_backup_legs_verified": True,
        "p1_schema_vetted": True,
        "derived_matches_hand_maintained": True,
        "regeneration_diff_empty": True,
        "flip_reversible": True,
        "hand_edit_after_flip": False,
        "file_path_retired": True,
        "db_path_verified": True,
        "big_bang_cutover": False,
    }
    assert evaluate(ok) == []
    assert "flip-before-derived-matches" in evaluate(
        dict(ok, derived_matches_hand_maintained=False)
    )
    print("pm_backlog_derived_view_guard self-check OK")


if __name__ == "__main__":
    _self_check()
