#!/usr/bin/env python3
"""Laptop-agent response contract guard (#16088).

Selector/argv slices landed today validated what goes into the
laptop-agent client. This guard names what must not come back out
unnoticed once the Python client routes through the deployed binary:
a success status paired with a nonzero exit (or the reverse),
truncated/unparseable JSON accepted as a result, stderr dropped on
failure so the cause is invisible, a timeout reported as success,
and client/binary version skew that is never surfaced.
"""


def evaluate(snap):
    findings = []
    status = snap.get("status")
    exit_code = snap.get("exit_code")
    if status == "ok" and exit_code not in (0, None):
        findings.append("ok-status-nonzero-exit")
    if status == "error" and exit_code == 0:
        findings.append("error-status-zero-exit")
    if snap.get("body_truncated") or snap.get("body_unparseable"):
        if snap.get("accepted_as_result"):
            findings.append("malformed-body-accepted")
    if status == "error" and not snap.get("stderr_surfaced"):
        findings.append("stderr-dropped-on-failure")
    if snap.get("timed_out") and status == "ok":
        findings.append("timeout-reported-ok")
    client = snap.get("client_version")
    binary = snap.get("binary_version")
    if client and binary and client != binary and not snap.get("skew_surfaced"):
        findings.append("version-skew-unsurfaced")
    return findings


def _self_check():
    ok = {
        "status": "ok",
        "exit_code": 0,
        "client_version": "1.2",
        "binary_version": "1.2",
    }
    assert evaluate(ok) == []
    assert "timeout-reported-ok" in evaluate(dict(ok, timed_out=True))
    print("laptop_agent_response_guard self-check OK")


if __name__ == "__main__":
    _self_check()
