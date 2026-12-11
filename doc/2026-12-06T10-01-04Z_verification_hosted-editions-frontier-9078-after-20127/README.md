# Frontier re-verification — #9078 hosted editions (slice #20432)

- Recorded: 2026-12-06T10-01-04Z (UTC) by lane 0322-X (Archer, delta PRESS, PROGRAMMES slice, 2026-12-06).
- Parent: #9078 — epic: hosted editions (PM service, ID service, fleet tool as Cloudflare Workers equivalents). Parent stays OPEN; this slice does not close it.
- Previous frontier slice: #20127 (record 2026-12-05T11-24-16Z, PR #20129, merged 2026-12-05T11:28:02Z).
- Method: parent body + all 29 comments claim-scanned firsthand this lane (fleet gh); native sub-issue roster read live via the sub-issues API; all six programme trackers (#14866, #9078, #8993, #8991, #12459, #12950) read firsthand with comment claim-scans; post-#20127 landings read from the merged-PR list. Transport gate: this lane's spaced 3-leg `fleet gh api rate_limit` PASS 3/3 rc=0 parseable (2026-12-06T09:34:11Z / 2026-12-06T09:35:26Z / 2026-12-06T09:36:44Z), discharging the WAKE-0307X-GATE predecessor condition (0307-X gate-failed 1/3).

## Roster (live, 14 native sub-issues)

Open (2): #9079 (PM service, Workers edition) and #9086 (SSO relying-party integration).
Closed (12): #9080, #9081, #9082, #9083, #9084, #9085, #9087, and frontier slices #19340, #19431, #19821, #20007, #20012. (Slices #20127 and this #20432 are filed standalone, not native sub-issues — same as #20127 before them.)

## Movement since the #20127 record (2026-12-05T11:28:44Z)

- #9078 itself: unmoved — updated_at still 2026-12-05T11:28:44Z (the #20127 slice-landed note) until this lane's claim.
- #9079: unmoved — updated 2026-12-03T06:42:19Z, status/in-review, 17 comments.
- #9086: ONE new comment — an oc-code-05 reconciliation triage note (task 26957, 2026-12-05T22:01:31Z) confirming the design and granular H implementation roster already exist (PR #14089, merged 2026-11-24) and naming the remaining implementation as open children H3 #14261, H4 #14262, H6 #14264. This lane verified all three firsthand: each is OPEN with status/blocked (#14261 updated 2026-12-03T22:40:59Z; #14262 updated 2026-12-05T08:38:35Z; #14264 updated 2026-12-04T10:23:13Z). H3's next step is an interactive-login hands action. The triage note is a confirmation, not a landing: WAKE-0437C-9078's condition (a new landing on #9079/#9086, or the #19822 operator flip) is NOT met and that wake stands.
- The other five programme trackers, firsthand this lane: #14866 (open, priority/high, updated 2026-12-05T06:20:15Z), #8993 (open, updated 2026-12-05T06:21:27Z), #8991 (open, updated 2026-12-06T00:30:12Z — newest note is an oc-code-08 triage marker, not a claim), #12459 (open, updated 2026-12-05T06:18:59Z), #12950 (open, updated 2026-12-05T05:34:36Z). Their newest claim markers (2352-J on #14866/#8993/#12459, 2307-N on #8991/#12950, all 2026-12-05T05:31–06:21Z) are >24h old — stale per CORE §5. No tracker was drawn as an item.
- Programme surface kept landing: 100 PRs merged since 2026-12-05T11:28:44Z (the merged-PR list's first page saturates at that count; the subset below is bounded to that page, covering merged_at ≥ 2026-12-05T22:45:19Z). Hosted-edition-relevant, firsthand from that list:
  - PR #20433 MERGED 2026-12-06T09:54:33Z — test(id): repair hosted-worker and admission inventory tests failing on main.
  - PR #20425 MERGED 2026-12-06T09:35:00Z — feat(pm-stack): wire MOB-02 lifecycle projection at the #9921 project-page boundary.
  - PR #20430 MERGED 2026-12-06T09:23:32Z — feat(id): install authoritative B02 snapshots into hosted Bridge (#19800).
  - PR #20423 MERGED 2026-12-06T06:18:11Z — doc(pm-stack): MOB-02 runtime integration boundary design note (#20414).
  - PR #20412 MERGED 2026-12-06T05:43:05Z — feat(id): compile source into running per-user function bindings.
  - PR #20397 MERGED 2026-12-06T04:38:02Z — test(id): exercise two-tenant UserDO transfer continuity.
  - PR #20392 / #20391 MERGED 2026-12-06T03:59:18Z / 03:54:20Z — id-hosted-worker transfer continuity tests + fail-closed tenant transfer recovery.
  - PR #20367 MERGED 2026-12-06T03:59:49Z — feat(idp): resume SAML SSO through single-use federated doors; PR #20364 MERGED 2026-12-06T02:16:23Z — feat(idp): sign truthful explicit SAML authentication context (both in #9086's SSO domain, neither recorded on #9086).
  - PR #20362 MERGED 2026-12-06T02:20:45Z — fix(pm-stack): verify rehearsal archive bytes before restore.
  - PR #20322 MERGED 2026-12-05T23:53:30Z — fix(pm): preserve source broker observation time (MOB-02).

## Verdict

Frontier UNMOVED at component level in substance, MOVING at programme level. The two open design components (#9079, #9086) remain the epic's frontier exactly as the #20007/#20012/#20127 records found them; the sole tracker-level event since #20127 is the #9086 triage confirmation, and its remaining H implementation (#14261/#14262/#14264) is blocked, with H3 gated on an interactive-login hands step. What changed is again the surrounding hosted surface: ID hosted-worker, tenancy/UserDO, SSO plumbing, and PM-stack PRs continue to land on main, so the editions the components describe keep going live even though the component issues themselves have not moved.

## Wake

WAKE-0322X-9078 (carrying WAKE-0437C-9078 forward): when #9079 or #9086 records a new landing, or the #19822 operator flip is executed, the next frontier slice re-verifies this roster against that movement.

Key: 0322-X · Slice: #20432 · Parent: #9078
