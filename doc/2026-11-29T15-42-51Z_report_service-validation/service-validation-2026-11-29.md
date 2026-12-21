# Service validation — 2026-11-29

Date: 2026-11-29
Author: Archer

Produced for Drew's service-validation request of 2026-11-29.

---

# Service validation — 2026-11-29

Claims under test (Drew, 2026-11-29 08:02 CST):

1. All services have been ported into Cloudflare.
2. Only Atlas is in Turso.
3. The only laptop hard block is OpenChamber.

Method: `fleet gh` only (contents API, code search, raw file fetches) against developing-today/code on
2026-11-29, plus operational evidence from this morning's runs. Read-only; nothing was changed.
Verification gap, stated once: the GitHub route degraded badly mid-task (fleet gh cache daemon
EAGAIN / in-process timeouts — transport episode 2), so the CF programme issues' live states
(#14866, #14941, #14944, #14949, #14951, #14967–#14970, #14987) could not be freshly re-read.
Every verdict below rests on repo evidence actually fetched today plus the repo's own settled
inventories (2026-11-23/24), not on those issue states.

## Master table

| Service                                                                                           | Runs on                                                                                                                                                           | Cloudflare-ported?                                                                          | Turso?                                                                                                            | Laptop-hard-blocked?                                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Queue store (fleet-queue)                                                                         | Cloudflare D1 (`fleet-queue`, id c17186b0-e27f-4b0b-9429-54c1ecf2f4fb), via the fleet-hosted Worker's QUEUE_D1 binding                                            | Yes — store + hosted door (deployed by #14870; D1 created 2026-11-25)                       | Frozen Turso copy remains; still read by the monitor digest + turso-exec tooling                                  | Store: no. Broker path the fleet CLI actually uses: **yes in practice** — it transits the laptop tunnel endpoint (amd-6:4801), which was down today; lanes ran the no-queue fallback |
| Queue broker process                                                                              | Laptop (Rust broker; clients reach it via the laptop tunnel)                                                                                                      | No (store only)                                                                             | Reads/writes D1 now; Turso implementation (`turso_queue.rs`) still in the crate                                   | Yes, as the live client path stands today                                                                                                                                            |
| pm-notify                                                                                         | Cloudflare Worker (pm-notify.developing-today.workers.dev)                                                                                                        | Yes (shell)                                                                                 | No                                                                                                                | **Functionally yes** — its data source is the laptop aggregator; canary today: silent since 2026-11-29T12:40:32Z, snapshotSeq stuck at 16, alert delivered to 0 subscriptions        |
| PM aggregator                                                                                     | Laptop process; store + fleet feed on laptop disk (`~/.local/state/pm-aggregator/`)                                                                               | No — tier-1 hosted reads exist by design in front of it; aggregation/writes are laptop-side | No                                                                                                                | Yes for its function (write/aggregate); read-only front door partially survives by design                                                                                            |
| pm-service                                                                                        | Cloudflare Worker (live, answers honest 503 until tenant secrets exist)                                                                                           | Yes                                                                                         | Tenant store is libSQL-HTTP (`pm-stack/pm-service/src/tenant-store/libsql-http.ts`) — endpoint not verified today | No                                                                                                                                                                                   |
| PM console                                                                                        | Cloudflare (console/edge wrangler) + laptop-served parts                                                                                                          | Partially                                                                                   | Console carries a Turso admin module (`pm-stack/console/src/turso-admin.ts`)                                      | Partially                                                                                                                                                                            |
| Decision-events / voice-line / notify-relay / alignment                                           | Cloudflare Workers (wrangler configs in pm-stack)                                                                                                                 | Yes                                                                                         | voice-line-ledger is a Turso DB (4 rows at audit)                                                                 | No                                                                                                                                                                                   |
| fleet-hosted doors (non-queue: RP/tenancy/etc.)                                                   | Cloudflare Worker deployed, but per its own wrangler.toml the non-queue doors' production wiring "is still owned elsewhere — absent that config they fail closed" | Deployed, fail-closed                                                                       | Tenancy DB not wired                                                                                              | No (they fail closed everywhere, by design)                                                                                                                                          |
| Atlas search                                                                                      | Cloudflare Worker (read path) + atlas-core                                                                                                                        | Partially (Worker front; core store is Turso)                                               | **Yes — 33 Turso DBs** (atlas monolith + shards + secret stores + ask-ledger)                                     | No                                                                                                                                                                                   |
| fleet-platform (telemetry mirror & aggregates)                                                    | Turso + Worker sync writers                                                                                                                                       | No — D1 move designed (audit G1–G3, MOVE-CLEAN), not executed in any record fetched         | **Yes — live; 87% of all estate writes (57.4M rows) at the 2026-11-23 audit**                                     | No                                                                                                                                                                                   |
| fleet-mirror                                                                                      | Turso                                                                                                                                                             | No — retires after fleet-platform parity (audit G1)                                         | **Yes — live lagging copy**                                                                                       | No                                                                                                                                                                                   |
| muse-meta (coordination store)                                                                    | Turso                                                                                                                                                             | No — MOVE-WITH-BRIDGE designed (audit G6, low priority)                                     | **Yes — live**                                                                                                    | No                                                                                                                                                                                   |
| fleet-dispatch-jobs (pm-dispatch)                                                                 | Turso DB; dispatch programme runs on the laptop                                                                                                                   | No                                                                                          | **Yes — live**                                                                                                    | Yes (the dispatch programme itself is laptop-run)                                                                                                                                    |
| Small product stores: notes-submissions, bedside-and-away, voice-line-ledger, great-star-lord     | Turso                                                                                                                                                             | No — audit: each "fits D1 trivially"; great-star-lord STAYS by design                       | **Yes — live (small)**                                                                                            | No                                                                                                                                                                                   |
| Frozen staging/recovery copies (8 DBs, 2026-11-17/18)                                             | Turso                                                                                                                                                             | No — audit: never migrate, retire                                                           | Yes (frozen)                                                                                                      | No                                                                                                                                                                                   |
| OpenChamber                                                                                       | Laptop (hosted server; laptop port 3000 is an installed OpenChamber server)                                                                                       | No                                                                                          | No                                                                                                                | **Yes**                                                                                                                                                                              |
| OpenCode server                                                                                   | Laptop (127.0.0.1:13420 on amd; all lane sessions)                                                                                                                | No                                                                                          | No                                                                                                                | **Yes**                                                                                                                                                                              |
| Fleet conductor                                                                                   | Laptop programme                                                                                                                                                  | No                                                                                          | No                                                                                                                | **Yes**                                                                                                                                                                              |
| mcpx                                                                                              | Laptop daemon (mcpx.service) behind the mcpx.security.cab door                                                                                                    | Front door only                                                                             | No                                                                                                                | **Yes** (function dies with the daemon)                                                                                                                                              |
| Desktop Commander                                                                                 | Laptop process behind the commander.security.cab door (a worker shim exists in pkgs/desktop-commander/worker)                                                     | Front door only                                                                             | No                                                                                                                | **Yes** (function)                                                                                                                                                                   |
| id (identity)                                                                                     | Hosted Worker exists (pkgs/id/hosted-worker) + laptop provider components                                                                                         | Partially                                                                                   | libSQL legacy path in code (`pkgs/id/src/foreign_libsql.rs`)                                                      | Partially                                                                                                                                                                            |
| github-ci / github-backup / cold-store-reaper / d1-gateway / message-bridge / pkarr / lab-ops-hub | Cloudflare Workers (wrangler configs)                                                                                                                             | Yes                                                                                         | No                                                                                                                | No                                                                                                                                                                                   |

## Claim 1 — "All services have been ported into Cloudflare": REFUTED

What is genuinely ported (repo-verified today): the queue store + hosted queue door (D1,
#14870), pm-notify, pm-service, decision-events-worker, voice-line-worker, notify-relay,
console edge, fleet-hosted (fail-closed beyond the queue door), atlas-search worker,
mcpx worker, desktop-commander worker shim, github-ci, github-backup (+rehost), cold-store-reaper,
d1-gateway, message-bridge, pkarr-worker, lab-ops-hub, id hosted-worker, muse handoff worker —
~20 wrangler configs in-repo.

What is NOT ported: the PM aggregator (laptop process, laptop-disk store), the OpenCode server
(laptop), OpenChamber (laptop), the fleet conductor (laptop), pm-dispatch (laptop programme),
the mcpx daemon and Desktop Commander process (laptop, behind CF doors), the queue broker
process (laptop; only its store moved), and the fleet-platform telemetry plane (still Turso,
below). "All" does not survive contact with the aggregator and conductor alone.

## Claim 2 — "Only Atlas is in Turso": REFUTED

Settled estate (live `turso db list` on the laptop, 2026-11-23, recorded in
doc/2026-11-24T01-11-42Z_research_pm-book-programme-13900/turso-estate-list.md): **50 Turso
databases**, all in group `great-star-lord`. Atlas is 33 of them. The other 17:

- **fleet-platform** — live telemetry mirror & aggregates; **87% of all writes in the estate**
  (57,436,319 rows) at the 2026-11-23 audit (#13844). D1 move designed (G1–G3, MOVE-CLEAN);
  the audit itself made no moves, and no later execution record was found in today's evidence.
- **fleet-mirror** — live lagging copy of the same telemetry; retires only after D1 parity.
- **fleet-queue** — the queue's Turso DB. The live store cut to D1 on 2026-11-25 (verified in
  the fleet-hosted wrangler.toml: QUEUE_D1 binding, database created 2026-11-25T03:14:57Z,
  schema provisioned by #14870). The Turso copy is now a **frozen mirror — but it is still
  READ as if current**: the fleet monitor digest joins against it (newest row 2026-11-26) and
  the monitor's turso-exec route targets it. Known defect, filed on #2154. No evidence anything
  still writes it besides — possibly — mirror/sync residue; it is a read-side exception, named
  precisely.
- **muse-meta** — live coordination store (638K rows at audit). MOVE-WITH-BRIDGE, low priority.
- **fleet-dispatch-jobs** — pm-dispatch's jobs store, live.
- **notes-submissions, bedside-and-away, voice-line-ledger, great-star-lord** — small live
  product stores; the audit says each fits D1 trivially and great-star-lord STAYS by design.
- **8 frozen staging/recovery copies** (2026-11-17/18 Supabase→Turso recovery) — frozen, to be
  retired, never migrated.

Code-level corroboration from today's searches: `pkgs/fleet/crates/fleet-queue/src/turso_queue.rs`
(+ 6 modules) still in the fleet-queue crate; `pkgs/fleet/hosted-worker/src/libsql-queue-store.ts`

- `libsql-hrana-queue-store.ts` (the non-D1 fallback path — the deployed binding is D1);
  `pm-stack/console/src/turso-admin.ts`; `pm-stack/pm-service/src/tenant-store/libsql-http.ts`
  (libSQL-HTTP tenant store inside a live Worker — endpoint not verified today);
  `pkgs/id/src/foreign_libsql.rs`; `pkgs/deploy/quota-recorder.py` (TURSO_ hit);
  `pkgs/fleet/turso-exec.py`, `scripts/fleet_turso.py` (live tooling);
  `pkgs/agent-backup/*`, `pkgs/fleet/runtime-db-export/*` (backup/export tooling).
  Atlas itself: confirmed in Turso — `pkgs/atlas-search/crates/atlas-core/src/turso.rs`, 85 code
  hits under pkgs/atlas-search; audit verdict G7 STAY-TURSO by design (native libSQL vector search).
  Note: turso-databases.md names an `agent.events` stream (#5690), but the settled estate list has
  no separate agent-events database — its tables live inside the fleet-plane DBs.
  Conversion debt for the libsql-mode holdouts (atlas monolith + group DBs) is tracked on #6827.

## Claim 3 — "The only laptop hard block is OpenChamber": REFUTED

Strict test: the service cannot serve its function at all without the laptop (no live
Cloudflare-hosted path). OpenChamber passes that test — and so do at least five others:

- **OpenCode server** — laptop-only; every fleet lane session lives in it. No CF path.
- **Fleet conductor** — laptop programme; no CF path. (Today's record: ~29h of silence since
  its 2026-11-28 cycles — the programme is stood down with its scheduler.)
- **PM aggregator** — laptop process holding the decisions store + fleet feed on laptop disk
  (read there firsthand this morning by the decision processor via laptop-ssh). Tier-1 hosted
  reads exist by design, so the front door degrades instead of dying — but aggregation and
  writes are laptop-only.
- **pm-notify** — hosted Worker shell, laptop-fed function: today's canary shows it silent
  since 12:40:32Z with its snapshot sequence stuck at 16 after the laptop leg wedged; its
  silent-alert went to 0 subscriptions. Functionally laptop-blocked today.
- **Queue broker path** — store is D1 and a hosted door exists, but the broker endpoint the
  fleet CLI and lanes actually connect to is the laptop tunnel (amd-6:4801); it failed all
  morning (Felix's corroboration: control plane online, no packets pass) and every lane fell
  back to no-queue mode. Store ported; live path laptop-blocked.
- **mcpx daemon + Desktop Commander process** — CF doors (mcpx.security.cab,
  commander.security.cab) front laptop processes; the functions die with the laptop processes.
- **pm-dispatch** — laptop-run programme (its jobs store is Turso fleet-dispatch-jobs).

## Evidence log (fetched 2026-11-29 via fleet gh)

- pm-stack/ contents listing: aggregator, dispatch, projector, systemd/, compose.yml,
  cloudflare-export, pm-service, notify-relay, decision-events-worker, voice-line-worker,
  console, fleet-monitor, private-laptop-bridge, etc.
- Code search `filename:wrangler.*`: ~20 real Worker configs (listed in Claim 1).
- Code search `TURSO_` → 418 hits; `libsql` → 457 hits; `turso` in pkgs/atlas-search → 85 hits
  incl. crates/atlas-core/src/turso.rs.
- doc/fleet/turso-databases.md: fleet Turso rule + holdouts (atlas monolith, great-star-lord
  group DBs), conversion debt on #6827.
- turso-estate-list.md (settled 2026-11-23, live `turso db list`): 50 DBs, Atlas 33, fleet
  plane 4, muse-meta 1, small stores 4, frozen copies 8.
- Turso→D1 migration audit (#13844, 2026-11-23): per-family verdicts — fleet-platform
  MOVE-CLEAN (G1–G3, unexecuted in that record), fleet-queue STAY-TURSO (G4, later overridden
  by the CF-2 D1 cutover), muse-meta MOVE-WITH-BRIDGE (G6), Atlas STAY-TURSO (G7),
  small stores fit D1, great-star-lord STAYS.
- pkgs/fleet/hosted-worker/wrangler.toml: QUEUE_D1 binding to D1 `fleet-queue`
  c17186b0-e27f-4b0b-9429-54c1ecf2f4fb, "database pre-existed… created 2026-11-25T03:14:57Z",
  deployed by #14870; non-queue doors fail closed absent wiring owned elsewhere.
- Operational, today: pm-notify canary failure (silent since 12:40:32Z, snapshotSeq 16);
  decision store read from the laptop's ~/.local/state/pm-aggregator/ at 07:44 CST;
  queue broker tunnel to amd-6:4801 failing with lanes on fallback (Felix bridge note 12:48Z);
  laptop verified up at 06:36 CST with opencode.service active.
- Not obtained (route degraded): fresh states of #14866/#14941/#14944/#14949/#14951/#14967/
  #14968/#14969/#14970/#14987; pm-service's libsql-http endpoint; PORTS.md.
