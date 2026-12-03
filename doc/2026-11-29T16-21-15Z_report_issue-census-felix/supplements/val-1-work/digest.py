import json, re, os

W = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29"
)
OUT = os.path.join(W, "val-1-work")
data = json.load(open(os.path.join(W, "code-1-data.json")))
group = [json.loads(l) for l in open(os.path.join(W, "group-code-1.jsonl"))]
nums = [g["number"] for g in group]
# census decisions merged
dec = {}
for i in range(1, 13):
    p = os.path.join(W, f"decisions-{i}.json")
    if os.path.exists(p):
        for k, v in json.load(open(p)).items():
            dec[int(k)] = v


def labels(iss):
    return [l["name"] for l in iss["labels"]]


os.makedirs(os.path.join(OUT, "digest"), exist_ok=True)
B = 12
for bi in range(0, len(nums), B):
    batch = nums[bi : bi + B]
    lines = []
    for n in batch:
        e = data[str(n)]
        iss = e["issue"]
        cs = e["comments"]
        lines.append(f"===== #{n} =====")
        lines.append(f"TITLE: {iss['title']}")
        lines.append(f"LABELS@fetch: {', '.join(labels(iss))}")
        lines.append(f"UPDATED@fetch: {iss['updated_at']}  COMMENTS: {len(cs)}")
        lines.append(f"BLOCKED_BY: {[b['number'] for b in e['blocked_by']]}")
        body = (iss.get("body") or "").strip()
        lines.append(f"BODY ({len(body)} ch): {body[:1500]}")
        for c in cs:
            au = c["user"]["login"]
            cb = (c.get("body") or "").replace("\n", " ")
            tag = ""
            if au == "dezren39" and re.search(
                r"priorit|critical|expedite|next-up", cb, re.I
            ):
                tag = " <<DREWRY-PRIORITY"
            if cb.startswith("Census 2026-11-29"):
                tag = " <<CENSUS"
            lines.append(f"  [{au} {c['created_at'][:10]}]{tag}: {cb[:400]}")
        d = dec.get(n)
        if d:
            lines.append(
                f"CENSUS-DECISION: add={d.get('add')} remove={d.get('remove')} edges={d.get('edges')} close={d.get('close')}"
            )
        lines.append("")
    open(os.path.join(OUT, "digest", f"d{bi // B:02d}.txt"), "w").write(
        "\n".join(lines)
    )
print(
    "batches:",
    (len(nums) + B - 1) // B,
    "issues:",
    len(nums),
    "decisions found:",
    len(dec),
)
