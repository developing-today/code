#!/usr/bin/env python3
"""CODE-6R census apply: label fixes, blocked_by edges, census comment, progress log.
Usage: apply.py <specfile.py> [only_issue ...]
Spec module defines ITEMS = { number: {"add": [...], "remove": [...], "edges": [blocker,...], "comment": "..."} }
"""

import json, subprocess, sys, os, urllib.parse

REPO = "developing-today/code"
HERE = os.path.dirname(os.path.abspath(__file__))
PROGRESS = os.path.join(HERE, "..", "group-code-6r-progress.jsonl")
FLEET = os.path.expanduser("~/tools/fleet")


def gh(*args, inp=None):
    r = subprocess.run(
        [FLEET, "gh", "api", *args],
        input=inp,
        capture_output=True,
        text=True,
        cwd=os.path.expanduser("~"),
    )
    return r


def node_id(n):
    r = gh(f"repos/{REPO}/issues/{n}", "--jq", ".node_id")
    return r.stdout.strip()


def add_edge(n, blocker):
    q = "mutation($a:ID!,$b:ID!){addBlockedBy(input:{issueId:$a,blockingIssueId:$b}){issue{number}}}"
    body = json.dumps(
        {"query": q, "variables": {"a": node_id(n), "b": node_id(blocker)}}
    )
    r = gh("graphql", "--input", "-", inp=body)
    ok = '"addBlockedBy"' in r.stdout
    return ok, (r.stdout + r.stderr)[:200]


def main():
    spec = {}
    exec(open(sys.argv[1]).read(), spec)
    items = spec["ITEMS"]
    only = [int(x) for x in sys.argv[2:]]
    done = set()
    if os.path.exists(PROGRESS):
        for line in open(PROGRESS):
            try:
                done.add(json.loads(line)["number"])
            except Exception:
                pass
    for n, it in items.items():
        if only and n not in only:
            continue
        if n in done:
            print(n, "already in progress log, skip")
            continue
        rec = {
            "number": n,
            "add": it.get("add", []),
            "remove": it.get("remove", []),
            "edges": it.get("edges", []),
        }
        for lab in it.get("add", []):
            body = json.dumps({"labels": [lab]})
            r = gh(f"repos/{REPO}/issues/{n}/labels", "--input", "-", inp=body)
            rec.setdefault("label_add_results", []).append((lab, r.returncode))
        for lab in it.get("remove", []):
            enc = urllib.parse.quote(lab, safe="")
            r = gh(f"repos/{REPO}/issues/{n}/labels/{enc}", "-X", "DELETE")
            rec.setdefault("label_remove_results", []).append((lab, r.returncode))
        for b in it.get("edges", []):
            ok, msg = add_edge(n, b)
            rec.setdefault("edge_results", []).append((b, ok, msg if not ok else ""))
        cpath = os.path.join(HERE, "comments", f"{n}.txt")
        os.makedirs(os.path.dirname(cpath), exist_ok=True)
        with open(cpath, "w") as f:
            f.write(it["comment"])
        r = gh(f"repos/{REPO}/issues/{n}/comments", "-F", f"body=@{cpath}")
        rec["comment_posted"] = r.returncode == 0 and '"id"' in r.stdout
        if not rec["comment_posted"]:
            rec["comment_error"] = (r.stdout + r.stderr)[:300]
        with open(PROGRESS, "a") as f:
            f.write(json.dumps(rec) + "\n")
        print(
            n,
            "comment_posted=",
            rec["comment_posted"],
            "adds=",
            rec.get("label_add_results"),
            "rems=",
            rec.get("label_remove_results"),
            "edges=",
            rec.get("edge_results"),
        )
        sys.stdout.flush()


if __name__ == "__main__":
    main()
