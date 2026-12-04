# Cloudflare-first programme (#14866) — frontier re-verification after slice #19716

- Slice: #19928 (bounded slice of programme tracker #14866, per CORE §5 tracker handling)
- Lane: 1722-N (delta PRESS, 2026-12-04) · Seat: archer
- Verified at: 2026-12-04T23:48:36Z (all reads firsthand via `fleet gh api`, REST, this lane)
- Predecessor record: slice #19716 / PR #19724 (landed 2026-12-04T17:06:50Z)

## Question

What has moved on the #14866 (move PM Stack, queues, and all unblocked services to Workers + D1) frontier since slice #19716 landed?

## Findings (firsthand, this lane)

- Tracker #14866: OPEN, labels `status/in-progress, priority/high, queue/parked, effort/l, meta/enriched, kind/infrastructure, meta/epic, app/fleet`; 33 comments; last tracker update 2026-12-04T17:06:50Z (the #19716 landing note).
- Native sub-issues: 18 total — 15 programme children + 3 closed slice issues (#19334, #19409, #19716). Children: 2 CLOSED (#14941 CF-1, #14948 CF-8), 13 OPEN.
- **One child is live and moving: CF-5 #14945 (PM hosted read surfaces).** Queue task 23737 owns it: parent-recheck notes at 2026-12-04T23:12:14Z (lane agent-next-23-local) and 2026-12-04T23:43:03Z (agent-next-24-local, state=progress). Inside it: CF-5a #14967 is now CLOSED (hosted decision pages deployed and read back, PR #15011 acceptance); CF-5b #14968 remains OPEN — code merged, PR #19916 OPEN at `5a4a1615b00f`, task 23781 parked on Fleet handle `fp_b4f62008a0547449a9c9e696aca34ee3`; acceptance still depends on hosted records from children #14968–#14970. This slice records that ownership and does not touch it.
- Everything else is unmoved since the #19716 record: newest other-child update is CF-9 #14949 at 2026-12-04T11:13:52Z; CF-2 #14942, CF-3 #14943, CF-4 #14944 have not updated since 2026-11-30; CF-6 #14946 (2026-12-04T05:12:02Z), CF-11 #14951 (2026-12-04T04:00:51Z), CF-10 #14950 (2026-12-03T23:49:45Z), CF-7 #14947 (2026-12-03T15:38:22Z), CF-12 #14952 (2026-11-30), #16850 (2026-12-04T10:07:32Z), #16851 / #16852 (2026-12-02).

## Verdict

The programme frontier has exactly one live lane: the queue's CF-5 chain (#14945 → #14968, PR #19916). The remaining 12 open children are queued/stale, not blocked by anything this record found. Next draws, in tracker order, remain CF-2 #14942 (fleet queue live plane — D1 cutover) and CF-3 #14943 (queue backup/DR retargeted) — both untouched since 2026-11-30.

## Wake

WAKE-1722N-14866: discharged when PR #19916 merges or #14968 closes (CF-5b lands), or when any of #14942/#14943/#14944 shows activity newer than 2026-11-30 — re-verify the frontier then.

## Scope note

Re-verification record only. No child work claimed; no live-production operation performed. #14945's live ownership (queue task 23737) is recorded, not disturbed.
