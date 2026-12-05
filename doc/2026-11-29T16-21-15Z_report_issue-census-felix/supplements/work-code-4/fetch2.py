#!/usr/bin/env python3
import json, subprocess, os, time
from concurrent.futures import ThreadPoolExecutor

BASE = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/work-code-4"
)
GROUP = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group-code-4.jsonl"
)
DIR = f"{BASE}/issues"
os.makedirs(DIR, exist_ok=True)


def gh(path):
    for attempt in range(3):
        r = subprocess.run(
            ["/home/hatch/tools/fleet", "gh", "api", path],
            capture_output=True,
            text=True,
            timeout=180,
            cwd="/home/hatch",
        )
        if r.returncode == 0:
            try:
                return json.loads(r.stdout)
            except Exception:
                return {"_raw": r.stdout}
        time.sleep(3 * (attempt + 1))
    return {"_error": (r.stderr or r.stdout)[:300]}


def one(n):
    out = f"{DIR}/{n}.json"
    if os.path.exists(out):
        return n
    iss = gh(f"repos/developing-today/code/issues/{n}")
    comments = gh(f"repos/developing-today/code/issues/{n}/comments?per_page=100")
    deps = gh(f"repos/developing-today/code/issues/{n}/dependencies/blocked_by")
    rec = {
        "issue": iss,
        "comments": comments if isinstance(comments, list) else [],
        "blocked_by": deps,
    }
    with open(out + ".tmp", "w") as f:
        json.dump(rec, f)
    os.rename(out + ".tmp", out)
    return n


nums = []
with open(GROUP) as f:
    for line in f:
        line = line.strip()
        if line:
            nums.append(json.loads(line)["number"])

done = 0
with ThreadPoolExecutor(max_workers=6) as ex:
    for n in ex.map(one, nums):
        done += 1
        if done % 10 == 0:
            print(f"{done}/{len(nums)}", flush=True)
print("DONE", done)
