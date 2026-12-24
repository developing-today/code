#!/usr/bin/env python3
"""Guard for four-surface Atlas MCP credentials + probe (#17146).

Each calling surface holds a distinct credential (referenced by name only)
mapped to its own agent id, sensitivity ceiling, and corpus scope; its
harness must select a config generation including the atlas server; probe
evidence needs a provenance-carrying positive hit, an audit entry under the
surface identity, and both negative tests refused.
"""

from __future__ import annotations

SURFACES = ("openclaw", "opencode", "openchamber", "muse_lane")


def check_plan(plan: dict) -> list[str]:
    findings: list[str] = []
    surfaces = plan.get("surfaces") or {}
    agents: dict[str, str] = {}
    secrets: dict[str, str] = {}
    for name in SURFACES:
        entry = surfaces.get(name)
        if not entry:
            findings.append(f"surface {name} has no credential entry")
            continue
        agent = entry.get("agent_id")
        if not agent:
            findings.append(f"surface {name} has no agent id")
        elif agent in agents:
            findings.append(
                f"surfaces {agents[agent]} and {name} share agent id {agent}"
            )
        else:
            agents[agent] = name
        secret = entry.get("secret_name")
        if not secret:
            findings.append(
                f"surface {name} credential must be referenced by secret name"
            )
        elif secret in secrets:
            findings.append(
                f"surfaces {secrets[secret]} and {name} share credential {secret}"
            )
        else:
            secrets[secret] = name
        if entry.get("secret_value_present"):
            findings.append(
                f"surface {name} carries a secret value; reference by name only"
            )
        if not entry.get("ceiling"):
            findings.append(f"surface {name} has no sensitivity ceiling")
        if not entry.get("corpus_scope"):
            findings.append(f"surface {name} has no corpus scope")
        if not entry.get("config_includes_atlas"):
            findings.append(
                f"surface {name} harness config generation lacks the atlas server"
            )
        probe = entry.get("probe") or {}
        if not (probe.get("positive_hit") and probe.get("provenance")):
            findings.append(
                f"surface {name} probe lacks a positive hit with corpus/source_ref provenance"
            )
        if probe.get("audit_agent_id") != agent:
            findings.append(f"surface {name} audit entry is not under its own identity")
        if not probe.get("above_ceiling_refused"):
            findings.append(
                f"surface {name} negative test missing: above-ceiling retrieval refused"
            )
        if not probe.get("out_of_scope_refused"):
            findings.append(
                f"surface {name} negative test missing: out-of-scope retrieval refused"
            )
        if probe.get("wider_scope_cache_served"):
            findings.append(
                f"surface {name} served a cache entry computed for a wider scope"
            )
    if plan.get("closes_parent") and findings:
        findings.append("parent #8625 closes only when every surface probe passes")
    return findings


def _self_check() -> None:
    surfaces = {}
    for name in SURFACES:
        surfaces[name] = {
            "agent_id": f"atlas-{name}",
            "secret_name": f"ATLAS_TOKEN_{name.upper()}",
            "ceiling": "internal",
            "corpus_scope": ["code"],
            "config_includes_atlas": True,
            "probe": {
                "positive_hit": True,
                "provenance": True,
                "audit_agent_id": f"atlas-{name}",
                "above_ceiling_refused": True,
                "out_of_scope_refused": True,
            },
        }
    assert check_plan({"surfaces": surfaces}) == [], check_plan({"surfaces": surfaces})
    print("atlas_surface_credential_guard self-check ok")


if __name__ == "__main__":
    _self_check()
