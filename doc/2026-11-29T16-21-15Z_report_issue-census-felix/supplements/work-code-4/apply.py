#!/usr/bin/env python3
import json, os, subprocess, sys, time, urllib.parse
from concurrent.futures import ThreadPoolExecutor

BASE = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/work-code-4"
)
GROUP = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group-code-4.jsonl"
)
REPO = "repos/developing-today/code"

order = []
with open(GROUP) as f:
    for line in f:
        line = line.strip()
        if line:
            order.append(json.loads(line)["number"])
decisions = json.load(open(f"{BASE}/decisions.json"))
results = {}
if os.path.exists(f"{BASE}/results.json"):
    results = json.load(open(f"{BASE}/results.json"))


def gh(args, inp=None):
    for attempt in range(3):
        r = subprocess.run(
            ["/home/hatch/tools/fleet", "gh", "api"] + args,
            input=inp,
            capture_output=True,
            text=True,
            timeout=180,
            cwd="/home/hatch",
        )
        if r.returncode == 0:
            try:
                return True, json.loads(r.stdout) if r.stdout.strip() else {}
            except Exception:
                return True, {"_raw": r.stdout[:200]}
        time.sleep(3 * (attempt + 1))
    return False, {"error": (r.stderr or r.stdout)[:300]}


def payload(obj):
    p = f"/tmp-payload-{os.getpid()}-{abs(hash(json.dumps(obj))) % 99999}.json"
    path = os.path.expanduser(
        f"~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/work-code-4/{p}"
    )
    with open(path, "w") as f:
        json.dump(obj, f)
    return path


def apply_one(n):
    if str(n) in results and results[str(n)].get("comment_posted"):
        return n, "already done"
    dec = decisions[str(n)]
    ok, iss = gh([f"{REPO}/issues/{n}"])
    if not ok:
        return n, f"GET failed: {iss}"
    labels = [l["name"] for l in iss["labels"]]
    rec = {
        "state": iss["state"],
        "label_adds": [],
        "label_removes": [],
        "edges": {},
        "comment_posted": False,
    }
    if iss["state"] != "open":
        rec["note"] = "issue no longer open; skipped"
        results[str(n)] = rec
        return n, "not open"
    # idempotency: skip if my census comment already exists
    okc, comments = gh([f"{REPO}/issues/{n}/comments?per_page=100"])
    if okc and isinstance(comments, list):
        if any(
            (c.get("body") or "").startswith("Census 2026-11-29 (Felix):")
            for c in comments
        ):
            rec["comment_posted"] = True
            rec["note"] = "census comment already present"
            results[str(n)] = rec
            return n, "already commented"
    # labels
    adds = [l for l in dec["add"] if l not in labels]
    if adds:
        p = payload({"labels": adds})
        ok2, _ = gh([f"{REPO}/issues/{n}/labels", "-X", "POST", "--input", p])
        if ok2:
            rec["label_adds"] = adds
        else:
            rec["label_add_error"] = True
    for l in dec["remove"]:
        if l in labels:
            ok2, _ = gh(
                [
                    f"{REPO}/issues/{n}/labels/{urllib.parse.quote(l, safe='')}",
                    "-X",
                    "DELETE",
                ]
            )
            if ok2:
                rec["label_removes"].append(l)
    # edges
    failed_edges = []
    for t in dec["edges"]:
        tid = dec["edge_ids"].get(str(t))
        if not tid or not dec["issue_id"]:
            rec["edges"][str(t)] = "no-id"
            failed_edges.append(t)
            continue
        p = payload({"issue_id": tid})
        ok2, resp = gh(
            [f"{REPO}/issues/{n}/dependencies/blocked_by", "-X", "POST", "--input", p]
        )
        rec["edges"][str(t)] = "ok" if ok2 else f"failed: {resp.get('error', resp)}"
        if not ok2:
            failed_edges.append(t)
    # comment
    body = open(f"{BASE}/comments/{n}.md").read()
    for t in failed_edges:
        body = body.replace(
            f"added native blocked_by edge to #{t} —",
            f"attempted native blocked_by edge to #{t} — the dependencies API refused it, so the gate remains recorded in prose only —",
        )
    p = payload({"body": body})
    ok2, resp = gh([f"{REPO}/issues/{n}/comments", "-X", "POST", "--input", p])
    rec["comment_posted"] = bool(ok2)
    if not ok2:
        rec["comment_error"] = str(resp)[:200]
    results[str(n)] = rec
    return (
        n,
        f"adds={rec['label_adds']} removes={rec['label_removes']} edges={rec['edges']} comment={rec['comment_posted']}",
    )


todo = [int(x) for x in sys.argv[1:]] if len(sys.argv) > 1 else order
done = 0
with ThreadPoolExecutor(max_workers=4) as ex:
    for n, msg in ex.map(apply_one, todo):
        done += 1
        print(f"[{done}/{len(todo)}] #{n}: {msg}", flush=True)
        with open(f"{BASE}/results.json", "w") as f:
            json.dump(results, f, indent=1)
print("APPLY DONE")
