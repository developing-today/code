#!/usr/bin/env python3
"""Guard for #6513 (Notion importer): resume/partial-failure slice.

Distinct from lane JO's notion_import_policy (IR/identity/links): this
checks that an interrupted import resumes from a checkpoint without
duplicates, rate limits back off, attachments are complete, and partial
failure is reported as partial — never as success.
"""

import sys


def validate(record):
    findings = []
    checkpoint = record.get("checkpoint") or {}
    if record.get("interrupted") and not checkpoint.get("cursor"):
        findings.append("interrupted import has no resume cursor")
    if record.get("resumed") and not record.get("dedupe_on_resume"):
        findings.append("resume does not dedupe already-imported objects")
    if record.get("rate_limited") and not record.get("backoff"):
        findings.append("rate limit hit with no backoff")
    attachments = record.get("attachments") or {}
    expected = attachments.get("expected") or 0
    fetched = attachments.get("fetched") or 0
    if fetched < expected and record.get("reported") == "complete":
        findings.append(
            f"reported complete with {fetched}/{expected} attachments fetched"
        )
    if record.get("failed_objects") and record.get("reported") == "complete":
        findings.append("reported complete despite failed objects")
    if record.get("failed_objects") and not record.get("loss_manifest"):
        findings.append("failed objects not recorded in a loss manifest")
    if checkpoint.get("cursor") and not checkpoint.get("source_identity"):
        findings.append("checkpoint cursor not bound to a source identity")
    if (
        record.get("resumed")
        and record.get("creates_on_resume")
        and not record.get("new_source_objects")
    ):
        findings.append(
            "resume created objects with no new source objects; "
            "repeat import must be 0 creates / 0 updates"
        )
    return findings


def _self_check():
    good = {
        "interrupted": True,
        "resumed": True,
        "dedupe_on_resume": True,
        "checkpoint": {"cursor": "page-42", "source_identity": "ws-1"},
        "rate_limited": True,
        "backoff": True,
        "attachments": {"expected": 5, "fetched": 5},
        "failed_objects": 0,
        "reported": "complete",
        "creates_on_resume": 0,
        "new_source_objects": 0,
    }
    assert validate(good) == [], validate(good)
    assert validate(dict(good, reported="complete", failed_objects=2))
    print("notion_import_resume_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
