#!/usr/bin/env python3
"""Per-viewer redaction guard for hidden information (#26103).

Reveal windows were pinned by lane LX; this core judges the
projection itself: a viewer's projection must not carry another
player's secret fields, must not contain a secret value anywhere
(nested or stringified), and a redaction placeholder must not leak
the secret's length. The projection's declared viewer must match
the viewer it is served to. Pure stdlib.
"""

from __future__ import annotations


def _walk(value):
    yield value
    if isinstance(value, dict):
        for item in value.values():
            yield from _walk(item)
    elif isinstance(value, (list, tuple)):
        for item in value:
            yield from _walk(item)


def check_projection(viewer, projection, field_owners, secret_values):
    findings = []
    declared = projection.get("_viewer")
    if declared is not None and declared != viewer:
        findings.append(f"viewer-mismatch:{declared}!={viewer}")
    flat = list(_walk(projection))
    flat_text = [str(v) for v in flat if not isinstance(v, (dict, list, tuple))]
    for field in sorted(field_owners):
        owner = field_owners[field]
        secret = secret_values.get(field)
        if owner != viewer and field in projection:
            value = projection[field]
            if secret is not None and value == secret:
                findings.append(f"secret-field-leaked:{field}")
            elif isinstance(value, dict) and value.get("redacted"):
                if secret is not None and value.get("length") == len(str(secret)):
                    findings.append(f"placeholder-leaks-length:{field}")
            elif (
                isinstance(value, str)
                and set(value) == {"*"}
                and secret is not None
                and len(value) == len(str(secret))
            ):
                findings.append(f"placeholder-leaks-length:{field}")
            elif value is not None:
                findings.append(f"secret-field-present:{field}")
        if owner != viewer and secret is not None:
            if any(
                str(secret) == text or str(secret) in text for text in flat_text if text
            ):
                if f"secret-field-leaked:{field}" not in findings:
                    findings.append(f"secret-value-leaked:{field}")
    return sorted(set(findings))


def _self_check():
    owners = {"p1.hand": "p1", "p2.hand": "p2"}
    secrets = {"p2.hand": "AS-KS"}
    ok = {"_viewer": "p1", "p1.hand": "QS-JS", "p2.hand": {"redacted": True}}
    assert check_projection("p1", ok, owners, secrets) == []
    bad = {"_viewer": "p1", "note": "saw AS-KS"}
    assert check_projection("p1", bad, owners, secrets) == [
        "secret-value-leaked:p2.hand"
    ]
    print("hidden_info_redaction_guard self-check ok")


if __name__ == "__main__":
    _self_check()
