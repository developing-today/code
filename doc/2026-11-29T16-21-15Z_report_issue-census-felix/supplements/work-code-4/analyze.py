#!/usr/bin/env python3
import json, os, re, glob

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

rows = []
for n in order:
    p = f"{DIR}/{n}.json"
    if not os.path.exists(p):
        rows.append({"number": n, "missing": True})
        continue
    d = json.load(open(p))
    iss = d["issue"]
    if "_error" in iss:
        rows.append({"number": n, "error": iss["_error"]})
        continue
    labels = [l["name"] for l in iss["labels"]]
    prios = [l for l in labels if l.startswith("priority/")]
    kinds = [l for l in labels if l.startswith("kind/")]
    statuses = [l for l in labels if l.startswith("status")]
    body = iss.get("body") or ""
    comments = d["comments"]
    ctext = "\n".join((c.get("body") or "") for c in comments)
    bb = d["blocked_by"]
    bb_nums = [x.get("number") for x in bb] if isinstance(bb, list) else bb
    named = set()
    for m in re.finditer(
        r"(?:[Bb]locked by|[Dd]epends on|[Bb]locker[:\s]*|prerequisite[s]?[^#\n]*|gated on|after|requires)\s*#(\d{3,5})",
        body + "\n" + ctext,
    ):
        named.add(int(m.group(1)))
    last = comments[-1] if comments else None
    rows.append(
        {
            "number": n,
            "title": iss["title"],
            "state": iss["state"],
            "labels": labels,
            "prios": prios,
            "kinds": kinds,
            "statuses": statuses,
            "body_len": len(body),
            "n_comments": len(comments),
            "blocked_by": bb_nums,
            "named_blockers": sorted(named),
            "last_comment": (last["created_at"], last["user"]["login"])
            if last
            else None,
            "has_acceptance": bool(
                re.search(
                    r"acceptance|Acceptance criteria|Done when|Definition of done", body
                )
            ),
            "has_files": bool(
                re.search(r"(pkgs/|src/|pm-stack/|\.rs|\.ts|\.sh)", body)
            ),
        }
    )

with open(f"{BASE}/analysis.json", "w") as f:
    json.dump(rows, f, indent=1)
for r in rows:
    if r.get("missing") or r.get("error"):
        print(r["number"], "MISSING/ERROR", r.get("error", ""))
        continue
    print(
        f"#{r['number']} prio={r['prios']} kind={r['kinds']} status={r['statuses']} bb={r['blocked_by']} named={r['named_blockers']} body={r['body_len']} comments={r['n_comments']} acc={r['has_acceptance']} files={r['has_files']}"
    )
