#!/usr/bin/env python3
"""Apply census decisions from decisions.jsonl via fleet gh api only.
Decision: {n, set_priority, add_labels:[], remove_labels:[], add_blocked_by:[numbers], comment, close}
set_priority: ensure exactly this priority/* label (add if missing, remove other priority/*).
Idempotent via applied.txt. Live label state is re-read per issue before changes.
"""

import json, subprocess, sys, os, time
from urllib.parse import quote

W = os.path.dirname(os.path.abspath(__file__))
FLEET = os.path.expanduser("~/tools/fleet")
REPO = "developing-today/code"
DONE_FILE = os.path.join(W, "applied.txt")
LOG = os.path.join(W, "apply.log")


def api(method, path, payload=None):
    cmd = [FLEET, "gh", "api", path]
    if method != "GET":
        cmd += ["-X", method]
    if payload is not None:
        fn = os.path.join(W, "payload.json")
        with open(fn, "w") as f:
            json.dump(payload, f)
        cmd += ["--input", fn]
    r = subprocess.run(
        cmd, capture_output=True, text=True, cwd=os.path.expanduser("~"), timeout=120
    )
    return r.returncode, r.stdout.strip(), r.stderr.strip()


def log(msg):
    with open(LOG, "a") as f:
        f.write(msg + "\n")
    print(msg, flush=True)


_id_cache = {}
try:
    for it in json.load(open(os.path.join(W, "all-open.json"))):
        _id_cache[it["number"]] = it["id"]
except Exception:
    pass


def issue_id(num):
    if num in _id_cache:
        return _id_cache[num]
    rc, out, err = api("GET", f"repos/{REPO}/issues/{num}")
    if rc != 0:
        raise RuntimeError(f"GET issue {num} failed: {err}")
    _id_cache[num] = json.loads(out)["id"]
    return _id_cache[num]


def apply_one(d):
    n = d["n"]
    rc, out, err = api("GET", f"repos/{REPO}/issues/{n}")
    if rc != 0:
        log(f"#{n} GET failed rc={rc} {err[:120]}")
        return False
    cur = {l["name"] for l in json.loads(out)["labels"]}
    adds = list(d.get("add_labels") or [])
    removes = list(d.get("remove_labels") or [])
    sp = d.get("set_priority")
    if sp:
        if sp not in cur:
            adds.append(sp)
        removes += [l for l in cur if l.startswith("priority/") and l != sp]
    adds = [a for a in adds if a not in cur]
    removes = [r for r in removes if r in cur]
    if adds:
        rc, out, err = api("POST", f"repos/{REPO}/issues/{n}/labels", {"labels": adds})
        log(f"#{n} add_labels {adds} rc={rc} {err[:120]}")
        if rc != 0:
            return False
    for lab in removes:
        rc, out, err = api(
            "DELETE", f"repos/{REPO}/issues/{n}/labels/{quote(lab, safe='')}"
        )
        log(f"#{n} remove_label {lab} rc={rc} {err[:120]}")
    for b in d.get("add_blocked_by", []):
        bid = issue_id(b)
        rc, out, err = api(
            "POST",
            f"repos/{REPO}/issues/{n}/dependencies/blocked_by",
            {"issue_id": bid},
        )
        log(f"#{n} add_blocked_by {b} (id {bid}) rc={rc} {err[:160]}")
    if d.get("comment"):
        rc, out, err = api(
            "POST", f"repos/{REPO}/issues/{n}/comments", {"body": d["comment"]}
        )
        log(f"#{n} comment rc={rc} {err[:160]}")
        if rc != 0:
            return False
    if d.get("close"):
        rc, out, err = api(
            "PATCH",
            f"repos/{REPO}/issues/{n}",
            {"state": "closed", "state_reason": "completed"},
        )
        log(f"#{n} CLOSE rc={rc} {err[:160]}")
        if rc != 0:
            return False
    return True


def main():
    only = None
    if "--only" in sys.argv:
        only = {int(x) for x in sys.argv[sys.argv.index("--only") + 1].split(",")}
    done = set()
    if os.path.exists(DONE_FILE):
        done = {int(x) for x in open(DONE_FILE).read().split()}
    for line in open(os.path.join(W, "decisions.jsonl")):
        line = line.strip()
        if not line:
            continue
        d = json.loads(line)
        n = d["n"]
        if only and n not in only:
            continue
        if n in done:
            continue
        ok = apply_one(d)
        if ok:
            with open(DONE_FILE, "a") as f:
                f.write(f"{n}\n")
            done.add(n)
        else:
            log(f"#{n} FAILED — will retry on rerun")
        time.sleep(0.3)


if __name__ == "__main__":
    main()
