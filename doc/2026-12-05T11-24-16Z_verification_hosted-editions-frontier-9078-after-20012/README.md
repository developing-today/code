# Frontier re-verification — #9078 hosted editions (slice #20127)

- Recorded: 2026-12-05T11-24-16Z (UTC) by lane 0437-C (Archer, alpha DRIVE, AUTHOR programme slices, 2026-12-05).
- Parent: #9078 — epic: hosted editions (PM service, ID service, fleet tool as Cloudflare Workers equivalents). Parent stays OPEN; this slice does not close it.
- Previous frontier slices: #20007 (record 2026-12-05T04:00Z, PR #20039) and #20012 (record 2026-12-05T04:09Z, PR #20032, merged 2026-12-05T10:20:54Z).
- Method: parent body + comments claim-scanned firsthand this lane (fleet gh); native sub-issue roster read live via the sub-issues API; post-#20012 landings read from the merged-PR list. Transport gate: this lane's spaced 3-leg `fleet gh api rate_limit` PASS 3/3 rc=0 parseable (2026-12-05T10:38:44Z / 10:39:44Z / 10:40:45Z).

## Roster (live, 14 native sub-issues)

Open (2): #9079 (PM service, Workers edition) and #9086 (SSO relying-party integration).
Closed (12): #9080, #9081, #9082, #9083, #9084, #9085, #9087, and frontier slices #19340, #19431, #19821, #20007, #20012.

## Movement since the #20012 record (2026-12-05T04:09Z)

The component roster is unmoved — #9079 and #9086 carry no new landings — but the hosted PM surface the epic exists to produce kept landing on main, firsthand from the merged-PR list:

- PR #20043 MERGED 2026-12-05T04:52Z — pm-stack: aggregator opts into embedded projector listener.
- PR #20087 MERGED 2026-12-05T06:43Z — pm-console: canonical /health path.
- PR #20090 MERGED 2026-12-05T07:55Z — pm-notify: deploy through Actions release gate.
- PR #20099 MERGED 2026-12-05T08:27Z — pm-frontdoor: redirect projects at edge.
- PR #20101 MERGED 2026-12-05T08:38Z — pm-edge test: all-actions worker registry.
- PR #20093 MERGED 2026-12-05T08:59Z — pm-aggregator: saved views cut over to Turso backend.
- PR #20107 MERGED 2026-12-05T09:43Z — pm-front-door: publish target route manifest.
- PR #20112 MERGED 2026-12-05T10:24Z — pm-front-door: render unknown-route pages.

## Verdict

Frontier MOVED at programme level, UNMOVED at component level. The two open design components (#9079, #9086) remain the epic's frontier exactly as the #20007/#20012 records found them, and the operator-gated #19822 satellite-board flip recorded there still stands as a remainder. What changed is the surrounding hosted surface: eight PM-service/front-door PRs landed after the last record, so the editions the components describe are progressively live even though the component issues themselves have not moved.

## Wake

WAKE-0437C-9078: when #9079 or #9086 records a new landing, or the #19822 operator flip is executed, the next frontier slice re-verifies this roster against that movement.

Key: 0437-C · Slice: #20127 · Parent: #9078
