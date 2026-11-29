#!/usr/bin/env python3
import json, os, re, sys

BASE = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/work-code-4"
)
DIR = f"{BASE}/issues"
GROUP = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group-code-4.jsonl"
)
order = []
with open(GROUP) as f:
    for line in f:
        line = line.strip()
        if line:
            order.append(json.loads(line)["number"])

lo, hi = int(sys.argv[1]), int(sys.argv[2])
for n in order[lo:hi]:
    d = json.load(open(f"{DIR}/{n}.json"))
    iss = d["issue"]
    body = iss.get("body") or ""
    print(f"\n===== #{n} {iss['title'][:110]}")
    print("BODY-HEAD:", re.sub(r"\s+", " ", body[:600]))
    for c in d["comments"][-2:]:
        print(
            f"LASTC {c['created_at']} {c['user']['login']}:",
            re.sub(r"\s+", " ", (c.get("body") or ""))[:380],
        )
