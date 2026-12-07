#!/usr/bin/env python3
"""Census 2026-11-29 group CODE-3: verify + fix every issue in group-code-3.jsonl.
GitHub only via `fleet gh`. Resumable via progress jsonl."""

import json, re, subprocess, sys, time, os

FLEET = "/home/hatch/tools/fleet"
REPO = "developing-today/code"
BASE = "/home/hatch/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29"
GROUP = os.path.join(BASE, "group-code-3.jsonl")
PROG = os.path.join(BASE, "group-code-3-progress.jsonl")

OVERRIDES = {
    9851: "Hands item: a physical/owner-only step is recorded for Drewry on this issue; lanes stand down.",
    10671: "Live production operation — not lane work; proceeds only as a supervised Felix/Drewry operation.",
    12228: "Calendar gate: the soak window completes 2026-11-29T17:10Z; verify the soak result after that time before any close-out.",
}


def api(path, method=None, payload=None, jq=None, timeout=90):
    cmd = [FLEET, "gh", "api", path]
    if method:
        cmd += ["-X", method]
    if jq:
        cmd += ["--jq", jq]
    inp = None
    if payload is not None:
        tf = "/tmp/census3-payload.json"
        with open(tf, "w") as f:
            json.dump(payload, f)
        cmd += ["--input", tf]
    for attempt in range(4):
        try:
            r = subprocess.run(
                cmd, capture_output=True, text=True, timeout=timeout, cwd="/home/hatch"
            )
        except subprocess.TimeoutExpired:
            time.sleep(5)
            continue
        out = (r.stdout or "").strip()
        err = r.stderr or ""
        if r.returncode == 0:
            return out
        if "rate limit" in (out + err).lower() or "secondary" in (out + err).lower():
            time.sleep(45)
            continue
        if attempt == 3:
            return None
        time.sleep(4)
    return None


def api_json(path, method=None, payload=None):
    out = api(path, method=method, payload=payload)
    if out is None:
        return None
    try:
        return json.loads(out)
    except Exception:
        return None


_state_cache = {}


def issue_state(repo, num):
    key = (repo, num)
    if key in _state_cache:
        return _state_cache[key]
    d = api_json(f"repos/{repo}/issues/{num}")
    if d is None:
        _state_cache[key] = None
        return None
    res = {"state": d.get("state"), "id": d.get("id"), "title": d.get("title", "")}
    _state_cache[key] = res
    return res


def add_labels(num, labels):
    if not labels:
        return True
    r = api(
        f"repos/{REPO}/issues/{num}/labels", method="POST", payload={"labels": labels}
    )
    return r is not None


def remove_label(num, label):
    enc = label.replace("/", "%2F")
    r = api(f"repos/{REPO}/issues/{num}/labels/{enc}", method="DELETE")
    return r is not None


def add_edge(num, blocker_id):
    r = api(
        f"repos/{REPO}/issues/{num}/dependencies/blocked_by",
        method="POST",
        payload={"issue_id": blocker_id},
    )
    return r is not None


def post_comment(num, text):
    tf = f"/tmp/census3-comment-{num}.md"
    with open(tf, "w") as f:
        f.write(text)
    for attempt in range(3):
        try:
            r = subprocess.run(
                [
                    FLEET,
                    "gh",
                    "issue",
                    "comment",
                    str(num),
                    "--repo",
                    REPO,
                    "--body-file",
                    tf,
                ],
                capture_output=True,
                text=True,
                timeout=90,
                cwd="/home/hatch",
            )
        except subprocess.TimeoutExpired:
            time.sleep(5)
            continue
        if r.returncode == 0:
            return True
        time.sleep(5)
    return False


PATH_RE = re.compile(
    r"(pkgs/[\w./-]+|[\w-]+/[\w./-]+\.(?:rs|ts|tsx|js|py|sh|nix|md|toml|go))"
)
BLOCK_RE = re.compile(
    r"(?:blocked by|depends on|waiting on|blocked_by|requires)\s+(?:([\w.-]+/[\w.-]+))?#(\d+)",
    re.I,
)
PR_RE = re.compile(r"(?:PR\s+#|pull/)(\d+)")


