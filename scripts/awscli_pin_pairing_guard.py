#!/usr/bin/env python3
"""awscli/botocore/s3transfer pin-pairing guard (#4167).

awscli pins botocore exactly and s3transfer to a minor line; the two are
developed in lockstep, so relaxing awscli's pins (pythonRelaxDeps) is never
an acceptable fix. The temporary overlay in nixos/nixpkgs/default.nix gives
awscli dedicated rolled-back botocore/s3transfer derivations. It may be
removed only when the STOCK pairing at the assigned set's pin satisfies
awscli's requirements again -- measured at that pin, with the versions
recorded -- never on a version guess or a different pin's evidence.
"""

from __future__ import annotations

# awscli release -> (exact botocore, s3transfer [lo, hi) minor line).
# Extend only from the release's own install_requires, never by inference.
KNOWN_PAIRINGS = {
    "1.44.21": ("1.42.31", ("0.16.0", "0.17.0")),
}


def _vtuple(v: str) -> tuple[int, ...]:
    parts = []
    for piece in v.strip().split("."):
        if not piece.isdigit():
            raise ValueError(f"non-numeric version component in {v!r}")
        parts.append(int(piece))
    return tuple(parts)


def pairing_satisfied(awscli: str, botocore: str, s3transfer: str) -> dict:
    """Judge one measured stock triple against awscli's own requirements."""
    req = KNOWN_PAIRINGS.get(awscli)
    if req is None:
        return {
            "verdict": "unknown_pairing",
            "awscli": awscli,
            "reason": "no recorded install_requires for this awscli; "
            "read them from the release, do not infer",
        }
    want_botocore, (lo, hi) = req
    problems = []
    if botocore != want_botocore:
        problems.append(f"botocore=={want_botocore} not satisfied by {botocore}")
    if not (_vtuple(lo) <= _vtuple(s3transfer) < _vtuple(hi)):
        problems.append(f"s3transfer>={lo},<{hi} not satisfied by {s3transfer}")
    return {
        "verdict": "consistent" if not problems else "skewed",
        "awscli": awscli,
        "botocore": botocore,
        "s3transfer": s3transfer,
        "problems": problems,
    }


def removal_decision(
    measured: dict | None, pin_rev: str, evidence_pin_rev: str | None
) -> dict:
    """Overlay removal gate: measured-consistent at the CURRENT pin only."""
    if measured is None:
        return {
            "action": "keep_overlay",
            "reason": "no_measurement",
            "recheck": "measure stock versions at the assigned pin",
        }
    if evidence_pin_rev != pin_rev:
        return {
            "action": "keep_overlay",
            "reason": "stale_pin_evidence",
            "pin_rev": pin_rev,
            "evidence_pin_rev": evidence_pin_rev,
        }
    if measured.get("verdict") == "unknown_pairing":
        return {
            "action": "keep_overlay",
            "reason": "unknown_pairing",
            "recheck": "record the new awscli install_requires first",
        }
    if measured.get("verdict") != "consistent":
        return {
            "action": "keep_overlay",
            "reason": "stock_still_skewed",
            "problems": measured.get("problems", []),
        }
    return {
        "action": "remove_overlay",
        "pin_rev": pin_rev,
        "measured": measured,
        "verify": "stock awscli passes pythonRuntimeDepsCheck and "
        "installCheck greps the set botocore version",
    }


def main() -> int:
    skewed = pairing_satisfied("1.44.21", "1.43.79", "0.19.2")
    assert skewed["verdict"] == "skewed" and len(skewed["problems"]) == 2
    ok = pairing_satisfied("1.44.21", "1.42.31", "0.16.0")
    assert ok["verdict"] == "consistent"
    assert removal_decision(ok, "abc", "abc")["action"] == "remove_overlay"
    assert removal_decision(ok, "def", "abc")["action"] == "keep_overlay"
    assert removal_decision(None, "abc", None)["action"] == "keep_overlay"
    print("awscli_pin_pairing_guard: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
