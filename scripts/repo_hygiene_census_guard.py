#!/usr/bin/env python3
"""Guard for #3205: per-repo hygiene census completeness.

Every repo needs a rewrite verdict; junk classes need a verdict; fork
upstream history must not be counted as own junk; census must be fresh;
large repos need a per-repo note issue.
"""

import json, sys

VERDICTS = {"keep", "rewrite", "archive", "delete-junk", "no-action"}


def evaluate(cfg):
    f = []
    if cfg.get("census_age_days", 999) > cfg.get("max_age_days", 90):
        f.append("census-stale")
    seen = set()
    for r in cfg.get("repos", []):
        name = r.get("name", "?")
        if name in seen:
            f.append(f"duplicate-repo:{name}")
        seen.add(name)
        if r.get("verdict") not in VERDICTS:
            f.append(f"missing-verdict:{name}")
        if r.get("junk_classes") and r.get("verdict") in (None, "no-action"):
            f.append(f"junk-without-action:{name}")
        if r.get("is_fork") and r.get("counts_upstream_as_junk"):
            f.append(f"fork-upstream-counted-as-junk:{name}")
        if r.get("fresh_clone_mb", 0) > cfg.get("large_mb", 500) and not r.get(
            "note_issue"
        ):
            f.append(f"large-repo-without-note:{name}")
        if r.get("commits") is None:
            f.append(f"commit-count-unmeasured:{name}")
    if cfg.get("expected_repos") is not None and len(seen) < cfg["expected_repos"]:
        f.append("census-incomplete")
    return sorted(set(f))


def main():
    if "--self-check" in sys.argv or len(sys.argv) == 1:
        ok = {
            "census_age_days": 3,
            "expected_repos": 1,
            "repos": [
                {
                    "name": "code",
                    "commits": 10,
                    "verdict": "keep",
                    "fresh_clone_mb": 100,
                }
            ],
        }
        assert evaluate(ok) == [], evaluate(ok)
        print("repo_hygiene_census_guard self-check ok")
        return 0
    print(json.dumps(evaluate(json.load(sys.stdin))))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