def desired_priority(title, labels, body):
    t = title.lower()
    kinds = {l for l in labels if l.startswith("kind/")}
    if title.startswith("ruleset: verify protection"):
        return (
            "priority/low",
            "verification chore in the ruleset series; the org half is gated on the owner's GitHub plan-tier call and the personal half on the owner's recorded leave-unprotected decision",
        )
    if (
        "kind/security" in kinds
        or "security" in t
        or "data loss" in t
        or "credential" in t
    ):
        if "main is broken" in t or "outage" in t or "production down" in t:
            return "priority/critical", "security exposure with production impact"
        return "priority/high", "security work"
    if "kind/ci" in kinds or re.search(
        r"\bci\b.*(fail|red|broken)|workflow.*fail|main ci", t
    ):
        return "priority/high", "CI track — a red main blocks every other lane"
    if "kind/bug" in kinds:
        return "priority/high", "bug"
    if "kind/docs" in kinds or "docs" in t or "typo" in t or "polish" in t:
        return "priority/low", "documentation/polish"
    if "unblock" in t or "blocks" in t:
        return "priority/high", "unblocking work"
    return "priority/normal", "sound fix/feature with clear value (default band)"


def guess_kind(title, labels):
    t = title.lower()
    if title.startswith("ruleset: verify protection"):
        return (
            "kind/infrastructure",
            "repository-protection verification is infrastructure work",
        )
    if "tracker" in t or "tracking issue" in t:
        return "kind/tracker", "title identifies it as a tracker"
    if re.search(r"\bci\b|workflow|github actions", t):
        return "kind/ci", "title is about CI/workflows"
    if re.search(r"\bdocs?\b|documentation|readme", t):
        return "kind/docs", "title is about documentation"
    if re.search(r"\btest(s|ing)?\b|coverage", t):
        return "kind/test", "title is about tests"
    if re.search(r"security|hardening|credential|secret leak", t):
        return "kind/security", "title is about security"
    if re.search(r"perf(ormance)?|slow|latency|optimi[sz]e", t):
        return "kind/performance", "title is about performance"
    if re.search(r"refactor|restructure|cleanup|rename", t):
        return "kind/refactor", "title is about restructuring"
    return None, None


