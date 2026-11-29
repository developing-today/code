#!/usr/bin/env python3
import json, os, sys

DATA = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/code-1-data.json"
)
GROUP = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group-code-1.jsonl"
)

nums = [json.loads(l)["number"] for l in open(GROUP) if l.strip()]
data = json.load(open(DATA))
lo, hi = int(sys.argv[1]), int(sys.argv[2])  # index range into nums
for n in nums[lo:hi]:
    rec = data.get(str(n))
    print("=" * 100)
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
    print(
        f"assignees: {[a['login'] for a in iss.get('assignees', [])]} created {iss['created_at']} updated {iss['updated_at']}"
    )
    body = (iss.get("body") or "").strip()
    print(f"--- body ({len(body)} chars) ---")
    print(body[:3000])
    bb = rec["blocked_by"]
    if isinstance(bb, list):
        print(f"blocked_by edges: {[b.get('number') for b in bb]}")
    else:
        print(f"blocked_by: {str(bb)[:200]}")
    comments = rec["comments"]
    if isinstance(comments, list):
        print(f"--- {len(comments)} comments ---")
        for c in comments:
            cb = (c.get("body") or "").strip().replace("\n", " ")
            print(f"  [{c['user']['login']} {c['created_at']}] {cb[:600]}")
    else:
        print(f"comments: {str(comments)[:200]}")
