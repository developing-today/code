#!/usr/bin/env python3
"""Agent sampling on route-model variants core (#18542).

OpenCode V2 ignores agent-level temperature/maxTokens; those move
onto model variants and agents select one via the variant field.
This core derives the variant set from the four agents' intended
sampling (classifier/classifier-complex/reasoner at temperature 0
with 256/512 caps on the classifiers, coder at 0.2), dedupes
identical profiles onto one variant, proves V1 behavior is
unchanged, and gates the live load test on observed request
temperatures matching intent.
"""

from __future__ import annotations

import copy

# Intended sampling from the issue; route models the agents use.
AGENTS = {
    "classifier": {"temperature": 0, "max_tokens": 256},
    "classifier-complex": {"temperature": 0, "max_tokens": 512},
    "reasoner": {"temperature": 0, "max_tokens": None},
    "coder": {"temperature": 0.2, "max_tokens": None},
}
ROUTE_MODELS = ("scout", "workhorse", "specialist")


class SamplingError(ValueError):
    pass


def _profile_key(spec):
    temp, cap = spec.get("temperature"), spec.get("max_tokens")
    if not isinstance(temp, (int, float)) or not 0 <= temp <= 2:
        raise SamplingError(f"temperature {temp!r} outside 0..2")
    if cap is not None and (not isinstance(cap, int) or cap <= 0):
        raise SamplingError(f"max_tokens {cap!r} must be positive")
    return (float(temp), cap)


def variant_name(spec):
    temp, cap = _profile_key(spec)
    label = str(int(temp)) if temp == int(temp) else str(temp)
    name = f"temp-{label.replace('.', 'p')}"
    if cap is not None:
        name += f"-cap-{cap}"
    return name


def build_variants(agents=None, models=ROUTE_MODELS):
    """One variant per distinct sampling profile, carried by every
    route model; each agent selects exactly its profile's variant."""
    agents = AGENTS if agents is None else agents
    if not agents:
        raise SamplingError("no agents given")
    for m in models:
        if m not in ROUTE_MODELS:
            raise SamplingError(f"unknown route model {m!r}")
    variants, selection = {}, {}
    for agent, spec in agents.items():
        name = variant_name(spec)
        variants.setdefault(
            name,
            {
                "temperature": float(spec["temperature"]),
                "maxTokens": spec.get("max_tokens"),
                "models": list(models),
            },
        )
        selection[agent] = name
    return {"variants": variants, "agent_variant": selection}


def check_v1_unchanged(before, after):
    """V1 config must be byte-for-byte the same object content; the
    variant migration is additive for V2 only."""
    if copy.deepcopy(before) != copy.deepcopy(after):
        raise SamplingError(
            "V1 behavior changed; variant migration must leave V1 config untouched"
        )
    return {"v1_unchanged": True}


def cli_config_plan(hosts, cli_json):
    """V2 client config is global: fleet hosts running the V2
    client get the repo cli.json as their global client config;
    project-local copies are not read and must not be relied on."""
    for key in ("theme", "diffs", "session"):
        if key not in cli_json:
            raise SamplingError(f"cli.json missing {key!r}")
    plan = []
    for h in hosts:
        plan.append(
            {
                "host": h["name"],
                "install_global_cli_json": bool(h.get("v2_client")),
                "source": "repo .opencode/cli.json",
            }
        )
    return plan


def load_test_gate(observed, agents=None):
    """Live V2 load test: every agent's observed request
    temperature must equal intent; a missing agent is a failure,
    not a pass by absence."""
    agents = AGENTS if agents is None else agents
    findings = []
    for agent, spec in agents.items():
        seen = observed.get(agent)
        if seen is None:
            findings.append(f"{agent}: no observed request")
        elif float(seen) != float(spec["temperature"]):
            findings.append(
                f"{agent}: observed temperature {seen} != intended "
                f"{spec['temperature']}"
            )
    return {"pass": not findings, "findings": findings}


def _self_check():
    built = build_variants()
    assert built["agent_variant"]["coder"] == "temp-0p2"
    assert built["variants"]["temp-0-cap-256"]["maxTokens"] == 256
    assert load_test_gate(
        {"classifier": 0, "classifier-complex": 0, "reasoner": 0, "coder": 0.2}
    )["pass"]
    print("agent_sampling_variants self-check ok")


if __name__ == "__main__":
    _self_check()
