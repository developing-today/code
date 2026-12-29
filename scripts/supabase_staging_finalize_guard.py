#!/usr/bin/env python3
"""Guard successful Supabase backup staging finalization (#3860).

Aborting failed multipart uploads is only half the contract: a
successful run must finalize its staging object under a hash name with
a matching manifest entry, or remove it, so staging is empty between
runs. The bucket also needs a short incomplete-upload lifecycle
backstop, and a stranded possible-only-copy object needs a manifest
landing or a documented disposition before anyone deletes it.
"""

import math

MAX_LIFECYCLE_ABORT_DAYS = 7


def evaluate(state):
    """Keys: upload_succeeded, staging_object_present,
    finalized_hash_named, manifest_entry_present, staging_removed,
    manifest_sha_matches, lifecycle_abort_days,
    stranded_object_present, stranded_disposition, stranded_deleted."""
    findings = []
    finalized = bool(state.get("finalized_hash_named"))
    manifest = bool(state.get("manifest_entry_present"))
    removed = bool(state.get("staging_removed"))

    if state.get("upload_succeeded"):
        if not finalized and not removed:
            findings.append("success-without-finalize-or-remove")
        if state.get("staging_object_present"):
            findings.append("staging-not-empty-after-success")
    if finalized != manifest:
        findings.append("finalize-manifest-mismatch")
    if manifest and not state.get("manifest_sha_matches"):
        findings.append("manifest-hash-mismatch")

    days = state.get("lifecycle_abort_days")
    if (
        isinstance(days, bool)
        or not isinstance(days, (int, float))
        or not math.isfinite(days)
        or days <= 0
        or days > MAX_LIFECYCLE_ABORT_DAYS
    ):
        findings.append("lifecycle-backstop-missing-or-too-long")

    disposition = state.get("stranded_disposition")
    if state.get("stranded_object_present") and disposition not in (
        "manifest",
        "documented",
    ):
        findings.append("stranded-object-undispositioned")
    if disposition == "manifest" and not manifest:
        findings.append("stranded-manifest-disposition-unproven")
    if state.get("stranded_deleted") and disposition not in ("manifest", "documented"):
        findings.append("stranded-object-deleted-without-disposition")
    return findings


def _self_check():
    base = {
        "upload_succeeded": True,
        "staging_object_present": False,
        "finalized_hash_named": True,
        "manifest_entry_present": True,
        "staging_removed": True,
        "manifest_sha_matches": True,
        "lifecycle_abort_days": 7,
        "stranded_object_present": False,
        "stranded_disposition": None,
        "stranded_deleted": False,
    }
    assert evaluate(base) == []
    assert "staging-not-empty-after-success" in evaluate(
        {**base, "staging_object_present": True}
    )
    print("supabase_staging_finalize_guard self-check ok")


if __name__ == "__main__":
    _self_check()
