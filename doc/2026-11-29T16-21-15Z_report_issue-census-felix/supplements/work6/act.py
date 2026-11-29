#!/usr/bin/env python3
"""Census actions via fleet gh api. Usage:
act.py labels <n> add=<csv> remove=<csv>
act.py block <n> <blocker_n>          (add blocked_by edge via GraphQL addBlockedBy)
act.py comment <n> <file>             (post comment from file)
act.py close <n>                      (REST PATCH close completed)
act.py state <n>                      (print state of an issue)
"""

import json, subprocess, sys, urllib.parse

R = "developing-today/code"
GH = ["/home/hatch/tools/fleet", "gh", "api"]


def api(args, inp=None):
    out = subprocess.run(
        GH + args, input=inp, capture_output=True, text=True, cwd="/home/hatch"
    )
    if out.returncode != 0:
        print("ERR", out.stderr.strip()[:400] or out.stdout.strip()[:400])
        sys.exit(1)
    return out.stdout


def node_id(n):
    out = api([f"repos/{R}/issues/{n}", "--jq", ".node_id"])
    return out.strip()


def main():
    cmd = sys.argv[1]
    if cmd == "labels":
        n = sys.argv[2]
        add, rem = [], []
        for a in sys.argv[3:]:
            k, v = a.split("=", 1)
            (add if k == "add" else rem).extend([x for x in v.split(",") if x])
        if add:
            body = json.dumps({"labels": add})
            api(
                [f"repos/{R}/issues/{n}/labels", "-X", "POST", "--input", "-"], inp=body
            )
            print(f"#{n} added {add}")
        for lab in rem:
            api([f"repos/{R}/issues/{n}/labels/{lab}", "-X", "DELETE"])
            print(f"#{n} removed {lab}")
    elif cmd == "block":
        n, b = sys.argv[2], sys.argv[3]
        q = {
            "query": "mutation($a:ID!,$b:ID!){addBlockedBy(input:{issueId:$a,blockingIssueId:$b}){issue{number}}}",
            "variables": {"a": node_id(n), "b": node_id(b)},
        }
        out = api(["graphql", "--input", "-"], inp=json.dumps(q))
        print(f"#{n} blocked_by #{b}: {out.strip()[:200]}")
    elif cmd == "comment":
        n, f = sys.argv[2], sys.argv[3]
        body = json.dumps({"body": open(f).read()})
        out = api(
            [f"repos/{R}/issues/{n}/comments", "-X", "POST", "--input", "-"], inp=body
        )
        d = json.loads(out)
        print(f"#{n} comment {d.get('id')} {d.get('html_url')}")
    elif cmd == "close":
        n = sys.argv[2]
        api(
            [
                f"repos/{R}/issues/{n}",
                "-X",
                "PATCH",
                "-f",
                "state=closed",
                "-f",
                "state_reason=completed",
            ]
        )
        print(f"#{n} CLOSED")
    elif cmd == "state":
        out = api(
            [f"repos/{R}/issues/{sys.argv[2]}", "--jq", '"\\(.state) \\(.title)"']
        )
        print(out.strip())


main()
