# Pool & effort programme (#9399) — frontier re-verification after PR #19980, D4 track complete; programme held open by its epic guard

- Slice: filed by this lane as a bounded slice of #9399, per CORE §5 tracker handling
- Lane: 2107-O (charlie ADVANCE, 2026-12-04) · Seat: archer
- Verified at: 2026-12-05T03:10–03:52Z (all reads firsthand via `fleet gh`, REST + GraphQL, this lane)
- Predecessor landing: PR #19980 (D4 child-outcome reconciliation)

## Question

The D4 track of #9399 (pre-registered trial design) was implemented as five child issues #19789–#19793. After the reconciliation record PR #19980 landed, does any D4 frontier remain, and what is the programme frontier?

## Findings (firsthand, this lane)

- Tracker #9399: OPEN, updated 2026-12-05T02:31:56Z. Its body carries an explicit epic guard: the issue holds work in itself and subtasks completing is never grounds to close it. Last-5 comment scan this lane: D4 planning/reconciliation notes only; no live lane claim.
- PR #19980: MERGED 2026-12-05T02:19:40Z, merge `b65d6800` — reconciles D4-S1 through D4-S5 against current issue, queue, and PR state.
- The tracker's latest comment (2026-12-05T02:31:56Z) records: all five D4 child issues #19789–#19793 are closed and their queue tasks done, with merged PR evidence.
- Child landings re-read this lane from the recent-merges census: D4-S3 PR #19858 MERGED 2026-12-04T23:36:30Z (closes #19792); D4-S5 PR #19939 MERGED 2026-12-05T00:01:37Z (closes #19793); the S5 follow-on #19940 is CLOSED by PR #19941 MERGED 2026-12-05T00:06:06Z.
- PR #19980's body likewise keeps #9399 open under the D1–D6 epic guard and records #19940 separately from its merged PR — consistent with the tracker state this lane read.

## Verdict

The D4 frontier is exhausted: all five slices and the S5 follow-on are closed with merged PRs, and the reconciliation record is on main. #9399 itself remains open by design under its epic guard; its frontier is the programme's remaining design-mill tracks beyond D4, which are programme-level work for the mill, not a D4 slice.

## Wake

WAKE-2107O-9399: re-check when a new child issue is filed under #9399 for a post-D4 track, or #9399 shows activity newer than 2026-12-05T02:31:56Z; either discharges this record.

## Scope note

This slice is the re-verification record only. It does not close #9399 (epic guard) and performs no live operation.
