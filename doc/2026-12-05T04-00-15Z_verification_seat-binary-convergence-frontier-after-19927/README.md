# U5 seat-binary convergence (#18344) — frontier re-verification after slice (a) (PR #19927), fleet binary covered; four named binaries remain

- Slice: filed by this lane as a bounded slice of #18344, per CORE §5 tracker handling
- Lane: 2107-O (charlie ADVANCE, 2026-12-04) · Seat: archer
- Verified at: 2026-12-05T03:10–03:52Z (all reads firsthand via `fleet gh`, REST + GraphQL, this lane)
- Predecessor landing: PR #19927 (slice (a), fleet binary keeper)

## Question

#18344 (U5) scopes convergence for five pinned seat binaries — fleet, tailscale/tailscaled, bws, op, and restic — with checksum verification, retain-prior, safe-window swap, and a secrets-broker refresh deferral. Lane 1811-B-GL's scoping verdict named slice (a), the fleet binary only, as drawable now. After slice (a) landed, what frontier remains?

## Findings (firsthand, this lane)

- Tracker #18344: OPEN, updated 2026-12-04T23:49:18Z. Last-3 comment scan this lane: the 1811-B-GL scoping verdict (2026-12-03T06:46:41Z, PARTIALLY drawable), lane 1722-L's slice (a) claim (2026-12-04T23:42:43Z), and its landed note (23:49:18Z). No live claim.
- PR #19927: MERGED 2026-12-04T23:48:50Z, merge `0d82955` — `scripts/muse/fleet-binary-keeper.sh` gains retain-prior, post-swap health check, and census state, for the fleet binary only (PR body and landed note agree on the fleet-only bound).
- The issue's own scope names the remaining binaries explicitly: tailscale/tailscaled, bws, op, and restic are in the pinned set slice (a) did not cover, and the acceptance criteria (checksum gate, health-failure leaves the running binary in place, safe-window-only swap, secrets-broker refresh prevents swap with pin/running/pending visible to the drift census, tests for the named cases) are stated per binary set, not per the fleet binary alone.

## Verdict

The fleet-binary frontier of #18344 is landed. The remaining frontier is the convergence leg for the other four named binaries (tailscale/tailscaled, bws, op, restic), including the secrets-broker refresh deferral — seat machine-state work in the keeper/init-ensure paths, drawable as its own bounded slice by a lane on the seat route; no verification slice beyond this record exists until it moves.

## Wake

WAKE-2107O-18344: re-check when a keeper/convergence PR for any of tailscale, bws, op, or restic lands referencing #18344, or #18344 shows activity newer than 2026-12-04T23:49:18Z; either discharges this record.

## Scope note

This slice is the re-verification record only. It performs no binary swap, no daemon restart, and no live operation.
