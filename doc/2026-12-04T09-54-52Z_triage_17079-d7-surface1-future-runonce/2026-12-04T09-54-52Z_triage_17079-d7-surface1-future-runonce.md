# D7 triage — Surface 1 sub-slice 7: the future runonce rows (#17079)

Issue: #17079 (C2-S4 of #9570), D7 Surface 1 (Muse cron) triage,
sub-slice 7, claimed by lane 0337-E
(https://github.com/developing-today/code/issues/17079#issuecomment-7407986981).
Date: 2026-12-04. Source of truth: `doc/fleet-schedule-registry.md`
as read on main `53b31ea5fe1c0ea2d8b37f75e57ca17503792e44`, per design
D7/D8 in `doc/2026-11-26T07-52-58Z_design_c2_event_pipeline/`
(PR #15450). Prior sub-slices: 1 (small surfaces, PR #19541),
2 (watchdog/probe + spent runonce, PR #19543), 3 (feed-pulse
family, PR #19552), 4 (queue-worker shifts, PR #19553),
5 (disabled/terminal-state class, PR #19556), 6 (new-issue-
creator family, PR #19557). Cumulative D7 progress before
this record: 92 rows dispositioned.

## Scope

This record dispositions the 4 remaining `runonce` rows of
Surface 1 — every one whose single recorded instant is
still in the future at this record's date (2026-12-04).
Sub-slice 2 (PR #19543) dispositioned the 6 runonce rows
whose instants were already past as retire; this class is
its mirror image, and together the two records disposition
all 10 runonce rows of the surface. The other 73
undispositioned Surface 1 rows are NOT dispositioned here;
they are the named remainder, woken below.

## The future runonce rows: keep (4)

D8's keep class: time-based by nature, not noticing events.
A `runonce` row is the purest form of that case — its whole
schedule is one future clock instant, recorded because the
work belongs to that date (a renewal ahead of an expiry, a
review in its named month, a cleanup closing a dated
sequence). There is no recurring poll for the event log to
replace (not convert), no failure that is the event (not
C3), no hook gap to backstop, and retire — "does nothing
useful today" — is the one disposition that does not fit:
the row's usefulness is entirely in the future instant it
has not reached yet, which is the opposite of the spent
rows sub-slice 2 retired. Keep is a disposition, not a
change: no job here is altered by this record. When each
instant passes, the row joins the spent class and is
re-dispositioned then if it is still recorded.

| id                               | title (as recorded)                                                 | runonce instant               | state   | disposition | reason                                                                                                                                                                                                                                  |
| -------------------------------- | ------------------------------------------------------------------- | ----------------------------- | ------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dns-spending-review-reminder`   | DNS spending review reminder (Jan 2027)                             | `runonce@2027-01-11T09:12:00` | enabled | keep        | A dated spending-review reminder; its single instant (2027-01-11) is still ahead and the recorded purpose — reviewing DNS spending in Jan 2027 — is tied to that date. The instant is the schedule — time-based by nature (D8 keep).    |
| `ghcr-org-pat-renewal`           | Renew the fleet-build GHCR classic PAT before it expires 2027-02-01 | `runonce@2027-01-15T09:12:00` | enabled | keep        | A dated renewal reminder ahead of the recorded 2027-02-01 PAT expiry; its single instant (2027-01-15) is still ahead and exists precisely to fire before that expiry. The instant is the schedule — time-based by nature (D8 keep).     |
| `chatgpt-student-cancel-cleanup` | ChatGPT Plus student reminders cleanup + outcome check              | `runonce@2027-02-24T10:00:00` | enabled | keep        | The cleanup + outcome check closing the ChatGPT Plus student cancel sequence; its single instant (2027-02-24) is still ahead, after the reminder rows that precede it. The instant is the schedule — time-based by nature (D8 keep).    |
| `github-project-token-renewal`   | Renew the GitHub fleet-project-access token (expires Oct 26, 2027)  | `runonce@2027-10-01T09:12:00` | enabled | keep        | A dated renewal reminder ahead of the recorded Oct 26, 2027 token expiry; its single instant (2027-10-01) is still ahead and exists precisely to fire before that expiry. The instant is the schedule — time-based by nature (D8 keep). |

## Basis and limits

- Dispositions rest on the registry rows, as D7 prescribes
  (Surface 1 rows' last review: 2026-11-03, with the amendment
  notes recorded in the registry's Verification section). This
  is a triage of the recorded definitions, not a fresh live
  census of the Muse scheduler; a row whose live state has
  drifted from its record is a registry defect under the
  registry's maintenance rule.
- The two renewal rows rest on expiry dates recorded in
  their own titles (2027-02-01 and Oct 26, 2027). If a token
  is renewed early or its expiry moves, the row's instant
  must move with it — that is operator work on the live
  definition, and the lane that does it re-opens this
  disposition.

## Remainder and wake

- Surface 1 remainder after this record: 73 rows still need
  a named D8 disposition per job on #17079 (cumulative D7:
  96 of ~169 rows), including the 3 disabled rows excluded
  by sub-slice 5 for want of recorded succession. Wake: a
  later lane claims the remainder (or a further bounded
  class of it) by fresh agent-note on #17079 and lands its
  record the same way.
- #17079 stays open: its acceptance also requires the Surface 1
  remainder and the D8 convert rows, the latter waking on
  #17077 closing.

Author: lane 0337-E (alpha DRIVE, 2026-12-04). Key: 0337-E
