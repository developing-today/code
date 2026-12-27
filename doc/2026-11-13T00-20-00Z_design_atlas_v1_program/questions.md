# Atlas v1 mill — current decision register (task 15341, #9091)

**Status:** current decision record, written 2026-12-04 and revised the same
day. It records, for every open question in the Atlas v1 design set, the
explicit options, the owning design's recommendation, the safe default in
effect for this design-only task, and the technical/operational prerequisites
that would unlock a later change. It **links** the
[Drew batch](../2026-12-03T08-15-00Z_questions_atlas_v1_drew_batch_9091/note.md)
rather than replacing the owning designs; those designs remain the authority
for their content. Current state is the
[design-set ledger](../living/atlas-v1-design-set-ledger.md).

This register is a **decision record, not an active instruction**, and it
**does not authorize any operation beyond task 15341's design-only work**.
Under [FDR-0013](../decisions/FDR-0013-no-owner-decision-gates.md) and the
[decide-and-proceed skill](../../.agents/skills/decide-and-proceed/SKILL.md),
a product/design/scope choice is the owning workstream's to make on evidence;
it never becomes a wait on a person. This register therefore **replaces the
agent-authored "Gate: Drew" / "needs a human answer" phrasing** that earlier
drafts of this batch and register carried: that phrasing had no source in
Drew's own words and is hereby superseded. Only a genuine **hands** step
(physical, interactive-login, payment, signature) may wait.

