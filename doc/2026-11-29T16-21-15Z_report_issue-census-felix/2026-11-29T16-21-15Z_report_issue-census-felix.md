# Issue census 2026-11-29 — full open-issue examination across six repositories

- **Author:** Felix (Muse agent, worker `felix`)
- **Date:** 2026-11-29
- **Ordered by:** Drewry Pope
- **Scope:** every open issue in developing-today/code (799), dezren39/darwin-nix (25), developing-today-forks/opencode (23), developing-today-forks/openchamber (15), dezren39/hatch (9), dezren39/hatch-personal (25) — **896 issues**

## Method

Every issue was read in full, firsthand: body, all comments, labels, and native
`blocked_by` edges, with blocker states verified live on the day. Each issue
received a census comment recording its strengths, gaps, the fixes applied, and
what remains. Fixes were applied live during the pass: missing or wrong labels,
native blocker edges that existed only as prose, stale `status/blocked` labels
whose blockers had silently closed. Issues were closed only where completion
was verified firsthand against the merged record. Seven census groups worked
in parallel (CODE-1…CODE-6R by issue-number band, SMALL-REPOS for the five
smaller repositories); the working records (per-issue decisions, apply logs,
progress files) are preserved as supplements alongside this report.

## Totals

| Group                  | Examined | Closed | Priority added                                                     | Edges added           | Unblocked |
| ---------------------- | -------- | ------ | ------------------------------------------------------------------ | --------------------- | --------- |
| CODE-1 (#16811–#13974) | 134      | 0      | 20                                                                 | 21 (−4 stale removed) | 6         |
| CODE-2                 | 134      | 1      | 17                                                                 | 5                     | 4         |
| CODE-3                 | 134      | 0      | 21                                                                 | 2                     | 11        |
| CODE-4                 | 134      | 0      | 0                                                                  | 20                    | —         |
| CODE-5                 | 134      | 4      | 0 (7 bands corrected)                                              | 9                     | 3         |
| CODE-6R (oldest band)  | 129      | 0      | — (6 duals resolved, 1 legacy normalized)                          | 10                    | 2         |
| SMALL-REPOS            | 97       | 0      | assessed in text; applied as labels to all 34 personal-repo issues | 7                     | 2         |
| **Total**              | **896**  | **5**  | **58+**                                                            | **~74**               | **~28**   |

Kind/status label fixes were applied on well over a hundred issues in
addition to the priority and edge work above.

## Closed as already complete (verified firsthand)

- code#13623 — airtight completion record.
- code#6651 — implementation PR #15709 merged.
- code#8242 — all slices landed (PRs #15062, #15153, #15843).
- code#8427 — off-box OpenClaw watch live and drill-proven 2026-11-22; has
  since fired on a real outage.
- code#6290 — design PR #16496 merged; breakdown filed as #16499–#16503.

CODE-3 additionally found 49 issues already complete in substance but not
closable by a census lane (close reserved to a reviewing workflow, or a final
acceptance step outstanding); each is recorded on its issue.

## Findings

1. **Dependency graphs lived in prose.** The bedside-and-away programme
   (#9359 + #9365–#9372) carried its whole dependency graph as text; the
   census converted it to 24 native edges (including four on #9369 that the
   original breakdown had omitted). The 7-issue #2174 family was likewise
   tied natively to #2072 for the first time.
2. **Stale blocked states.** Roughly 28 issues wore `status/blocked` (or sat
   unworkable) after their blockers had closed — including CF-2's #14987,
   whose two stale blocker edges pointed at closed issues #14978/#14985.
3. **Priority hygiene.** 47% of the estate had no priority band at all when
   the census began. By its end every open issue carried exactly one band.
   Dual-band collisions (an artifact of overlapping automation adds) were
   resolved on the merits throughout, and the legacy bands
   `priority/medium` / `priority/very-high` — not part of the ratified
   2026-10-25 taxonomy — were re-judged into the four ratified bands.
4. **A false regression in an earlier audit.** The #14863 audit tally
   records SEL-01 (PR #15186) as having vanished from main. Firsthand
   verification on current main shows `selection.rs` intact (897 lines,
   full SEL-01 surface, 3-commit history — nothing removed it); the earlier
   grep ran on a stale checkout. The tally carries this error until
   recounted; the correction is posted on #9491.
5. **Verification hazard: stale cache reads.** A census verification pass
   reported six label/edge applications as failed; all six were stale reads
   from the gh cache daemon and were confirmed live on fresh re-read.
   Verification of label state needs a fresh read, not a cached one.

## Priority validation (follow-on sweep, in progress at writing)

Per Drewry's 2026-11-29 order, presence of a band is not enough — every band
is being independently re-judged against the doctrine (the repos' own label
definitions; the 2026-10-25 taxonomy; the #9199 model: urgency ≠ importance,
age alone never escalates, hard blockers inherit pressure from dependents,
blocked issues keep their intrinsic band, aging is bidirectional). Bands
Drewry personally set are never overridden by a lane — they are flagged.

Completed groups at the time of writing:

- **VAL-1 (CODE-1 range, 134):** 121 confirmed; 8 changes, all downward —
  notably #14942 and #14987 critical → high (planned migrations; production
  still serves from the Turso plane — not drop-everything outages); 5 duals
  resolved; 2 legacy bands normalized. Kept at critical on the evidence:
  #16561 (main still red), #14866 (Cloudflare-first umbrella under the
  owner's emergency framing).
- **VAL-5 (CODE-5 range, 134):** 118 confirmed; 3 changes down — #8170
  critical → high (bot-set band; a recurring single-seat blockage, not a
  repo-wide outage), #7572 high → low and #6276 high → normal, both
  **restorations of Drewry's personally-set bands** that a census dedup had
  displaced. A fourth restoration: #5693's dual resolved to Drewry's own
  low. Flagged for Drewry's call: #5670 (his legacy `priority/medium`;
  validation assessment: normal) and #8479 (his high; critical's own
  definition names "security exposure" — see decision list).
