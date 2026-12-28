#!/usr/bin/env python3
"""Guard slice for developing-today/code#25905: GitHub Actions fleet bootstrap.

Bounded, offline validation of a record describing the live state;
the umbrella stays open for live wiring. Exit 1 with findings named.
"""

import copy, json, sys

WAYS = {"compile-ref", "artifact-ref", "pinned-download"}
SECRETS = {"ONEPASSWORD_ACCESS_TOKEN", "BITWARDEN_ACCESS_TOKEN"}


def validate(r):
    f = []
    ways = set(r.get("obtain_ways") or [])
    if ways != WAYS:
        f.append(f"obtain ways must be exactly {sorted(WAYS)}")
    secrets = set(r.get("repo_secrets") or [])
    if len(secrets) > 2:
        f.append("more than 2 repo secrets")
    for s in sorted(secrets - SECRETS):
        f.append(f"secret outside 1Password+Bitwarden pair: {s}")
    if r.get("exclusions_via_env"):
        f.append("exclusions via env vars, must be inside derivation")
    if not r.get("exclusions_in_derivation"):
        f.append("deploy-everything exclusions not in derivation")
    if r.get("action_deploys"):
        f.append("action must only boot, not deploy")
    if not (r.get("pinned_version") and r.get("pinned_sha256")):
        f.append("pinned download without version+sha256")
    if r.get("artifact_ref") != r.get("current_ref"):
        f.append("artifact binary not bound to current ref")
    if r.get("compile_ref") != r.get("current_ref"):
        f.append("compile path not building current ref")
    return f


GOOD = {
    "obtain_ways": sorted(WAYS),
    "repo_secrets": sorted(SECRETS),
    "exclusions_in_derivation": True,
    "exclusions_via_env": False,
    "action_deploys": False,
    "pinned_version": "0.1.0",
    "pinned_sha256": "abc",
    "artifact_ref": "sha1",
    "compile_ref": "sha1",
    "current_ref": "sha1",
}


def main(argv):
    if not argv or "--self-check" in argv:
        bad = validate({})
        good = validate(copy.deepcopy(GOOD))
        print(json.dumps({"good_findings": good, "empty_findings": len(bad)}))
        return 0 if not good and bad else 1
    rec = json.load(sys.stdin)
    findings = validate(rec)
    for x in findings:
        print(x)
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
