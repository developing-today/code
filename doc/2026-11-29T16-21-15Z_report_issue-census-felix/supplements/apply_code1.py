#!/usr/bin/env python3
"""Apply census CODE-1 decisions via fleet gh only. Resumable via apply-state.json."""

import subprocess, json, glob, os, sys, time, urllib.parse

BASE = os.path.dirname(os.path.abspath(__file__))
FLEET = "/home/hatch/tools/fleet"
REPO = "developing-today/code"
STATE_F = os.path.join(BASE, "apply-state.json")
LOG_F = os.path.join(BASE, "apply-log.jsonl")

group = [
    json.loads(l)["number"]
    for l in open(os.path.join(BASE, "group-code-1.jsonl"))
    if l.strip()
]
dec = {}
for f in sorted(glob.glob(os.path.join(BASE, "decisions-*.json"))):
    dec.update(json.load(open(f)))
state = json.load(open(STATE_F)) if os.path.exists(STATE_F) else {}
logf = open(LOG_F, "a")
id_cache = {}


def save_state():
    json.dump(state, open(STATE_F, "w"), indent=1)


def gh(method, path, payload=None):
    cmd = [FLEET, "gh", "api", path]
    if method != "GET":
        cmd += ["-X", method]
    tmp = None
    if payload is not None:
        tmp = f"/tmp/census-payload-{os.getpid()}.json"
        with open(tmp, "w") as fh:
            json.dump(payload, fh)
        cmd += ["--input", tmp]
    try:
        r = subprocess.run(
            cmd, capture_output=True, text=True, timeout=240, cwd="/home/hatch"
        )
        return r.returncode, r.stdout.strip(), r.stderr.strip()
    except subprocess.TimeoutExpired:
        return -1, "", "TIMEOUT"


def log(n, step, ok, detail=""):
    rec = {
        "issue": n,
        "step": step,
        "ok": ok,
        "detail": detail[:300],
        "ts": time.strftime("%H:%M:%S"),
    }
    logf.write(json.dumps(rec) + "\n")
    logf.flush()
    print(rec, flush=True)


def blocker_id(num):
    if num not in id_cache:
        rc, out, err = gh("GET", f"repos/{REPO}/issues/{num}")
        if rc == 0:
            id_cache[num] = json.loads(out)["id"]
        else:
            id_cache[num] = None
            log(num, "resolve_id", False, err or out)
    return id_cache[num]


only = sys.argv[1:]  # optional: restrict to specific issue numbers
for n in group:
    if only and str(n) not in only:
        continue
    d = dec[str(n)]
    st = state.setdefault(str(n), {})
    # 1. label adds
    if d.get("add") and not st.get("labels_add"):
        rc, out, err = gh(
            "POST", f"repos/{REPO}/issues/{n}/labels", {"labels": d["add"]}
        )
        ok = rc == 0
        st["labels_add"] = ok
        log(n, "labels_add", ok, err if not ok else ",".join(d["add"]))
        save_state()
        time.sleep(1)
    # 2. label removes
    if d.get("remove") and not st.get("labels_remove"):
        allok = True
        for lab in d["remove"]:
            rc, out, err = gh(
                "DELETE",
                f"repos/{REPO}/issues/{n}/labels/" + urllib.parse.quote(lab, safe=""),
            )
            if rc != 0:
                allok = False
                log(n, "label_remove:" + lab, False, err or out)
            time.sleep(1)
        st["labels_remove"] = allok
        log(n, "labels_remove", allok, ",".join(d["remove"]))
        save_state()
    # 3. edge adds
    if d.get("edges") and not st.get("edges_add"):
        allok = True
        for b in d["edges"]:
            bid = blocker_id(b)
            if bid is None:
                allok = False
                continue
            rc, out, err = gh(
                "POST",
                f"repos/{REPO}/issues/{n}/dependencies/blocked_by",
                {"issue_id": bid},
            )
            if rc != 0:
                # an already-existing edge is effectively applied
                if "already" in (err + out).lower() or "422" in (err + out):
                    log(n, f"edge_add:{b}", True, "already-exists")
                else:
                    allok = False
                    log(n, f"edge_add:{b}", False, err or out)
            else:
                log(n, f"edge_add:{b}", True)
            time.sleep(1)
        st["edges_add"] = allok
        save_state()
    # 4. edge removes
    if d.get("remove_edges") and not st.get("edges_remove"):
        allok = True
        for b in d["remove_edges"]:
            bid = blocker_id(b)
            if bid is None:
                allok = False
                continue
            rc, out, err = gh(
                "DELETE",
                f"repos/{REPO}/issues/{n}/dependencies/blocked_by",
                {"issue_id": bid},
            )
            if rc != 0:
                allok = False
                log(n, f"edge_remove:{b}", False, err or out)
            else:
                log(n, f"edge_remove:{b}", True)
            time.sleep(1)
        st["edges_remove"] = allok
        save_state()
    # 5. census comment
    if not st.get("comment"):
        rc, out, err = gh(
            "POST", f"repos/{REPO}/issues/{n}/comments", {"body": d["comment"]}
        )
        ok = rc == 0
        cid = ""
        if ok:
            try:
                cid = str(json.loads(out).get("id", ""))
            except Exception:
                pass
        st["comment"] = ok
        if cid:
            st["comment_id"] = cid
        log(n, "comment", ok, err if not ok else "id=" + cid)
        save_state()
        time.sleep(1)

print("APPLY DONE")
