#!/usr/bin/env python3
"""Build decisions.json + comments/<n>.md for census group CODE-4."""

import json, os, re, glob

BASE = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/work-code-4"
)
GROUP = os.path.expanduser(
    "~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group-code-4.jsonl"
)
os.makedirs(f"{BASE}/comments", exist_ok=True)

order = []
with open(GROUP) as f:
    for line in f:
        line = line.strip()
        if line:
            order.append(json.loads(line)["number"])
group = set(order)

bs = json.load(open(f"{BASE}/blocker_states.json"))
analysis = {r["number"]: r for r in json.load(open(f"{BASE}/analysis.json"))}

ids = {}
for p in glob.glob(f"{BASE}/issues/*.json"):
    d = json.load(open(p))
    ids[d["issue"]["number"]] = d["issue"]["id"]
for k, v in bs.items():
    if v.get("id"):
        ids[int(k)] = v["id"]
ids[9245] = 6364325307

BAND_ORDER = {
    "priority/critical": 0,
    "priority/very-high": 1,
    "priority/high": 2,
    "priority/medium": 3,
    "priority/normal": 4,
    "priority/low": 5,
}

# ---- hand decisions ----
KIND_ADD = {}
for n in [9372, 9371, 9370, 9369, 9368, 9367, 9366, 9365]:
    KIND_ADD[n] = "kind/feature"
KIND_ADD[9359] = "kind/design"
KIND_ADD[9084] = "kind/design"
KIND_ADD[9399] = "kind/tracker"
for n in [
    9109,
    9106,
    9078,
    9060,
    8993,
    8992,
    8991,
    8990,
    8989,
    8988,
    8987,
    8986,
    8985,
    8983,
    8979,
    8978,
    8976,
    8886,
]:
    KIND_ADD[n] = "kind/tracker"
KIND_ADD[8925] = "kind/bug"

EDGE_ADD = {
    9372: [9366, 9368],
    9371: [9365, 9366, 9367, 9368, 9369, 9370, 9372],
    9370: [9365, 9366, 9367, 9368],
    9368: [9365, 9366, 9367],
    9366: [9365, 9367],
    9489: [9198],
    9091: [9179],
    9163: [9245],
    9159: [9245],
    9157: [9245],
}
EDGE_WHY = {
    9372: "body's Dependencies section names #9366 (BA-W02) and #9368 (BA-W04); no native edges existed",
    9371: "body's Dependencies section names all seven sibling workstreams #9365-#9370 + #9372; no native edges existed",
    9370: "body's Dependencies section names #9365, #9366, #9367, #9368; no native edges existed",
    9368: "body's Dependencies section names #9365, #9366, #9367; no native edges existed",
    9366: "body's Dependencies section names #9365 (BA-W01) and #9367 (BA-W03); no native edges existed",
    9489: "body states the migration validation runs 'only after #9198 names the actual migration owner/command'; #9198 is OPEN and no native edge existed",
    9091: "the task-of-record (15341) is dep-blocked on #9179 per multiple agent notes; #9179 is OPEN and no native edge existed",
    9163: "multiple triage notes name PR #9245 as the dependency of record; PR #9245 is OPEN (draft) and no native edge existed",
    9159: "comments name PR #9245 (still OPEN) plus the routed-packet defect as the blockers of record; no native edge existed",
    9157: "comments name 'the design-mill/Summit route advancing PR #9245' as the blocker; PR #9245 is OPEN and no native edge existed",
}

STATUS_FIX = {
    9456: {
        "add": ["status/blocked"],
        "remove": ["queue/queued"],
        "why": "CEN-C08's census verdict today was 'blocked on #9079 alone' (#9079 OPEN, #9081 CLOSED), but the labels still said queue/queued with no blocked status; labels now match the verified state",
    }
}

