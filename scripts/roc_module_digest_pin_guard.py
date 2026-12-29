#!/usr/bin/env python3
"""Guard for #26108: installed Roc module digest pin.

Each installed module record must carry the compiler version that built
it and a strong digest of the module bytes, and the observed digest at
load time must equal the recorded pin. A module installed twice with
divergent digests, a weak digest algorithm, or a missing version is
named, never silently accepted.
"""

import sys

STRONG_ALGORITHMS = {"sha256", "sha384", "sha512", "blake3"}
HEX = set("0123456789abcdef")


def _is_hex_digest(value):
    return (
        isinstance(value, str)
        and len(value) >= 64
        and all(c in HEX for c in value.lower())
    )


def validate(record):
    findings = []
    modules = record.get("modules") or []
    if not modules:
        findings.append("no installed modules recorded")
    seen = {}
    for mod in modules:
        name = mod.get("name")
        if not name:
            findings.append("installed module without a name")
            continue
        if not mod.get("compiler_version"):
            findings.append(f"{name}: compiler version not recorded")
        algo = (mod.get("digest_algorithm") or "").lower()
        if algo not in STRONG_ALGORITHMS:
            findings.append(
                f"{name}: digest algorithm {algo or 'missing'} is not a strong pin"
            )
        recorded = mod.get("recorded_digest")
        observed = mod.get("observed_digest")
        if not _is_hex_digest(recorded):
            findings.append(f"{name}: recorded digest missing or malformed")
        elif observed != recorded:
            findings.append(f"{name}: observed digest does not match the recorded pin")
        if name in seen and seen[name] != recorded:
            findings.append(f"{name}: installed twice with divergent digests")
        seen[name] = recorded
    return findings


def _good():
    digest = "a" * 64
    return {
        "modules": [
            {
                "name": "hex-tactics",
                "compiler_version": "0.0.1-alpha2",
                "digest_algorithm": "sha256",
                "recorded_digest": digest,
                "observed_digest": digest,
            }
        ]
    }


def main():
    assert validate(_good()) == []
    bad = _good()
    bad["modules"][0]["observed_digest"] = "b" * 64
    assert validate(bad), "digest mismatch must be flagged"
    print("roc_module_digest_pin_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
