#!/usr/bin/env python3
"""TLS 1.3 external PSK importer audit (RFC 9258).

Issue #26412: verify external PSK configurations enforce "imp binder"
separation from resumption ("res binder") derivation, reject (D)TLS
1.2 targets for imported PSKs, and keep ImportedIdentity.context free
of sensitive cleartext.
"""

from __future__ import annotations

import re

IMP_BINDER_LABEL = "imp binder"
RES_BINDER_LABEL = "res binder"
ALLOWED_HASHES = {"sha256", "sha384"}
SENSITIVE_KEY_RE = re.compile(
    r"(?i)(password|passwd|secret|token|private|credential|api[_-]?key)"
)
# Long hex/base64 blobs in context look like key material, not bindings.
BLOB_RE = re.compile(r"^[A-Za-z0-9+/=_-]{40,}$")


def audit_psk_entry(entry: dict) -> list[str]:
    findings: list[str] = []
    name = entry.get("identity") or "<unnamed>"

    target = str(entry.get("target_protocol") or "").lower()
    if target not in ("tls1.3", "dtls1.3", "tls 1.3", "dtls 1.3"):
        findings.append(f"{name}: imported PSK target {target!r} is not (D)TLS 1.3")

    label = entry.get("binder_label")
    if label != IMP_BINDER_LABEL:
        findings.append(
            f"{name}: binder label {label!r} != {IMP_BINDER_LABEL!r} "
            f"(resumption separation not enforced)"
        )
    if entry.get("kdf_label") == RES_BINDER_LABEL:
        findings.append(f"{name}: KDF label reuses resumption binder label")

    if entry.get("hash") not in ALLOWED_HASHES:
        findings.append(f"{name}: hash {entry.get('hash')!r} not allowed")

    context = entry.get("context")
    if not isinstance(context, dict) or not context:
        findings.append(f"{name}: ImportedIdentity.context missing/empty")
    else:
        for key, value in context.items():
            if SENSITIVE_KEY_RE.search(str(key)):
                findings.append(f"{name}: context key {key!r} is sensitive")
            if isinstance(value, str) and BLOB_RE.match(value):
                findings.append(f"{name}: context[{key!r}] looks like key material")
    return findings


def audit_psk_config(entries: list[dict]) -> dict:
    findings: list[str] = []
    seen: set[str] = set()
    for entry in entries:
        identity = entry.get("identity")
        if identity in seen:
            findings.append(f"{identity}: duplicate external PSK identity")
        seen.add(identity)
        findings.extend(audit_psk_entry(entry))
    return {"ok": not findings, "findings": findings, "audited": len(entries)}


if __name__ == "__main__":
    demo = audit_psk_config(
        [
            {
                "identity": "svc-a",
                "target_protocol": "tls1.3",
                "binder_label": IMP_BINDER_LABEL,
                "hash": "sha256",
                "context": {"role": "client", "peer": "svc-b"},
            }
        ]
    )
    print("tls13_psk_importer_audit: ok =", demo["ok"])
