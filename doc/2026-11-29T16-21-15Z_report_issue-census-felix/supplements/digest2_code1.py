#!/usr/bin/env python3
import json, os, sys, re

DATA = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/code-1-data.json"
)
GROUP = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group-code-1.jsonl"
)

nums = [json.loads(l)["number"] for l in open(GROUP) if l.strip()]
data = json.load(open(DATA))
lo, hi = int(sys.argv[1]), int(sys.argv[2])
KEYS = [
    "MERGED",
    "merged",
    "CLOSED",
    "closed",
    "slice landed",
    "SLICE LANDED",
    "parked",
    "claimed",
    "stand-down",
    "stood down",
    "verdict",
    "Verdict",
    "DONE",
    "done",
    "released",
    "blocked",
    "Blocked",
    "wake",
    "complete",
    "Complete",
]
for n in nums[lo:hi]:
    rec = data.get(str(n))
    print("=" * 90)
    if not rec:
        print(f"#{n} NOT FETCHED")
        continue
    iss = rec["issue"]
    if "_error" in iss:
        print(f"#{n} ISSUE FETCH ERROR: {iss['_error']}")
        continue
    labels = [l["name"] for l in iss.get("labels", [])]
    print(f"#{n} [{iss['state']}] {iss['title']}")
    print(f"labels: {labels}")
    body = (iss.get("body") or "").strip()
    # strip pm-metadata block
    body = re.sub(
        r"<!-- pm-metadata:start -->.*?<!-- pm-metadata:end -->", "", body, flags=re.S
    ).strip()
    print(f"--- body ({len(body)} chars) ---")
    print(body[:1800])
    bb = rec["blocked_by"]
    if isinstance(bb, list):
        print(f"blocked_by edges: {[b.get('number') for b in bb]}")
    else:
        print(f"blocked_by: {str(bb)[:150]}")
    comments = rec["comments"]
    if isinstance(comments, list):
        print(f"--- {len(comments)} comments (key lines) ---")
        for c in comments:
            cb = (c.get("body") or "").strip().replace("\n", " ")
            hits = [k for k in KEYS if k in cb]
            tag = ",".join(sorted(set(hits))[:3])
            print(
                f"  [{c['user']['login'][:18]} {c['created_at'][5:16]}|{tag}] {cb[:280]}"
            )
    else:
        print(f"comments: {str(comments)[:150]}")
