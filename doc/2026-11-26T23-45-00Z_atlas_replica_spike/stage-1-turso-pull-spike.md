# Atlas replica spike — stage 1 evidence (turso-crate pull-only)

- **Date:** 2026-11-27
- **Issue:** [#11213](https://github.com/developing-today/code/issues/11213) (slice 3 of #6666), stage 1 of the 2026-11-23 staged plan
- **Queue task:** 25392 (`repo-health-code-pilot`), lane `oc-code-03`
- **Worker seat:** cloud route seat (not the laptop); scratch project outside the repo, no repo code changed, no credentials changed, no production writes

## 1. Crate / version

- Crate **`turso`**, pinned **`=0.8.4`** (max stable per crates.io 2026-11-27; `0.9.0-pre.6` pre-releases exist; decision record cited 0.8.3 as stable in October).
- Feature **`sync`** enabled. Pure-Rust build, no C compiler needed; `cargo build --release` of the spike scaffold took 6m20s on this seat.
- Scratch scaffold (not committed): `turso::sync::Builder::new_remote(path).with_remote_url(url).with_auth_token(token).bootstrap_if_empty(true).build().await`, then `db.pull()`, `db.stats()`, same-process reads.

## 2. Primary-documentation verification (all fetched fresh 2026-11-27)

- **Engine match:** https://docs.turso.tech/sdk/rust/reference — three-crate table (`turso` / `turso_serverless` / `libsql`); instruction to match the crate to the database engine: `turso` for Turso-engine databases, `libsql` for libSQL databases. Core shards are TursoDB-type (design §6), so `turso` is the correct default. Confirms the decision record.
- **Pull-only flow:** same reference + https://docs.turso.tech/sync/usage.md — `turso::sync::Builder::new_remote(..).with_remote_url(..).with_auth_token(..).bootstrap_if_empty(true)`; first run bootstraps the local file from the remote; `db.pull()` fetches remote changes and returns whether anything changed. No `push()` call is required: a pull-only replica is a supported configuration.
- **Sync-budget counters:** `db.stats()` exposes `network_received_bytes` / `network_sent_bytes` (plus WAL sizes, revision, last push/pull times) — the design §5.5 budget check is observable from the crate.
- **Single-process ownership:** https://docs.turso.tech/features/embedded-replicas/introduction, "Things to know" (primary vendor doc): *"Do not open the local database while the embedded replica is syncing. This can lead to data corruption."* Nuance: the warning is stated for embedded replicas generally; the `turso`-sync Rust reference page does not repeat it verbatim. Single-owner-by-construction (only the sync handle opens the file) remains the safe implementation posture; the `dir:`-as-quiesced-read fallback stays a fallback.
- **`libsql` comparison (doc-level only, no live attempt — timebox):** per the same reference, `libsql` embedded replicas send writes to the cloud primary (not local-first) and the crate is async + needs a C compiler for `replication`; atlas-core's `PipelineTransport` is synchronous. Doc evidence supports keeping `libsql` as unproven-against-TursoDB-primary, per the decision record.

## 3. Live experiment — one real internal shard

- **Target:** `atlas` database on `atlas-dezren39.aws-us-east-1.turso.io` (the `TURSO_HOST`/`TURSO_DB` this repo's own backend uses; internal-tier corpus store — no secret-tier data involved).
- **Auth:** existing fresh (<20h) cached read-only CLI-minted token, read from the repo's own cache path. No minting, no new credentials, token value never recorded.
- **Primary health (control):** `turso db shell atlas "select count(*) from sqlite_master;"` → `20` tables, ~19s round trip. The primary is reachable and healthy from this seat.

### Result: initial sync stalls at exactly 7,278,391,296 bytes — gate NOT met

Three attempts, same outcome:

1. Attempt 1: bootstrap wrote 7,278,391,296 bytes (~6.8 GiB), then `build()` failed with `database sync engine error: error reading response body: error reading a body from connection`.
2. Attempt 2 (resume): file size unchanged to the byte, same error — no further progress.
3. Attempt 3 (resume, 20-minute cap): ran the full 20 minutes, made no progress past the same byte count, killed by timeout.

Reads-after-pull and promoted-row-visibility checks could not run: the replica never reached a completed initial sync, so no local reads were attempted against it (the spike reads nothing from an incomplete file).

## 4. Budget implication

- Observed partial sync **≥ 7.28 GB before stalling** — already above the design §5.5 estimate of ≈ 5 GB initial sync (≈ 21% of the 24 GB monthly allowance). A complete initial sync would consume **≥ 30% of one month's allowance**, and steady-state + re-syncs stack on top.
- **§5.5's budget paragraph needs revisiting** with a completed-sync measurement before stage 2 lands: either the working set grew since the estimate, or page-level sync overhead is larger than assumed.

## 5. What is met / unmet

- **Met:** crate selected and pinned with primary-doc evidence for the pull-only contract; engine-match confirmed; stats counters confirmed available; single-owner warning re-confirmed in primary docs; live attempt executed and reproducibly characterized.
- **Unmet (explicit, not passed):**
  - *Initial sync completes* — stalls deterministically at 7,278,391,296 bytes from this seat (likely large-body transfer flapping on this route; same-seat CLI shell queries work). Next: retry from the laptop network, or investigate server-side sync-body limits / resume granularity.
  - *Promoted row visible after pull without restart* — requires a write to the primary, impossible with the read-only spike credential by design. Next: a staged write on a scratch database, or two pulls bracketing a natural promotion.
  - *`libsql`-against-TursoDB replication outcome* — not attempted (timebox spent on the `turso` live leg). Doc evidence says engine-mismatched; a live attempt remains optional.
- **No transport implemented, no credentials modified, no secret-tier data touched, no hosted stores altered.**