**Box 4 (#9091) is satisfied by questions answered _or_ batched.** The
acceptance text reads "Open questions answered in the mill or batched to
Drew with options + a recommendation." Every question below has a safe default
already in effect, so **no human answer is required for design-mill
completion**. An answer only turns something on or confirms the default.
Nothing here enables a schedule, ingests personal data, runs a backfill, or
compacts/deletes an archive.

Sources: [query-as-data §4.5/§8](../2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md)
(G), [backup mesh §1/§7](../2026-11-23T16-34-18Z_design_backup_mesh/note.md)
(B), [continuous ingestion §7](../2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/note.md)
(E), [search v1 §7](../2026-12-02T23-02-56Z_design_atlas_search_v1_9092/note.md)
(A), [sources inventory §4c/§6](../atlas-sources-inventory.md), and
[proto §K](../2026-11-12T23-59-00Z_design_atlas_v1_proto/note.md).

## Q1. Archived query answers — forever, or forever with compaction? (G, #9099)

| Option                                             | What it does                                                                                                                                                                    |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Forever, uncompacted                            | Keep every execution of every query exactly as served.                                                                                                                          |
| B. Forever with compaction **(recommended by §G)** | Keep every distinct answer; collapse _consecutive identical_ executions (same served set and versions digest) to first + last + count. Lossless in content; nothing is deleted. |
| C. Time window                                     | Retire answers older than a set age. This defeats the archive's cross-time purpose.                                                                                             |

- **Recommendation:** B is the design's recommendation and a **non-activated next-slice feature**.
- **Safe default in effect for this scope:** **retain all, uncompacted**, with the `query-archive` class in `dry-run`; nothing is compacted or retired.
- **Unlock path (G, #9099):** turn B on only as its own slice, gated on (a) the #6041 rule-engine `dry-run` showing a content-equivalent result, (b) a backup/restore test proving the compacted form is recoverable, and (c) tests on the first/last/count collapse. No owner answer is a release condition; no destructive step is in scope here.

## Q2. Delete Protection — any database that must stay deletable? (B, #9093)

| Option                         | What it does                                                                                         |
| ------------------------------ | ---------------------------------------------------------------------------------------------------- |
| A. No exceptions **(decided)** | Protection stays on for every Turso database.                                                        |
| B. Named exceptions            | Each exception names the database and why it must be deletable without first turning protection off. |

- **Recommendation / decision:** A. Protection is on for all 42 databases (verified per DB 2026-11-17); the mesh design records no exceptions. This register **chooses no exceptions**.
- **Safe default in effect:** A, unchanged.
- **Unlock path (B, #9093):** a future named exception is a **documented operational change** — a PR that names the database, states why, records the protection-off step and its audit, and restores protection after. It is not a person-approval gate; a deliberate delete still works by turning protection off for that one database first.

## Q3. Turn ingestion schedules on (#7969 / E, #9097)

| Option                                                | What it does                                                                                      |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| A. On — one timer family **(the recommended design)** | Laptop runs the 15-minute drain plus hourly and daily slots, each `atlas-sweep run-once` per leg. |
| B. Off — keep manual/dry runs only **(in effect)**    | Design and per-leg `run-once` requests exist; no timer is installed.                              |

- **Recommendation:** A is the design's target. **This design-only task keeps it off.**
- **Safe default in effect:** B — **off**. No schedule, timer, webhook or cron is enabled by this register. #7969 closing does **not** permit enabling now.
- **Unlock path (E, #9097):** an enabling slice needs (a) the correct runner version, (b) its config checked against the per-leg `run-once` contract, (c) a `doc/fleet-schedule-registry.md` row in the same PR, and (d) a verification run showing each leg drains and records its cursor. Those prerequisites, not an owner answer, govern.

## Q4. Ingest OpenCode reasoning text (E, #9097; inventory §4c)

| Option                                                                | What it does                                                                                              |
| --------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| A. Yes, opt-in `reasoning` chunk kind **(recommended design target)** | Adds reasoning text as a separately classed, opt-in chunk kind after the plain-text OpenCode leg is live. |
| B. No **(in effect)**                                                 | Reasoning text is never ingested.                                                                         |

- **Recommendation:** A is the design target, only as the opt-in kind and only after E5's plain-text leg runs.
- **Safe default in effect:** B — **off** (no reasoning text ingestion).
- **Unlock path (E, #9097):** a future scope change needs a stated **content/classification purpose** (which reasoning text, under which sensitivity/`chunk kind`, with retention and disclosure), plus the E5 prerequisite. It does not need, and must not claim, a blanket human permission.

## Q5. Slack channels (E, #9097; inventory §6)

The unit of change is **one named channel**, not "Slack".

| Per-channel option                     | What it does                                                                                   |
| -------------------------------------- | ---------------------------------------------------------------------------------------------- |
| A. Allowlist this channel              | Ingest that channel's export delta since the landed cursor; bots and heartbeat posts excluded. |
| B. Exclude / leave off **(in effect)** | Do not ingest that channel; it stays outside the allowlist.                                    |
| C. Whole workspace (not recommended)   | Ingest every channel's delta; broad access.                                                    |
| D. No Slack leg at all                 | Defer the whole leg; E7 stays only as a design/`run-once` slice.                               |

- **Recommendation:** A only for a short, explicitly configured list of channels, each with a stated lookback and exclusions; otherwise B/D.
- **Safe default in effect:** B/D — **off**; **no channels are supplied, so the allowlist is empty and no channel is ingested**.
- **Unlock path (E, #9097):** a future **configured named allowlist** (channel IDs + lookback + exclusions) in config, then E7 (#18765) runs for exactly those channels. This is never a whole-workspace grant.

## Q6. Gmail and Drive (E, #9097; inventory §6) — _batch left this without a recommendation_

| Option                                    | What it does                                                                             |
| ----------------------------------------- | ---------------------------------------------------------------------------------------- |
| A. Remain off **(in effect)**             | No leg until a bounded mailbox/Drive scope is actually specified.                        |
| B. Bounded leg after a scope is specified | Ingest only a named account/label/folder, lookback and exclusions, as its own leg issue. |
| C. Broad mailbox/Drive access             | Not recommended; excessive and privacy-loaded.                                           |

- **Recommendation:** A in effect; B only after an explicit, bounded scope exists.
- **Safe default in effect:** A — **off**; **no mailbox/Drive leg is scoped in this task**.
- **Unlock path (E, #9097):** a future leg needs a written bound (account, label/folder, lookback, exclusions) and its own leg issue with acceptance tests. No broad access, and no invented human-approval gate.

## Q7. Backfills past the #6019 bound, including first passes (E, #9097) — _batch left this without a recommendation_

| Option                                 | What it does                                                                        |
| -------------------------------------- | ----------------------------------------------------------------------------------- |
| A. Remain off **(in effect)**          | Each backfill/first pass needs its own bound before it runs.                        |
| B. Bounded per-leg first pass          | Allows a first pass only within a recorded per-leg bound (source, range, item cap). |
| C. Broad pre-approval beyond the bound | Not recommended; unbounded cost and data reach.                                     |

- **Recommendation:** A in effect; B only as a separately recorded per-leg bound.
- **Safe default in effect:** A — **off**; **no large backfill is scoped in this task** and the #6019 bounds are unchanged.
- **Unlock path (E, #9097):** a future backfill needs a per-leg **manifest** (source, range, item cap) plus a **budget** check, and a run that stays inside both. No human gate; the bound itself is the control.

## Q8. Widen the ID leg beyond Drew's own identities (E, #9097)

| Option                                          | What it does                                                          |
| ----------------------------------------------- | --------------------------------------------------------------------- |
| A. Keep the current narrow gate **(in effect)** | Ingest only Drew's own identities; no widening.                       |
| B. Widen after per-reader visibility is proven  | Uses the #13583 visibility model, then the same narrow, tested scope. |
| C. Widen now                                    | Not recommended; bypasses the unresolved visibility model.            |

- **Recommendation:** A.
- **Safe default in effect:** A — narrow gate, unchanged.
- **Unlock path (E, #9097):** widen only after an **actual per-reader visibility proof** from #13583 (its tests/oracle showing derived graph and search results per reader profile), not merely the issue's `user/review` label — that label is not a hold. Then a narrow, tested widening slice; no person-approval gate.

## Q9. Which second embedder, if two pass the oracle? (A, #9092)

| Option                                                                 | What it does                                                                  |
| ---------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| A. Cheaper self-hostable passing candidate **(recommended / default)** | If ≥2 candidates pass the benchmark oracle, pick the cheaper self-hosted one. |
| B. Highest-scoring candidate regardless of cost                        | Not recommended absent evidence it is needed.                                 |
| C. No second embedder yet                                              | Keep Snowflake Arctic alone until the oracle runs.                            |

- **Recommendation:** A, per the §A design. This is a **routine §A choice made on benchmark evidence**, recorded by dated amendment; it is not an owner question.
- **Safe default in effect:** A — cheaper self-hostable passing candidate; the question activates only when the benchmark shows two passing.
- **Unlock path (A, #9092):** the benchmark oracle (#18632/A6) must show two passing candidates; then §A records the cheaper self-hosted one. A real **payment or login** that only a person can complete is the only hands-shaped exception, and it would be stated as such — not a hypothetical privacy/spend gate.

## Operational defaults and corrections

- **Branch/worktree:** reuse `queue/15341-muse-send` in this worktree;
  current `main` was merged **into** it at `e140d1a8adf`. That is not a
  claim that this branch's PR has landed. After a PR merges, its branch is
  retired and subsequent acceptance slices use a fresh branch in the same
  worktree. No rebase, force-push or history replacement is used.
- **`j-rows.md`:** the numbered **statement cells are unchanged**; the parent
  added only an intro block, and the other audit owns the statement comparison.
- **`questions.md` is a decision record, not an active instruction**; it
  supersedes the earlier agent-authored wait phrasing and authorizes nothing
  beyond task 15341.
- **Unreviewed scratch excluded:** the earlier stopped session's unreviewed
  scratch drafts are not imported, not reviewed and not deleted; they stay as
  evidence and are not part of the design set.
- **Old brief archived in place:** `mill-brief.md` is retained as the historical
  2026-11-13 record with a dated header pointing here. This register records
  current choices; the task packet and current repository rules govern work.
  The numbered statement cells in `j-rows.md` remain verbatim.
- **§C gap — follow-on issues, do not implement:** the ledger's Atlas-side
  Metadata reader gap (§C §7 slices 2 and 6) is recorded for follow-on issue(s)
  under #9095; this design run records them rather than implementing a reader
  (§C stays additive and #9084 remains undecided).
- **Summit route retained:** the session stays on `opencode-route/summit`; no
  in-session model switch. Subsessions dispatch on
  `opencode-route/workhorse`.

## Contradictions — resolved by decision

1. `mill-brief.md` said every workstream reads it and follows it. **Decided:**
   it is now historical only; the dated header says so and points here.
2. The batch records Q6 and Q7 as having **no recommendation**. **Decided:** the
   safe default is **remain off**, and no broad access is granted.
3. Q3 cited #7969 as the gate, but #7969 closed 2026-11-30. **Decided:** closing
   #7969 does **not** permit enabling schedules; an enabling slice must satisfy
   the runner/config/registry/verification prerequisites above.
4. Q2 cited backup-mesh §7 (PITR/restic age bands) for Delete Protection, which
   is §1. **Decided:** the citation is corrected; the content (no exceptions) is
   right.
5. Q8 was "not asked yet" yet also a gated switch. **Decided:** the narrow gate
   stays until an actual #13583 per-reader visibility proof exists; the
   `user/review` label is not a hold.
6. Q1's "nothing is deleted" and "compaction" read uneasily. **Decided:** this
   scope retains all in `dry-run`; the recommended B compaction is a
   non-activated next slice that needs content-equivalence, backup/restore and
   collapse tests, and it deletes nothing.

## Q10. Metadata ownership without refiling landed PM/VFS work (decided 2026-12-04)

- **Options:** (A) leave remaining behavior only in #9095's design enumeration;
  (B) one oversized reader-and-all-producers issue; (C) independently workable
  Atlas registry/identity/reader/conformance/adoption slices, one small PM
  parity tail, and explicit folds for already-implemented behavior.
- **Recommendation / decision:** C, supported by the code/deduplication audit
  and fresh Metadata judge. Filed #19497, #19502, #19503, #19505, #19506,
  plus #19510 for only the unasserted PM projection/coercion parity tail.
  #12405 / `classify::review_schema_change` already own changed-section
  selection/no-restamp; #19503 owns published-version reading. No C07 planner
  duplicate is filed. The first real v2 candidate must supply its adapter;
  this decision does not publish a version or rewrite legacy metadata.
- **Operational guard:** GitHub issue blockers and labels alone did not gate
  queue claims. Exact queue hard edges were repaired by the external
  orchestrator and independently read back; C02–C05 tasks are blocked with
  worker null and broker observations, while C01/C06 are queued. The Summit
  owner kept task15341 and did not claim follow-on work.
- **Evidence:** [filing receipts](metadata-issue-receipts.json),
  [queue readback](queue-dependency-repair.json) and
  [accepted ticket scopes](metadata-implementation-issues.md). Eight writer
  paths/four mutable adapters retain unchanged legacy bytes and still detect
  genuine source changes. No production data, schedule or schema operation
  is authorized by this decision.
