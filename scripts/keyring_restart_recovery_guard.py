#!/usr/bin/env python3
"""Guard core for #10724: keyring restart recovery sequencing.

A gnome-keyring-daemon restart outside a desktop login session bypasses
the PAM unlock, so Secret Service consumers stay silently locked until a
human unlocks at the screen. The earlier slice judged unlock state; this
core judges the recovery sequence after a restart: an out-of-session
restart must re-unlock automatically (never from a plaintext file, never
manual-only), a consumer probe must run after the unlock, and a locked
probe must raise an alert instead of failing silently.
"""

from __future__ import annotations


def evaluate(events):
    findings = []
    ordered = sorted(events, key=lambda e: e.get("at", 0))
    restart = None
    unlocked = False
    auto_unlocked = False
    probed = False
    locked_probe = False
    alerted = False
    manual_flagged = False

    def close_restart():
        if restart is None:
            return
        if not probed:
            findings.append({"code": "restart-unprobed"})
        if not restart.get("in_session") and not unlocked:
            findings.append({"code": "restart-without-reunlock"})
        if locked_probe and not alerted:
            findings.append({"code": "locked-probe-unalerted"})

    for event in ordered:
        kind = event.get("kind")
        if kind == "daemon-restart":
            close_restart()
            restart = event
            unlocked = auto_unlocked = probed = False
            locked_probe = alerted = manual_flagged = False
        elif kind == "unlock":
            if event.get("source") == "plaintext-file":
                findings.append({"code": "plaintext-unlock-source"})
            unlocked = True
            if event.get("mode") == "auto":
                auto_unlocked = True
            elif (
                event.get("mode") == "manual"
                and restart is not None
                and not auto_unlocked
                and not manual_flagged
            ):
                findings.append({"code": "manual-unlock-only-recovery"})
                manual_flagged = True
        elif kind == "probe":
            if restart is not None:
                probed = True
                # An in-session restart unlocks via PAM at login, so a
                # probe needs no explicit unlock event before it; only
                # an out-of-session restart must re-unlock first.
                if not unlocked and not restart.get("in_session"):
                    findings.append(
                        {
                            "code": "probe-before-unlock",
                            "consumer": event.get("consumer"),
                        }
                    )
                if event.get("result") == "locked":
                    locked_probe = True
        elif kind == "alert":
            if locked_probe:
                alerted = True
    close_restart()
    return findings


def _self_check():
    good = [
        {"kind": "daemon-restart", "at": 0, "in_session": False},
        {"kind": "unlock", "at": 5, "mode": "auto", "source": "pam-session"},
        {"kind": "probe", "at": 10, "consumer": "agy", "result": "ok"},
    ]
    assert evaluate(good) == []
    silent = [
        {"kind": "daemon-restart", "at": 0, "in_session": False},
        {"kind": "probe", "at": 10, "consumer": "agy", "result": "locked"},
    ]
    codes = {f["code"] for f in evaluate(silent)}
    assert codes == {
        "probe-before-unlock",
        "restart-without-reunlock",
        "locked-probe-unalerted",
    }, codes
    print("keyring_restart_recovery_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