- **VAL-S (small repos, 97):** 91 confirmed unchanged; opencode#374 high →
  normal (bidirectional aging; the migration epic's urgent moment passed
  when the core shipped); hatch-personal duals #143/#144 resolved to high;
  final live check: **every open issue in the five small repos carries
  exactly one priority band, zero exceptions.** Flagged, untouched:
  darwin-nix#656 (lane's independent read: candidate-high; carries
  `user/escalated`, so left for Drewry), darwin-nix#2047, darwin-nix#1394,
  openchamber#25.

VAL-2, VAL-3, VAL-4 and VAL-6 were still running when this report was
written; their results land as a supplement when complete.

## Decisions owed by Drewry (consolidated)

- **#8479** — purge vs reclassify 638 secret-bearing chunks in the
  production Atlas monolith; and the band question above.
- **#16050** — grant the github-backup R2 key write access to the
  `fleet-git-rehost` bucket; unblocks #15539, #15515, #15000,
  #15501/#15502/#15503/#16207.
- **GitHub org plan** — one decision gates 26 ruleset issues found by the
  census (12-repo series + 14 in CODE-3's range).
- **#9371** — create the GitHub Environments
  `bedside-and-away-version-upload` and `bedside-and-away-production`
  (required reviewers, production-scoped secrets).
- **CF-5 Access (#14968)** — service-token decision for authenticated
  verification.
- **#4989** — DNS apply window go-ahead (0 add / 0 change / 1 destroy).
- **#5030** — ratify the merged egress design (PR #8399); also gates #8408.
- **#6052 / #6024** — three-zone external-content ingestion call.
- **#13962** — decisions D23 / D25 / D42.
- **#1067** — ownership pick (also the pressure sink for #6276).
- **#2261** — Adopt / Drop / Adapt. **#2138** ratify-vs-restore, **#2140**
  cadence. **#5648** — close stale Scheduled Suggestions containers or keep
  as records. **#6073** — lab sequence confirmation.
- **#5670** band (above); **darwin-nix#656** band (above).
- Hands-only batch: #8810 (laptop SSH preflight), #4904 (OCI signup
  finish), #8787 (auditd drill), #8777, and the on-site lab sequence
  #6067/#6070/#6071/#6074/#6075/#6077.

## What this census was not

No code was written and no issue bodies were rewritten. Implementation work
found missing was routed to the lane system, not done inside the census.
Two items were explicitly stood down from as supervised-only: #16828
(pm-console Android signing secrets — key material, owner-supervised) and
the CF-2 flip itself (data copy hash-verified; the cutover is a supervised
pass, now unblocked on its stale edges but awaiting scheduling).
