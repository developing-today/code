#!/usr/bin/env python3
"""Temporary-override removal readiness guard (#5447).

The nixpkgs-25 regex-pcre pkg-config/pcre override (nixos/environment)
exists because stock haskellPackages.regex-pcre is marked broken and fails
configure at the pinned channel rev. It may be removed only when BOTH hold,
measured, not assumed: (1) the nixpkgs-25 pin has advanced past the rev
where the breakage was recorded, and (2) stock regex-pcre (no override, no
problems-handler warn-through) builds at that new rev. A pin that has not
moved is not a recheck -- the recorded failure still stands. Evidence from
a different rev than the current pin never authorizes removal.
"""

from __future__ import annotations

# Rev where the stock breakage was last measured (wake recheck 2026-12-17).
RECORDED_BROKEN_REV = "d5cc6833999746cffdfe0598f7bc801a57b887a9"
OVERRIDE = "nixpkgs-25 haskellPackages.regex-pcre pkg-config/pcre (#5447)"


def readiness(current_pin_rev: str, stock_build: dict | None) -> dict:
    """stock_build: {rev, ok, detail} measured WITHOUT the override."""
    if current_pin_rev == RECORDED_BROKEN_REV:
        return {
            "action": "keep_override",
            "override": OVERRIDE,
            "reason": "pin_unchanged_since_recorded_breakage",
            "pin_rev": current_pin_rev,
            "recheck": "when the nixpkgs-25 channel rev advances",
        }
    if stock_build is None:
        return {
            "action": "keep_override",
            "override": OVERRIDE,
            "reason": "no_stock_build_evidence",
            "pin_rev": current_pin_rev,
            "recheck": "build stock regex-pcre at the new rev, override off",
        }
    if stock_build.get("rev") != current_pin_rev:
        return {
            "action": "keep_override",
            "override": OVERRIDE,
            "reason": "evidence_rev_mismatch",
            "pin_rev": current_pin_rev,
            "evidence_rev": stock_build.get("rev"),
        }
    if not stock_build.get("ok"):
        return {
            "action": "keep_override",
            "override": OVERRIDE,
            "reason": "stock_still_broken",
            "pin_rev": current_pin_rev,
            "detail": stock_build.get("detail", ""),
        }
    return {
        "action": "remove_override",
        "override": OVERRIDE,
        "pin_rev": current_pin_rev,
        "verify": "amd system closure evaluates and misfortune builds "
        "with no override and no problems handler",
    }


def main() -> int:
    assert readiness(RECORDED_BROKEN_REV, None)["action"] == "keep_override"
    assert readiness("newrev", None)["reason"] == "no_stock_build_evidence"
    assert (
        readiness("newrev", {"rev": "oldrev", "ok": True})["reason"]
        == "evidence_rev_mismatch"
    )
    assert (
        readiness("newrev", {"rev": "newrev", "ok": False})["action"] == "keep_override"
    )
    assert (
        readiness("newrev", {"rev": "newrev", "ok": True})["action"]
        == "remove_override"
    )
    print("override_removal_readiness_guard: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
