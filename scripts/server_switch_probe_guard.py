#!/usr/bin/env python3
"""Pre-switch probe guard for the web-shell server switcher (#26243).

Wiring (KA) and rollback (LB) slices assume the switch is attempted;
this slice names the gate before migration starts: the target must be
probed reachable, version-compatible, and authenticated within a
latency bound, and a failed/absent probe must abort the switch rather
than migrate the session onto a dead or incompatible server.
Pure stdlib; caller supplies switch rows.
"""

from __future__ import annotations

_MAX_LATENCY_MS = 3000


def check_switches(rows):
    """rows: [{target, probe:{reachable,version_ok,auth_ok,latency_ms}|None,
    migrated:bool, aborted:bool}]. Returns sorted findings."""
    findings = []
    for row in rows:
        target = row.get("target") or "<unnamed>"
        probe = row.get("probe")
        migrated = bool(row.get("migrated"))
        aborted = bool(row.get("aborted"))
        if not isinstance(probe, dict):
            findings.append(f"probe-missing:{target}")
            if migrated:
                findings.append(f"migrated-without-probe:{target}")
            continue
        ok = True
        if not probe.get("reachable"):
            findings.append(f"target-unreachable:{target}")
            ok = False
        if not probe.get("version_ok"):
            findings.append(f"version-incompatible:{target}")
            ok = False
        if not probe.get("auth_ok"):
            findings.append(f"auth-not-verified:{target}")
            ok = False
        lat = probe.get("latency_ms")
        if not isinstance(lat, (int, float)) or isinstance(lat, bool) or lat < 0:
            findings.append(f"latency-unmeasured:{target}")
            ok = False
        elif lat > _MAX_LATENCY_MS:
            findings.append(f"latency-over-bound:{target}:{lat}ms")
            ok = False
        if not ok and migrated:
            findings.append(f"migrated-despite-failed-probe:{target}")
        if not ok and not migrated and not aborted:
            findings.append(f"failed-probe-not-aborted:{target}")
        if ok and aborted and not migrated:
            findings.append(f"aborted-despite-good-probe:{target}")
    return sorted(findings)


def _self_check():
    good = [
        {
            "target": "eu-1",
            "probe": {
                "reachable": True,
                "version_ok": True,
                "auth_ok": True,
                "latency_ms": 120,
            },
            "migrated": True,
            "aborted": False,
        }
    ]
    assert check_switches(good) == []
    bad = [dict(good[0], probe=dict(good[0]["probe"], reachable=False))]
    assert "migrated-despite-failed-probe:eu-1" in check_switches(bad)
    print("server_switch_probe_guard self-check ok")


if __name__ == "__main__":
    _self_check()
