#!/usr/bin/env python3
"""cargo-auditable release-artifact gate (#24670).

Release executables built with `cargo auditable build --release --locked`
embed a compressed-JSON dependency inventory; `cargo audit bin` checks that
inventory against RustSec and a failing audit blocks publishing. This module
is the mechanical gate: it validates the build command, the embedded
inventory shape, and the audit verdict, and it refuses an undocumented or
expired bypass.
"""

from __future__ import annotations

import re
from datetime import date

_CHECKSUM = re.compile(r"^[0-9a-f]{64}$")
BLOCKING_SEVERITIES = {"high", "critical"}


def check_build_command(argv: list[str]) -> list[str]:
    """Release builds must be auditable, release-profile, and locked."""
    out = []
    if argv[:2] != ["cargo", "auditable"] or "build" not in argv:
        out.append(
            "release build is not `cargo auditable build`: "
            "no dependency inventory will be embedded"
        )
    if "--release" not in argv:
        out.append("release build missing --release")
    if "--locked" not in argv:
        out.append(
            "release build missing --locked: inventory may drift "
            "from the reviewed Cargo.lock"
        )
    return out


def validate_inventory(inventory: dict) -> list[str]:
    """Embedded inventory: packages with name/version/source/checksum."""
    out = []
    packages = inventory.get("packages")
    if not isinstance(packages, list) or not packages:
        return [
            "embedded inventory has no packages: artifact was not built "
            "with cargo auditable (or inventory was stripped)"
        ]
    for pkg in packages:
        name = pkg.get("name", "<unnamed>")
        if not pkg.get("version"):
            out.append(f"{name}: inventory entry missing version")
        if not pkg.get("source"):
            out.append(f"{name}: inventory entry missing source")
        checksum = pkg.get("checksum")
        if checksum is not None and not _CHECKSUM.match(str(checksum)):
            out.append(f"{name}: checksum is not a sha256 hex digest")
    return out


def gate_decision(
    findings: list[dict], override: dict | None = None, *, today: date | None = None
) -> dict:
    """Decide publish/block from `cargo audit bin` findings.

    Any high/critical finding blocks. A bypass override must name an
    approver, a reason, and an unexpired expiry date — otherwise the block
    stands. The decision always carries its reason for the lane log.
    """
    blocking = [
        f for f in findings if str(f.get("severity", "")).lower() in BLOCKING_SEVERITIES
    ]
    if not blocking:
        return {
            "publish": True,
            "blocking": [],
            "reason": "no high/critical RustSec findings in embedded inventory",
        }
    ids = [f.get("id", "<unknown>") for f in blocking]
    if override is None:
        return {
            "publish": False,
            "blocking": ids,
            "reason": f"cargo audit bin blocks release: {', '.join(ids)}",
        }
    missing = [k for k in ("approver", "reason", "expires") if not override.get(k)]
    if missing:
        return {
            "publish": False,
            "blocking": ids,
            "reason": f"bypass override missing {', '.join(missing)}: block stands",
        }
    expires = override["expires"]
    if isinstance(expires, str):
        expires = date.fromisoformat(expires)
    if expires < (today or date.today()):
        return {
            "publish": False,
            "blocking": ids,
            "reason": f"bypass override expired {expires.isoformat()}: block stands",
        }
    return {
        "publish": True,
        "blocking": ids,
        "reason": f"override by {override['approver']} until "
        f"{expires.isoformat()}: {override['reason']}",
    }


def _self_check() -> None:
    assert not check_build_command(
        ["cargo", "auditable", "build", "--release", "--locked"]
    )
    assert check_build_command(["cargo", "build", "--release"])
    assert validate_inventory({"packages": []})
    assert not validate_inventory(
        {
            "packages": [
                {
                    "name": "serde",
                    "version": "1.0.0",
                    "source": "registry",
                    "checksum": "a" * 64,
                }
            ]
        }
    )
    blocked = gate_decision([{"id": "RUSTSEC-2026-0001", "severity": "critical"}])
    assert not blocked["publish"], blocked
    print("cargo_auditable_gate self-check ok")


if __name__ == "__main__":
    _self_check()
