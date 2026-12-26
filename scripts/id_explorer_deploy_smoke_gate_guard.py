#!/usr/bin/env python3
"""id-explorer deploy smoke-gate guard (#30740).

A deploy is not promoted on upload success alone: a post-deploy smoke
check bound to the deployed digest must run and pass before traffic,
a failed or skipped smoke blocks promotion, and the smoke itself is
time-bounded so a hung check cannot hold the gate open forever.
"""

from __future__ import annotations

import sys


def validate_deploy(deploy: dict, max_smoke_seconds: int = 600) -> list[str]:
    errors: list[str] = []
    digest = (deploy.get("deployed_digest") or "").strip()
    if not digest:
        errors.append("deploy without deployed_digest")
    smoke = deploy.get("smoke") or {}
    if deploy.get("promoted"):
        if not smoke:
            errors.append("promoted without a smoke check")
        else:
            if smoke.get("skipped"):
                errors.append("promoted with skipped smoke check")
            if smoke.get("result") != "pass":
                errors.append(f"promoted with smoke result {smoke.get('result')!r}")
            if (smoke.get("digest") or "").strip() != digest:
                errors.append("smoke digest does not match deployed digest")
    if smoke:
        dur = smoke.get("duration_seconds")
        if dur is None:
            errors.append("smoke without duration_seconds")
        elif dur < 0 or dur > max_smoke_seconds:
            errors.append(f"smoke duration {dur}s outside bound {max_smoke_seconds}s")
        if smoke.get("result") not in ("pass", "fail"):
            errors.append(f"smoke unknown result {smoke.get('result')!r}")
        if smoke.get("result") == "fail" and not smoke.get("incident"):
            errors.append("failed smoke without named incident")
    if deploy.get("traffic_shifted") and not deploy.get("promoted"):
        errors.append("traffic shifted before promotion")
    return errors


def main() -> int:
    deploy = {
        "deployed_digest": "sha256:abc",
        "promoted": True,
        "traffic_shifted": True,
        "smoke": {
            "result": "pass",
            "digest": "sha256:abc",
            "duration_seconds": 42,
            "skipped": False,
        },
    }
    errs = validate_deploy(deploy)
    print("id_explorer_deploy_smoke_gate_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
