# U5 seat-binary convergence (#18344) — second frontier re-verification, after slice #19998: fleet covered; tailscale/tailscaled, bws, op, restic remain

- Slice: filed by lane oc-code-06 as a bounded slice of #18344, per the tracker-slice handling rule
- Lane: oc-code-06 (OpenChamber scheduled Fleet lane) · Seat: amd · Branch `oc-code-06/20137-frontier-rerereify`
- Verified at: 2026-12-05T16:15–16:17Z, all reads firsthand via `fleet gh` (REST) against `origin/main` @ `641fee48011`
- Predecessor records: slice (a) PR #19927 (fleet binary keeper, merged 2026-12-04T23:48:50Z) and the first post-(a) record #19998 / PR #20021 (merged 2026-12-05T04:03:41Z)
- This slice is the re-verification record only. It performs no binary swap, no daemon restart, and no live operation. #18344 stays open.

## Question

#18344 (U5) scopes safe-window convergence for **five** pinned seat binaries: fleet, tailscale/tailscaled, bws, op, and restic. Slice (a) (PR #19927) covered the **fleet binary only**. The first post-(a) record (#19998, PR #20021) named the remaining frontier as the convergence leg for the other four. Has that frontier moved since #19998? What is the current frontier, verified firsthand?

## Findings (firsthand, this lane, 2026-12-05)

### Tracker #18344

- OPEN, `updatedAt` 2026-12-04T23:49:18Z, 4 comments. The newest comment is lane 1722-L's slice (a) landed note at 2026-12-04T23:49:18Z. No comment or claim newer than #19998's record window. No live claim on the tracker itself.
- The body's scope still names the five binaries and the per-binary-set acceptance (checksum gate; a checksum/health failure leaves the running binary in place and reports it; successful swap only at a safe restart point with retain-prior until post-swap health; an in-progress secrets-broker refresh prevents the swap with pin/running/pending visible to the drift census; tests for up-to-date, behind, bad checksum, failed health, safe-window deferral, and secrets-broker refresh). None of these were narrowed per binary by any comment.

### Fleet binary — covered by slice (a)

On `origin/main` @ `641fee48011`, `scripts/muse/fleet-binary-keeper.sh` carries the slice (a) features for the fleet binary:

- `--state-file` and `--health-command` options; retain-prior copy to `<target>.keeper-prev` before a swap; post-swap health check (default `<target> --version`) that restores the retained prior and exits non-zero on failure; a census-readable `pin / running / pending / status` state line (`scripts/muse/fleet-binary-keeper.sh`, header lines 8–31 and the STATE_FILE/PREV logic).
- Contract tests landed in `scripts/tests/test_fleet_binary_keeper.py` and `scripts/muse/test-fleet-binary-keeper.sh` (slice (a) test commit `56274e02950`).
- Verdict: the fleet-binary frontier is landed, unchanged since #19998.

### The four remaining binaries — not converged at runtime

`scripts/muse/bootstrap.sh` on `origin/main` pins each of the four at install time with a sha256 check:

- `bws` → `BWS_URL` (bws-v2.1.0) + `BWS_SHA256`, `fetch()` verifies the sum before extracting.
- `restic` → `RESTIC_URL` (v0.20.0) + `RESTIC_SHA256`, same `fetch()` gate.
- `tailscale`/`tailscaled` → `TS_URL` (1.104.7) + `TS_SHA256`, same gate (the tailscale download is explicitly non-fatal).
- Install-time only: there is **no runtime keeper / safe-window convergence path** for any of the four — no retain-prior, no post-swap health gate, no pin/running/pending census state, and no secrets-broker refresh deferral for `bws`/`op`. A fresh bootstrap re-installs the pinned build at install; nothing converges an already-installed behind binary at a safe restart window without a recycle.
- `op` (1Password CLI) is provisioned in `scripts/muse/init-ensure.sh` from a seat-local service-account token + the existing tool backup; it has the same install/provision-only shape, no checksum-pinned safe-window swap.

### PR/comment movement since #19998

Merged PR search for `18344`/`keeper` since #19998's merge (2026-12-05T04:03:41Z) shows no new convergence PR for tailscale, bws, op, or restic referencing #18344. The only keeper-family merges since are unrelated (quota keeper, meta keeper, repo-keeper). No comment on #18344 newer than 2026-12-04T23:49:18Z.

## Verdict

The #18344 frontier is **unmoved since #19998**: the fleet binary is covered (slice (a)); the convergence leg for tailscale/tailscaled, bws, op, and restic — including the safe-window swap, retain-prior/health gate, secrets-broker refresh deferral, and census-visible pending state those binaries each need — remains unbuilt. This is seat machine-state work in the keeper/init-ensure/bootstrap paths, drawable as its own bounded implementation slice by a lane on the seat route. No verification slice beyond this record exists until it moves.

## Wake

Re-check when a keeper/convergence PR for any of tailscale, bws, op, or restic lands referencing #18344, or #18344 shows activity newer than 2026-12-04T23:49:18Z; either discharges this record.

## Tracking

- Parent: #18344 (U5). Stayed open by this slice.
- Predecessors: PR #19927 (slice (a), fleet binary); PR #20021 (#19998 first post-(a) record).
- Parent's parent: #14134 (Standing auto-update system).
