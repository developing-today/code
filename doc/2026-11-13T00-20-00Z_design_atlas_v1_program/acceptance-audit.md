# Atlas v1 starter (#9091) — acceptance audit

**Audit 2026-12-04T05:20Z, corrected 05:40Z.** Branch `queue/15341-muse-send`
HEAD `2a93974f471`; `origin/main` `ae115de0121` was **merged into this branch**
at `e140d1a8adf` (not a branch PR landing). j-rows and mill-brief are **tracked
on this branch at `04c2ecd910d`**, not on `main`. No GitHub writes.

## Method (reproducible)

1. Ledger/designs read from `origin/main` and the merged worktree at the
   baseline above.
2. `fleet gh issue view --json state,stateReason,subIssues,parent,body` for
   #9091, #9092–#9101 and named children/legs; last 2 comments ≤1200 chars.
   Census 2026-12-04T05:10–05:40Z.
3. **§J verbatim:** `python3 -I` parsed proto §J and `j-rows.md` (strip
   header/separator): **34/34 statements and homes equal, 0 diffs.**
4. Read each design's current-state/options/sources and slice table.

The census/initial gap list below is the **pre-filing snapshot**. See the
verified follow-through at the end for the current issue relationships and
filing state; do not treat the snapshot's parentless counts as live state.

## Census

| #    | §          | State         | Native children                                   | Other key issues                             | Design (merged)                    |
| ---- | ---------- | ------------- | ------------------------------------------------- | -------------------------------------------- | ---------------------------------- |
| 9091 | starter    | OPEN/REOPENED | 0                                                 | —                                            | §J; ledger r8; Drew batch          |
| 9092 | A          | OPEN          | 8; A1–A5,A8 closed; **A6 #18632, A7 #18633 open** | #10154/#10166; #9133                         | #18616; harness #18889             |
| 9093 | B          | OPEN          | **0** (legs prose-only)                           | #13461,#13463 open; see list                 | #13467; #9094 folded; #19269       |
| 9094 | B-research | CLOSED        | 0                                                 | —                                            | measured study                     |
| 9095 | C          | OPEN          | **0**                                             | #9073/#9074; #9060 §12; #14177/#18487 closed | #12259; #13527 fixtures            |
| 9096 | D          | CLOSED        | 4 all closed                                      | #12406 (`#8479`) open, parentless            | #12399                             |
| 9097 | E          | OPEN          | 10 **all closed**                                 | #6023/#8622/#8626/#14162 closed              | #18770 + inventory                 |
| 9098 | F          | OPEN          | **0**                                             | #13107 open, parentless; #9084 closed        | composition/cost/hydration records |
| 9099 | G          | OPEN          | 8 **all closed**                                  | #8245/#8246/#7647                            | #18605; G7 report                  |
| 9100 | H          | CLOSED        | 4 all closed                                      | #9115,#9084,#3125                            | #14176 + H1–H4                     |
| 9101 | I          | CLOSED        | 6 **all closed**                                  | —                                            | #18944                             |

**B readback (2026-12-04):** #13455, #13456, #13457, #13458, #13461, #13463,
#14250, #14251 **OPEN**; #13459, #13462, #14247, #17628 **CLOSED**; #17643
**CLOSED / not planned**.

## What #9091 is

#9091 is **design + ticketing**, not implementation/benchmark acceptance. Its
boxes ask for §J coverage, versioned designs (or explicit folds), granular
issues, question batching, and a current checklist. Therefore **A6/A7's
missing benchmark runs block #9092's implementation/results acceptance, not
#9091** — #9091's requirement is satisfied by A's protocol (design §4) plus
the filed A6/A7 slices.

## Boxes

