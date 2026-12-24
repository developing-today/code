#!/usr/bin/env python3
"""OCI cloud-extension readiness gate (code#1091 slice).

Pure core of the epic's acceptance: the OCI tenancy is live with
guardrails (quotas + budget alert) and the Always Free fleet is
provisioned, or the blocker is escalated with a named next step;
egress-offload patterns are documented.  PAYG is refused outright
without quotas AND a budget alert -- the guardrails are the
precondition, not a follow-up.  Provisioning itself stays with the
umbrella (the tenancy is externally blocked); this module only
judges a recorded state.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class CloudState:
    tenancy_status: str  # "live", "in-progress", "restricted", ...
    quotas_set: bool = False
    budget_alert_set: bool = False
    api_keys_ready: bool = False
    payg_enabled: bool = False
    witness_nodes: int = 0
    egress_patterns_documented: bool = False
    blocker_next_step: str = ""

    def __post_init__(self) -> None:
        if self.witness_nodes < 0:
            raise ValueError("negative witness node count")


def verdict(state: CloudState) -> dict:
    missing: list[str] = []
    if state.payg_enabled and not (state.quotas_set and state.budget_alert_set):
        return {
            "status": "refused",
            "reason": "PAYG enabled without quotas and budget alert guardrails",
            "missing": [
                m
                for m, ok in (
                    ("quotas", state.quotas_set),
                    ("budget-alert", state.budget_alert_set),
                )
                if not ok
            ],
        }
    if state.tenancy_status != "live":
        if not state.blocker_next_step:
            return {
                "status": "blocked-unnamed",
                "reason": "tenancy not live and no named next step recorded",
                "missing": ["blocker-next-step"],
            }
        return {
            "status": "blocked-escalated",
            "reason": f"tenancy {state.tenancy_status}; next: {state.blocker_next_step}",
            "missing": ["live-tenancy"],
        }
    for name, ok in (
        ("quotas", state.quotas_set),
        ("budget-alert", state.budget_alert_set),
        ("api-keys", state.api_keys_ready),
    ):
        if not ok:
            missing.append(name)
    if missing:
        return {
            "status": "not-ready",
            "reason": "guardrails incomplete",
            "missing": missing,
        }
    if state.witness_nodes == 0:
        return {
            "status": "ready-to-provision",
            "reason": "tenancy live with guardrails; free fleet not yet up",
            "missing": ["witness-nodes"],
        }
    if not state.egress_patterns_documented:
        return {
            "status": "provisioned-undocumented",
            "reason": "fleet up; egress-offload patterns not documented",
            "missing": ["egress-patterns"],
        }
    return {
        "status": "complete",
        "reason": "tenancy live, guardrails set, fleet up, egress documented",
        "missing": [],
    }
