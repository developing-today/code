# Verification — hosted-editions programme (#9078) frontier after the 2026-11-30 census

- Slice: #19340 (lane 1237-J, alpha DRIVE 2026-12-03, programme-slices)
- Programme: #9078 — epic: hosted editions — PM service, ID service, and fleet tool as workable Cloudflare Workers equivalents
- Baseline: census slice #17206 (lane 0707-K, 2026-11-30) and roster baseline slice #17158 (lane 0407-K, 2026-11-30), both on #9078
- Reads: firsthand REST reads this lane, 2026-12-03 ~19:10–19:25Z (programme body + all 18 comments; native sub-issue rosters of #9078, #9079, #9086; all 17 comments of #9079; all 16 comments of #12831; the seven H-issues #14259–#14265 read individually)

## Headline

The design roster is unchanged in shape — **9 native children, 7 closed / 2 open** — but the frontier moved underneath it:

- **#9079's gating decision landed today.** The 2026-12-02 triage (task 26666) recorded that the design's acceptance is met but two PROPOSED recommendations needed ratification before #12831 (ReconcileDO). On 2026-12-03T06:42:19Z a `decision:v1` note (by agent-next-20-local) ratified both: one Cloudflare Worker with route modules and a per-board `ReconcileDO` serializing hosted runs; a D1 row as the authoritative writer-of-record lease for hosted and laptop writers, with a monotonically increasing fencing epoch checked before the first mutation and before each hosted mutation batch, failing closed on a missing/mismatched lease. The note explicitly supersedes §5's older tenant-Turso lease location in favour of the #14866 programme's D1 direction.
- **#12831 is unblocked by that decision but not yet implementation-ready.** Its two remaining slices (ReconcileDO orchestration port; laptop `project-reconcile.sh` startup lease guard) were claimed for scoping today by lane 1811-B-GY (xaltha) and verdicted 2026-12-03T07:31:30Z: neither slice has a code surface in this repo today — the guard's target file does not exist here at all, and the port exists only as design prose. Both need a scoping decision before they are pick-up-and-code work. Slice 1 (PR #18880) and the flip runbook (PR #18900) are already landed.
- **#9086's design acceptance is met; its H-roster is 4 closed / 3 open, and none of the seven are native sub-issues.** The 2026-12-02 triage (task 26665) confirms the design landed (PR #14089; the #9077 gap filed on #9077; H1–H7 filed as #14259–#14265) — but the native sub-issue roster of #9086 reads **0** this lane, unlike #9079 whose 8 implementation children are native sub-issues. The H-issues hang off the design by number only.
- **The three open H-issues are one gate chain**: H3 #14261 (deterministic work merged — PRs #15091/#15799/#15958; sole remainder is the live production OAuth pass the account holder performs interactively) blocks H4 #14262 (browser issuance UI merged, PR #18171; waiting on H3 + provider gates), which blocks H6 #14264 (first-consumer full loop; cannot start until H3 + H4 complete; moved today, updated 2026-12-03T01:11:42Z, still blocked).

## Evidence table 1 — the 9 native design children of #9078, read live this slice

| Child                                            | State  | Status / queue labels                    | Updated (UTC)        | Comments |
| ------------------------------------------------ | ------ | ---------------------------------------- | -------------------- | -------- |
| #9079 PM service, Workers edition (design)       | open   | status/in-review                         | 2026-12-03T06:42:19Z | 17       |
| #9080 ID service, Workers edition (design)       | closed | status/blocked, queue/blocked            | 2026-11-26T08:29:36Z | 78       |
| #9081 fleet tool, Workers/TS equivalent (design) | closed | status/done, status/parked, queue/parked | 2026-11-24T07:34:42Z | 54       |
| #9082 store abstraction (design)                 | closed | status/done, status/triaged              | 2026-11-23T20:53:40Z | 11       |
| #9083 tenancy architecture (design)              | closed | status/done                              | 2026-11-23T03:07:15Z | 9        |
| #9084 media/data plane (design)                  | closed | status/in-review, queue/parked           | 2026-11-30T05:13:03Z | 21       |
| #9085 fleet tool v2 in TypeScript (design)       | closed | status/in-review, status/triaged         | 2026-11-27T08:17:32Z | 16       |
| #9086 SSO relying-party integration (design)     | open   | status/triaged                           | 2026-12-02T20:04:43Z | 17       |
| #9087 self-hosted tier (design)                  | closed | status/done                              | 2026-11-22T14:58:53Z | 6        |

Plus this slice (#19340), added as a native sub-issue by this lane: roster 10 at record time.

## Evidence table 2 — #9079's 8 native implementation children

| Child                                       | State                      | Updated (UTC)        | Comments |
| ------------------------------------------- | -------------------------- | -------------------- | -------- |
| #12825 tenant store schema + migrations     | closed (status/done)       | 2026-11-24T00:25:57Z | 3        |
| #12826 hosted collector                     | closed (status/done)       | 2026-11-24T13:13:26Z | 3        |
| #12828 hosted read API parity               | closed (status/done)       | 2026-11-24T13:13:47Z | 5        |
| #12829 Workers dashboard surfaces           | closed                     | 2026-12-01T20:10:15Z | 14       |
| #12830 BoardDO live board state             | closed (status/done)       | 2026-11-26T22:37:09Z | 14       |
| #12831 ReconcileDO + writer-of-record lease | open (status/needs-triage) | 2026-12-03T07:31:30Z | 16       |
| #12832 hosted PM identity wiring            | open (queue/queued)        | 2026-11-29T16:27:46Z | 9        |
| #12833 dual-edition conformance suite       | closed                     | 2026-11-27T04:17:52Z | 13       |

## Evidence table 3 — #9086's H-roster (#14259–#14265; filed, not native sub-issues)

| Child                                  | State                                | Updated (UTC)        | Comments |
| -------------------------------------- | ------------------------------------ | -------------------- | -------- |
| H1 #14259 claim-shape contract         | closed                               | 2026-11-25T09:06:59Z | 3        |
| H2 #14260 identity_link table          | closed                               | 2026-11-26T17:56:17Z | 6        |
| H3 #14261 surface A browser login      | open (status/blocked, queue/blocked) | 2026-12-02T18:19:15Z | 17       |
| H4 #14262 agent credentials + surfaces | open (status/blocked, queue/blocked) | 2026-12-01T20:09:05Z | 26       |
| H5 #14263 sync peer-auth               | closed                               | 2026-11-26T15:18:22Z | 5        |
| H6 #14264 first-consumer full loop     | open (status/blocked, queue/blocked) | 2026-12-03T01:11:42Z | 7        |
| H7 #14265 gate-relaxation drill        | closed                               | 2026-11-27T20:31:27Z | 12       |

## Frontier statement

- **Lane-workable now**: no unclaimed, ungated implementation slice exists under this programme. #12832 (identity wiring, queue/queued, unmoved since 2026-11-29) is the closest candidate; it composes the #9077 session binding whose design side sits in the H-chain, and its own record was not opened by this slice — a future lane should premise-check #12832 firsthand before drawing it.
- **Gated**: #12831 on a scoping decision (its remaining slices have no code surface in this repo, per the 1811-B-GY verdict today); H4 on H3; H6 on H3 + H4.
- **Genuine stops (CORE §5)**: H3 #14261's sole remainder is the account holder's interactive live-production OAuth pass — §5(a) hands-only and §5(b) live production operation; it is recorded on #14261 as the account holder's own decision to perform.
- **Roster hygiene gap (recorded, not fixed by this slice)**: #9086's seven H-issues are not native sub-issues (roster reads 0), while #9079's implementation children are. Linking them is a one-act fix for the next programme-tending pass; this slice records the gap rather than mutating rosters outside its acceptance.

## Wake (machine-checkable)

Next frontier pass is due when any of these fires: (1) #12831 gains a comment after 2026-12-03T07:31:30Z recording a scoping decision or a landed slice; (2) #14261 closes (the H3 live pass performed) — which unblocks the H4/H6 chain; (3) #9086's native sub-issue roster becomes non-zero; (4) #12832 moves (updated_at advances past 2026-11-29T16:27:46Z). On any fire: re-read the rosters live and grade the moved item on its own record.

No frontier issue was closed or re-labelled by this slice. Key: 1237-J.
