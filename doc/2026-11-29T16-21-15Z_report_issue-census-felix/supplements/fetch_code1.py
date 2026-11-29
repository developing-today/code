#!/usr/bin/env python3
import json, subprocess, sys, os
from concurrent.futures import ThreadPoolExecutor

FLEET = os.path.expanduser("~/tools/fleet")
GROUP = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group-code-1.jsonl"
)
OUT = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/code-1-data.json"
)
REPO = "developing-today/code"


def gh(path):
    r = subprocess.run(
        [FLEET, "gh", "api", path],
        capture_output=True,
        text=True,
        timeout=120,
        cwd=os.path.expanduser("~"),
    )
    if r.returncode != 0:
        return {"_error": (r.stderr or r.stdout)[:300]}
    try:
        return json.loads(r.stdout)
    except Exception:
        return {"_error": "bad json: " + r.stdout[:200]}


def fetch(num):
    issue = gh(f"repos/{REPO}/issues/{num}")
    comments = gh(f"repos/{REPO}/issues/{num}/comments?per_page=100")
    blocked = gh(f"repos/{REPO}/issues/{num}/dependencies/blocked_by")
    return num, {"issue": issue, "comments": comments, "blocked_by": blocked}


nums = []
with open(GROUP) as f:
    for line in f:
        line = line.strip()
        if line:
            nums.append(json.loads(line)["number"])
print(f"{len(nums)} issues", flush=True)

data = {}
if os.path.exists(OUT):
    with open(OUT) as f:
        data = json.load(f)
todo = [n for n in nums if str(n) not in data]
print(f"{len(todo)} to fetch", flush=True)

done = 0
with ThreadPoolExecutor(max_workers=12) as ex:
    for num, rec in ex.map(fetch, todo):
        data[str(num)] = rec
        done += 1
        if done % 20 == 0:
            print(f"{done}/{len(todo)}", flush=True)
            with open(OUT, "w") as f:
                json.dump(data, f)
with open(OUT, "w") as f:
    json.dump(data, f)
print("DONE", len(data), flush=True)
