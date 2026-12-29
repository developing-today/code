#!/usr/bin/env python3
"""Nix build-user ACL contract guard (#12752).

The seat's nix-persist store rolled back across a runtime restart and
the new instance lacked nixbld build ACLs. Watermark slices landed
today guarded the keeper's state file; this guard names the store
side: nixbld group missing or empty, store writable by non-build
users, daemon socket open beyond the build group, trusted-users
wildcarded, and sandboxing disabled without a recorded reason.
"""


def evaluate(snap):
    findings = []
    members = snap.get("nixbld_members")
    if members is None:
        findings.append("nixbld-group-unknown")
    elif len(members) == 0:
        findings.append("nixbld-group-empty")
    if snap.get("store_world_writable"):
        findings.append("store-world-writable")
    if snap.get("store_group") not in (None, "nixbld", "root"):
        findings.append("store-group-unexpected")
    if snap.get("daemon_socket_world_writable"):
        findings.append("daemon-socket-world-writable")
    trusted = snap.get("trusted_users") or []
    if "*" in trusted:
        findings.append("trusted-users-wildcard")
    if snap.get("sandbox") is False and not snap.get("sandbox_off_reason"):
        findings.append("sandbox-off-unexplained")
    return findings


def _self_check():
    ok = {
        "nixbld_members": ["nixbld1"],
        "store_group": "nixbld",
        "trusted_users": ["root"],
        "sandbox": True,
    }
    assert evaluate(ok) == []
    assert "nixbld-group-empty" in evaluate(dict(ok, nixbld_members=[]))
    print("nix_build_acl_guard self-check OK")


if __name__ == "__main__":
    _self_check()
