#!/usr/bin/env python3
"""Account connection campaign: API/OAuth first, no new MFA unless forced, tokens filed in Bitwarden by name only.

Bounded guard slice for developing-today/code#8836 (lane PA,
2026-12-24). validate(record) returns named findings; an empty list
means the record satisfies every invariant stated on the issue.
The umbrella issue stays open for its live remainder.
"""

import sys


def _ok_0(v):
    return v == ["api", "oauth"]


def _ok_1(v):
    return v is True


def _ok_2(v):
    return v is True


def _ok_3(v):
    return v is False


def _ok_4(v):
    return v is True


def _ok_5(v):
    return v is True


def _ok_6(v):
    return v is True


def _ok_7(v):
    return bool(v)


def validate(record):
    findings = []
    if not _ok_0(record.get("auth_preference")):
        findings.append("API keys where possible, OAuth wherever possible")
    if not _ok_1(record.get("new_mfa_only_if_forced")):
        findings.append("no new MFA unless a service forces it")
    if not _ok_2(record.get("tokens_in_bitwarden_named")):
        findings.append("every created token filed in Bitwarden under a clear name")
    if not _ok_3(record.get("token_values_in_record")):
        findings.append("records carry names only, never token values")
    if not _ok_4(record.get("checklist_complete")):
        findings.append("checklist covers every account in the campaign")
    if not _ok_5(record.get("laptop_repeat_planned")):
        findings.append("the set is repeated on the laptop")
    if not _ok_6(record.get("completions_verified")):
        findings.append("per-account completions verified, not assumed")
    if not _ok_7(record.get("living_doc")):
        findings.append("living document recorded")
    return findings


GOOD = {
    "auth_preference": ["api", "oauth"],
    "new_mfa_only_if_forced": True,
    "tokens_in_bitwarden_named": True,
    "token_values_in_record": False,
    "checklist_complete": True,
    "laptop_repeat_planned": True,
    "completions_verified": True,
    "living_doc": "doc/living/account-connection-campaign.md",
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("account_connection_campaign_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
