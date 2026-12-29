#!/usr/bin/env python3
"""On-device Android Keystore Ed25519 evidence gate (issue #22205).

The enrollment spike's API-33 Ed25519 verdict is doc-derived only.
This core judges a confirmation-run record: a real-device run with a
Keystore-backed Ed25519 key that signs and verifies confirms the
verdict; an emulator-only run narrows it (emulators may expose
software-backed keys a real device refuses); software fallback,
missing sign/verify, or a sub-API-33 run rejects it.  No record, no
confirmation -- documentation alone never confirms.
"""

from __future__ import annotations
import re

MIN_API = 33
_SHA256 = re.compile(r"^[0-9a-f]{64}$")


def evaluate(record):
    """Return {verdict: confirmed|narrowed|rejected, reasons:[...]}."""
    if not isinstance(record, dict) or not record:
        return {"verdict": "rejected", "reasons": ["no evidence record"]}
    reasons = []
    if record.get("algorithm") != "Ed25519":
        reasons.append("algorithm is not Ed25519")
    api = record.get("api_level")
    if not isinstance(api, int) or api < MIN_API:
        reasons.append(f"api_level {api!r} below {MIN_API}")
    if record.get("keystore_backed") is not True:
        reasons.append("key is not Keystore-backed")
    if record.get("software_fallback") is True:
        reasons.append("software fallback was used")
    if record.get("sign_verify_ok") is not True:
        reasons.append("sign/verify round-trip not proven")
    if not record.get("alias"):
        reasons.append("key alias not recorded")
    fp = record.get("public_key_sha256") or ""
    if not _SHA256.match(fp):
        reasons.append("public_key_sha256 missing or malformed")
    kind = record.get("device_kind")
    if kind not in ("real", "emulator"):
        reasons.append(f"device_kind {kind!r} not real/emulator")
    if reasons:
        return {"verdict": "rejected", "reasons": reasons}
    if kind == "emulator":
        return {
            "verdict": "narrowed",
            "reasons": [
                "emulator-only run: narrows the doc verdict, "
                "real-device confirmation still owed"
            ],
        }
    level = record.get("security_level")
    note = f"real-device run, security_level={level or 'unrecorded'}"
    return {"verdict": "confirmed", "reasons": [note]}


def _good(**over):
    rec = {
        "algorithm": "Ed25519",
        "api_level": 34,
        "keystore_backed": True,
        "software_fallback": False,
        "sign_verify_ok": True,
        "alias": "id-enrollment",
        "public_key_sha256": "a" * 64,
        "device_kind": "real",
        "security_level": "trusted_environment",
    }
    rec.update(over)
    return rec


def self_check():
    assert evaluate(_good())["verdict"] == "confirmed"
    assert evaluate(_good(device_kind="emulator"))["verdict"] == "narrowed"
    assert evaluate(_good(software_fallback=True))["verdict"] == "rejected"
    assert evaluate({})["verdict"] == "rejected"
    print("android_keystore_ed25519_evidence self-check ok")


if __name__ == "__main__":
    self_check()
