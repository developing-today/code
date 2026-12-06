# SSO landings reconciliation — #9086 under #9078 (slice #20439)

- Recorded: 2026-12-06T10:32:04Z (UTC) by lane 0407-X (Archer, charlie ADVANCE, PROGRAMMES slice, 2026-12-06).
- Parent: #9078 — epic: hosted editions (PM service, ID service, fleet tool as Cloudflare Workers equivalents). Component: #9086 — design(pm-stack): SSO relying-party integration. Both stay OPEN; this slice closes neither.
- Origin of the slice: predecessor slice #20432 (closed 2026-12-06T10:05:23Z, PR #20436 merged 2026-12-06T10:04:31Z) verified firsthand that two SAML SSO landings in #9086's domain were recorded on neither #9086 nor #9078. This slice records them and reconciles them against #9086's remaining implementation roster.
- Transport gate: this lane's spaced 3-leg `fleet gh api rate_limit` PASS 3/3 rc=0 parseable (leg starts 2026-12-06T10:16:01Z / 10:17:24Z / 10:19:33Z, gaps 83.2s / 129.2s, core remaining 6054 / 6037 / 6013), after a 240s stagger.

## The unrecorded landings, verified firsthand this lane (GraphQL)

- PR #20367 — feat(idp): resume SAML SSO through single-use federated doors — MERGED 2026-12-06T03:59:49Z, merge commit d4795f093d32099609dbd8e1346677baea3913d3.
- PR #20364 — feat(idp): sign truthful explicit SAML authentication context — MERGED 2026-12-06T02:02:58Z, merge commit e5b614322f2557505ccc782bce0b3ab35022da65. (Slice #20432's record printed 02:16:23Z for this PR; the live mergedAt read firsthand this lane is 02:02:58Z, which stands as the corrected value.)
- Confirmation of the gap: #9086's full comment list (25 comments, newest 2026-12-05T22:01:31Z, the oc-code-05 reconciliation triage, task 26957) contains no mention of #20367, #20364, or SAML — predecessor's flag was accurate at filing time. The landing note this slice posts on #9086 is the first recording there.

## Sweep for further unrecorded landings

Merged-PR list (closed, updated-desc, first page of 50) read firsthand this lane: since the #20432 record (2026-12-06T10:01:04Z) the only merges are PR #20436 (the #20432 record itself, 10:04:31Z), #20435 (fix(id-import-notion), 10:02:07Z), #20437 (fix(id-core), ~10:05Z), and #20434 (fix(id-import-atproto), 10:18:45Z). None is in #9086's SSO relying-party domain; the three ID PRs belong to the ID-service surface already tracked by the programme-level frontier records, not to #9086. No further unrecorded #9086-domain landing exists as of this record.

## Reconciliation against the H roster

#9086's remaining implementation, per its own newest comment and verified firsthand this lane (issue reads + GraphQL):

- H3 #14261 — OPEN, status/blocked, updated 2026-12-03T22:40:59Z, 18 comments. Its acceptance carries a `hands:v1 kind=interactive-login` marker (Drew signs in through each linked door) — a CORE §5(a) hands-only step. Neither SAML landing discharges it: they are provider-side (idp) plumbing, not the surface-A browser login.
- H4 #14262 — OPEN, status/blocked, updated 2026-12-05T08:38:35Z. Agent credentials + surface C; depends on H1 #14259 / H2 #14260. The SAML landings do not touch the client-credentials flow it specifies.
- H6 #14264 — OPEN, status/blocked, updated 2026-12-04T10:23:13Z. Depends on H3 + H4; downstream of both, unmoved.

Verdict: the two SAML landings are real provider-side progress in #9086's domain and are now recorded on #9086, but they move none of the three remaining H children — the relying-party frontier of #9086 is exactly where the #20432 record left it. H3 remains the critical path and remains gated on its interactive-login hands step.

## Frontier wake check (WAKE-0322X-9078)

Firsthand this lane: #9079 OPEN unmoved (updated 2026-12-03T06:42:19Z, 17 comments); #9086 OPEN unmoved at tracker level (updated 2026-12-05T22:01:31Z until this slice's note); #19822 (operator writer flip) OPEN unmoved (2026-12-04T20:42:44Z) — the flip has NOT been executed. The wake's frontier condition (a new landing recorded on #9079/#9086, or the #19822 flip) was therefore NOT met at this lane's start, and no new frontier re-verification slice was cut. WAKE-0322X-9078 stands unchanged; this slice is a bookkeeping reconciliation, not a discharge of that wake. (This slice's own landing note on #9086 is a bookkeeping record of already-merged PRs, not a new component landing, and does not by itself trigger the frontier re-verification the wake names.)

Key: 0407-X · Slice: #20439 · Parent: #9078 · Component: #9086