- **Box 1 MET:** 34/34, none unmapped, no moved home.
- **Box 2 MET in substance:** A,B,C,D,E,G,H,I have merged designs; F's
  measurement records are explicitly folded into Part C's evidence/placement
  track (parent-drafted §"Atlas workstream F incorporation", not yet merged —
  review only). F is measurement, **not implementation done**: no verdict and
  the live two-way run is unrun (#13107 open); it never settles #9084.
- **Box 3 MET for A,D,E,G,H,I.** **B:** legs exist but only prose-link to
  #9093 (GitHub parent null, sub-issue list empty) → owner attaches existing
  legs natively, **no refile**. **C:** the Atlas-side metadata reader for
  design §7 slices 2/6 is unbuilt and unfiled, so **box 3 is open until a real
  reader issue exists**; recording it merely as a "slice owned by #9095" does
  **not** satisfy box 3. Owner will file after the gap audit. **F:** #13107 is
  the right measurement issue but parentless and really belongs to #9134
  (hot-cache), feeding F → link it, native attach optional.
- **Box 4 MET:** Drew batch #18967; defaults in effect.
- **Box 5 NOT MET:** ledger r8 stale → r9.

## r8 ledger defects

- E "E6/E9 open" → **all 10 closed** (#18764 23:45Z, #18767 09:42Z).
- G "G8 open" → **#18614 closed 09:14Z**.
- I "I2–I6 open" → **#9101 + all 6 closed** (10:42–11:07Z); §2 row and box-3
  text stale.
- E/G/I bodies unticked though evidence says done (housekeeping).
- B design still says #9094 open / #13462 gated; both **CLOSED**.
- **Reviewed, not edited:** ledger §2.1 version-crosswalk (#6020 + Part C
  folds) and Part C's explicit F-incorporation paragraph are parent drafts;
  they are consistent with this audit and satisfy the V2+ and F-fold gaps
  once merged.

## Prior art / V1 / V2+

Designs ground current state in code/issue refs (A 27, B 21, E 29, G 25, I 15,
H 15); H has rejected alternatives, A a flag table. Research is folded by
precise link, not a mandatory `research.md` filename (#9094 is the true study;
F has measurement records). V2+ is now crosswalked to #6020 and Part C in
ledger §2.1 (see `research-reconciliation.md`).

## j-rows / mill-brief

j-rows 34/34 verbatim; tracked on branch at `04c2ecd`, not yet on main — keep
as derived index. Mill-brief was written 2026-11-13 as an **active** spec
("read first"), but its three-file/output contract no longer matches reality.
Keep as historical with a "superseded — not active instructions" banner; point
to the ledger. Do not delete.

## Minimal blockers (for #9091)

1. **C box 3:** file one Atlas reader issue (owner does this after gap audit);
   reword the design's conformance box to cover projection. This — not C's
   design (box 2) — is what remains open.
2. **B box 3:** native-attach existing legs #13455–#13463, #14250, #14251; no
   refile.
3. **F:** link #13107; keep F measurement-only with the Part C fold.
4. **Ledger r9:** refresh E/G/I/B states and box-3 I text.
5. **Mill-brief:** history banner.

Not #9091 blockers: A6/A7 (they complete #9092 results) and the live F run
(it completes #9098 evidence, never a design).

## Not claimed

The original audit itself closed/ticked/re-parented/commented nothing.
Native counts are GitHub sub-issue relations, not prose. F records are
measurement evidence, C fixtures an oracle, not a reader.

## Verified filing follow-through (2026-12-04)

- Existing B legs are now 13 native children of #9093. #13107 is under
  #9098 and #12406 under #9096; no duplicate implementation issues were filed.
- Five C-META Atlas slices are native children of **open** #9095:
  C01 #19497/task27335, C04 #19502/task27336, C02 #19503/task27338,
  C03 #19505/task27339, C05 #19506/task27340. Fresh review additionally
  confirmed one small PM projection/conformance parity tail C06, filed as
  #19510/task27342 (open, correctly labeled, native parent9095, queued, no
  prerequisites). Independent post-write
  readback verified **OPEN**, lifecycle/priority/effort/app labels, acceptance
  and named oracles, exact native blocked-by edges, and five **queued**
  feature-slice pilot tasks with runnable done checks. Readback timestamps,
  labels and dependency numbers are in [receipts](metadata-issue-receipts.json).
- **Queue safety gap repaired and read back:** native issue edges and labels
  alone did not gate broker claims; the initial queued/`blocked_deps:null`
  state was not accepted. The orchestrator repaired the lifecycle graph.
  Independent parent readback verifies task27336 blocked by issue19497;
  task27338 by19497/19502; task27339 by19503/19502; task27340 by19497/19503.
  All four are **blocked**, worker null, with exact active `blocked_deps` and
  broker observations `issue open`. Effective last-check→next-check cadence
  is 900s (raw interval field is null); blocked-until is 72h after recording.
  Tasks27335/27342 remain queued with no hard prerequisites. The Summit owner
  did not claim another task; delegated correction was stopped once the
  orchestrator's repair was reported. Receipts retain actual raw/readback
  fields, not a falsely synthesized lifecycle state.
- Fresh Metadata review found two omitted staging writers and a real
  producer-migration hazard. C01/C05 now cover **eight writer paths**,
  including sweep/classified staging; C05 acceptance tests legacy/envelope
  comparison paths so metadata-only updates are not silently skipped.
  Task27335 has authored scope-correction note27; it was not recreated or
  requeued. C05 also covers repo_docs as the fourth mutable adapter and
  preserves unchanged legacy meta/item/chunk rows (task note29). C03 uses
  an explicit `--test metadata_conformance` target and requires seven cases,
  not a zero-test filtered pass (note30). Fresh review **unqualifiedly approved
  C01–C05** after those corrections; C06 is the small accepted PM parity tail,
  while C07 is not filed because changed-section/no-restamp already exists
  under #12405 and reader-version dispatch belongs to #19503.
- Statement/questions slice **#19504 merged** at
  `ece97fd2ffb9ee4e7a86f492816c7ba465f74d43`, after a fresh workhorse judge
  approved actual diffs: 34/34 exact statement/home cells, unchanged original
  brief body, resolving relative links, and no person-wait/operation grant.
- Metadata follow-through **#19518 merged** at
  `6bb4e08da946db63ee68f4245fce3dca6a4a394a`, including §7.1, six filings,
  receipts/queue evidence and Q10. Ledger r9, F's explicit Part C fold and
  per-A–I research/V1→V2+ reconciliation remain in the final reviewable diff.
- The [fresh whole-deliverable review](full-acceptance-review.md) now gives
  **APPROVE TO MERGE**, with B1/B2 resolved and no design/content gap.
  Only B3 remains: land these final records, read them back on main, update
  #9091's five boxes with exact evidence, then close/complete. No pre-merge
  completion is asserted.

### Remaining five-box gate

| Box                                | Evidence now                                                                                                                        | Remaining action                                                                  |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| 1 — statement inventory            | 34/34 exact, #19504 merged                                                                                                          | final judge confirm no regression                                                 |
| 2 — versioned designs/folds        | A/B/C/D/E/G/H/I on main; F amendment + crosswalk reviewed in diff                                                                   | merge fold/reconciliation; read back main links                                   |
| 3 — granular implementation issues | existing A–I slices plus five Atlas C issues and one PM parity tail; labels/parents/oracles and GitHub + queue hard edges read back | final judge and merge Metadata routing/receipts; no implementation-complete claim |
| 4 — answered/batched questions     | Q1–Q10 register: Q1–Q9 on main via #19504; Q10 Metadata ownership decision/evidence in this follow-through                          | merge Q10; no person wait or operation grant                                      |
| 5 — current checklist              | r9 and this audit reflect live census                                                                                               | merge; update #9091 with exact PR/issue/task evidence                             |

Compact native-child/closure-comment readback additionally confirms A:8,
B:13, C:6, D:5, E:10, F:1, G:8, H:4 and I:6 native children. E/G design closure
comments name landed designs/slices; I says closed as implemented. A6/A7,
D #12406 and F #13107 remain open. B #17643 closed as duplicate→#17640,
which closed as superseded→#14943 (open, parent#14866, blocked by#14942).
Retain that existing hierarchy; #13458 and the live D1 leg are not complete.

C03's stale packet filter is **not acceptance authority**: issue#19505,
task note30 and the audited/read-back queue `acceptance_contract` govern.
The effective command is the explicit integration target, with seven fixture
cases and nonzero tests mandatory. No supported in-place payload edit exists;
raw stale payload is preserved transparently, not accepted as a green check.

Next implementation remains A6/A7 reports, B live mesh legs (including the
existing #14943 D1-plane follow-through), C reader/writer work, D #12406
remediation and F #13107 measurement. This is not a reason to
claim those workstreams complete, nor to keep a finished design-and-ticketing
starter open after its own five boxes have evidence.
