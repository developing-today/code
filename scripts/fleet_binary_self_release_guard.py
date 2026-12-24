#!/usr/bin/env python3
"""Fleet binary self-release guard (#25908).

fleet/vX.Y.Z + repo version replaces fleet-static-<sha7>; the
bootstrap pin consumes latest with sha256 verification;
publish-fleet.sh retires into `fleet release` (one publish path,
never two). A release whose checksum the bootstrap does not
verify, whose version does not advance, or that still publishes
through the legacy script/tag is not a self-release. Pure core;
the live release pipeline stays with the umbrella.
"""
from __future__ import annotations

import re
from dataclasses import dataclass

_TAG = re.compile(r"^fleet/v(\d+)\.(\d+)\.(\d+)$")
_SHA256 = re.compile(r"^[0-9a-f]{64}$")


@dataclass(frozen=True)
class FleetRelease:
    name: str
    tag: str = "fleet/v1.2.3"
    repo_version: str = "1.2.3"
    previous_tag: str = "fleet/v1.2.2"
    artifact_sha256: str = "a" * 64
    bootstrap_pin: str = "latest"
    bootstrap_verifies_sha256: bool = True
    publish_path: str = "fleet release"
    publish_fleet_sh_retired: bool = True
    pin_update_atomic: bool = True
    rollback_available: bool = True


def parse_version(tag: str):
    """(major, minor, patch) for a fleet/vX.Y.Z tag, else None."""
    m = _TAG.match(tag or "")
    if not m:
        return None
    return tuple(int(x) for x in m.groups())


def is_newer(tag: str, previous_tag: str) -> bool:
    new, old = parse_version(tag), parse_version(previous_tag)
    if new is None or old is None:
        return False
    return new > old


def validate(items) -> list:
    f = []
    for it in items:
        p = f"{it.name}:"
        if it.tag.startswith("fleet-static-"):
            f.append(f"{p} legacy fleet-static-<sha7> tag {it.tag!r} "
                     f"not replaced by fleet/vX.Y.Z")
        version = parse_version(it.tag)
        if version is None:
            f.append(f"{p} tag {it.tag!r} is not fleet/vX.Y.Z")
        else:
            expected = ".".join(str(x) for x in version)
            if it.repo_version != expected:
                f.append(f"{p} repo version {it.repo_version!r} != "
                         f"tag version {expected!r}")
            if not is_newer(it.tag, it.previous_tag):
                f.append(f"{p} version {it.tag} does not advance past "
                         f"{it.previous_tag}")
        if not _SHA256.match(it.artifact_sha256 or ""):
            f.append(f"{p} artifact sha256 is not 64 lowercase hex")
        if it.bootstrap_pin != "latest":
            f.append(f"{p} bootstrap pin consumes "
                     f"{it.bootstrap_pin!r}, not latest")
        if not it.bootstrap_verifies_sha256:
            f.append(f"{p} bootstrap does not verify sha256")
        if it.publish_path != "fleet release":
            f.append(f"{p} publish path is {it.publish_path!r}, "
                     f"not `fleet release`")
        if not it.publish_fleet_sh_retired:
            f.append(f"{p} publish-fleet.sh not retired (dual "
                     f"publish path)")
        if not it.pin_update_atomic:
            f.append(f"{p} bootstrap pin update is not atomic")
        if not it.rollback_available:
            f.append(f"{p} no rollback to the previous verified "
                     f"release")
    return f


def self_check() -> None:
    good = FleetRelease("fleet")
    assert validate([good]) == [], validate([good])
    assert parse_version("fleet/v2.0.10") == (2, 0, 10)
    assert is_newer("fleet/v1.2.10", "fleet/v1.2.9")
    assert not is_newer("fleet/v1.2.3", "fleet/v1.2.3")
    bad = FleetRelease("fleet", tag="fleet-static-abc1234")
    assert validate([bad]), "legacy tag must be flagged"


if __name__ == "__main__":
    self_check()
    print("fleet_binary_self_release_guard: ok")
