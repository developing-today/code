#!/usr/bin/env python3
"""Guard against leaked incomplete multipart uploads in supabase backup
staging (code#3860).

A failed staging upload retried under a new key without aborting the
old upload leaks invisible multipart parts; staging must be empty
between runs. An unaccounted staging object may be the only copy of an
export: it is preserved and named, never deleted by reconciliation.
Malformed counts fail closed.
"""


def _valid_count(value):
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def evaluate(state):
    """Keys: upload_failed, abort_attempted, abort_succeeded,
    retried_under_new_key, incomplete_uploads, staging_objects,
    unaccounted_object_present, unaccounted_object_deleted."""
    findings = []
    incomplete = state.get("incomplete_uploads")
    staging = state.get("staging_objects")
    if not _valid_count(incomplete) or not _valid_count(staging):
        return ["malformed-staging-state"]
    if state.get("upload_failed") and not state.get("abort_attempted"):
        findings.append("upload-failure-without-abort")
    if state.get("abort_attempted") and not state.get("abort_succeeded"):
        findings.append("multipart-abort-failed")
    if (
        state.get("upload_failed")
        and state.get("retried_under_new_key")
        and not state.get("abort_succeeded")
    ):
        findings.append("retry-without-abort-leaks-upload")
    if incomplete > 0:
        findings.append("incomplete-multipart-uploads-present")
    if staging > 0:
        findings.append("staging-not-empty-between-runs")
    if state.get("unaccounted_object_present"):
        findings.append("unaccounted-staging-object-preserve")
    if state.get("unaccounted_object_deleted"):
        findings.append("unaccounted-object-deleted")
    return findings


def _self_check():
    base = {
        "upload_failed": False,
        "abort_attempted": False,
        "abort_succeeded": False,
        "retried_under_new_key": False,
        "incomplete_uploads": 0,
        "staging_objects": 0,
        "unaccounted_object_present": False,
        "unaccounted_object_deleted": False,
    }
    assert evaluate(base) == []
    assert "upload-failure-without-abort" in evaluate({**base, "upload_failed": True})
    print("supabase_multipart_abort_guard self-check ok")


if __name__ == "__main__":
    _self_check()
