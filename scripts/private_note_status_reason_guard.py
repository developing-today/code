#!/usr/bin/env python3
"""Private note CRUD/search + status-reason separation guard (#9464, JRN-02).

Private notes never serialize into public surfaces; corrections append
and supersede rather than mutate; search stays inside the owner's
scope; the public status reason is a separate, deliberately public
field. Names: private note in public surface, correction mutates
original, search escapes owner scope, status reason carries private
text, supersede chain broken, hard delete without tombstone, note
visible to non-owner, export includes private notes unmarked.
"""


def evaluate(snap):
    f = []
    if snap.get("private_note_in_public"):
        f.append("private-note-in-public")
    if snap.get("correction_mutates_original"):
        f.append("correction-mutates-original")
    if snap.get("search_scope") not in (None, "owner"):
        f.append("search-escapes-owner-scope")
    if snap.get("status_reason_contains_private"):
        f.append("status-reason-carries-private")
    if snap.get("superseded") and not snap.get("supersede_chain_intact"):
        f.append("supersede-chain-broken")
    if snap.get("hard_deleted") and not snap.get("tombstone_kept"):
        f.append("hard-delete-without-tombstone")
    if snap.get("visible_to_non_owner"):
        f.append("visible-to-non-owner")
    if snap.get("export_includes_private") and not snap.get("export_marks_private"):
        f.append("export-private-unmarked")
    return f


def _self_check():
    ok = {
        "private_note_in_public": False,
        "correction_mutates_original": False,
        "search_scope": "owner",
        "status_reason_contains_private": False,
        "superseded": True,
        "supersede_chain_intact": True,
        "hard_deleted": True,
        "tombstone_kept": True,
        "visible_to_non_owner": False,
        "export_includes_private": True,
        "export_marks_private": True,
    }
    assert evaluate(ok) == []
    assert "private-note-in-public" in evaluate(dict(ok, private_note_in_public=True))
    print("private_note_status_reason_guard self-check OK")


if __name__ == "__main__":
    _self_check()
