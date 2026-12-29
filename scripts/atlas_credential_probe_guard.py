#!/usr/bin/env python3
"""Atlas credential-probe guard (#17146, lane OS slice).

Four MCP surfaces, each with its own configured credential, a passing
positive probe, and a negative probe proving a bad credential is
rejected. Pure record validator.
"""

import sys


def validate(record):
    f = []
    if not isinstance(record, dict):
        return ["record-not-object"]
    surfaces = record.get("surfaces")
    if not isinstance(surfaces, list):
        f.append("surfaces-missing")
        surfaces = []
    if len(surfaces) != 4:
        f.append("surface-count-not-four")
    seen = set()
    creds = {}
    for s in surfaces:
        if not isinstance(s, dict):
            f.append("surface-not-object")
            continue
        name = s.get("name") or "unnamed"
        if name in seen:
            f.append(f"duplicate-surface-{name}")
        seen.add(name)
        if s.get("credential_configured") is not True:
            f.append(f"credential-missing-{name}")
        if s.get("probe_ok") is not True:
            f.append(f"probe-failed-{name}")
        if s.get("negative_probe_rejected") is not True:
            f.append(f"negative-probe-accepted-{name}")
        cid = s.get("credential_id")
        if cid:
            if cid in creds:
                f.append(f"shared-credential-{name}")
            creds[cid] = name
    return f


def _s(name, cid):
    return {
        "name": name,
        "credential_configured": True,
        "probe_ok": True,
        "negative_probe_rejected": True,
        "credential_id": cid,
    }


GOOD = {
    "surfaces": [
        _s("mcpx", "cred-1"),
        _s("opencode", "cred-2"),
        _s("openchamber", "cred-3"),
        _s("id", "cred-4"),
    ]
}


def main():
    findings = validate(GOOD)
    if findings:
        print("FAIL", findings)
        return 1
    print("atlas_credential_probe_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