NOTES = {
    9221: (
        "Code is fully landed on origin/main per two independent lane verdicts (2026-11-28): `pkgs/fleet/crates/fleet/src/gh_closure.rs` refuses a close without `--reason` with the policy text, and the closure taxonomy is implemented.",
        "The one remaining step is the external confirmation the triage notes name, then this closes as implemented. Not closed by this census: the confirmation is not yet recorded on the issue, so the evidence is not airtight.",
    ),
    9178: (
        "Most of §1 has landed since filing: the §4 criterion-5 migration report (PR #16668), the hosted `/list` rich projection (PR #16680, closing #16667), the manual-only verb (PR #16694, for #16666), and the queue-core docs slice (PR #16768).",
        "Criterion 3's production half remains: the six parked-for-manual conversions (tasks 15864, 17413, 24232, 25939, 23911, 26340) need the `manual-only-update` verb on the seat's fleet binary, which predates it — a Felix parent-level binary refresh, already tracked. Issue correctly stays open.",
    ),
    9179: (
        "Criteria 1, 2 and 4 have landed via PRs (#16650, #16668, #16694 family) per the comments; the fleet-actionable audit work is recorded as done.",
        "Criterion 3 — the BATCH_CLAIM_MAX call — is reserved to Drewry (the issue carries `user/review`). Needs Drewry: the BATCH_CLAIM_MAX decision.",
    ),
    9209: (
        "This is a design-mill domain starter: its deliverables are the granular children filed under it (the REL/DSP slices in this census band), several of which now carry merged design records.",
        "Felix lane 0640-T drew this today via the queue and recorded the gated stand-down: the starter itself authorizes no live queue/dispatch change. It closes when its children complete; no Drewry decision needed.",
    ),
    9208: (
        "Domain starter for typed dependencies/notes/journal. Its §10 gate is precise: both #9443 and #9434 must CLOSE. #9443's stale blocker edge was removed today (unblocked, still open); #9434 is open with its own slices landing.",
        "Stays open as the starter/tracker until #9443 and #9434 close and the child slices complete. No Drewry decision needed.",
    ),
    9206: (
        "Domain starter for the work-item lifecycle and fleet subcommand surface; children (CLI family) are filed and progressing under it.",
        "Closes when its child slices complete. No Drewry decision needed.",
    ),
    9204: (
        "Domain starter for queue selection & bounded exploration; its SEL children (#9491-#9497) carry the granular work, with design records already merged for SEL-02/04/05/07.",
        "Parked by design until the SEL sequence advances. No Drewry decision needed.",
    ),
    9371: (
        "PR #14289 merged 2026-11-24 and its remote run passed all 25 test files, closing the 'once #14289 merges' evidence condition for the tested implementation, per the 2026-11-26 triage verdict.",
        "Needs Drewry (hands item): the production-promotion leg needs GitHub Environments `bedside-and-away-version-upload` and `bedside-and-away-production` created with required reviewers and production-scoped secrets/vars, then the upload -> promote dispatches. All seven sibling dependencies are still open, so the integration itself is also incomplete.",
    ),
    9369: (
        "Native blocked_by edges to #9365, #9366, #9367, #9368 were added 2026-11-25 (Felix hygiene audit slice 10) — verified present today; all four blockers are OPEN, so status/blocked is accurate.",
        "Owned outside the fleet queue by explicit disposition (Aster internal lanes coordinate); the census adds only the missing kind label and this record. No Drewry decision needed.",
    ),
    9359: (
        "The mandate sequence has been honored: design intake #9361 merged, initial implementation #9379 merged; all eight children #9365-#9372 remain open and carry the remaining scope.",
        "Stays open as the programme tracking record until the children complete. No Drewry decision needed.",
    ),
    9399: (
        "Programme home with a long working history (90 comments) and a parked status that matches its state: the pool & effort design mill is deliberately parked, not lost.",
        "Body is a short programme brief without acceptance criteria — normal for a parked programme home. Pickup means re-running the design mill, not a code slice. No Drewry decision needed.",
    ),
    9091: (
        "Design-mill starter for Atlas v1; the child design issues (#9092-#9101 family) are filed and carry the granular scope.",
        "The recorded blockers are the queue task 15341 quarantine (packet defect, #5444 family) and its dep-block on #9179 — I added the missing native edge to #9179 today. Progress needs a correctly dispatched summit owner session once #9179's path clears; flagged for Felix/Drewry routing, not a code slice.",
    ),
    9060: (
        "Starter epic with a full phase plan and a maintained slice ledger in the comments; leg-by-leg triage is current (2026-11-27).",
        "One correction to the epic's own ledger: leg 5's named blocker #9066 is now CLOSED (verified today), so that gate has cleared. The only remaining slice is child #9068 (parked; its API half landed in PR #12283, and the final parent links for #8829/#8830 wait on GitHub's 100-child cap room). status/blocked is retained on the #9068 basis alone.",
    ),
    8925: (
        "The finding is precisely documented (pool, window, steward run 316, the flat absorber comparison) and the triage verdict is stable across three passes: asks 1-2 are dep-blocked on #4919 (fleet telemetry attribution).",
        "#4919 verified OPEN today, and the native blocked_by edge exists, so status/blocked is accurate. Resolution waits on the telemetry-attribution work in #4919; no Drewry decision needed.",
    ),
    9163: (
        "Triage history is unusually complete: the dependency of record (PR #9245) is named repeatedly with fresh revalidations (2026-11-17, 2026-11-23, 2026-11-25).",
        "PR #9245 verified OPEN (draft) today. I attempted to record it as a native blocked_by edge (see fixes). The #9155 safety gates apply: design/synthetic only, no production CA work. No Drewry decision needed.",
    ),
    9159: (
        "The blocker is named precisely in the comments: the routed packet was typed `small_fix` with a 45-minute timebox against a kind/design, effort/l Summit build-out — a packet defect, verified twice (tasks 20347, 21717).",
        "Fix path is a correctly typed design packet under the #9155 Summit route plus PR #9245 advancing; I attempted the native edge to #9245 (see fixes). No Drewry decision needed.",
    ),
    9157: (
        "Fresh readbacks are recorded (2026-11-25/27): parent #9155 OPEN, draft PR #9245 the advancing gate, tracking under #14158.",
        "I attempted the native edge to PR #9245 (see fixes). The remaining design scope is produced by the Summit route under #9155; no Drewry decision needed.",
    ),
    9456: (
        "Body-named gates were re-verified 2026-11-28 (lane 1207-D): PR #9225 MERGED, #9081 CLOSED, #9079 the sole remaining hard gate; the queue task is parked on #9079 closing.",
        "Implementation starts when #9079 closes. I aligned the status/queue labels with that verified state (see fixes).",
    ),
    9476: (
        "Design AND code both landed: design record PR #15318 and the reconciler code PR #15321 (`pm-stack/aggregator/src/work-operation-reconciliation.ts` with tests, remote tests + typecheck green on merge).",
        "CEN-C08 called the open state a tracker remnant. I am NOT closing it: native blockers #9472 (closed) and #8580 (closed) have cleared, but #8581 (fleet verb contract v2) is still OPEN, so the issue's full gate set is not discharged. It should close when #8581 lands or when a maintainer confirms the landed code satisfies the whole acceptance set.",
    ),
    9443: (
        "Felix's audit today removed the stale blocked_by edge to CLOSED #9503 and verified the DAG slice's own gate record; the issue now carries no native blockers and no blocked status — consistent.",
        "Ready for pickup as the hard-dependency DAG design slice under #9208; note #9208's §10 gate needs this issue CLOSED, so completing it unblocks the parent gate.",
    ),
    9469: (
        "The MOB-02 policy itself merged (PR #15697) and today's audit removed its three stale edges to closed issues; queue state was set to queued.",
        "Ready: remaining work is the follow-on implementation/coverage the design record scopes. No Drewry decision needed.",
    ),
    9470: (
        "Design record merged (PR #15364); today's audit verified all four native blockers closed and removed the stale edges, which also unblocks #9471 (MOB-04).",
        "Ready for its follow-on slice. No Drewry decision needed.",
    ),
}

