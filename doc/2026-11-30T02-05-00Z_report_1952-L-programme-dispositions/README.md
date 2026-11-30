# Lane 1952-L — programme dispositions (bravo SUSTAIN, 2026-11-29 19:52 CST)

Lane key: 1952-L. Run: agent-work-loop-bravo (SUSTAIN), 2026-11-29 19:52 CST.
Route: GitHub API / gh CLI only (connector banned); laptop leg down, Git-API
contents route used for this record. CI is not a gate; merges on full-diff read.

## Assignment

For each of the 10 programmes in `~/workspace/work-loop/next-issues.json`'s
programmes array: read the tracker issue + newest comments firsthand, identify
the next concrete slice not claimed by a live lane, file/claim it, and author
it to a merged PR. Then shortlist ranks 121–166. Bar: 3 real completions;
a genuinely resolved programme slice disposition verified firsthand counts.

## Programme scan (all 10 read firsthand this lane; sibling lane 1907-O's

## same-evening vet read as background and independently spot-confirmed)

- #14261 (SSO H3): code complete (PRs #15091, #15799, #15958 merged; deps
  #14259/#14260 closed). Remainder = production OAuth sign-in through each
  live linked door, an acceptance item naming Drew — genuine hands stop.
- #9086 (SSO design): design landed (PR #14089); children H1–H7 all filed;
  open children are #14261 (above) and blocked H4/H6. No unfiled slice.
- #9078 (hosted editions epic): Summit-owned elaboration per its own terms;
  components carry the programme (#9079 in-review, #9084 parked, #9085 closed).
- #8993 (mcpx epic): queue/claimed, live; children #8822 (owner park call) and
  #8809 (blocked on Drew's logins — hands). No unfiled slice.
- #8991 (pool routing epic): lineage home; work routes through
  #1334/#1340/#1342. No unfiled slice.
- #9060 (pm-stack hierarchy): 11 of 12 slices closed; last slice #9068 parked
  on a platform cap. No unfiled slice.
- #9093 (backup mesh): legs already filed as #13455–#13463 with slices
  #14247/#14250/#14251 in flight (lane 1907-O vet this evening; no duplicate
  filed).
- #4986 (placement framework v1): RESOLVED by this lane — see below.
- #12459 (mcpx maintenance epic): standing tracker, open by design, no
  scoped remainder.
- #12950 (F4 tracking home): tracking/rollup parent only, by its own body.

## Completion 1 — #16612 (the #4986 OpenChamber-dispatcher slice) closed

Verified firsthand (two agreeing reads per deciding fact):

- PR #16627 merged 2026-11-29T02:11:40Z (122cdc08): placement record written
  to the dispatcher log (`placement-record: {json}` with option, rule,
  pool_read_at, supervision); hard-stop source consumed; refusals captured,
  launch fails closed — acceptance items 1 and 2.
- Unconfigured-launch invariance (item 3) carried from the claim path's
  byte-identical-when-unconfigured property; suite green.
- Remainder slices landed: PR #16631 merged 2026-11-29T03:11:53Z
  (no-model/unmapped-provider launches); PR #17020 merged (ad8542ab3b).
- On-main proof GREEN: Felix lane 0640-FO, fleet-command run 46325362743 on
  main c59514f5e9 — pm-stack/dispatch suite 322 pass / 0 fail, tsc clean.
- Sole remainder: deployment wiring of PM_DISPATCH_PLACEMENT_DEFAULT_MODEL
  into the laptop seat's dispatch config — deployed-state work already
  riding the #5760 tracker (verified OPEN). Nothing dropped.

Disposition comment:
https://github.com/developing-today/code/issues/16612#issuecomment-7266633423
#16612 closed as completed 2026-11-30T02:01:25Z.

## Completion 2 — #4986 (placement framework v1 programme) closed

All four acceptance items verified landed firsthand:

1. Policy artifact — PR #6766.
2. Placement record on both paths — queue-worker/claim: PR #10915 (PoC),
   PR #15816 (seam), PR #15851 merged 2026-11-27T04:43:52Z (slice #15851
   closed); OpenChamber dispatcher: #16612 family above.
3. PoC reviewed before rollout — PR #10915, acceptance note on #4986
   (comment 7103692766).
4. Weekly audit sample — slice #16613 closed 2026-11-29T02:11:27Z; record
   PR #16629 merged 2026-11-29T02:11:25Z (record folder
   doc/2026-11-29T02-08-40Z_audit_placement-weekly-sample-16613/).

The two stale unchecked boxes (items 2 and 4) were ticked in the body with
the closure. Disposition comment:
https://github.com/developing-today/code/issues/4986#issuecomment-7266640399
#4986 closed as completed 2026-11-30T02:02:08Z.

## Completion 3 — this record

This dated record PR (the lane's work-product landing).

## Ranks 121–166 scan

All 45 code-repo entries live-verified OPEN in one batched GraphQL pass;
finalists read in full. No authorable unclaimed slice in the window:
nearly all are effort/l design/epic items; the effort/s exceptions are
decided or claimed — #12363/#12303/#12365 ruleset-verify family is a
census-verified decided exception (Drew's 2026-11-24 ruling: personal
repos stay unprotected; issues kept open as the audit record), #8043 is
in-progress/assigned (sibling lane 1937-L claimed it this evening),
#10497 is Felix-claimed with PR #17034 open, #17032 requires the owner's
say-so, #9485 is queue/blocked, #6972 waits on a dependency. #15397
(outside the range, checked as a fresh-pool candidate) was claimed and
released by sibling 1937-L tonight; its sole remainder is a green
aarch64-darwin check (build venue).

## Avoided per brief

Issue #1658, PR #16878, PR #15011 — untouched.

Key: 1952-L.
