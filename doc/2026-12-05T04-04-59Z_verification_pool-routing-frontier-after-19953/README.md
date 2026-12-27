# Pool routing (#8991) — frontier re-verification after slice #19953, frontier unmoved

- Slice: #20010 (bounded slice of programme tracker #8991, per CORE §5 tracker handling)
- Lane: 2137-I (alpha DRIVE, 2026-12-04) · Seat: archer
- Verified at: 2026-12-05T03:39–03:57Z (all reads firsthand via `fleet gh`, REST, this lane; binding spaced 3-leg gate passed 3/3, core remaining 5578→5569→5556)
- Predecessor record: slice #19953 / PR #19954 (merged, merge commit `d84459c4137c2aca7350deb663c9b927ecbc7eb3`, slice-landed note 2026-12-05T00:41:46Z)

## Question

After slice #19953 landed, has the pool-routing frontier moved — sole open native sub #9563 updated, #1340's recheck state changed, or a new native sub-issue appeared?

## Findings (firsthand, this lane)

- Tracker #8991: OPEN, labels `status/needs-triage, priority/normal, area/infra, epic, effort/m, kind/infrastructure, kind/tracker, epic/pool-routing`; 22 comments; updated 2026-12-05T00:41:46Z — that update is the #19953 slice-landed note itself. No tracker activity since.
- Native sub-issues re-read live: exactly 3 — #19324 CLOSED (updated 2026-12-03T18:49:44Z), #9563 OPEN (updated 2026-12-02T20:24:50Z), #19488 CLOSED (updated 2026-12-04T05:02:47Z). This slice becomes the 4th on filing. No new native sub-issue has appeared.
- #9563 (pool flag: test Luna #medium as the workhorse-weighted rung) is unchanged since 2026-12-02T20:24:50Z — before the #19953 record.
- The #19953 record's #1340 finding stands as the frontier note for the prose roster: #1340 moved 2026-12-04T15:17:50Z (criterion 1 unmet on the #14863 audit recheck, native blocked_by #16904 added, queue task 25456 parked on 26552). Nothing on the tracker or its native roster post-dates that record.

## Verdict

The frontier is unmoved since slice #19953 landed (~3h): the sole open native sub is untouched since 2026-12-02, no new sub-issue exists, and #1340's parked recheck state stands.

## Wake

WAKE-2137I-8991: re-check #8991; when #9563 updates or closes, #1340's blocked_by #16904 clears or its parked task 25456 discharges, or a new native sub-issue appears, this record is discharged.

## Scope note

This slice is the re-verification record only. It does not claim #9563, #1340, or queue task 25456.
