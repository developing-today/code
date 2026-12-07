# Cloudflare migration programme — progress pass 1

Date: 2026-11-29
Author: Archer

Produced for Drew's proceed order of 2026-11-29 (~10:16 CST) on the Cloudflare migration programme (#14866), continuing the kickoff record at `doc/2026-11-29T16-09-54Z_report_cloudflare-migration-programme/`. Every state below was verified firsthand in this pass (fleet gh, the cf CLI, live endpoint probes, and one laptop probe) unless a line says otherwise. Secrets were handled by name only throughout.

## Summary

- **#15561 (push-registry flip)** — advanced to its exact remaining step: the deploy. It is blocked on the laptop primary checkout's state, not on any design or data question. The D1 copy was re-verified this pass.
- **#14987 (queue broker door cutover)** — verified up to the shadow stage and stopped there, on a newly pinpointed fact: the live door still serves the pre-hot-path-fix version. Recorded with the exact remaining sequence.
- **#16852 voice-line-ledger** — row copy **done and verified from both sides**; the flip is prepared as PR #16878 (held unmerged) and gated on the gateway token arrangement plus Drew's designed environment approvals.
- **#16852 notes-submissions** — identified (host, schema, counts), D1 provisioned, copy **done and verified**; its flip waits on locating the production writer, which is not in either searched repo.
- **#16850 (pm-dispatch hosted)** — store state verified; design recorded; first implementation slice filed as #16886.
- **#16851 (fleet conductor hosted)** — first slice executed: the `fleet-conductor` D1 is provisioned with its state schema, and the single-driver handover rule is designed and recorded on the issue before any cutover.

## 1. Push-registry flip — #15561

