#!/usr/bin/env python3
"""Guard slice for developing-today/code#25901: fleet build local verb dirty discipline.

Bounded, offline validation of a record describing the live state;
the umbrella stays open for live wiring. Exit 1 with findings named.
"""

import copy, json, sys


def validate(r):
    f = []
    if not r.get("unit_dir"):
        f.append("not run in a unit directory")
    dirty = bool(r.get("tree_dirty") or r.get("deploy_dir_dirty"))
    mode = r.get("mode") or "clean"
    if dirty and mode not in ("commit", "dirty"):
        f.append("dirty tree build without --commit or --dirty")
    if mode == "dirty" and not r.get("version_marked_dirty"):
        f.append("--dirty build version not marked dirty")
    if mode == "commit" and not r.get("commit_sha"):
        f.append("--commit build without recorded commit sha")
    v = r.get("version")
    if not v:
        f.append("no local build version tagged")
    elif v in (r.get("existing_versions") or []):
        f.append(f"version not unique: {v}")
    if not dirty and mode == "dirty":
        f.append("clean tree marked dirty")
    if r.get("built") and dirty and mode == "clean":
        f.append("built despite dirty tree")
    return f


GOOD = {
    "unit_dir": "units/api",
    "tree_dirty": False,
    "deploy_dir_dirty": False,
    "mode": "clean",
    "version": "api-1.2.3+local.1",
    "existing_versions": ["api-1.2.2"],
    "built": True,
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
