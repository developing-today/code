#!/usr/bin/env python3
import json, subprocess, sys, os
from concurrent.futures import ThreadPoolExecutor

R = "developing-today/code"
GH = ["/home/hatch/tools/fleet", "gh", "api"]
OUT = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/work6r/live"
)
os.makedirs(OUT, exist_ok=True)


def api(path):
    out = subprocess.run(
        GH + [path], capture_output=True, text=True, cwd="/home/hatch", timeout=180
    )
    if out.returncode != 0:
        return {"_error": (out.stderr or out.stdout).strip()[:300]}
    try:
        return json.loads(out.stdout)
    except Exception:
        return {"_error": "bad json"}


def fetch(n):
    p = os.path.join(OUT, f"{n}.json")
    if os.path.exists(p):
        return n, "cached"
    iss = api(f"repos/{R}/issues/{n}")
    if "_error" in iss:
        return n, f"ERR issue {iss['_error']}"
    coms = api(f"repos/{R}/issues/{n}/comments?per_page=100")
    felix_census = False
    cen = False
    if isinstance(coms, list):
        for c in coms:
            b = c.get("body") or ""
            if b.startswith("Census 2026-11-29 (Felix):"):
                felix_census = True
            if "Census 2026-11-29" in b[:80]:
                cen = True
    deps = api(f"repos/{R}/issues/{n}/dependencies/blocked_by")
    blocked_by = []
    if isinstance(deps, list):
        blocked_by = [{"number": d["number"], "state": d["state"]} for d in deps]
    data = {
        "number": n,
        "state": iss["state"],
        "title": iss["title"],
        "labels": [l["name"] for l in iss.get("labels", [])],
        "comments_count": iss["comments"],
        "felix_census": felix_census,
        "any_census_today": cen,
        "blocked_by": blocked_by,
        "updated_at": iss["updated_at"],
    }
    with open(p, "w") as f:
        json.dump(data, f)
    return (
        n,
        f"ok felix={felix_census} cen={cen} labels={len(data['labels'])} blocked_by={blocked_by}",
    )


nums = [int(x) for x in sys.argv[1:]]
with ThreadPoolExecutor(max_workers=4) as ex:
    for n, msg in ex.map(fetch, nums):
        print(n, msg, flush=True)
