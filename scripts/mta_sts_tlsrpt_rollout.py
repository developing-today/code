#!/usr/bin/env python3
"""MTA-STS (RFC 8461) + TLSRPT (RFC 8460) rollout gate (#25741).

Domain onboarding order is the whole point: publish the policy in
mode: testing with a TLSRPT record collecting reports, validate
that sending MTAs report no policy failures, only then promote to
mode: enforce.  Every policy edit must rotate the DNS TXT `id`
(senders cache by id; an unrotated id means the edit may never be
seen).  Opting out is mode: none with a rotated id -- deleting the
TXT record is not an opt-out, it just strands cached policies.
"""

from __future__ import annotations

import re

MODES = ("testing", "enforce", "none")
MAX_AGE_MIN = 86400  # RFC 8461: at least a day to be useful
MAX_AGE_MAX = 31557600  # RFC 8461 ceiling (one year)
ENFORCE_MAX_AGE_MIN = 604800  # a week before enforce is credible
ID_RE = re.compile(r"^[A-Za-z0-9]{1,32}$")


class MtaStsError(ValueError):
    pass


def parse_txt(record):
    """Parse a `v=...; key=value; ...` TXT record into a dict."""
    if not isinstance(record, str) or not record.strip():
        raise MtaStsError("empty TXT record")
    fields = {}
    for part in record.split(";"):
        part = part.strip()
        if not part:
            continue
        if "=" not in part:
            raise MtaStsError(f"TXT field {part!r} has no '='")
        key, _, value = part.partition("=")
        fields[key.strip().lower()] = value.strip()
    return fields


def parse_policy(text):
    """Parse an MTA-STS policy file (key: value lines, mx repeats)."""
    policy = {"mx": []}
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        if ":" not in line:
            raise MtaStsError(f"policy line {line!r} has no ':'")
        key, _, value = line.partition(":")
        key, value = key.strip().lower(), value.strip()
        if key == "mx":
            policy["mx"].append(value)
        else:
            policy[key] = value
    return policy


def audit(mta_sts_txt, tlsrpt_txt, policy_text):
    """Findings for one domain's published records + policy."""
    findings = []
    txt = parse_txt(mta_sts_txt)
    if txt.get("v") != "STSv1":
        findings.append("mta-sts-txt-version")
    if not ID_RE.match(txt.get("id", "")):
        findings.append("mta-sts-txt-id-invalid")
    if tlsrpt_txt is None:
        findings.append("tlsrpt-missing")
    else:
        rpt = parse_txt(tlsrpt_txt)
        if rpt.get("v") != "TLSRPTv1":
            findings.append("tlsrpt-version")
        rua = rpt.get("rua", "")
        if not (rua.startswith("mailto:") or rua.startswith("https:")):
            findings.append("tlsrpt-rua-invalid")
    policy = parse_policy(policy_text)
    if policy.get("version") != "STSv1":
        findings.append("mta-sts-policy-version")
    mode = policy.get("mode")
    if mode not in MODES:
        findings.append("mta-sts-policy-mode-invalid")
    try:
        max_age = int(policy.get("max_age", ""))
    except ValueError:
        max_age = None
        findings.append("mta-sts-max-age-not-an-integer")
    if max_age is not None:
        if not (MAX_AGE_MIN <= max_age <= MAX_AGE_MAX):
            findings.append("mta-sts-max-age-out-of-range")
        elif mode == "enforce" and max_age < ENFORCE_MAX_AGE_MIN:
            findings.append("mta-sts-enforce-max-age-too-short")
    if mode in ("testing", "enforce") and not policy["mx"]:
        findings.append("mta-sts-no-mx-patterns")
    for pattern in policy["mx"]:
        if pattern.startswith("*.") and pattern.count("*") > 1:
            findings.append("mta-sts-mx-pattern-invalid")
        elif "*" in pattern and not pattern.startswith("*."):
            findings.append("mta-sts-mx-pattern-invalid")
    return findings


def promotion_gate(
    current_mode,
    target_mode,
    *,
    tlsrpt_present,
    testing_days,
    failure_rate,
    policy_changed,
    old_id,
    new_id,
):
    """Whether a mode transition may proceed; returns findings
    (empty = allowed).  Covers testing->enforce promotion and the
    mode: none opt-out."""
    findings = []
    if target_mode not in MODES:
        return ["mta-sts-target-mode-invalid"]
    if policy_changed and old_id == new_id:
        findings.append("mta-sts-id-not-rotated")
    if not ID_RE.match(new_id or ""):
        findings.append("mta-sts-txt-id-invalid")
    if target_mode == "enforce":
        if current_mode != "testing":
            findings.append("mta-sts-enforce-without-testing")
        if not tlsrpt_present:
            findings.append("mta-sts-enforce-without-tlsrpt")
        if testing_days < 7:
            findings.append("mta-sts-testing-period-too-short")
        if failure_rate > 0.01:
            findings.append("mta-sts-testing-failures-unresolved")
    if target_mode == "none" and not tlsrpt_present:
        # Keep reporting during opt-out so breakage stays visible.
        findings.append("mta-sts-optout-without-tlsrpt")
    return findings


def _self_check():
    assert (
        audit(
            "v=STSv1; id=2026122401",
            "v=TLSRPTv1; rua=mailto:tlsrpt@example.com",
            "version: STSv1\nmode: testing\nmx: mail.example.com\nmax_age: 86400\n",
        )
        == []
    )
    assert (
        promotion_gate(
            "testing",
            "enforce",
            tlsrpt_present=True,
            testing_days=14,
            failure_rate=0.0,
            policy_changed=True,
            old_id="2026120101",
            new_id="2026122401",
        )
        == []
    )
    got = promotion_gate(
        "testing",
        "enforce",
        tlsrpt_present=False,
        testing_days=1,
        failure_rate=0.5,
        policy_changed=True,
        old_id="same",
        new_id="same",
    )
    assert "mta-sts-id-not-rotated" in got, got
    print("mta_sts_tlsrpt_rollout self-check ok")


if __name__ == "__main__":
    _self_check()
