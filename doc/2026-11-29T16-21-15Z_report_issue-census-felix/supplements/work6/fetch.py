#!/usr/bin/env python3
import json, subprocess, sys

R = "developing-today/code"
GH = ["/home/hatch/tools/fleet", "gh", "api"]


def api(path):
    out = subprocess.run(GH + [path], capture_output=True, text=True, cwd="/home/hatch")
    if out.returncode != 0:
        return {"_error": out.stderr.strip()[:300]}
    try:
        return json.loads(out.stdout)
    except Exception:
        return {"_error": "bad json: " + out.stdout[:200]}


def show(n):
    iss = api(f"repos/{R}/issues/{n}")
    if "_error" in iss:
        print(f"===== #{n} ERROR {iss['_error']}")
        return
    labels = [l["name"] for l in iss.get("labels", [])]
    print(f"===== #{n} [{iss['state']}] {iss['title']}")
    print(f"labels: {', '.join(labels)}")
    print(
        f"assignees: {[a['login'] for a in iss.get('assignees', [])]} comments={iss['comments']} created={iss['created_at']} updated={iss['updated_at']}"
    )
    body = (iss.get("body") or "").strip()
    print(f"--- body ({len(body)} chars) ---")
    print(body[:3500])
    if len(body) > 3500:
        print("...[body truncated]")
    deps = api(f"repos/{R}/issues/{n}/dependencies/blocked_by")
    if isinstance(deps, list):
        print(f"blocked_by edges: {[(d['number'], d['state']) for d in deps]}")
    elif isinstance(deps, dict) and "_error" not in deps:
        print(f"blocked_by raw: {json.dumps(deps)[:200]}")
    else:
        print(f"blocked_by: ERR {deps.get('_error', '')[:120]}")
    blocking = api(f"repos/{R}/issues/{n}/dependencies/blocking")
    if isinstance(blocking, list) and blocking:
        print(f"blocking edges: {[(d['number'], d['state']) for d in blocking]}")
    coms = api(f"repos/{R}/issues/{n}/comments?per_page=100")
    if isinstance(coms, list):
        print(f"--- comments: {len(coms)} ---")
        for c in coms:
            b = (c.get("body") or "").replace("\n", " ").strip()
            print(f"[{c['created_at'][:10]} {c['user']['login']}] {b[:500]}")
    else:
        print(f"comments ERR: {coms.get('_error', '')[:120]}")
    print()


for n in sys.argv[1:]:
    show(int(n))