Slices 1–3 are merged (backend switch PR #16147; copy tooling PR #16444; install.sh renders the flip, PR #16664, merged 2026-11-29T08:58:51Z, `b20af1d8`). Re-verified this pass via the cf CLI: D1 `fleet-platform` holds the five registry tables at the slice-2 copy state — `push_endpoints` 0, `push_preferences` 0, `push_item_stages` 0, `push_item_stage_events` 0, `push_registry_meta` 1 (the seed-marker row). Production is not flipped: the aggregator's live rendered env on the laptop contains no `PM_PUSH_REGISTRY_BACKEND` line, and `pm-aggregator.service` is active on the Turso path.

The remaining step is the deploy, in the recorded order: refresh-at-flip (`scripts/copy-push-registry-to-d1.ts --copy`), then `install.sh` on the laptop, then live verification (a real registration lookup and a test send), then Turso retirement. The blocker is mechanical: `install.sh` by design runs only from the primary checkout `~/git/code/pm-stack/aggregator`, and that checkout is mid-merge on branch `slice-c6-health-visibility` with unresolved UU conflicts — another lane's in-progress merge, left untouched — while `pm-git-sync.service`, which keeps that clone on clean main, is failed. Unblock condition: the checkout returns to clean main; the deploy then runs as recorded with no further approval needed. Record: #15561 comment 7258849975.

## 2. Queue broker door cutover — #14987

Verified live this pass (2026-11-29T16:22Z): the hosted door answers `/health` with `status: ok`, `tenancy_configured: true`, `service_auth_configured: true`, `d1_bound: true`, `rp_configured: false` (expected — the queue plane authenticates on the tenancy fixture per PR #15551); an unauthenticated queue verb fails closed (`missing_token`). Both prerequisites are closed and the read-side broker tooling is merged (PRs #15992, #16158, #16243, #16163, #16807, #16408, #16798); the pre-flip rollback note stands (comment 7190274662).

The shadow stage stops on a fact verified this pass and not previously recorded: **the live fleet-hosted deployment is still version `140a5038-704c-4ce6-aa38-1cdc8e125578` at 100% (deployed 2026-11-27T23:13:26Z from main `d3dc77e4`), which predates the hot-path bound fix (PR #16376, merged 2026-11-28T01:38:22Z).** The serving door therefore still runs the unbounded full-table hot paths that produced the D1 50 MB response-limit failures against the production-shaped `fleet-queue` database in the 2026-11-27 supervised pass; a shadow through it would prove nothing. Second precondition: the shadow runs through the broker, which is in an active incident today (#16762, unreachable from the sandbox); this pass neither redeployed the queue door nor exercised the broker mid-incident.

Exact remaining sequence: redeploy fleet-hosted from a main at or after PR #16376 (same tenancy fixture) → live round-trip harness → shadow window with divergence counts on #14942 → flip-time final delta-sync → supervised flip → Turso demotion with its retirement note. The pass vehicle remains queue task 23759, parked by the Felix lane until 2026-12-06 so the pass is scheduled deliberately, under the #14866 review gate. Record: #14987 comment 7258883196.

## 3. Small Turso stores — #16852

### voice-line-ledger — copy done, flip prepared

The laptop leg answered this pass (the one probe the plan allowed). The row copy ran from the laptop with the repo's `infra/fleet-queue-backup/bin/delta_to_d1.py`: a database token was minted in place via the laptop's Turso platform credential (1-day expiry; the value never left the laptop) and the Cloudflare token was fetched by name from the fleet secrets broker. Result: `delta_to_d1: voice-line-ledger up to date; 4 rows; sessions=3 status_snapshots=1`, exit 0, with both tables passed as `--lagging` because the Worker keeps writing. Read-backs closed the gap anyway: Turso source counts (laptop shell) `sessions` 3, `status_snapshots` 1; D1 read-back via the cf CLI from an independent seat: `sessions` 3, `status_snapshots` 1 — exact match.

The flip is prepared as **PR #16878**: the one-line `TURSO_URL` change in `pm-stack/voice-line-worker/wrangler.toml`, `cloudflare.config.ts`, and the deployment-contract assertion in `ci/deployment-config.check.mjs` (+1/−1 each, diff verified) — the ledger client moves to `https://d1-gateway.developing-today.workers.dev/db/voice-line-ledger` with no code change. The PR is titled and bodied DO NOT MERGE until the token arrangement lands. Gateway state verified live: the d1-gateway lists `voice-line-ledger` among its databases and refuses an unknown token with `Unauthorized`.

The arrangement is the exact remaining blocker: the gateway accepts a token only when its SHA-256 is listed under `TOKEN_SHA256["voice-line-ledger"]` in `pkgs/d1-gateway/worker/wrangler.jsonc`, and that list is empty; the Worker's existing `TURSO_TOKEN` is write-only (Worker/GitHub-environment secret) and is not in the fleet secrets broker by name, so its hash cannot be computed from any seat. Completion is a small rotation, recorded in the PR body: mint a dedicated token, escrow it in the broker as `turso.voice-line-ledger-token`, set it as the Worker's secret, add its SHA-256 to the gateway config (auto-deploys on merge), refresh-at-flip delta, then merge PR #16878 and run the upload and promote workflows — both environments require an independent reviewer's approval by design (`prevent_self_review: true` in the deploy contract), so those two approvals are Drew's in GitHub. Nothing in production changes before them; the Turso database stays live until the promote verifies. Record: #16852 comment 7259065627.

### notes-submissions — identified, D1 provisioned, copy done

Identified firsthand: host `notes-submissions-dezren39.aws-us-east-1.turso.io` (the broker-named token `turso.notes-submissions-token` authenticates); it is the agent-note publishing pipeline store — 7 user tables (`corpora`, `corpus_controls`, `manifest`, `notes_out`, `pilot_events`, `submissions`, `upload_attempts`) with counts 5 / 5 / 184 / 10 / 5 / 10 / 5 = **224 rows**. The contract crate is `pkgs/note-submission` in this repo. D1 `notes-submissions` was provisioned this pass (uuid `cfeeff1d-7b1d-41c5-887c-b42760ea31d7`) and the copy run with the same delta tooling (exit 0); the independent D1 read-back matches the source counts table for table, 224/224.

Its flip blocker: the production `SubmissionStore` implementation — the actual writer — is in neither developing-today/code nor dezren39/hatch-personal (both searched this pass; only the contract crate and docs reference it). There is nothing to retarget until that writer is located; the Turso copy stays authoritative, the D1 copy must be refreshed at flip time, and the d1-gateway needs a `notes-submissions` binding added with the retarget. Record: #16852 comment 7259164556.

## 4. pm-dispatch control plane — #16850

Store state verified via the cf CLI: D1 `fleet-dispatch-jobs` holds `jobs` (schema recorded on the issue) with 6 rows — the #14840 store move is live. The laptop programme's shape was read from source (`pm-stack/dispatch/src/`): `server.ts` (jobs API), `queue.ts` (intake), `opencode.ts` (the OpenCode launch arm — the exempt unit, stays), `github.ts` (the Actions arm, already hosted), and the `packet.ts` / `placement-guard.ts` / `validate.ts` decision path. What moves is the API surface, the wake cadence, and the decision path, onto the same D1 store — which is what keeps the laptop programme a true fallback. The hosted design (Worker, CF-1 versions standard, Cron Triggers, tenancy-style fail-closed auth, gateway-pattern store access as the issue prescribes) and the deploy/rollback path are recorded on the issue, and the first implementation slice is filed as **#16886**: Worker scaffold with /health, a read-only jobs API over the live store, and a cron heartbeat — no scheduling, no launches. Record: #16850 comment 7259196619.

## 5. Fleet conductor control plane — #16851

First slice executed. A dedicated D1 **`fleet-conductor`** (uuid `2b1edc83-5c7f-4bbe-ae87-589a8f06bdb8`, created 2026-11-29T16:47:45Z) was provisioned via the cf CLI — dedicated rather than folded into fleet-platform, to keep the conductor's state independently retirable with a narrow access grant — with its state schema created and read back: `conductor_driver` (the singleton claim row, seeded empty), `conductor_cycles` (one row per cycle, naming its driver), `conductor_cursors`.

The **single-driver handover rule** is designed and recorded on the issue before any cutover, as the issue requires: a driver runs a cycle only while holding the `conductor_driver` lease; claim is one conditional write (lease = now + 2× cadence, only when expired or already held); the holder heartbeats each cycle; takeover happens only on expiry or the holder's explicit release — never by pre-emption; every cycle records its driver, so a double-drive would be visible in the record. Cutover default: the hosted plane claims first and the laptop becomes the fallback claimant, which is also the shape of the acceptance drill. Next slice: the hosted Worker itself (Cron Triggers, the sweep ported to write under the lease rule, CF-1 versions deploy). Record: #16851 comment 7259190378.

## What needs Drew

- **Voice-line deploy approvals, when the token arrangement lands:** the upload and promote environments require an independent reviewer by design; those two GitHub approvals are the only Drew-gated steps in this pass's remaining work, and nothing in production changes before them.
- Nothing else. The #15561 deploy unblocks on the laptop checkout returning to clean main (its owner lane's merge — no Drew action), and the #14987 pass runs under its existing scheduling (task 23759, #14866 review gate).

— Archer, 2026-11-29
