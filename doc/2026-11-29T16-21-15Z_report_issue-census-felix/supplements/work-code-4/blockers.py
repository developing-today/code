#!/usr/bin/env python3
import json, subprocess, os, time, glob, re
from concurrent.futures import ThreadPoolExecutor

BASE = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/work-code-4"
)
GROUP = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group-code-4.jsonl"
)
group = set()
with open(GROUP) as f:
    for line in f:
        line = line.strip()
        if line:
            group.add(json.loads(line)["number"])

targets = set()
for p in glob.glob(f"{BASE}/issues/*.json"):
    d = json.load(open(p))
    bb = d["blocked_by"]
    if isinstance(bb, list):
        for x in bb:
            if x.get("number"):
                targets.add(x["number"])
    text = (
        (d["issue"].get("body") or "")
        + "\n"
        + "\n".join((c.get("body") or "") for c in d["comments"])
    )
    for m in re.finditer(r"#(\d{3,5})", text):
        targets.add(int(m.group(1)))
targets -= group
# keep only plausible issue numbers in this repo's range
targets = {t for t in targets if 100 <= t <= 20000}


def gh(n):
    for attempt in range(3):
        r = subprocess.run(
            [
                "/home/hatch/tools/fleet",
                "gh",
                "api",
                f"repos/developing-today/code/issues/{n}",
            ],
            capture_output=True,
            text=True,
            timeout=180,
            cwd="/home/hatch",
        )
        if r.returncode == 0:
            d = json.loads(r.stdout)
            return n, {
                "state": d["state"],
                "is_pr": "pull_request" in d,
                "id": d["id"],
                "title": d["title"][:80],
                "merged_at": (d.get("pull_request") or {}).get("merged_at"),
            }
        time.sleep(3 * (attempt + 1))
    return n, {"state": "ERROR"}


out = {}
known = f"{BASE}/blocker_states_known.json"
if os.path.exists(known):
    kj = json.load(open(known))
    for k, v in kj.items():
        out[k] = {
            "state": v["state"],
            "is_pr": v.get("is_pr", False),
            "title": v.get("note", ""),
            "merged_at": v.get("merged_at"),
        }
sf = f"{BASE}/blocker_states.json"
if os.path.exists(sf):
    out.update(json.load(open(sf)))
todo = [n for n in sorted(targets) if str(n) not in out]
print("todo", len(todo), flush=True)
with ThreadPoolExecutor(max_workers=4) as ex:
    for n, rec in ex.map(gh, todo):
        out[str(n)] = rec
with open(sf, "w") as f:
    json.dump(out, f, indent=1)
print("DONE", len(out))
