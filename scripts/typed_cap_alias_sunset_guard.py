#!/usr/bin/env python3
"""Capability-alias sunset guard for typed profiles (#26114).

Typed profiles and the stringly-migration ratchet landed earlier; the
alias table that lets old capability names keep working is the next
place stringly names hide forever. Every alias needs an owner and a
sunset day, must resolve (through other aliases) to a registry cap
without cycling or shadowing one, and a typed profile must use the
canonical name, never the alias. Pure stdlib; caller supplies data.
"""

from __future__ import annotations


def check_aliases(aliases, registry, profiles, now_day):
    """aliases: {alias: {target, sunset_day, owner}}.
    registry: iterable of canonical cap names.
    profiles: {name: {typed, caps}}. Returns sorted findings."""
    findings = []
    known = set(registry)
    if not known:
        return ["empty-registry"]
    for alias in sorted(aliases):
        row = aliases[alias]
        if alias in known:
            findings.append(f"alias-shadows-cap:{alias}")
        if not row.get("owner"):
            findings.append(f"alias-missing-owner:{alias}")
        sunset = row.get("sunset_day")
        if not isinstance(sunset, int):
            findings.append(f"alias-missing-sunset:{alias}")
        elif sunset < now_day:
            findings.append(f"expired-alias:{alias}")
        # Resolve the chain, naming cycles and unknown ends.
        chain, cur = [alias], alias
        while cur in aliases:
            nxt = aliases[cur].get("target")
            if nxt in chain:
                findings.append(
                    "alias-cycle:" + "->".join(chain + [str(nxt)]))
                break
            if nxt not in aliases:
                if nxt not in known:
                    findings.append(f"alias-to-unknown:{alias}:{nxt}")
                break
            chain.append(nxt)
            cur = nxt
    for name in sorted(profiles):
        caps = profiles[name].get("caps", [])
        if len(caps) != len(set(caps)):
            findings.append(f"duplicate-caps:{name}")
        for cap in sorted(set(caps)):
            if cap in aliases:
                if profiles[name].get("typed"):
                    findings.append(f"raw-alias-in-typed-profile:{name}:{cap}")
            elif cap not in known:
                findings.append(f"unknown-cap:{name}:{cap}")
    return sorted(set(findings))


def _self_check():
    aliases = {"network": {"target": "net", "sunset_day": 200,
                           "owner": "felix"}}
    profiles = {"app": {"typed": True, "caps": ["net"]}}
    assert check_aliases(aliases, ["net"], profiles, 100) == []
    assert "expired-alias:network" in check_aliases(
        aliases, ["net"], profiles, 300)
    bad = {"app": {"typed": True, "caps": ["network"]}}
    assert "raw-alias-in-typed-profile:app:network" in check_aliases(
        aliases, ["net"], bad, 100)
    print("typed_cap_alias_sunset_guard self-check ok")


if __name__ == "__main__":
    _self_check()
