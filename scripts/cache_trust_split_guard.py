#!/usr/bin/env python3
"""Read-only PR vs trusted publisher split for shared build caches.

Bounded guard slice for developing-today/code#22953 (lane PJ,
2026-12-24). CI trust boundaries separate read-only pull-request
cache consumers from protected-branch cache publishers across Nix
.narinfo binary caches and REAPI/CAS caches, with periodic no-cache
hermeticity rebuild audits. validate(record) returns named findings;
empty means satisfied. The umbrella stays open for live enforcement.
"""

import sys

CACHE_KINDS = {"nix-narinfo", "reapi-cas"}


def validate(record):
    f = []
    if set(record.get("cache_kinds") or []) != CACHE_KINDS:
        f.append("both Nix .narinfo and REAPI/CAS caches are covered")
    if record.get("pr_cache_access") != "read-only":
        f.append("pull-request jobs are read-only cache consumers")
    if record.get("pr_has_publish_credential") is not False:
        f.append("PR jobs hold no cache publish credential")
    if record.get("publisher_source") != "protected-branch":
        f.append("only protected-branch runs publish to shared caches")
    if (
        not record.get("publisher_identity")
        or not record.get("pr_identity")
        or record.get("publisher_identity") == record.get("pr_identity")
    ):
        f.append("publisher identity is distinct from the PR identity")
    if record.get("pr_artifacts_promoted") is not False:
        f.append("PR-built artifacts are never promoted into the trusted cache")
    if record.get("cache_entries_signed") is not True:
        f.append("published cache entries are signed and verified on consume")
    days = record.get("hermeticity_audit_interval_days")
    if not (isinstance(days, (int, float)) and 0 < days <= 31):
        f.append("no-cache hermeticity rebuild audit runs at least monthly")
    if record.get("audit_failure_blocks_publish") is not True:
        f.append("a failed hermeticity audit blocks further publishing")
    return f


GOOD = {
    "cache_kinds": ["nix-narinfo", "reapi-cas"],
    "pr_cache_access": "read-only",
    "pr_has_publish_credential": False,
    "publisher_source": "protected-branch",
    "publisher_identity": "cache-publisher",
    "pr_identity": "pr-readonly",
    "pr_artifacts_promoted": False,
    "cache_entries_signed": True,
    "hermeticity_audit_interval_days": 7,
    "audit_failure_blocks_publish": True,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("cache_trust_split_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