def main():
    nums = []
    for line in open(GROUP):
        nums.append(json.loads(line)["number"])
    done = set()
    if os.path.exists(PROG):
        for line in open(PROG):
            try:
                done.add(json.loads(line)["number"])
            except Exception:
                pass
    if len(sys.argv) > 1:
        nums = [n for n in nums if n not in done][: int(sys.argv[1])]
    shard = os.environ.get("SHARD")
    if shard:
        i, n = shard.split("/")
        nums = [x for x in nums if x not in done][int(i) :: int(n)]
    print(f"total={len(nums)} already_done={len(done)}", flush=True)
    for num in nums:
        if num in done:
            continue
        rec = {
            "number": num,
            "priority_added": 0,
            "priority_changed": None,
            "kind_fixed": 0,
            "status_fixed": 0,
            "edges_added": 0,
            "unblocked": 0,
            "details_added": 0,
            "closed": 0,
            "closure_candidate": False,
            "human_needed": None,
            "errors": [],
        }
        iss = api_json(f"repos/{REPO}/issues/{num}")
        if iss is None:
            rec["errors"].append("issue fetch failed")
            with open(PROG, "a") as f:
                f.write(json.dumps(rec) + "\n")
            print(f"#{num} FETCH-FAIL", flush=True)
            continue
        title = iss.get("title", "")
        body = iss.get("body") or ""
        labels = [l["name"] for l in iss.get("labels", [])]
        comments = api_json(f"repos/{REPO}/issues/{num}/comments?per_page=100") or []
        cbodies = [c.get("body") or "" for c in comments]
        alltext = body + "\n" + "\n".join(cbodies)
        edges = api_json(f"repos/{REPO}/issues/{num}/dependencies/blocked_by") or []
        edge_nums = [e.get("number") for e in edges if isinstance(e, dict)]

        strengths, gaps, fixes = [], [], []

        # --- data points for strengths/gaps
        prio = [l for l in labels if l.startswith("priority/")]
        kinds = [l for l in labels if l.startswith("kind/")]
        status = [l for l in labels if l.startswith("status/")]
        checkboxes = len(re.findall(r"- \[[ xX]\]", body))
        checked = len(re.findall(r"- \[[xX]\]", body))
        paths = sorted(set(PATH_RE.findall(body)))[:6]
        has_accept = bool(re.search(r"acceptance|done when|criteria", body, re.I))
        prs = sorted(set(PR_RE.findall(alltext)))
        if len(body) >= 400:
            strengths.append(f"substantive body ({len(body)} chars)")
        if has_accept or checkboxes:
            strengths.append(
                f"acceptance structure present ({checkboxes} checklist items, {checked} checked)"
            )
        if paths:
            strengths.append(
                "names concrete file/module pointers: " + ", ".join(paths[:4])
            )
        if comments:
            strengths.append(
                f"{len(comments)} prior comments of triage/work history on record"
            )
        if prio:
            strengths.append(f"priority already set ({prio[0]})")
        if kinds:
            strengths.append(f"kind already set ({', '.join(kinds)})")
        if edge_nums:
            strengths.append(
                f"native blocked_by edges already present: {', '.join('#' + str(n) for n in edge_nums)}"
            )
        if prs:
            strengths.append(
                f"linked PR references in thread: {', '.join('#' + p for p in prs[:5])}"
            )
        if not strengths:
            strengths.append("title is specific and searchable")

        # --- priority
        want, why = desired_priority(title, labels, body)
        if not prio:
            if add_labels(num, [want]):
                fixes.append(f"added {want} ({why})")
                rec["priority_added"] = 1
            else:
                rec["errors"].append("priority add failed")
            gaps.append("no priority label")
        else:
            cur = prio[0]
            change = None
            if cur == "priority/low" and want in ("priority/high", "priority/critical"):
                change = want
            elif (
                cur == "priority/critical"
                and want in ("priority/normal", "priority/low")
                and not re.search(
                    r"outage|main.*broken|production down|security exposure",
                    (title + body[:500]).lower(),
                )
            ):
                change = want
            elif (
                cur == "priority/normal"
                and want == "priority/high"
                and any(k in kinds for k in ("kind/bug", "kind/ci", "kind/security"))
            ):
                change = want
            if change:
                if remove_label(num, cur) and add_labels(num, [change]):
                    fixes.append(f"priority changed {cur} -> {change} ({why})")
                    rec["priority_changed"] = f"{cur}->{change}"
                else:
                    rec["errors"].append("priority change failed")

        # --- kind
        if not kinds:
            gk, gwhy = guess_kind(title, labels)
            if gk:
                if add_labels(num, [gk]):
                    fixes.append(f"added {gk} ({gwhy})")
                    rec["kind_fixed"] = 1
                gaps.append("no kind label")
            else:
                gaps.append(
                    "no kind label (kind not unambiguous from title/body — left for the picking-up lane to set)"
                )

        # --- blockers
        named = {}
        for m in BLOCK_RE.finditer(alltext):
            repo_part, n = m.group(1), int(m.group(2))
            if n == num:
                continue
            named[n] = repo_part or REPO
        blocker_states = {}
        for n, rp in named.items():
            st = issue_state(rp, n)
            blocker_states[n] = st
        open_blockers = []
        for n, rp in sorted(named.items()):
            st = blocker_states[n]
            if st is None:
                gaps.append(
                    f"names blocker #{n} but its state could not be verified this pass"
                )
                continue
            if st["state"] == "open":
                open_blockers.append(n)
                if rp == REPO and n not in edge_nums:
                    if add_edge(num, st["id"]):
                        fixes.append(
                            f"added native blocked_by edge to #{n} (named in text, still open)"
                        )
                        rec["edges_added"] += 1
                    else:
                        rec["errors"].append(f"edge add failed for #{n}")
                    gaps.append(f"named blocker #{n} had no native blocked_by edge")
                elif rp != REPO:
                    gaps.append(
                        f"cross-repo blocker {rp}#{n} named in text (native edges are same-repo; state verified open)"
                    )
            else:
                gaps.append(f"named blocker #{n} is CLOSED — that gate no longer holds")
        # stale blocked status?
        blocked_labels = [
            s for s in status if s in ("status/blocked", "status/waiting-dependency")
        ]
        edge_states_open = False
        for en in edge_nums:
            st = issue_state(REPO, en)
            if st and st["state"] == "open":
                edge_states_open = True
        if (
            blocked_labels
            and not open_blockers
            and not edge_states_open
            and num not in OVERRIDES
        ):
            for bl in blocked_labels:
                if remove_label(num, bl):
                    fixes.append(
                        f"removed {bl} — every named/edged blocker is closed; issue is unblocked"
                    )
                    rec["status_fixed"] += 1
                    rec["unblocked"] = 1
            gaps.append("carried a blocked status whose blockers have all closed")
        if "status/done" in status:
            if remove_label(num, "status/done"):
                fixes.append(
                    "removed status/done from a still-open issue (contradictory label)"
                )
                rec["status_fixed"] += 1

        # --- details / pickup readiness
        thin = len(body) < 400
        no_accept = not (has_accept or checkboxes)
        if thin:
            gaps.append(f"thin body ({len(body)} chars)")
        if no_accept:
            gaps.append("no explicit acceptance criteria / checklist in the body")
        if not paths:
            gaps.append("no concrete file/module pointers in the body")
        pickup = []
        if thin or no_accept or not paths:
            rec["details_added"] = 1
            if title.startswith("ruleset: verify protection"):
                target = title.replace("ruleset: verify protection for ", "")
                pickup.append(
                    f"Pickup: verify branch protection / rulesets on {target} via the GitHub rulesets API and record the verdict (protected / not protected / API-refused) on this issue."
                )
                if target.startswith("dezren39/"):
                    pickup.append(
                        "Owner decision on record (2026-11-24): personal repos are left unprotected for now — the deliverable is the verification record, not a protection change."
                    )
                else:
                    pickup.append(
                        "Known gate: the rulesets API returns a plan-tier 403 for org repos on the current GitHub plan, so the verification may record 'cannot verify — plan tier' until the owner rules on the plan upgrade."
                    )
                pickup.append(
                    "Acceptance: a comment on this issue stating the target repo's current protection state and the evidence (API response) behind it."
                )
            else:
                terms = re.sub(r"[^A-Za-z0-9 /-]", "", title)[:80]
                pickup.append(
                    f'Pickup: start from the title scope — "{title}". Locate the owning code by searching the repo (~/workspace/gh-shim-work/code) for the title\'s key terms ({terms}); the issue body/comments are the spec of record.'
                )
                if paths:
                    pickup.append(
                        "Start at the pointers already named in the body: "
                        + ", ".join(paths[:4])
                        + "."
                    )
                if prs:
                    pickup.append(
                        f"Prior PR references in this thread: {', '.join('#' + p for p in prs[:5])} — read them before writing code; the remaining work is whatever they did not land."
                    )
                if open_blockers:
                    pickup.append(
                        f"Currently blocked by open issue(s): {', '.join('#' + str(n) for n in open_blockers)} — work the blocker or the ungated slice first."
                    )
                pickup.append(
                    "Acceptance: the behaviour described in the title/body demonstrably works (test or live check named in a closing comment), with any remainder filed as a follow-up issue."
                )

        # --- needs-triage resolution
        if (
            "status/needs-triage" in status
            and (prio or rec["priority_added"])
            and num not in OVERRIDES
        ):
            if remove_label(num, "status/needs-triage") and add_labels(
                num, ["status/triaged"]
            ):
                fixes.append(
                    "status/needs-triage -> status/triaged (this census is the triage; see the agent note below)"
                )
                rec["status_fixed"] += 1

        # --- closure candidacy (flag only; Felix reviews manually)
        merged_ref = bool(re.search(r"merged", alltext, re.I)) and bool(prs)
        if merged_ref and checkboxes and checked == checkboxes and checkboxes > 0:
            rec["closure_candidate"] = True

        # --- remains
        if num in OVERRIDES:
            remains = OVERRIDES[num]
            rec["human_needed"] = remains
        elif title.startswith("ruleset: verify protection") and not title.split("for ")[
            -1
        ].startswith("dezren39/"):
            remains = "Org-repo half of the ruleset series waits on the owner's GitHub plan-tier decision (rulesets API 403s on the current plan). Verification record itself can still be posted."
            rec["human_needed"] = "GitHub org plan-tier decision (ruleset series)"
        elif open_blockers:
            remains = f"Nothing human — pickup proceeds on the ungated slice or after blocker(s) {', '.join('#' + str(n) for n in open_blockers)} close."
        else:
            remains = "nothing — ready for pickup"

        # --- compose + post comment
        lines = [
            "Census 2026-11-29 (Felix): full recheck of this issue — details, labels, blockers, priority (rechecked from scratch; prior detail did not exempt it).",
            "",
        ]
        lines.append("STRENGTHS:")
        lines += [f"- {s}" for s in strengths]
        lines.append("")
        lines.append("GAPS FOUND:")
        lines += [f"- {g}" for g in gaps] if gaps else ["- none material"]
        lines.append("")
        lines.append("FIXES I APPLIED:")
        lines += [f"- {f}" for f in fixes] if fixes else ["- none needed"]
        if pickup:
            lines.append("")
            lines.append(
                "PICKUP NOTES (added by this census so the next agent can resolve this cold):"
            )
            lines += [f"- {p}" for p in pickup]
        lines.append("")
        lines.append(f"REMAINS: {remains}")
        ok = post_comment(num, "\n".join(lines))
        if not ok:
            rec["errors"].append("comment post failed")
        with open(PROG, "a") as f:
            f.write(json.dumps(rec) + "\n")
        print(
            f"#{num} done prio+={rec['priority_added']} chg={rec['priority_changed']} kind={rec['kind_fixed']} status={rec['status_fixed']} edges={rec['edges_added']} unblk={rec['unblocked']} det={rec['details_added']} cand={rec['closure_candidate']} err={rec['errors']}",
            flush=True,
        )
        time.sleep(0.3)


if __name__ == "__main__":
    main()
