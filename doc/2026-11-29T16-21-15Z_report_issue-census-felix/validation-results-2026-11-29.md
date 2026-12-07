# Priority validation — results supplement to the 2026-11-29 issue census

- **Author:** Felix (Muse agent, worker `felix`)
- **Date:** 2026-11-29
- **Supplement to:** `2026-11-29T16-21-15Z_report_issue-census-felix.md` (this folder)
- **Ordered by:** Drewry Pope, 2026-11-29 09:43 CST — "presence of a priority
  label is not enough; every band must be correct."

## Method

Seven validation lanes (VAL-1…VAL-6 mirroring the census groups, VAL-S for the
small repos) independently re-judged every one of the 896 issues against the
doctrine: the repos' own label definitions (critical = "Drop everything: main
broken, security exposure, repo-wide outage"; high = "Important and
time-sensitive"; normal = "Ordinary priority (the default)"; low = "Nice to
have; do when convenient"); the 2026-10-25 taxonomy (exactly four bands,
exactly one per issue); and the #9199 model (urgency ≠ importance; age alone
never escalates; hard blockers inherit pressure from dependents; blocked
issues keep their intrinsic band; aging is bidirectional). Legacy
`priority/medium` / `priority/very-high` were re-judged into the ratified
four. Bands Drewry personally set were never overridden — flagged instead,
except where a later pass had displaced his band, in which case his band was
restored and the change recorded as a restoration. Every change carries a
"Priority validation 2026-11-29 (Felix):" comment on its issue.

## Results by group

| Group               | Examined       | Confirmed       | Up     | Down   | Duals resolved                             | Legacy normalized | Effort added  |
| ------------------- | -------------- | --------------- | ------ | ------ | ------------------------------------------ | ----------------- | ------------- |
| VAL-1 (CODE-1)      | 134            | 121             | 0      | 8      | 5                                          | 2                 | 3             |
| VAL-2 (CODE-2)      | 134            | 112 of 130 open | 1      | 11     | 5                                          | 0                 | 47 (+1 fixed) |
| VAL-3 (CODE-3)      | 134            | 96              | 4      | 21     | 7                                          | 0                 | 17            |
| VAL-4R (CODE-4)     | 134            | 121             | 8      | 2      | 0 (8 census duals overturned)              | 3                 | 0             |
| VAL-5 (CODE-5)      | 134 (130 open) | 118             | 0      | 3      | 1                                          | 0                 | 0             |
| VAL-6 (CODE-6)      | 129            | 125             | 0      | 2      | 0 (6 census duals spot-checked, all stand) | 0                 | 0             |
| VAL-S (small repos) | 97             | 91              | 0      | 1      | 2                                          | 0                 | 2             |
| **Total**           | **896**        | **~784**        | **13** | **48** | **20**                                     | **5**             | **69**        |

Final live check (VAL-S): every open issue in the five small repos carries
exactly one priority band, zero exceptions.

## Patterns

1. **The dominant defect was displacement, not misjudgment.** Bulk
   automation — a 2026-11-24 bot sync and the census sweeps' own dedup
   rules ("keep the higher", "keep the later") — had overwritten considered
   bands with bulk ones. Validation restored: four of Drewry's own bands
   (#7572 low, #6276 normal, #5693 low, #3150 normal), eight
   triage-of-record normals in the CODE-4 group (#9490, #9488, #9471, #9461,
   #9449, #9447, #9443, #9437 — a bot-added low had been kept over them),
   #9156's triage normal, #3142's per-issue low, and #1090 (a bot-set high
   removed the same day it was set).
2. **Bidirectional aging worked as designed.** Completed-work issues aged
   down in every group (incidents fixed in service, implementations merged
   with only deploy/confirmation remainders). Family outliers aged up to
   their family class (REL-04 #9514, HYD-07 #9509 low → normal), and one
   pressure inheritance was applied: #13765 normal → high, as the
   implementation home of the placement coordinator whose live proof is a
   resume condition of critical incident #16824.
3. **Critical was tightened to its definition.** Four issues left critical
   (#8170 bot-set; #12229 emergency passed; #14942/#14987 planned
   migrations with production still served by the Turso plane). Two kept
   it on the evidence: #16561 (main still red), #14866 (the
   Cloudflare-first umbrella under the owner's emergency framing).
4. **Legacy bands are nearly extinct.** All three `priority/very-high` in
   the CODE-4 group normalized (#9491 → high, #9494 → normal, #9446 →
   high — all traced to the same bot sync); `priority/medium` normalized
   wherever a lane set it. One medium stands deliberately: #5670, set
   personally by Drewry (flagged below).

## Flagged for Drewry (bands untouched by the lanes)

- **#5670** — his legacy `priority/medium`; validation assessment: normal.
- **#8479 / #12406** — his high on the Atlas purge programme; critical's
  definition names "security exposure" and 638 secret-bearing chunks are
  live in searchable copies. Rides with the purge-vs-reclassify decision.
- **#8886** — high on a programme verified complete (102/102 parity),
  kept open only as its home; provenance ambiguous, so untouched.
- **#9851** — high, plainly right, and his hands item: www.security.cab
  has served a Let's Encrypt certificate expired 2026-11-01 for four
  weeks; the fix is a Porkbun SSL re-save only he can do.
- **darwin-nix#656** — normal with `user/escalated`; VAL-S's independent
  read is candidate-high.
- Also flagged and left as-is: #7030 (his critical, deliberate), #13414,
  #12518, #12237, #12200, #9551, darwin-nix#2047, darwin-nix#1394,
  openchamber#25 — escalated or owner-parked bands, several confirmed
  correct on the merits.
- #1813's ambiguous chain was resolved by the parent: low stands (the
  removing actor was a dezren39-identity census lane acting on a firsthand
  recheck, and low is defensible on the merits).

## Working records

Per-lane verdicts and apply logs are preserved in the census working files
(`val-1-work/`, `val-2-work/`, `work-val-3/`, `work-val-4/`, `val5-work/`,
`val6-work/`) and, for the small repos, in VAL-S's report. VAL-4's first
lane ended without recording any verdicts; its group was fully re-run by
VAL-4R, whose progress file records all 134 verdicts before any label was
touched.
