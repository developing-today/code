#!/usr/bin/env python3
"""Supabase backup multipart-upload / staging-reconcile guard (#3860).

Staging uploads leaked incomplete multipart uploads and staging was
never reconciled against the manifest. Earlier slices guarded the
reconcile core; this guard names the leak side: incomplete uploads
past their abort bound, uploads with unknown age, no abort policy at
all, staging objects the manifest does not know, manifest entries
with no object behind them, completed uploads with zero parts, and
duplicate upload ids hiding one another.
"""

MAX_INCOMPLETE_AGE_HOURS = 24


def evaluate(snap):
    findings = []
    uploads = snap.get("multipart_uploads")
    if uploads is None:
        findings.append("multipart-uploads-unknown")
        uploads = []
    seen_ids = set()
    for up in uploads:
        uid = up.get("id")
        if uid in seen_ids:
            findings.append("duplicate-upload-id")
        seen_ids.add(uid)
        if up.get("state") == "incomplete":
            age = up.get("age_hours")
            if age is None:
                findings.append("multipart-upload-age-unknown")
            elif age > MAX_INCOMPLETE_AGE_HOURS:
                findings.append("multipart-upload-stale")
        if up.get("state") == "completed" and not up.get("parts"):
            findings.append("completed-upload-missing-parts")
    if not snap.get("abort_after_hours"):
        findings.append("abort-policy-missing")
    staging = snap.get("staging_objects")
    manifest = snap.get("manifest_objects")
    if staging is None or manifest is None:
        findings.append("staging-reconcile-unknown")
    else:
        if set(staging) - set(manifest):
            findings.append("staging-object-unreconciled")
        if set(manifest) - set(staging):
            findings.append("manifest-object-missing")
    return findings


def _self_check():
    ok = {
        "multipart_uploads": [
            {"id": "u1", "state": "completed", "parts": 3, "age_hours": 1}
        ],
        "abort_after_hours": 24,
        "staging_objects": ["a"],
        "manifest_objects": ["a"],
    }
    assert evaluate(ok) == []
    stale = dict(
        ok, multipart_uploads=[{"id": "u2", "state": "incomplete", "age_hours": 72}]
    )
    assert "multipart-upload-stale" in evaluate(stale)
    print("supabase_backup_multipart_guard self-check OK")


if __name__ == "__main__":
    _self_check()
