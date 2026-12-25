#!/usr/bin/env python3
"""IDEA-0262 (#22320): SetRoles executor gate for manifest role tables.

World manifests may carry a versioned [role_config] table that plan/diff
thread as a reported-only SetRoles step. The wire executor must refuse
SetRoles in apply until the admin role path lands; plan/diff reporting
is always allowed. This gate encodes exactly that split.
"""

from __future__ import annotations

SUPPORTED_ROLE_CONFIG_VERSIONS = frozenset({1})


def validate_role_config(config: dict) -> list[str]:
    errors = []
    version = config.get("version")
    if version not in SUPPORTED_ROLE_CONFIG_VERSIONS:
        errors.append(
            f"role_config version {version!r} unsupported; "
            f"supported: {sorted(SUPPORTED_ROLE_CONFIG_VERSIONS)}"
        )
    roles = config.get("roles")
    if not isinstance(roles, dict) or not roles:
        errors.append("role_config.roles must be a non-empty table")
    else:
        for name, members in roles.items():
            if not isinstance(members, list) or not all(
                isinstance(m, str) and m for m in members
            ):
                errors.append(f"role {name!r}: members must be non-empty strings")
            if (
                len(set(members)) != len(members)
                if isinstance(members, list)
                else False
            ):
                errors.append(f"role {name!r}: duplicate members")
    return errors


def setroles_step(config: dict, *, phase: str, admin_role_path_landed: bool) -> dict:
    """Return the SetRoles step verdict for plan/diff/apply."""
    errors = validate_role_config(config)
    if errors:
        return {"action": "refuse", "phase": phase, "errors": errors}
    if phase in ("plan", "diff"):
        return {
            "action": "report_only",
            "phase": phase,
            "roles": sorted(config["roles"]),
        }
    if phase == "apply":
        if not admin_role_path_landed:
            return {
                "action": "refuse",
                "phase": phase,
                "errors": [
                    "SetRoles apply refused: admin role path has not landed "
                    "(IDEA-0262); plan/diff remain reported-only"
                ],
            }
        return {"action": "execute", "phase": phase, "roles": sorted(config["roles"])}
    return {"action": "refuse", "phase": phase, "errors": [f"unknown phase {phase!r}"]}


def _self_check() -> None:
    cfg = {"version": 1, "roles": {"admin": ["a"], "member": ["b", "c"]}}
    assert (
        setroles_step(cfg, phase="plan", admin_role_path_landed=False)["action"]
        == "report_only"
    )
    assert (
        setroles_step(cfg, phase="apply", admin_role_path_landed=False)["action"]
        == "refuse"
    )
    assert (
        setroles_step(cfg, phase="apply", admin_role_path_landed=True)["action"]
        == "execute"
    )
    assert validate_role_config({"version": 99, "roles": {"x": ["a"]}})
    assert validate_role_config({"version": 1, "roles": {"x": ["a", "a"]}})


if __name__ == "__main__":
    _self_check()
    print("setroles_executor_gate: ok")