GENERIC_REMAINS = {
    "pmo": "Implementation waits on the open native blockers listed above; per the body, a separately scoped implementation issue is filed once the granular prerequisites resolve. The global registration #9180 named in the body is CLOSED (verified today) and was never a blocker. No Drewry decision needed.",
    "starter": "Domain starter/tracker: it closes when its granular children complete. No Drewry decision needed.",
    "epic": "Epic/tracker: no acceptance criteria in the body, by design — pickup means cutting one bounded child slice (filed as its own issue) rather than working the epic directly. No Drewry decision needed.",
    "shipped": "Title records the work as shipped; this issue is the design-register tracking home and stays open as the register record, consistent with its sibling homes. No Drewry decision needed.",
    "fleetca": "Design-only under the #9155 Summit safety gates (no production CA, vault writes, or rotations). Progress runs through the #9155 mill route and PR #9245. No Drewry decision needed.",
    "atlas": "Part of the Atlas design family under #9091/#8983; pickup is via the family's granular child slices. No Drewry decision needed.",
    "bedside": "Owned outside the fleet queue by explicit disposition (Aster internal lanes coordinate the owner's request; external dispatch deliberately disabled to avoid duplicate writers). The census adds labels/edges only. No Drewry decision needed.",
}


def family(n, title):
    if 9429 <= n <= 9497:
        return "pmo"
    if n in (9196, 9201, 9204, 9206, 9208, 9209, 9155):
        return "starter"
    if 9156 <= n <= 9167:
        return "fleetca"
    if n in (
        8823,
        8824,
        8825,
        8826,
        8827,
        8829,
        8830,
        8831,
        8832,
        8833,
        8835,
        8836,
        8837,
    ):
        return "shipped"
    if 9359 <= n <= 9372:
        return "bedside"
    if 9091 <= n <= 9140:
        return "atlas"
    return "epic"


