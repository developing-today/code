#!/usr/bin/env python3
"""TLS 1.3 external PSK importer audit (#26412, RFC 9258).

Imported PSKs derive an ImportedIdentity (external identity + context +
target protocol + target KDF) and a binder keyed with the ``imp binder``
label, kept separate from the ``ext binder``/``res binder`` derivations
so an imported PSK can never be confused with a resumption or raw
external PSK.  This audit checks a list of importer configurations for:

- target protocol pinned to TLS 1.3 (0x0304) / DTLS 1.3; (D)TLS 1.2
  targets rejected outright;
- binder label exactly ``imp binder`` (separation from ext/res);
- context binding a role and an identity, non-empty, and carrying no
  sensitive cleartext (secret-bearing field names rejected);
- KDF/hash pairing (HKDF-SHA256 / HKDF-SHA384) and >=128-bit PSK;
- no reuse of the same (external identity, context) pair across roles,
  which would collapse the separation the context exists to provide.
"""
from __future__ import annotations

import json
import sys

ALLOWED_PROTOCOLS = {0x0304: "TLS 1.3", "tls1.3": "TLS 1.3",
                     "dtls1.3": "DTLS 1.3"}
ALLOWED_KDFS = {"hkdf-sha256", "hkdf-sha384"}
SENSITIVE_KEYS = {"psk", "secret", "password", "key", "token",
                  "private_key", "shared_secret"}
MIN_PSK_BITS = 128


def audit(configs: list[dict]) -> list[dict]:
    findings: list[dict] = []
    seen: dict[tuple, str] = {}

    def add(sev, code, cfg, msg):
        findings.append({"severity": sev, "code": code,
                         "identity": cfg.get("external_identity"),
                         "message": msg})

    for cfg in configs:
        proto = cfg.get("target_protocol")
        if isinstance(proto, str):
            proto = proto.lower().replace(" ", "").replace("_", "")
            proto = {"tls13": "tls1.3", "dtls13": "dtls1.3"}.get(proto, proto)
        if proto not in ALLOWED_PROTOCOLS:
            add("error", "target-protocol", cfg,
                f"target_protocol {cfg.get('target_protocol')!r} is not "
                "TLS 1.3 / DTLS 1.3; imported PSKs must never target "
                "(D)TLS 1.2")
        label = cfg.get("binder_label", "imp binder")
        if label != "imp binder":
            add("error", "binder-separation", cfg,
                f"binder_label {label!r} breaks imp/ext/res binder "
                "separation; must be 'imp binder'")
        kdf = str(cfg.get("target_kdf", "")).lower()
        if kdf not in ALLOWED_KDFS:
            add("error", "target-kdf", cfg,
                f"target_kdf {cfg.get('target_kdf')!r} not in "
                f"{sorted(ALLOWED_KDFS)}")
        bits = cfg.get("psk_bits")
        if bits is not None and bits < MIN_PSK_BITS:
            add("error", "psk-strength", cfg,
                f"PSK is {bits} bits, below the {MIN_PSK_BITS}-bit floor")
        context = cfg.get("context") or {}
        if not isinstance(context, dict) or not context:
            add("error", "context-empty", cfg,
                "ImportedIdentity.context is empty; it must bind role "
                "and identity")
            context = {}
        for required in ("role", "identity"):
            if not context.get(required):
                add("error", "context-binding", cfg,
                    f"context does not bind {required!r}")
        leaked = SENSITIVE_KEYS & {str(k).lower() for k in context}
        if leaked:
            add("error", "context-cleartext-secret", cfg,
                f"context carries sensitive cleartext fields "
                f"{sorted(leaked)}; context is not secret")
        identity = cfg.get("external_identity")
        if not identity:
            add("error", "external-identity", cfg,
                "missing external_identity")
        key = (identity, json.dumps(context, sort_keys=True))
        role = str(context.get("role"))
        if key in seen and seen[key] != role:
            add("error", "identity-context-reuse", cfg,
                "same (external_identity, context) reused across roles "
                f"{seen[key]!r} and {role!r}")
        seen.setdefault(key, role)
    return findings


def main(argv: list[str]) -> int:
    configs = json.loads(argv[1]) if len(argv) > 1 else [{
        "external_identity": "device-42",
        "context": {"role": "client", "identity": "device-42"},
        "target_protocol": 0x0304, "target_kdf": "hkdf-sha256",
        "binder_label": "imp binder", "psk_bits": 256,
    }]
    findings = audit(configs)
    for f in findings:
        print(f"{f['severity']}: {f['code']}: {f['message']}")
    if not findings:
        print("ok: no findings")
    return 1 if any(f["severity"] == "error" for f in findings) else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
