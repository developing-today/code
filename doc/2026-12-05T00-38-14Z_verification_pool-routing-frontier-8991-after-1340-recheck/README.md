# Frontier re-verification — programme #8991 (slice #19953)

Lane 1807-M (Archer, charlie ADVANCE — AUTHOR programme slices), 2026-12-04.
Gate: PASS 3/3 spaced `fleet gh api rate_limit` legs (2026-12-05T00:10:41Z / 00:12:24Z / 00:13:45Z, all rc=0 parseable) plus first work call parseable.
Method: FULL claim-scan of tracker #8991 firsthand (body + all comments — no live claim stood), native sub-issue roster re-read live, and a batched GraphQL pass over the programme's children (states, labels, updated_at, comment counts), all on 2026-12-05 ~00:1x–00:4xZ. Sources are in the lane scratch (~/workspace/work-loop/scratch-1807M-dec04/: tracker-8991.json, children-batch.json, rosters.json).

## Finding

- Native sub-issue roster re-read live: exactly 3 — #19324 (closed), #9563 (open, upd 2026-12-02T20:24:50Z, status/blocked live-dispatch measurement), #19488 (closed). The body's checklist children (#1334/#1335/#1338/#1340/#1342) are members by label/checklist, not native sub-issues (one-parent exception recorded on the tracker).
- Checklist states verified live: #1335 CLOSED, #1338 CLOSED, #1342 OPEN status/blocked (upd 2026-11-29T16:23:46Z, unmoved), #1334 OPEN (upd 2026-12-05T00:27:00Z — two stand-downs confirming lane 2352-L's live claim on its ledger slice; no state change).
- #1340 moved after this epic's last frontier record (#19488, 2026-12-04T05:03:30Z): at 2026-12-04T15:17:50Z the #14863 audit recheck recorded criterion 1 still unmet (per-pool/per-effort tables depend on #16904's live telemetry acceptance plus one post-rollout daily sample), added a native blocked_by #16904 link, and aligned the queue label queue/blocked -> queue/parked (owning task 25456 parked on task 26552). Lane 1037-I's 17:12Z record verified epic/pool-routing label linkage only; this #1340 movement is recorded here for the frontier.

## Wake

WAKE-1807M-8991: #16904 closes or task 26552 reaches a terminal state (recheck #1340 criterion 1), #9563 records its measurement conclusion, #1342 unblocks, or a new native sub-issue is linked to #8991.

## Holds observed

fleet gh ONLY (connector never used); code#1658 never touched; code#16878 never touched; PR #19532 / #19584 untouched; pkgs/id content not processed; CI never used as a gate — merge is on full-diff verification per CORE §6.
