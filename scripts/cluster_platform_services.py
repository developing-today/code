#!/usr/bin/env python3
"""Platform-services plan gate for the lab cluster (#1088).

Pure offline validation of a declarative platform-services plan: every
required service present, deployed from config with a health check, the
object-storage decision recorded with evidence, replication quorum
witnessed and node-loss tested, and no HashiCorp anything (program rule).
Live deployment stays with the umbrella; this is the plan contract.
"""

import sys

REQUIRED_SERVICES = ("postgres", "object-storage", "nats", "fluxcd")
OBJECT_STORAGE_CHOICES = ("rustfs", "seaweedfs")
BANNED = ("hashicorp", "vault", "consul", "nomad", "terraform")
REQUIRED_TUNNELS = ("cloudflare-tunnel", "tailscale")


def _nonblank(value):
    return isinstance(value, str) and bool(value.strip())


def validate_plan(plan):
    """Return a list of findings; empty means the plan satisfies #1088."""
    findings = []
    if not isinstance(plan, dict):
        return ["plan must be a mapping"]
    services = plan.get("services")
    if not isinstance(services, list) or not services:
        return ["plan.services must be a non-empty list"]
    by_name = {}
    for svc in services:
        if not isinstance(svc, dict) or not _nonblank(svc.get("name")):
            findings.append("every service needs a name")
            continue
        name = svc["name"].strip().lower()
        if name in by_name:
            findings.append(f"duplicate service: {name}")
        by_name[name] = svc
        blob = " ".join(str(v).lower() for v in svc.values())
        for banned in BANNED:
            if banned in blob:
                findings.append(f"{name}: HashiCorp component banned ({banned})")
        if svc.get("source") != "declarative":
            findings.append(f"{name}: must be deployed from declarative config")
        if svc.get("health_check") is not True:
            findings.append(f"{name}: health check required")
    for required in REQUIRED_SERVICES:
        if required not in by_name:
            findings.append(f"missing required service: {required}")
    storage = plan.get("object_storage") or {}
    if storage.get("choice") not in OBJECT_STORAGE_CHOICES:
        findings.append("object_storage.choice must be rustfs or seaweedfs")
    if not _nonblank(storage.get("reasoning")):
        findings.append("object_storage decision needs recorded reasoning")
    evidence = storage.get("evidence")
    if not isinstance(evidence, list) or not [e for e in evidence if _nonblank(e)]:
        findings.append("object_storage decision needs evidence, not preference")
    repl = plan.get("replication") or {}
    if not _nonblank(repl.get("witness")):
        findings.append("replication needs a quorum witness (tie-breaker)")
    if repl.get("node_loss_tested") is not True:
        findings.append("replication behaviour must be node-loss tested")
    tunnels = {str(t).strip().lower() for t in plan.get("tunnels") or []}
    for tunnel in REQUIRED_TUNNELS:
        if tunnel not in tunnels:
            findings.append(f"missing tunnel: {tunnel}")
    return findings


def demo_plan():
    return {
        "services": [
            {"name": n, "source": "declarative", "health_check": True}
            for n in REQUIRED_SERVICES
        ],
        "object_storage": {
            "choice": "rustfs",
            "reasoning": "S3 surface parity measured against SeaweedFS buckets",
            "evidence": ["bench-2026-12: put/get p95 recorded"],
        },
        "replication": {
            "engine": "drbd-linstor",
            "witness": "spare-pi",
            "node_loss_tested": True,
        },
        "tunnels": list(REQUIRED_TUNNELS),
    }


def main(argv):
    if argv == ["--self-check"]:
        assert validate_plan(demo_plan()) == []
        print("cluster_platform_services self-check ok")
        return 0
    print(__doc__)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
