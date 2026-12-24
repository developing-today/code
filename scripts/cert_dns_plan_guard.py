#!/usr/bin/env python3
"""fleet cert dns plan/verify guard core (#13724).

Pure core: CAA constrains issuance to the fleet CA set, TLSA/DANE
pins issued leaves, plan output is digest-bound so apply executes
exactly what was planned, and the apply leg stays behind the
#9155 production gate — a plan alone never authorises a write.
"""
from __future__ import annotations

import hashlib
import json
import re

_HOST = re.compile(r"^(?=.{1,253}$)([a-z0-9-]+\.)+[a-z]{2,}$")
_HEX = re.compile(r"^[0-9a-f]+$")


class DnsPlanError(ValueError):
    pass


def _host(value, name="host"):
    if not isinstance(value, str) or not _HOST.match(value):
        raise DnsPlanError(f"{name} must be a lowercase FQDN")
    return value


def caa_record(host, issuer, critical=False, iodef=None):
    _host(host)
    if not isinstance(issuer, str) or not issuer.strip() \
            or '"' in issuer or ";" in issuer:
        raise DnsPlanError("issuer must be a plain CA identifier")
    record = {"type": "CAA", "name": host,
              "flags": 128 if critical else 0,
              "tag": "issue", "value": issuer}
    if iodef is not None:
        if not isinstance(iodef, str) \
                or not iodef.startswith(("mailto:", "https://")):
            raise DnsPlanError("iodef must be mailto: or https://")
        record["iodef"] = iodef
    return record


def deny_all_caa(host):
    """No issuance at all: issue ";" — distinct from no CAA record,
    which permits every CA."""
    _host(host)
    return {"type": "CAA", "name": host, "flags": 0,
            "tag": "issue", "value": ";"}


def tlsa_record(host, port, cert_sha256, usage=3, selector=1,
                matching=1):
    _host(host)
    if not isinstance(port, int) or isinstance(port, bool) \
            or not 1 <= port <= 65535:
        raise DnsPlanError("port out of bound")
    if usage not in (0, 1, 2, 3) or selector not in (0, 1) \
            or matching not in (0, 1, 2):
        raise DnsPlanError("TLSA usage/selector/matching invalid")
    if not isinstance(cert_sha256, str) \
            or len(cert_sha256) != 64 \
            or not _HEX.match(cert_sha256):
        raise DnsPlanError("cert_sha256 must be 64 lowercase hex")
    if matching == 1 and len(cert_sha256) != 64:
        raise DnsPlanError("SHA-256 matching needs a full digest")
    return {"type": "TLSA", "name": f"_{port}._tcp.{host}",
            "usage": usage, "selector": selector,
            "matching": matching, "data": cert_sha256}


def plan_digest(records):
    canonical = json.dumps(sorted(
        records, key=lambda r: json.dumps(r, sort_keys=True)),
        sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(canonical.encode()).hexdigest()


def verify_plan(records, expected_digest):
    if not records:
        raise DnsPlanError("empty plan verifies nothing")
    names = [(r["type"], r["name"]) for r in records]
    caa_hosts = {r["name"] for r in records if r["type"] == "CAA"}
    tlsa_hosts = {r["name"].split("._tcp.", 1)[1]
                  for r in records if r["type"] == "TLSA"}
    unpinned = sorted(tlsa_hosts - caa_hosts)
    return {"digest": plan_digest(records),
            "matches": plan_digest(records) == expected_digest,
            "records": len(records),
            "tlsa_without_caa": unpinned}


def apply_decision(records, planned_digest, gate_open):
    """Apply executes only the exact planned digest and only with
    the production gate open; either failing is a refusal, and a
    drifted plan must be re-planned, never applied approximately."""
    digest = plan_digest(records)
    if digest != planned_digest:
        return {"apply": False,
                "reason": "plan drifted since planning; re-plan"}
    if gate_open is not True:
        return {"apply": False,
                "reason": "apply leg behind the #9155 gate"}
    return {"apply": True, "digest": digest,
            "records": len(records)}


def _self_check():
    records = [caa_record("svc.example.com", "fleet-ca"),
               tlsa_record("svc.example.com", 443, "a" * 64)]
    digest = plan_digest(records)
    assert verify_plan(records, digest)["matches"]
    assert verify_plan(records, digest)["tlsa_without_caa"] == []
    assert not apply_decision(records, digest, False)["apply"]
    assert apply_decision(records, digest, True)["apply"]
    drifted = records + [deny_all_caa("other.example.com")]
    assert not apply_decision(drifted, digest, True)["apply"]
    print("cert_dns_plan_guard self-check ok")


if __name__ == "__main__":
    _self_check()
