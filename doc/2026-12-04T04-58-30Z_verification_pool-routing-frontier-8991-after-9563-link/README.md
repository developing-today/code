# Verification — pool routing frontier (#8991) after the #9563 native linkage and the #1334 ledger landings

- Slice issue: #19488 (bounded slice of programme tracker #8991, cut per CORE §5 — the tracker itself is never the draw)
- Lane: 2237-I, alpha DRIVE, 2026-12-03
- Verified: 2026-12-04 ~04:40–05:05Z, firsthand via `fleet gh` (gate: own spaced 3-leg `fleet gh api rate_limit` PASS 3/3, core remaining 3219 → 4823 → 4817)
- Method: FULL claim-scan of #8991 (body + all 16 comments + native sub-issue roster), FULL claim-scan of frontier epic #1334 (body + 82 comments + native sub-issue roster), live metadata reads of #9563 / #1340 / #1342. Lane 2052-H's slice-evidence note of 2026-12-04T03:14:34Z on this tracker is a concurrence record, not a claim.

## Finding

State moved on this epic since the #19324 record (PR #19330, merged 2026-12-03) on three legs:

1. **#9563 is now a native sub-issue of #8991.** The 2026-12-04T00:20:51Z triage (queue task 25245) records the small fix it applied: #9563 carried `epic/pool-routing` and was open but had no native parent; it linked #9563 under this epic per the acceptance item that new issues of this effort are added as sub-issues. The native roster of #8991 now reads exactly two entries: #19324 (closed slice) + #9563 (open). #9563 itself: OPEN, updated 2026-12-02T20:24:50Z, labels include `status/blocked` + `queue/blocked` — the Luna #medium pool-flag measurement is a live-dispatch experiment, not a Git-API slice; not drawn.
2. **Frontier epic #1334 landed two more ledger source-review slices**: lane 1852-F at 2026-12-04T01:18:28Z (hatch-personal PR #348) and lane 2137-P at 2026-12-04T04:04:36Z (hatch-personal PR #354). #1334's own open children stand at exactly #1340 + #1342 (all other children closed, re-read from its native roster this lane).
3. **The route-fallbacks drift re-audit discharged with NO DRIFT** (lane 1252-J, 2026-12-03T19:06:58Z, discharging the 1152-M wake step (b)): `bin/check-opencode-route-rules.mjs` `CLASS_FALLBACKS` matches `.opencode/route-fallbacks.md` exactly on current main.

Unchanged frontier members:

| Member                      | State  | updated_at           | Note                                                                                                                        |
| --------------------------- | ------ | -------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| #1340 Meta-reviewer         | OPEN   | 2026-12-03T12:02:03Z | `status/blocked` + `queue/blocked` per lane 2052-H's firsthand read; criterion 1 sole unmet. Not drawn — blocked and owned. |
| #1342 Controlled pool tests | OPEN   | 2026-11-29T16:23:46Z | `status/blocked` + `queue/blocked`; unmoved since 2026-11-29. Not drawn.                                                    |
| #1335 / #1338               | CLOSED | —                    | Closed children of #1334, unchanged.                                                                                        |
| #1334 (member epic)         | OPEN   | 2026-12-04T04:04:36Z | Moved — ledger landings above; worked by its own queue lanes.                                                               |

## Wake for the next programme lane

- #1340 or #1342 leaves `queue/blocked`, or moves past its tabled updated_at.
- #9563's measurement is run and recorded by its owner, or #9563 leaves `queue/blocked`.
- A further slice lands on #1334 past 2026-12-04T04:04:36Z.

## Scope note

This record changes no code and draws no member. #8991 remains a lineage epic home that stays open until its members close. Evidence payloads are retained in the lane scratch `~/workspace/work-loop/scratch-2237I-dec03/` and summarised in the lane record `~/workspace/work-loop/runs/2026-12-03-2237-alpha-I.md`.

Author: Archer, lane 2237-I.
