#!/usr/bin/env python3
"""PM-apps flake-service readiness gate (code#1752 slice).

#1752 brings Grist, Kaneo, Pad, and ready-for-agent in as flake
services.  The record says the modules landed and only the reboot
proof remains.  This pure core decides what a readiness record may
claim: a server counts only when its flake unit serves on its
existing port with its existing data home bound in place (never
orphaned), backup coverage is present, and hand units are retired
only after the NixOS unit proves it serves.  A switch-time answer
is never promoted to a reboot proof.
"""
from __future__ import annotations

from dataclasses import dataclass

EXPECTED_PORTS = {
    "grist": 8484,
    "kaneo": 5173,
    "pad": 7777,
    "ready-for-agent": 6056,
}


@dataclass(frozen=True)
class Server:
    name: str
    port: int
    flake_unit_serves: bool
    data_home_bound: bool
    backup_covered: bool
    hand_unit_retired: bool
    reboot_proven: bool = False

    def __post_init__(self) -> None:
        if self.name not in EXPECTED_PORTS:
            raise ValueError(f"unknown pm-app server: {self.name!r}")


def classify(server: Server) -> dict:
    problems: list[str] = []
    if server.port != EXPECTED_PORTS[server.name]:
        problems.append("wrong-port")
    if not server.flake_unit_serves:
        problems.append("flake-unit-not-serving")
    if not server.data_home_bound:
        problems.append("data-home-orphaned")
    if not server.backup_covered:
        problems.append("no-backup-coverage")
    # Hand units retire in the same change that proves the flake
    # unit serves -- never before that proof exists.
    if server.hand_unit_retired and not server.flake_unit_serves:
        problems.append("hand-unit-retired-before-proof")
    if problems:
        claim = "not-ready"
    elif server.reboot_proven:
        claim = "reboot-proven"
    else:
        claim = "serving-awaiting-reboot-proof"
    return {"name": server.name, "claim": claim, "problems": problems}


def summarize(servers: list[Server]) -> dict:
    verdicts = [classify(s) for s in servers]
    names = {v["name"] for v in verdicts}
    missing = sorted(set(EXPECTED_PORTS) - names)
    return {
        "servers": len(verdicts),
        "missing": missing,
        # All four present, serving, and reboot-proven is the only
        # state that satisfies #1752's acceptance.
        "acceptance_met": not missing
        and all(v["claim"] == "reboot-proven" for v in verdicts),
        "awaiting_reboot_proof": [
            v["name"]
            for v in verdicts
            if v["claim"] == "serving-awaiting-reboot-proof"
        ],
        "not_ready": [v["name"] for v in verdicts if v["claim"] == "not-ready"],
    }
