# Frontier re-verification — #15001 backup-freshness family (open children)

- Lane: 0452-L (bravo SUSTAIN, AUTHOR verification/doc slices, 2026-12-05)
- Verified at: 2026-12-05T11-49-02Z (live, fleet gh REST + search API, firsthand this lane)
- Parent: #15001 — state **closed** (updated_at 2026-11-26T17:47:55Z, 18 comments) — the monitor feature landed; its freshness children keep filing against it
- Slice issue: #20134

## Claim scan

The parent is closed, so no claim scan applies to it. Each open child below was read by title/state/updated_at this pass; the children's newest comments are monitor intake reviews only (e.g. #20065, intake 2026-12-05T06:46:25Z) — no lane claim stands on any of them.

## Open [backup-freshness] children (live this pass, 9)

Title search `backup-freshness in:title, state:open` returned total_count 9:

- #18297 — d1_export is stale — updated 2026-12-05
- #15515 — main CI failure: github-backup hosted freshness (run 45794883171) — updated 2026-12-05
- #16207 — cloudflare_rehost for developing-today/fleet is stale — updated 2026-12-05
- #15503 — cloudflare_rehost for developing-today/code is missing — filed by 2026-12-04
- #20065 — cloudflare_rehost for developing-today/code is missing — filed 2026-12-05
- #15502 — cloudflare_rehost for developing-today-forks/opencode is missing — updated 2026-12-05
- #20064 — cloudflare_rehost for developing-today-forks/opencode is missing — filed 2026-12-05
- #15501 — cloudflare_rehost for developing-today-forks/openchamber is missing — filed by 2026-12-04
- #20063 — cloudflare_rehost for developing-today-forks/openchamber is missing — filed 2026-12-05

## Finding: duplicate filings

Three of today's filings duplicate an already-open child with the identical title, one per rehost target:

- #20065 duplicates #15503 (code)
- #20064 duplicates #15502 (opencode)
- #20063 duplicates #15501 (openchamber)

The freshness monitor is re-filing "missing" findings it already has open instead of updating them. This slice links each duplicate pair here and in a pointer comment on each 2026-12-05 duplicate; closing them as duplicates is left recorded as the recommendation (the monitor owner's dedupe fix is the durable repair — a monitor that dedupes on (check, target) before filing).

## Verdict

Frontier **MOVED**: the family grew by three children on 2026-12-05, all duplicates — the underlying freshness state (three rehost targets missing, one stale, one d1_export stale, plus the hosted-freshness CI failure #15515) is unchanged from the 2026-12-04 filings. The tracker-equivalent frontier is the dedupe gap, not new backup state.

The children stay open; this slice records the frontier only and does not close them. Wake WAKE-0452L-15001: a further [backup-freshness] filing, or any of the 9 children closing, discharges this wake for a fresh re-verification slice; the duplicate pairs (#20063/#15501, #20064/#15502, #20065/#15503) are the first check.

## Sources

- `fleet gh api search/issues?q=repo:developing-today/code+type:issue+state:open+backup-freshness+in:title` — total_count 9 + roster, 2026-12-05Tthis run (lane scratch freshness-children.txt)
- `fleet gh api repos/developing-today/code/issues/15001` — parent state, 2026-12-05Tthis run
- `fleet gh api repos/developing-today/code/issues/20065/comments` — intake-only claim scan, 2026-12-05Tthis run