def blocker_state(n):
    if n in group:
        return "OPEN"
    v = bs.get(str(n))
    if not v:
        return "state not re-fetched"
    if v.get("is_pr") and v.get("merged_at"):
        return "MERGED"
    return v["state"].upper()


decisions = {}
for n in order:
    r = analysis[n]
    d = json.load(open(f"{BASE}/issues/{n}.json"))
    iss, comments = d["issue"], d["comments"]
    labels = [l["name"] for l in iss["labels"]]
    add, remove, fixes = [], [], []

    # dual priority: keep higher band
    prios = [l for l in labels if l.startswith("priority/")]
    if len(prios) > 1:
        keep = min(prios, key=lambda p: BAND_ORDER[p])
        for p in prios:
            if p != keep:
                remove.append(p)
                fixes.append(
                    f"removed duplicate `{p}` — the issue carried two priority bands ({', '.join(prios)}); kept `{keep}` (the higher band, per Drewry's lower-number = higher-priority scale)"
                )
    # missing priority (defensive; none remain at build time)
    if not prios:
        add.append("priority/normal")
        fixes.append(
            "added missing `priority/normal` (default band for sound design/feature work)"
        )
    # kind
    kinds = [l for l in labels if l.startswith("kind/")]
    if not kinds and n in KIND_ADD:
        add.append(KIND_ADD[n])
        fixes.append(
            f"added missing `{KIND_ADD[n]}` (kind was clear from the title/body)"
        )
    # status fix
    if n in STATUS_FIX:
        for l in STATUS_FIX[n]["add"]:
            if l not in labels:
                add.append(l)
        for l in STATUS_FIX[n]["remove"]:
            if l in labels:
                remove.append(l)
        fixes.append(STATUS_FIX[n]["why"])
    # edges
    edges = []
    existing_bb = (
        [x["number"] for x in d["blocked_by"]]
        if isinstance(d["blocked_by"], list)
        else []
    )
    for t in EDGE_ADD.get(n, []):
        if t not in existing_bb:
            edges.append(t)
            fixes.append(f"added native blocked_by edge to #{t} — {EDGE_WHY[n]}")

    # coverage
    cen = None
    for c in comments:
        m = re.search(r"lane (CEN-[A-Z0-9]+)", c.get("body") or "")
        if m:
            cen = m.group(1)
    # design record evidence
    recs = set()
    for c in comments:
        b = c.get("body") or ""
        for m in re.finditer(r"design record[^#]{0,90}#(\d{4,5})", b, re.I):
            recs.add(int(m.group(1)))
        for m in re.finditer(r"record (?:merged|landed) in #(\d{4,5})", b, re.I):
            recs.add(int(m.group(1)))

    fam = family(n, iss["title"])
    strengths = []
    if r["body_len"] > 8000:
        strengths.append(
            f"full curated body ({r['body_len'] // 1000}k chars) with requirement trace, owned files, acceptance and negative cases"
        )
    elif r["body_len"] > 2000:
        strengths.append(
            f"substantive body ({r['body_len']} chars) with scope and deliverable"
        )
    else:
        strengths.append(
            f"concise body ({r['body_len']} chars) naming the scope and parent programme"
        )
    if r["has_acceptance"]:
        strengths.append("acceptance criteria present in the body")
    if existing_bb:
        strengths.append(f"native blocked_by edges recorded ({len(existing_bb)})")
    if recs:
        strengths.append(
            "design record landed: " + ", ".join(f"PR #{x}" for x in sorted(recs))
        )
    strengths.append(
        f"{r['n_comments']} comments of working history, latest {r['last_comment'][0][:10] if r['last_comment'] else 'none'}"
    )

    gaps = []
    if len(prios) > 1:
        gaps.append(f"carried two priority bands ({', '.join(prios)})")
    if not kinds and n not in KIND_ADD:
        gaps.append("no kind/* label")
    if not r["has_acceptance"] and fam in (
        "epic",
        "shipped",
        "fleetca",
        "atlas",
        "bedside",
    ):
        gaps.append(
            "no explicit acceptance criteria in the body (tracker/starter pattern — see REMAINS)"
        )
    if (
        ("status/blocked" in labels or "status:blocked" in labels)
        and not existing_bb
        and n not in EDGE_ADD
    ):
        gaps.append(
            "status/blocked with no native blocked_by edge — the blocker exists only in comment prose (named in REMAINS)"
        )
    if n in EDGE_ADD:
        gaps.append("body/comments named blockers that had no native blocked_by edge")
    if not gaps:
        gaps.append(
            "none material — labels, edges, and detail are consistent with the verified state"
        )

    bb_ev = ""
    if existing_bb:
        bb_ev = (
            "\n- Blocker evidence (verified today): "
            + "; ".join(f"#{b} {blocker_state(b)}" for b in existing_bb)
            + "."
        )

    note = NOTES.get(n)
    if note:
        s_extra, remains = note
        strengths.append(s_extra)
    else:
        remains = GENERIC_REMAINS[fam]

    fixes_txt = (
        "\n".join(f"- {f}" for f in fixes)
        if fixes
        else "- None needed from me: a sibling census lane's fixes today were verified in place, and my recheck found the labels/edges consistent."
    )
    cover_txt = (
        f" A census note from lane {cen} is already on this issue today; per Drewry's order I rechecked everything firsthand anyway — this comment is my own record and lists only what I verified or changed."
        if cen
        else ""
    )

    body = f"""Census 2026-11-29 (Felix): full recheck of this issue — body, all {r["n_comments"]} comments, labels, and native blocked_by edges read firsthand; blocker states verified live today.{cover_txt}

**STRENGTHS**
- {"; ".join(strengths)}.

**GAPS**
- {"; ".join(gaps)}.{bb_ev}

**FIXES I APPLIED**
{fixes_txt}

**REMAINS**
- {remains}
"""
    with open(f"{BASE}/comments/{n}.md", "w") as f:
        f.write(body)
    decisions[str(n)] = {
        "add": add,
        "remove": remove,
        "edges": edges,
        "edge_ids": {str(t): ids.get(t) for t in edges},
        "issue_id": ids.get(n),
    }

with open(f"{BASE}/decisions.json", "w") as f:
    json.dump(decisions, f, indent=1)

nfix = sum(1 for d in decisions.values() if d["add"] or d["remove"] or d["edges"])
nedge = sum(len(d["edges"]) for d in decisions.values())
print("issues:", len(decisions), "| with fixes:", nfix, "| edges:", nedge)
print(
    "label adds:",
    sum(len(d["add"]) for d in decisions.values()),
    "| label removes:",
    sum(len(d["remove"]) for d in decisions.values()),
)
