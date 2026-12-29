#!/usr/bin/env python3
"""Audit OTel redactionprocessor pipeline configs (#25877).

The redaction processor masks attribute values whose keys are not in
``allowed_keys``.  Misconfiguration fails open in a few specific ways:

- a wildcard or missing allowlist lets everything through unmasked;
- ``ignored_keys`` bypass redaction entirely, so an ignored key that
  is also allowed (or sensitive) is a silent hole;
- ``allowed_values`` takes precedence over ``blocked_values``, so
  setting both can un-block values the operator meant to mask;
- ``hash_function`` md5/sha1 is not a FIPS-compliant choice for
  hashed redaction -- hmac-sha256 / sha3 family only;
- blocked-value regexes run per attribute (RE2 in the collector);
  nested-quantifier patterns and very long patterns are a CPU-cost
  smell worth flagging before they reach a hot pipeline.
"""

from __future__ import annotations

import json
import re
import sys

STRONG_HASHES = {
    "hmac-sha256",
    "hmac-sha512",
    "sha256",
    "sha512",
    "sha3-256",
    "sha3-384",
    "sha3-512",
}
WEAK_HASHES = {"md5", "sha1", "sha-1", "none", ""}
NESTED_QUANTIFIER = re.compile(r"\([^)]*[+*][^)]*\)[+*]")
MAX_PATTERN_LENGTH = 512


def validate_config(config: dict) -> list[str]:
    """Return findings for one redactionprocessor config."""
    findings: list[str] = []

    allowed = config.get("allowed_keys")
    if not allowed:
        findings.append(
            "allowed_keys must be an explicit non-empty allowlist "
            "(fail-closed); missing/empty masks or passes by default"
        )
        allowed = []
    if "*" in allowed:
        findings.append("allowed_keys wildcard '*' fails open")
    if len(set(allowed)) != len(allowed):
        findings.append("allowed_keys contains duplicates")

    ignored = config.get("ignored_keys") or []
    overlap = sorted(set(ignored) & set(allowed))
    if overlap:
        findings.append(
            "ignored_keys overlap allowed_keys (ignored bypasses "
            f"redaction): {', '.join(overlap)}"
        )
    if "*" in ignored:
        findings.append("ignored_keys wildcard '*' disables redaction")

    blocked = config.get("blocked_values") or []
    allowed_values = config.get("allowed_values") or []
    if blocked and allowed_values and not config.get("value_precedence_acknowledged"):
        findings.append(
            "blocked_values and allowed_values both set: "
            "allowed_values wins, blocked patterns may be bypassed; "
            "set value_precedence_acknowledged to accept"
        )

    hash_function = str(config.get("hash_function", "")).strip().lower()
    if config.get("hash_values"):
        if hash_function in WEAK_HASHES:
            findings.append(
                "hash_values requires a strong hash_function "
                "(hmac-sha256/sha3 family), not "
                f"{hash_function or 'unset'!r}"
            )
        elif hash_function not in STRONG_HASHES:
            findings.append(
                f"unrecognised hash_function {hash_function!r}; "
                "use hmac-sha256 or sha3 family"
            )
    elif hash_function in WEAK_HASHES - {""}:
        findings.append(
            f"weak hash_function {hash_function!r} configured; "
            "remove it or use hmac-sha256/sha3"
        )

    for pattern in blocked:
        if len(pattern) > MAX_PATTERN_LENGTH:
            findings.append(
                f"blocked_values pattern over {MAX_PATTERN_LENGTH} "
                "chars: review RE2 CPU cost"
            )
        if NESTED_QUANTIFIER.search(pattern):
            findings.append(
                f"blocked_values pattern {pattern[:40]!r} has a "
                "nested quantifier: review RE2 CPU cost"
            )
        try:
            re.compile(pattern)
        except re.error as exc:
            findings.append(
                f"blocked_values pattern {pattern[:40]!r} does not compile: {exc}"
            )
    return findings


def validate_pipeline(pipeline: dict) -> dict:
    """Validate every redaction processor in a collector config."""
    processors = pipeline.get("processors", {})
    per_processor = {}
    for name, config in processors.items():
        if name.split("/")[0] != "redaction":
            continue
        findings = validate_config(config or {})
        if findings:
            per_processor[name] = findings
    return {"ok": not per_processor, "findings": per_processor}


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print("usage: otel_redaction_audit.py <collector.json>")
        return 0
    with open(argv[1], encoding="utf-8") as handle:
        pipeline = json.load(handle)
    result = validate_pipeline(pipeline)
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
