#!/usr/bin/env python3
"""Lint core for #25687: HTTP Via loop detection & pseudonym redaction.

Gateways append "received-protocol received-by" to Via (RFC 9110
7.6.3), refuse to forward when their own pseudonym is already present
(loop), and never leak internal hostnames across a trust boundary --
a pseudonym stands in for the real host there.
"""

from __future__ import annotations

import ipaddress
import re

_INTERNAL_SUFFIXES = (
    ".internal",
    ".local",
    ".svc",
    ".cluster.local",
    ".home.arpa",
    ".lan",
    ".corp",
)
_ENTRY = re.compile(
    r"^\s*(?P<proto>[^\s]+)\s+(?P<by>[^\s(]+)"
    r"(?:\s*\((?P<comment>[^)]*)\))?\s*$"
)


def parse_via(headers):
    """Parse one or more Via header values, preserving order."""
    entries, malformed = [], []
    for header in headers or []:
        for part in _split(header):
            m = _ENTRY.match(part)
            # received-protocol = [protocol-name "/"] protocol-version
            if not m or not re.fullmatch(
                r"([A-Za-z][\w.+-]*/)?\d+(\.\d+)?", m.group("proto")
            ):
                malformed.append(part.strip())
                continue
            entries.append(
                {
                    "protocol": m.group("proto"),
                    "by": m.group("by"),
                    "comment": m.group("comment"),
                }
            )
    return entries, malformed


def _split(header):
    parts, depth, cur = [], 0, ""
    for ch in header:
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth = max(0, depth - 1)
        if ch == "," and depth == 0:
            parts.append(cur)
            cur = ""
        else:
            cur += ch
    if cur.strip():
        parts.append(cur)
    return parts


def _is_internal(host):
    host = host.split(":")[0].lower()
    if host.endswith(_INTERNAL_SUFFIXES):
        return True
    try:
        return ipaddress.ip_address(host).is_private
    except ValueError:
        return "." not in host  # bare short hostname


def evaluate(
    headers,
    own_pseudonym,
    received_protocol=None,
    appended=None,
    crosses_boundary=False,
):
    findings = []
    entries, malformed = parse_via(headers)
    for part in malformed:
        findings.append({"code": "via-malformed-entry", "entry": part})
    seen = {}
    for entry in entries:
        by = entry["by"].lower()
        if by in seen:
            findings.append({"code": "via-loop-duplicate-hop", "by": by})
        seen[by] = entry
        if own_pseudonym and by == own_pseudonym.lower():
            findings.append({"code": "via-loop-own-pseudonym", "by": by})
        if crosses_boundary and _is_internal(entry["by"]):
            findings.append({"code": "via-internal-host-leak", "by": entry["by"]})
        comment = entry.get("comment") or ""
        if crosses_boundary and (
            _is_internal(comment.split()[0]) if comment.split() else False
        ):
            findings.append({"code": "via-comment-host-leak", "by": entry["by"]})
    if received_protocol is not None:
        if not appended:
            findings.append({"code": "via-not-appended"})
        else:
            got, bad = parse_via([appended])
            if bad or not got:
                findings.append({"code": "via-appended-malformed"})
            elif got[0]["protocol"].lower() != received_protocol.lower():
                findings.append(
                    {
                        "code": "via-appended-protocol-mismatch",
                        "appended": got[0]["protocol"],
                        "received": received_protocol,
                    }
                )
            elif own_pseudonym and got[0]["by"].lower() != own_pseudonym.lower():
                findings.append(
                    {"code": "via-appended-not-pseudonym", "by": got[0]["by"]}
                )
    return findings


def _self_check():
    ok = evaluate(["1.1 edge-a"], "gw-7", received_protocol="1.1", appended="1.1 gw-7")
    assert ok == [], ok
    loop = evaluate(["1.1 gw-7"], "gw-7")
    assert {f["code"] for f in loop} == {"via-loop-own-pseudonym"}
    print("http_via_loop_lint self-check ok")


if __name__ == "__main__":
    _self_check()
