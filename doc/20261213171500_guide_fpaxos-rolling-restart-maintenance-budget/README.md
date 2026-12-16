# FPaxos rolling-restart maintenance budget

Created: 2026-12-13 · Issue: developing-today/code#24702 ·
Source supplement: `doc/20261213033803_research_supplement-flexible-paxos-fpaxos-quorum-intersection/README.md`
(Refs #21513, #18437, #20785)

Operator guide for planning rolling restarts of a Multi-Paxos service
that uses flexible (FPaxos) quorums. It states the maintenance budget,
validates the `|Q2| - 1` leader-election-tolerance figure from #24702
against the general rule, and gives worked examples and a calculator
an operator can apply to any topology in a few minutes.

## Definitions

- `N` — number of acceptors in the deployment.
- `Q1` — a phase-1 (leader-election / ballot) quorum; `|Q1|` its size.
- `Q2` — a phase-2 (replication / commit) quorum; `|Q2|` its size.
- Simple FPaxos quorums are valid only if every phase-1 quorum
  intersects every phase-2 quorum. For plain size-based quorums over
  the same `N` acceptors that condition is exactly:

      |Q1| + |Q2| > N        (minimum intersection = |Q1| + |Q2| - N >= 1)

  If this does not hold, the configuration is not a valid FPaxos
  configuration at all — fix the quorum sizes before planning any
  maintenance. No restart budget below applies to an invalid
  configuration.

## The budget

A rolling restart takes acceptors out of service temporarily. Two
different questions must not be conflated:

1. **Live-service budget (binding for normal rolling restarts).**
   While maintenance is in progress the service must still be able to
   elect a leader (phase 1) and commit entries (phase 2), so the
   acceptors left up must still contain a `Q1` and a `Q2`:

       k_live = N - max(|Q1|, |Q2|)

   At most `k_live` acceptors may be down concurrently **in total** —
   planned restarts plus any unplanned failures share this one
   budget. If one acceptor has already failed, the restart batch
   shrinks by one.

2. **The `|Q2| - 1` figure, validated.** `|Q2| - 1` is the
   leader-election tolerance of a **symmetric majority** deployment:
   there `|Q1| = |Q2| = (N + 1) / 2`, so
   `k_live = N - |Q2| = |Q2| - 1` exactly, and the two formulas agree.
   In an **asymmetric** deployment they do not agree, and
   `|Q2| - 1` is **not** a safe concurrent-restart allowance: it can
   leave fewer than `|Q2|` acceptors up, so no phase-2 quorum — and
   therefore no leader election that can commit — exists (worked
   example 2). Validate every planned budget against `k_live`;
   quote `|Q2| - 1` only for the symmetric case it describes.

Safety precondition for both: a rolling restart **preserves acceptor
state** (stable storage survives the restart). Intersection is a
safety property of stored state; a restart that wipes state is not
maintenance, it is acceptor loss, and it is outside this budget
entirely.

## Worked example 1 — symmetric (the `|Q2| - 1` case)

Topology: `N = 5`, `|Q1| = 3`, `|Q2| = 3` (plain majorities).

- Validity: `|Q1| + |Q2| = 6 > 5` ✓; minimum intersection `6 - 5 = 1`.
- Live-service budget: `k_live = 5 - max(3, 3) = 2`.
- Headline check: `|Q2| - 1 = 2` — agrees with `k_live`, as it must
  for symmetric majorities.
- Plan: restart at most 2 acceptors concurrently; in practice restart
  1–2, wait for each to rejoin and catch up, then continue. If one
  acceptor is already down unplanned, restart at most 1.

## Worked example 2 — asymmetric (where `|Q2| - 1` misleads)

Topology: `N = 7`, `|Q1| = 3`, `|Q2| = 5` (small election quorums,
large commit quorums — the usual reason to choose FPaxos).

- Validity: `|Q1| + |Q2| = 8 > 7` ✓; minimum intersection `8 - 7 = 1`.
- Live-service budget: `k_live = 7 - max(3, 5) = 2`.
- Headline check: `|Q2| - 1 = 4` — **does not agree**. Restarting 4
  acceptors concurrently would leave `7 - 4 = 3` up, and `3 < |Q2| =
5`: no phase-2 quorum can form, so the service cannot commit and a
  leader election cannot complete phase 2. The budget is 2, not 4.
- Plan: restart at most 2 acceptors concurrently, shared with any
  unplanned failure, exactly as in example 1 — the asymmetric quorum
  choice bought cheaper elections, not a larger maintenance window.

## Grid quorums

For grid quorums there is no single `|Q1|` / `|Q2|` pair to plug in.
The rule is the same, applied per construction: after removing the
planned concurrent-restart set, at least one complete phase-1 quorum
and one complete phase-2 quorum must still be constructible from the
acceptors left up, under the grid's own row/column rules. Evaluate
that constructibility check directly for the planned set; never
transfer the `|Q2| - 1` figure from a size-based quorum to a grid.

## Calculator

    budget(N, Q1, Q2):
        require Q1 + Q2 > N            # otherwise: invalid FPaxos config
        k_live = N - max(Q1, Q2)       # binding concurrent-down budget
        headline = Q2 - 1              # symmetric-case tolerance only
        headline_is_safe = (headline == k_live)
        return k_live, headline, headline_is_safe

Reference table (all rows satisfy `|Q1| + |Q2| > N`):

| N   | \|Q1\| | \|Q2\| | k_live | \|Q2\| - 1 | headline safe?  |
| --- | ------ | ------ | ------ | ---------- | --------------- |
| 3   | 2      | 2      | 1      | 1          | yes (symmetric) |
| 5   | 3      | 3      | 2      | 2          | yes (symmetric) |
| 5   | 2      | 4      | 1      | 3          | no — use 1      |
| 7   | 3      | 5      | 2      | 4          | no — use 2      |
| 7   | 4      | 4      | 3      | 3          | yes (symmetric) |
| 9   | 3      | 7      | 2      | 6          | no — use 2      |

## Operator checklist

1. Read `N`, `|Q1|`, `|Q2|` from the live configuration; verify
   `|Q1| + |Q2| > N` (or the grid constructibility rule).
2. Compute `k_live`; subtract acceptors already down unplanned.
3. Restart at most the remainder, concurrently, state preserved.
4. Wait for each restarted acceptor to rejoin and catch up before
   starting the next batch; re-check step 2 before every batch.
5. Abort the roll if an unplanned failure consumes the budget;
   resume only when the arithmetic in step 2 allows it again.
