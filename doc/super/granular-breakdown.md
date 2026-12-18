# Super — Granular Breakdown

Epic: #27657 · Acceptance ledger: doc/super/README.md · Recorded 2026-12-18

This is the granular breakdown of the Super directive (Drew, 2026-12-18): every
part and subpart of the request, split atomically. Each item carries its
covering epic child (or GAP where no child covers it), the current state found
by the 2026-12-18 census of pkgs/id, a concrete test, and a quality bar. The
GAP summary and the LIMITS register (every cap found, its issue, and its 10x
path) close the document. An item is done only when its test passes with
recorded evidence — the same standard as the acceptance ledger.

Sources: 2026-12-18 pkgs/id census (42 apps, seven store ports, hosted edition
not yet deployed), 2026-12-18 scale/Cloudflare research (limits cited to live
Cloudflare docs), and the five supplied floor-plan drawings.

---

## How to read this draft

- **ID:** S<area>.<item> — grouped by area. Compound directive sentences are split into atomic items.
- **Cover:** existing epic child that plausibly covers the item by its title/scope, or **GAP** if no child does. Epic = #27657 "[ID] Super • persistent social hotel, arcade and warehouse — delivery epic". Children: #27658 Hotel geometry, controls and accessible phone play · #27659 World persistence, social identity and presence · #27660 Warehouse addresses, discovery and pneumatic travel · #27661 Backroom shared objects and interaction fidelity · #27662 Atmosphere, room changes and field play · #27663 Cabinet quality, launch, live watch and multiplayer · #27664 Graph-backed run history, rankings and app SDK · #27665 Offline continuity and reconnect reconciliation · #27667 Graph capacity, large objects and query latency · #27668 Skins, events, social services and instance access. #27666 is unrelated (daily codebase review, confirmed in GOAL.md) — never a cover. Interpretation rule used here: a child covers the *area* it names; a specific named behaviour, easter egg, exact choreography, or model that is not in any child title is marked GAP even when its parent area is covered, so the parent can decide to fold it in or file it.
- **State (census):** `exists` = shipped in pkgs/id as censused · `partial` = primitives exist, product/behaviour incomplete · `net-new` = census found nothing · `unknown` = census did not establish it.
- **Test:** one concrete test that would prove the item (automated where possible; otherwise a scripted live/manual check with a pass condition).
- **Quality bar:** the minimum standard for a YES answer, not an aspiration.

---

## S1 — ID platform capability, ease of use, app-authoring SDK, delivery discipline

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S1.1 | ID is more capable after Super work than before (net capability gain, measured) | #27657 | partial | Before/after capability checklist from census §1–§5 re-run; every S-item that flips net-new→exists is counted | No regression in census counts (42 apps, 27 crates, 38 CLI commands/156 leaves); gain is itemised, not asserted |
| S1.2 | ID is easy to use for an end user (five-minute path works) | #27664 | partial | Fresh user runs `serve → world invite → world join → world records` on loopback per census §1.5 | Completes <300 s (existing budget in README #12595), zero undocumented steps |
| S1.3 | ID is easy to write an app for (documented guest contract) | #27664 | partial | New author builds a minimal Roc guest using only published docs | Guest uses Plaza ABI v1 (8 fns: init/update/view/layout/records/wants/snapshot/restore), compiles, hosts, joins; no source-diving required |
| S1.4 | App SDK: Roc path is complete and current | #27664 | partial | Build all 42 apps + ~28 examples from clean checkout | 100% build or each failure has a filed issue; book count matches tree (census gap: book says 14 apps, tree has 42) |
| S1.5 | App SDK: Rust SDK path (rust-counter/rust-world/rust-orbit twins) | #27664 | partial | Rust twin of a Roc guest produces identical journal/state for same inputs | Journal equality, as worker-poc proved for roc-counter (13 steps equal) |
| S1.6 | App SDK: Zig path (zig-counter/zig-sdk) | #27664 | partial | Zig guest hosts, joins, steps, snapshots/restores | Same Plaza contract conformance suite passes as Roc/Rust |
| S1.7 | Capability (`wants`) protocol is documented and enforced | #27664 | exists | Guest requesting ungranted cap gets stable error (`cap_denied` etc.); guest within caps succeeds | Errors are the documented set (`cap_denied, unknown_cap, bad_args, failed, actor_denied, outside_ceiling, result_too_large`); doc cap 64 KiB, subscribe/requests ≤64 enforced |
| S1.8 | App manifest (`app.toml`) discovery is coherent | #27664 | partial | `GET /v1/apps/{app}/manifest` for every packaged app; `POST /v1/runs` refuses missing-capability app with 403 and never starts it | All 42 manifests load; no app starts without its required capabilities (census §1.5.3 behaviour preserved) |
| S1.9 | App distribution: gallery/registry/publications work end-to-end | #27664 | partial | Publish a bundle `.idpb`, list it in gallery, install it on a second node, delist via Tombstone | Signed registry flow works; unlisted worlds refused; gallery 404s only when `--gallery-dir` unset (documented behaviour) |
| S1.10 | Ecosystem ladder beyond gallery (share/fork #6291, gallery updates #6293, hosted public gallery #6294, creator tooling #6308) | GAP | unknown | — (design records only per census §1.5.4) | Each ladder step is either implemented or explicitly deferred with an issue; none silently assumed shipped |
| S1.11 | Upstream main is tracked continuously | GAP | partial | `git fetch origin` succeeds on a healthy clone; ahead/behind vs origin/main is computable and recorded per lane | Fetch never blocked by stale refspec (census blocker: `refs/heads/drive-set/set1213` missing, object `f3aca6a9…` unreadable, origin/main locally `db4da8bcbf`, HEAD `a7bbe3c5f6` on `drive-patches/strategy-doc`); divergence is a number, not unknown |
| S1.12 | Changes merge to main whenever possible | GAP | unknown | Every landed lane names its PR and merge commit on main | No finished PR sits open (standing merge authority); primary clones stay on main+clean; work in worktrees only |
| S1.13 | Regular deployment cadence | GAP | partial | Deploy log shows dated deploys of ID/Super increments with live verification | Book site is not the only live URL (today it is the only one, census §3.4); each deploy has a smoke result |
| S1.14 | Subagents used whenever practical at each stage | GAP | unknown | Lane records name subagent delegations and their returned evidence | Process item: each stage report lists subagents spawned or why none was practical |
| S1.15 | Document first and as you go (findings, learnings, actions) | #27657 | partial | Design/breakdown docs exist in-repo under doc/ dated-folder convention before/with implementation | No implementation lane without a preceding/updated doc; summary is never the only record |
| S1.16 | Issue for every problem/gap/confusion/opportunity found | #27657 | partial | Issue list cross-checked against census §6 gaps (11 items) + this draft's GAP list | Every GAP and every census §6 item has exactly one issue or an explicit covered-by-child note |
| S1.17 | Meta epic exists and parents all Super work | #27657 | exists | Epic #27657 lists all children; children link back | Epic + 10 children (#27658–#27665, #27667, #27668) confirmed; no orphan Super issue |
| S1.18 | Play nicely with parallel workstream (do not duplicate-dispatch) | #27657 | partial | Lane plan reconciles against epic note ("deliberately deferring duplicate pilot dispatch") before any dispatch | Zero duplicate dispatches into files the parallel workstream is integrating |
| S1.19 | Plan and statuses tracked live; plan amended as understanding shifts | GAP | partial | GOAL.md plan checkboxes + this breakdown are updated in the same pass as any scope change | Status is never older than the last merged increment |
| S1.20 | Completion criterion: every granular item answered YES with evidence | #27657 | net-new | Evidence checklist walks S1–S17; each YES links a test result, deploy URL, or measurement | 100% YES-with-evidence; a YES without a link does not count |
| S1.21 | Clone health restored before merge-to-main work is planned | GAP | partial | Healthy leg fetches + walks origin/main; untracked `wt/` (49-byte `wt/.git`) named and untouched or resolved by owner | No merge plan is built on the broken clone censused 2026-12-18 |

## S2 — ID graph: model, stores, query

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S2.1 | Graph used for local storage wherever possible | #27667 | partial | Super client stores world/inventory/run data in local ID store, not ad-hoc files | All Super local state is in a named ID port (record/blob/event/world/object-bucket/message-stream/transport) |
| S2.2 | Graph used for hosted storage wherever possible | #27667 | partial | Same data model round-trips local↔hosted via bridge/export | No hosted-only shadow schema for graph data |
| S2.3 | Seven store ports stay distinct (no flattened "one store") | #27667 | exists | `tests/store_port_boundary.rs` passes | An adapter serves exactly one port or returns structured unsupported (ARCHITECTURE slice 9110-01) |
| S2.4 | Content-addressed blobs (iroh-blobs, hash-named, deduped) | #27667 | exists | Put same bytes twice → one blob, same hash | Dedupe proven; blob gate: fetch only for a current member of a referencing world, refusals indistinguishable |
| S2.5 | Signed event log is the authority (id-events v9, BLAKE3 op IDs, `after` ≤32) | #27667 | exists | Ingest outcomes exercised: accepted/duplicate/fork/waiting/refused | `verify_strict` on all ingest; domain `id.events.v1` |
| S2.6 | Metadata tag dual index (alpha + omega) works for Super objects | #27667 | exists | Tag search by key, by value, by key:value, literal, bare term (ANDed) | Same syntax in Rust, CLI, REPL and `GET /api/tags/search` |
| S2.7 | Graph triple index (SPO/POS/OSP) is wired into the crate root | #27667 | partial | `id-store` crate root exports graph index (census: header says slice 9110-09 has not wired it yet); `tests/graph_index_rebuild.rs` passes via public API | Index usable without by-path include; rebuild from signed records reproduces count + XOR-BLAKE3 digest per table |
| S2.8 | Graph query: paged scans with cost reporting | #27667 | partial | Pattern query returns `ScanCost{scanned_rows, scanned_bytes}` + opaque Continuation; page size enforced 1..=1000 | No scan silently filters; no silent truncation (see Limit L-GRAPH-PAGE) |
| S2.9 | A shipped general graph query language / expressive query API | GAP | net-new | Query combining predicate + traversal + filter + sort + limit executes against the live store (not a JSON snapshot) | Today: none shipped (census §2.3); `id nav` on snapshot files does not satisfy this item |
| S2.10 | Live-store graph navigation (neighbours/backlinks/threads/history/path) | #27667 | partial | `id nav` equivalents run against the live store, with cursor paging and named cuts | API v1 (#15469/#7612) semantics preserved; paging explicit, never silent |
| S2.11 | Complex queries perform (indexed, not scans) at Super scale | #27667 | net-new | Benchmark suite: top query shapes (leaderboard, presence, tag search, warehouse index) at 1M/10M objects | Every hot query has a covering index; scan-based hot query = failure (research §2.2) |
| S2.12 | Large files: chunked, manifest-based, resumable | #27667 | partial | 1 GiB+ file stored as content-addressed chunks + manifest; interrupted upload resumes; range read works | Blobs never stored in graph rows; row holds hash+size+manifest only (research §2.4); native max blob size documented (today undocumented, census §2.4) |
| S2.13 | Tiny-asset bundling (sprites/stickers/tiles packed, not millions of tiny R2 ops) | #27667 | net-new | Reskin pack of 10k tiny assets stored/served as bundles with index manifest | R2 op count per pack is O(bundles), not O(assets) (research §2.4 small-blob trap) |
| S2.14 | Graph index/data is derived, never authority; corruption detected | #27667 | exists | Corrupt an index table → `verify()` reports corruption instead of serving it | Signed records remain the only authority |
| S2.15 | Hosted KV surface is not mistaken for a graph query surface | #27667 | exists | Hosted `PUT|GET|DELETE /v1/kv/<key>` (key regex `[A-Za-z0-9._-]{1,128}`) documented as point access only | No Super feature depends on hosted-KV search that does not exist |

## S3 — Graph scale, latency programme, client spectrum

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S3.1 | Millions of tiny objects in one shard (comfortable point) | #27667 | partial | Load 1M and 5M tiny objects into one shard; point queries + top queries measured | Research planning number ≈1 KB/object all-in; 1–5M/shard is the comfortable operating point |
| S3.2 | 10M tiny objects in one shard (stretch) | #27667 | net-new | Load 10M; report bytes, index size, p50/p99 point-query latency | 10M ≈ 3–10 GB — at the 10 GB DO/D1 cap; success requires tight encoding (BLOB 32 B keys, no JSON in hot tables, ≤~4 indexes/hot table) |
| S3.3 | Single-shard cap raised toward 100M | #27667 | net-new | Document + prototype: self-hosted SQLite/Turso/Postgres shard at 100M rows, indexed point queries | On Cloudflare this is NOT raisable (10 GB hard cap, research §2.2 verdict); item is YES only with (a) the limit documented, (b) logical-shard striping built, and (c) the non-CF escape hatch prototyped |
| S3.4 | Sharding to 100M+ total (logical shard over many DOs) | #27667 | net-new | 100M objects across shards by binding/room/game/spatial cell; directory lookup `object_id → shard` works | No distributed joins in hot path; cross-shard = fan-out+merge, materialised global index, or scatter-gather with budget (research §2.3) |
| S3.5 | Shard keys are per-entity, not hash-everything | #27667 | net-new | Schema review: tenant=`binding_id`, room=`room_id`/`world_id`, leaderboard=`game_id`(+time bucket), public=jurisdiction, warehouse=spatial cell | Each entity class names its shard key and why |
| S3.6 | Shard split/move reuses migration machinery (freeze→snapshot→import→activate) | #27667 | partial | Split a live shard with the UserDO migration verbs (freeze/seal/unfreeze/snapshot/import/activate, #3404) | Zero data loss; placement generations/watermarks honoured (`503 placement_stale` etc.) |
| S3.7 | Huge ops/sec: per-room throughput measured and batched | #27667 | partial | Room DO benchmark at 10–20 Hz tick batching | Plan 500–2,000 msg/s per room DO (research §2.5); per-input unbatched journaling does not pass |
| S3.8 | Huge bandwidth: state on WS deltas, bulk bytes on R2/CDN | #27667 | net-new | Spectate/replay/asset load test; WS carries deltas only | R2 default 100 Gbps up/down per account respected; spectate/replay bytes never ride the state WS |
| S3.9 | Every limit gets an issue + a 10x-raise path, even when today's capacity is plenty | #27667 | partial | Limits register (§Limits below) cross-checked: each row has an issue or is listed as no-issue-found | 100% of register rows have a 10x path column filled |
| S3.10 | Latency: anything at 100 ms gets an issue + plan toward 10 ms | #27667 | net-new | Latency histogram (Server-Timing + Analytics Engine) per feature; every ≥100 ms p50 feature listed | No ≥100 ms feature without an issue and a named cause (cross-region primary / cold cache / serial subrequests — research §1.1) |
| S3.11 | Latency: 10 ms tier = same-metro authoritative (room DO) | #27667 | net-new | Same-metro client↔room-DO RTT measured warm | Budget 7–17 ms RTT same continent warm (research §1.2); hot state in owning DO, persistent hibernating WS, no per-message D1 hop |
| S3.12 | Latency: <1 ms tier honestly scoped to local apply / in-process / same-POP | #27667 | net-new | Local-apply latency measured (guest replay 0.17 µs/event, fan-out 1.44 µs/delivery are the repo baselines) | No doc claims global <1 ms authoritative RTT; fibre floor ≈1 ms RTT/100 km stated wherever <1 ms is claimed (research §1.3/§1.4) |
| S3.13 | Latency: prediction + reconciliation for beyond-10 ms clients | #27667 | net-new | Client predicts own movement, server corrects; correction is auditable in the journal | Perceived latency <1 ms for own actions at any distance; corrections never silent |
| S3.14 | Tick design: inputs batched per tick; journal append per batch, not per input | #27667 | partial | Social rooms tick 10–20 Hz; fast cabinets ≤60 Hz; journal growth measured | Local analogue exists (journal ack modes sync/batched=1 sync/64 appends/async); DO design follows it |
| S3.15 | Client spectrum: one binary protocol, negotiated profiles | GAP | net-new | Same frames negotiate thin/standard/rich/server at connect | One protocol, four profiles (research §3); two protocols = failure |
| S3.16 | Client spectrum: microcontroller (thin) profile | GAP | partial | ESP32-class device (id-hw-shell spike: presence/journal-head/confirm-act, 996-line lib) subscribes to one room, displays/actuates | ≤1 KB frames, server-filtered deltas, snapshot-on-join, resume token, no full replica; CBOR/postcard only |
| S3.17 | Client spectrum: phone (standard) profile | #27658 | partial | Phone holds current-room + inventory + friends subgraph only; delta sync on foreground; push-wake for invites | Accessible phone play is in #27658's title; profile must also bound data/battery (research §3) |
| S3.18 | Client spectrum: high-end gaming (rich) profile | GAP | net-new | PC client holds full room replica in Wasm, 30–60 Hz interpolation, prefetches adjacent rooms/cabinets, streams assets from R2/CDN | Deterministic guest runs client-side identically (spectate/replay for free) |
| S3.19 | Client spectrum: datacenter/server profile | GAP | net-new | Headless node does bulk sync (snapshot+delta), multi-MB frames, streaming cursors, backpressure; GPU work committed as signed events | Same frames, larger batches; GPU/physics/AI stays outside the graph protocol |
| S3.20 | Interest management is a protocol feature | #27667 | net-new | Client declares spatial/topic interest; server filters before sending; warehouse with 10⁶ cabinets stays browsable | Server never sends out-of-interest state deltas |
| S3.21 | QoS tiers on the wire (authoritative inputs > deltas > presence > ambient) | GAP | net-new | Under induced congestion, authoritative inputs are delivered before ambient chat/reactions | Tier order enforced and tested, not documented only |
| S3.22 | Sync state per entity is on the wire (`live \| stale \| offline-authored*`) | #27665 | net-new | Client renders entity state from wire sync state (drives offline greyscale, S14) | No client guesses sync state locally |
| S3.23 | Many-worlds p99 latency target actually met | #27667 | partial | Unloaded many-worlds run (1,000 idle + 100 active, 2,000 offered/s) records `target_met=true` | p99 ≤50 ms; today: misses in every recorded run (5,650 ms, 4,549 ms, 426 ms post-fix under load) — in-repo issue #557 stays the tracker until met |
| S3.24 | Participant cap vs scale tiers reconciled (256 vs 320/3,200) | #27667 | partial | Scale-tier generator records requested vs attained side-by-side; opt-in profile experiment run | Cap 256 default preserved or changed by decision; tension in #6304 spine / #13088 (100x) is resolved or explicitly carried |

## S4 — Cloudflare hosted backend & hosted multiplayer servers

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S4.1 | Hosted edition is actually deployed (not a local-only scaffold) | GAP | net-new | Live hosted URL answers; jurisdiction canary passes on a real account | Today: NOT deployed (census §3.1); `wrangler.toml` is `wrangler dev`/tests only; placeholder D1 id `00000000-…-000000000001`; gated on #2285/#3403 — those gates are closed or the deployment does not count |
| S4.2 | R2 buckets provisioned per jurisdiction (US/EU/FedRAMP) | GAP | net-new | Blob put/get in each jurisdiction bucket; missing jurisdiction fails closed | No unrestricted fallback (existing design intent preserved) |
| S4.3 | No KV binding gap: KV either declared and used per §S4.10 or explicitly not used | GAP | partial | `wrangler.toml` reviewed (today: no KV binding declared) | Decision recorded; "KV caches may be global" disclosure gap from the book is closed |
| S4.4 | Front door auth: server-resolved binding only; client headers grant nothing | #27659 | exists | Forged `X-Binding-Id`/`X-Jurisdiction` refused on disagreement; internal headers/credential stripped before forwarding | Existing front-door (`src/worker.ts`, ~360 lines) behaviour preserved in production |
| S4.5 | UserDO per tenant (SQLite, hibernating WS bridge) in production | GAP | partial | Two tenants isolated; bridge push/pull/ws with resume works after DO eviction/hibernation | One DO per `binding_id` (32-hex, never email/subject); jurisdiction-restricted namespace only via `src/routing.ts` |
| S4.6 | TenantOpsDO provisioning state machine in production | GAP | partial | Tenant lifecycle `requested → db_creating → db_ready → active` (+suspend, export-only, two-phase delete) exercised | Turso provider seam configured or fails closed (today unconfigured ⇒ fails closed) |
| S4.7 | PublicPlaneDO (publications + GC sweep) in production | GAP | partial | Publication round-trip; 6-hourly cron GC sweep (`23 */6 * * *`) runs live | Capability key set; unset ⇒ fails closed (existing intent) |
| S4.8 | D1 tenancy DB holds control-plane only, never user content | GAP | exists | Schema test (`test/tenancy-schema.test.ts` invariant) passes in CI | Invariant "never central: no user content, no keys, no token values" holds |
| S4.9 | Hosted multiplayer server = one Durable Object per room/world | #27663 | partial | worker-poc pattern generalised: DO + SQLite journal runs an unmodified Roc guest; journal equality vs native wasmtime host | PoC proved 13 steps equal + cold-start PASS (#2271); Super rooms meet the same equality bar |
| S4.10 | KV used only for hot, read-mostly, staleness-tolerant data | #27667 | net-new | Audit: no counter/lock/presence stored in KV | KV limits respected: 25 MiB value, 512 B key, 1 write/s/key, ≤60 s propagation (research §4.1) |
| S4.11 | D1 used for control plane/catalogue/directory/leaderboard snapshots only | #27667 | partial | Audit: no per-tick game state in D1 | D1 is single-threaded, 10 GB/DB unraisable; hot path is DO SQLite |
| S4.12 | R2 for blobs/bundles/replays/exports behind manifests; custom domain + cache, never `r2.dev` in prod | #27667 | net-new | Replay file served via CDN cache; signed URL required for private blobs | R2 egress $0 preserved; bodies streamed, never buffered in the 128 MB isolate |
| S4.13 | Queues for all async work (index projection, leaderboard materialisation, replay audit, notifications, GC) | GAP | net-new | Each async pipeline survives duplicate delivery | Consumers idempotent (signed event IDs); messages ≤128 KB, larger payloads are R2 pointers |
| S4.14 | WebRTC used only for voice/video/spectate-video; never authoritative game state | GAP | net-new | Ranked game runs entirely on DO WebSockets with WebRTC disabled | SFU/TURN limits respected (research §4.1); TURN is fallback only (~10–20% of peers) |
| S4.15 | Storage contract enforced in prod (budget ladder, watermarks, ceilings) | #27667 | partial | Drive a tenant to 50/75/90% budget thresholds; hard ceiling returns `413 ceiling_exceeded`; per-binding cap returns retryable 429 + `Retry-After` (#15485) | Ladder has 10-pt hysteresis; `admit` never refuses a journal append below hard ceiling |
| S4.16 | Blob GC exists on hosted (R2 bytes do not leak forever) | GAP | partial | Delete last reference → bytes eventually collected by GC | Today: R2 bytes are never deleted, GC does not exist (#9935 family) — item is YES only when that changes |
| S4.17 | Cost shape modelled before launch (tick-batching + hibernation) | GAP | net-new | Cost model at 10–20 Hz batched vs 60 msg/s unbatched published in design record | Model shows the ~100× cost difference (research §4.3) and the shipped design is on the batched side |
| S4.18 | Containers/Hyperdrive/Analytics Engine/Logpush/Workflows evaluated for their named niches | GAP | unknown | Evaluation note per primitive (GPU/heavy cabinets, external Postgres, latency histograms, long migrations) | Each is adopted or rejected with a reason; none adopted by default |

## S5 — World core: persistence, identity, presence, chat, social graph

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S5.1 | Single official persistent world exists and persists across restarts | #27659 | partial | Restart host; world state, positions, shared objects identical after restart | World = guest + journal + state (existing model); persistence is journal replay, not a snapshot hack |
| S5.2 | World journal is the recording of everything (see S13 for run-level detail) | #27659 | exists | `id world journal check/backup`, `replay`, `verify` (double-replay determinism) all pass on the Super world | Deterministic: replay re-feeds recorded host events, never re-asks providers |
| S5.3 | Joining requires a host-minted capability (invite→join) | #27659 | exists | Reach a node without a capability → no authority; with capability → joined | "Reaching a node is not authority" (README boundary) holds for Super |
| S5.4 | Presence: participant list with names (players/players.list) | #27659 | exists | Guest subscribing to `players` sees arrivals/departures (lounge greeting pattern) | Presence frames `id-presence/v1` / announcements `id-peer-announcement/v2` |
| S5.5 | Spatial/avatar presence: a 2.5D body in a room, with position | #27659 | net-new | Two clients see each other's avatar at the same tile, moving in real time | Census: no avatar, position, emote or spatial presence exists — this is built, not extended |
| S5.6 | Avatar appearance uses the existing avatar-generator style | GAP | unknown | Generated avatar renders in-world in generator style | Census: no avatar generator found in pkgs/id — parent must locate it elsewhere in the repo; style match is judged against that source, not invented |
| S5.7 | Avatar size variation exists (drives tube smoosh, S12.14) | #27659 | net-new | Small/average/large avatars render and collide correctly | Size is a real avatar property, not a client-only cosmetic |
| S5.8 | Chat in-world (`chat.say`/`chat.history`) with rate limiting | #27659 | exists | Send at >50 msgs/10 s → host rate limit applies per participant | Existing `CHAT_RATE_BURST` behaviour preserved; kinds `chat.message.v1`/`chat.anchor.v1` |
| S5.9 | Chat shows as speech bubbles over avatars | #27659 | net-new | Send chat → bubble renders over sender, visible to room, expires | Bubble is the primary in-world presentation (directive: "can talk shows bubble") |
| S5.10 | Varied actions/dances emotes | #27659 | net-new | Trigger each emote/dance; all room clients render it in sync | Emote set is data-driven (reskin-able, S15) |
| S5.11 | Stickers shown to other users (directly, as bubbles, or as animations) | #27659 | net-new | Send each sticker form; recipients render the same form | All three presentation forms in the directive are supported or the missing form is a GAP issue |
| S5.12 | Achievements shown to other users (directly, bubbles, or animations) | #27668 | net-new | Earn achievement → other users can see it in-world | Achievement display is a social surface, not only a profile page |
| S5.13 | Social identity: accounts, tiers, levels | #27659 | exists | Directory accounts with tiers anonymous/registered/verified and levels access/read/write/manage/moderator/admin work for Super users | Reuses id-directory (17 DirectoryEntry kinds, `directory.jsonl`), not a new identity store |
| S5.14 | Friends: friend entries + friend list usable as a group | #27659 | partial | Friend request/accept/remove flow; friend list referenced as an access group (S15.6) | Directory kinds `friend_requested/accepted/removed/removal_noted` shipped; group semantics are the new part |
| S5.15 | Petnames (per-owner, read-only) work in Super UI | #27659 | exists | `id petname` name renders for its owner only | No cross-user petname leakage |
| S5.16 | Discovery: gossip + mDNS on by default, DHT opt-in | #27659 | exists | Two nodes discover each other via gossip/mDNS with no config; DHT only with `--dht` | Defaults unchanged from census §5.2 |
| S5.17 | Positions, activities and chat are all recorded (world-level) | #27659 | net-new | Move, act, chat; replay reproduces all three | Recording is in the journal (see S13); a position/activity that is not in the journal does not count as recorded |
| S5.18 | Local user cache/log: everything cached locally, with user-controlled retention/clear | #27665 | net-new | User clears local cache/log; world still rejoins from server state; retention setting honoured | Directive: local logs may not be stored forever; clear is user-initiated and complete |
| S5.19 | Spectating a world = joining and receiving view frames (platform shape) | #27663 | partial | Spectator joins Territory-style: 9th+ participant spectates (census addendum A1) | Guest-level spectate exists in Territory only today; Super generalises it (S10.5) |
| S5.20 | Abuse controls: `id peers --abuse` counters and chat retention/compaction survive Super | #27659 | exists | `id compact` reclaims live-class chat bytes beyond per-author N (default 100); durable kinds untouched | Super chat volume does not break compaction |


## S6 — Hotel geometry: layout, rooms, furniture, floor plans

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S6.1 | Fixed north-up perspective for the whole hotel | #27658 | net-new | Camera orientation identical in every room; north is up on screen and on maps | No room rotates the view |
| S6.2 | Layout follows Drew's 5 floor-plan images (Drive root, in hidden_files/images/) | #27658 | partial | Room adjacency walk-test matches plan read in GOAL.md: reception middle-left/west-centre, bar below it, big room east/south, NE room, plant hall SW of backroom, arcade NW-ish, backroom west-centre enclosed room | Text spec overrides image ambiguity (GOAL.md ruling); oval+inscribed-circle northern feature (image 03, identity TBD) is either placed or its deferral is an issue |
| S6.3 | Spawn point = reception room (middle-left, with the desk) | #27658 | net-new | Fresh boot → avatar appears in reception near the desk | First-boot spawn, respawn, and offline-reconnect spawn (S14) all use this unless a rule says otherwise |
| S6.4 | Everywhere has plenty of seats | #27658 | net-new | Seat count per room audited against a per-room minimum in the design doc | No social room with zero usable seats |
| S6.5 | Little in-world board/card games are scattered everywhere | #27658 | net-new | Each social room has ≥1 playable in-world board/card surface | These are playable, not decorative sprites |
| S6.6 | Furniture/props are interactive where the spec says so (sit, open, use) | #27658 | partial | Interaction sweep: every spec-named prop responds | Non-interactive lookalikes are visually distinct or listed as decoration in the design doc |
| S6.7 | Big room can be redesigned/reconfigured for special events/times | #27662 | net-new | Apply an event layout, then restore the default layout; world state persists both | Layout change is a world operation (recorded), not a client mod |
| S6.8 | NE room can be combined with the big room for a bigger area | #27662 | net-new | Open the conjunction; avatars walk between rooms with no loading seam | Combined area behaves as one space for presence/chat/sound (S9) |
| S6.9 | Windows in south walls and the south-east wall section | #27662 | net-new | Visual audit + light test (S9.5) | Windows exist where specified and participate in ambience (birds, S9.8) |
| S6.10 | Three skylights in the big room ceiling (unseen, light-projecting) | #27662 | net-new | Light pattern on the big-room floor matches sun position/time/weather (S9.4) | Exactly 3 skylight light sources; no visible ceiling geometry required |

## S7 — Room specifics: reception, main bar, big room, NE den, plant hall

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S7.1 | Reception: beginner help is available in-world | #27668 | net-new | New user reaches help from reception without leaving the world | Help covers movement, chat, arcade, warehouse basics |
| S7.2 | Reception: feedback can be submitted in-world | #27668 | net-new | Submit feedback at reception; it arrives at its destination (recorded delivery) | Feedback is a social service (#27668 title), not a dead prop |
| S7.3 | Reception: mail is available in-world | #27668 | net-new | Send/receive mail at reception | Mail identity is the directory identity (S5.13) |
| S7.4 | Reception sometimes acts as a bar | #27662 | net-new | Reception bar mode on/off; drinks servable in bar mode (alcohol, S9.10) | Mode change is a room change (#27662), recorded |
| S7.5 | Main bar (below reception): tables and booths | #27658 | net-new | Visual/interaction audit: tables + booths present and sittable | Booths are distinct configurations, not reskinned tables |
| S7.6 | Main bar: variety of configuration capabilities built into the world | #27662 | net-new | Reconfigure bar layout in-world (e.g. move/preset furniture arrangements) | Configurations persist (S5.1) |
| S7.7 | Main bar: shop on the far wall | #27668 | net-new | Buy/sell at the shop counter | Shop is a social service surface (S15.9) |
| S7.8 | Shop accepts trade | #27668 | net-new | Two users trade via the shop; both inventories update atomically | No dupe/loss on disconnect mid-trade (journal-backed) |
| S7.9 | Shop performs certain crafting | #27668 | net-new | Craft each recipe the design doc lists at the shop | Recipe list is documented; unlisted crafting is not implied |
| S7.10 | Shop performs official responsibilities (named in design doc) | GAP | unknown | — | GAP: directive says "certain crafting and official responsibilities" without enumerating them; design doc must enumerate or this item cannot be YES |
| S7.11 | Jukebox in the south (main) bar | GAP | net-new | Select a track on the jukebox; room hears it (S9.12 dampening applies) | Jukebox is not in any child title — GAP candidate named in GOAL.md |
| S7.12 | Big room: seating along parts of the exterior walls | #27658 | net-new | Audit seating placement against design doc | Wall seating is usable (sit action works) |
| S7.13 | Big room: a few fireplaces | #27662 | net-new | Fireplaces present, lit state follows time/weather ambience | Count = design-doc number for "a few" (≥2) |
| S7.14 | Big room: islands of furniture in parts of the further half | #27658 | net-new | Audit island placement | Islands do not block soccer fields (S7.15) or main walkways |
| S7.15 | Big room: 2 mini soccer fields on the northern half | #27662 | net-new | Both fields present, playable simultaneously | Field play is #27662's title scope |
| S7.16 | Soccer balls can go anywhere, with physics | #27662 | net-new | Kick/dribble ball across rooms/thresholds; physics continuous | Ball is a world object with recorded state, not per-client |
| S7.17 | 4 nets for the 2 fields | #27662 | net-new | Score a goal in each of the 4 nets; goal detected | 2 nets per field |
| S7.18 | Far (wall-side) field: button raises/lowers little gate walls (indoor-soccer mode) | #27662 | net-new | Press button → walls raise; press again → lower; state persists and is recorded | Only the wall-side field has this; the other field does not gain it silently |
| S7.19 | Soccer walls usually catch the ball; in the air there are 0 invisible walls | #27662 | net-new | Ground ball blocked by wall; airborne ball passes over with no invisible collision | No invisible wall exists anywhere in the fields |
| S7.20 | Other games are available in/around the big room (beyond soccer) | #27662 | partial | At least the S6.5 board/card games are reachable from the big room | "Other games" enumerated in design doc |
| S7.21 | NE room by day: cozy den, dark, nice music | #27662 | net-new | At day time, enter NE room: lighting dark/cozy, den music playing | Day mode is the default den mode |
| S7.22 | NE room by night: dance hall — rave/techno/dubstep/pop/rock vibe | #27662 | net-new | At night, NE room switches to dance-hall lighting + music set | Genre set is data (reskin-able track list, S15.2) |
| S7.23 | NE room: large hidden gate that pulls down sometimes, effecting the room change | #27662 | net-new | Gate pull-down triggers/attends the den↔dance-hall change | Gate animation + room change are one recorded event |
| S7.24 | Inner room inside the NE room: locked, no user access | #27658 | net-new | Attempt entry by every movement/interaction path (incl. jump, tube, coordinates) → refused | Lock is absolute in this phase; no accidental backdoor via warehouse grid |
| S7.25 | Plant hall (west hall): ambient nature vibe, plants | #27662 | net-new | Plants present (plan: green star plants + round shrubs, white bench/feature); nature ambience plays (S9) | Matches floor-plan plant hall SW of backroom |
| S7.26 | Plant hall: birds (ambient) | #27662 | net-new | Bird sounds/presence occur in plant hall | Birds here are ambient, distinct from window birds (S9.8) |
| S7.27 | Make-your-own-music wall on the back wall of the plant area near the arcade | GAP | net-new | Compose a short piece at the music wall; another user hears it; piece is recorded | Not in any child title — GAP candidate named in GOAL.md |

## S8 — Controls, movement, physics, camera, accessibility

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S8.1 | Walk movement in 2.5D, fixed-north | #27658 | net-new | Walk every room; collision matches visible geometry | No walking through walls/furniture except designed pass-throughs |
| S8.2 | Action button exists and is the universal interact verb | #27658 | net-new | Every spec interaction (sit, open, tube, map, shop) is reachable via the action button | One verb, context-sensitive; no interaction requires an undocumented input |
| S8.3 | Jump button exists | #27658 | net-new | Jump on flat ground, onto permitted surfaces | Jump is a recorded input (S13) |
| S8.4 | Fast-move / run button exists | #27658 | net-new | Run speed measurably > walk speed; run+jump combination works (S8.7) | Speeds are documented constants |
| S8.5 | No jumping on tables | #27658 | net-new | Attempt table jump from every approach → cannot land/stand on a table | Tables are jump-excluded surfaces, by surface class |
| S8.6 | Can jump on a chair, with high fall risk if you move at all | GAP | net-new | Land on chair; move → heavy fall with high probability; stand still → no fall | Probability + "heavy fall" consequence are documented constants; drunk worsens it (S9.10). Specific fall model not in any child title — GAP |
| S8.7 | Run + timed jump clears the indoor-soccer walls; mistimed jump fails and you may fall | #27662 | net-new | Run+jump at correct timing clears; early/late jump fails, fall state entered | Timing window is a documented constant; success is skill, not RNG |
| S8.8 | Soccer field gates: 3 gates total across the 2 indoor-soccer walls' sides; gates are easy/quick but slower than jumping | #27662 | net-new | Count gates (=3); traverse by gate vs by jump; gate time > successful jump time | Gate count and placement match design doc exactly |
| S8.9 | Falling is a real state (heavy fall, recovery) | GAP | net-new | Fall from chair/wall; avatar enters fall state, recovers after documented duration | Fall state is recorded and visible to other users. Not in any child title — GAP (with S8.6) |
| S8.10 | Camera normally centres the avatar | #27658 | net-new | Walk mid-room: avatar stays centred | Centring is the default in every room |
| S8.11 | Camera stops centring when it would show past a wall | #27658 | partial | Walk to a wall: camera clamps at the wall | General rule; backroom has its own stricter rule (S11.10) |
| S8.12 | Accessible phone play (touch controls, readable UI) | #27658 | net-new | Complete core loop (walk, chat, launch a game, use tube) on a phone-size touch device | #27658 title includes "accessible phone play" — core loop, not just login |
| S8.13 | Shell fallback: a shell without a renderer uses the deterministic text projection | #27658 | exists | Join via terminal/TUI shell; surfaces render as text (`screen/1, text/1, form/1, scene/1, audio/1, widget/1, media/1`) | Existing shell-contract rule preserved; media/1 ≤64 items, ≤64 KiB, no embedded bytes/URLs |
| S8.14 | Alcohol impairs controls (input-level effect, S9.10) | GAP | net-new | Drink to each impairment level; input lag/wobble measured vs sober baseline | Impairment is in the input path, not only a visual filter. Model itself is GAP S9.10 |

## S9 — Atmosphere, time, weather, sound, alcohol

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S9.1 | Times of day exist and advance | #27662 | net-new | Accelerated clock run: dawn/day/dusk/night all occur | Day length is a documented constant (real-time or accelerated by design decision) |
| S9.2 | Ambience is appropriate per room × time of day | #27662 | net-new | Matrix check: each room at each time has its specified lighting/sound set | Matrix is in the design doc; an unspecified cell is a doc gap |
| S9.3 | Ambience is appropriate per environment condition (weather etc.) | #27662 | net-new | Force each weather state; affected rooms change ambience | Weather states enumerated (clear/clouds/storm at minimum) |
| S9.4 | Skylight light projection follows sun position, time, weather | #27662 | net-new | Big-room light pattern at noon vs dusk vs overcast matches model | 3 skylights (S6.10) are the source |
| S9.5 | Clouds affect light | #27662 | net-new | Cloud cover dims/shifts skylight + window light | Cloud state is shared world state, same for all clients |
| S9.6 | Storms + lightning occur and are perceived in-world | #27662 | net-new | Storm: lightning flashes (light) + thunder (sound, dampened per S9.12) | Flash/thunder offset is physically plausible or documented as stylised |
| S9.7 | Birds sitting in a window occur | #27662 | net-new | Observe window bird event; it is occasional, not constant | Event frequency is a documented rate |
| S9.8 | Flocks / hawks flying overhead occur (visible via skylight/light) | #27662 | net-new | Overhead flock/hawk event occurs and is perceivable in the big room | Distinct from plant-hall birds (S7.26) |
| S9.9 | Dragon-like shadow passing very fast, and ambiguous night-storm occurrences | GAP | net-new | Rare-event table exists with rates; events fire in test with forced RNG | These are *occasional/ambiguous* by spec — a deterministic always-on dragon fails the bar. Rare-event design not in any child title — GAP |
| S9.10 | Alcohol affects the drinker's controls + gives a slight visual effect on their client | GAP | net-new | Drink; measure control impairment + visual effect vs sober; effect scales with degree | Degrees are documented levels. Alcohol model is a GOAL.md GAP candidate — GAP |
| S9.11 | Other users can tell a user is drunk, depending on degree | GAP | net-new | Observer sees degree-appropriate tell (sway, etc.) at each level; no tell below threshold level | Tell is in-world (avatar behaviour), not a UI label only. With S9.10/S8.14 — GAP |
| S9.12 | Sound travels across rooms but dampens with distance | #27662 | net-new | Play a sound in room A; measure audibility in adjacent and distant rooms | Dampening curve is a documented function of distance |
| S9.13 | Sound dampens quicker with obstacles / other sounds | #27662 | net-new | Same distance, with/without intervening wall/other sound → with-obstacle is quieter/more muffled | Obstacle factor is separate from distance factor in the model |
| S9.14 | Room music sets exist per room/mode (den, dance hall genres, plant nature, bar) | #27662 | net-new | Each room/mode plays its specified set; sets are data | Track lists are reskin-able data (S15.2), not hardcoded |

## S10 — Arcade and cabinet launcher

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S10.1 | Arcade room exists with a couple dozen machines in the front area | #27663 | net-new | Count front machines (≈24 per spec groupings, S10.2) | Front area is neatly packed with walkable space around all machines |
| S10.2 | Cabinet groupings: sets of 3 per side, 6 per group, 4 groups in front pattern; 2 such groups near entrance, then 3 groups of 4 in the next row (per directive's corrected layout) | #27658 | net-new | Layout audit against the design doc's resolved grouping diagram | Directive gives two overlapping descriptions — design doc must resolve them into one diagram; audit is against that diagram, not the prose |
| S10.3 | Aisles are wide; columns exist; users can walk between machines | #27658 | net-new | 2 users fit at the sides of a machine pair; 3 users fit between the backs of paired machines | Clearance numbers are documented and measured in avatar widths |
| S10.4 | Seats in the back of the arcade | #27658 | net-new | Back seats present and sittable | — |
| S10.5 | Mini soccer in the arcade with bumper-rail gates | #27662 | net-new | Play mini soccer in arcade; bumper rails + gates work | Distinct from big-room fields (S7.15); rails are bumpers, not the S7.18 gate walls |
| S10.6 | Arcade giant wall gate, used only when changing cabinets or designs | #27662 | net-new | Gate can close only for a cabinet/design change operation | Gate never closes for any other reason in this phase |
| S10.7 | Wall gate can only close if no users are in that room | #27662 | net-new | Attempt close with a user inside → refused | No forced character movement to empty the room |
| S10.8 | Making the room desirable to leave / undesirable to stay (future lever) | GAP | unknown | — | Directive says "later maybe" — design note only in this phase; implementing it now is out of scope |
| S10.9 | Mr. Resetti-style clearing character/mechanism | GAP | net-new | — (design note) | GOAL.md GAP candidate — GAP. If designed, it is a design record, not a shipped NPC (see S16) |
| S10.10 | Curated arcade: only top 20–50 apps are in the arcade room | #27663 | net-new | Count curated cabinets: 20 ≤ n ≤ 50 | Curation list is data + a recorded selection process |
| S10.11 | Arcade is a veneer over a launchpad/store (launch any curated app from its cabinet) | #27663 | partial | Launch every curated cabinet; app starts with correct settings | Launch uses existing mechanisms (world hosting / web runs, census §1.5); a cabinet that only shows art fails |
| S10.12 | Fill the arcade with the most polished games (quality, not just count) | #27663 | partial | Each curated game passes the cabinet quality suite (S13 run/replay/leaderboard + no known crash) | Existing game pool: asteroids, burrow, cells, checkers, chess, chip8, orbit, pacifism, space-invaders, territory, tic-tac-toe (11) — curation beyond 11 requires new/polished games, which must be named |
| S10.13 | Others can watch you play at a cabinet | #27663 | partial | Spectator watches a live cabinet session without joining as a player | Generalises Territory's 9th+ spectate (addendum A1) into a platform surface (#27663 title: "live watch") |
| S10.14 | Multiplayer with others at a cabinet | #27663 | partial | Two users play the same cabinet session; inputs from both are journaled | Territory (≤8 seats, seats persist across leave/rejoin/restart) is the reference; chess/checkers as packaged are vs weak AI, not networked PvP — PvP versions are new work if curated as multiplayer |
| S10.15 | Arcade cabinets update sometimes when no one is there, based on usage + featured-online | GAP | net-new | Empty-arcade window: cabinet set/design updates from usage data + featured list; occupied arcade never updates under users | Update rule + "no one is there" check are documented. Not in any child title — GAP |
| S10.16 | Door in the back of the arcade leads to the backroom | #27661 | net-new | Walk arcade → back door → backroom | Door is non-descript (S11.1) |
| S10.17 | Warehouse access is beyond the backroom (S12), not a separate arcade exit | #27660 | net-new | Only path arcade→warehouse is via backroom hall (S11.9) unless a design decision adds another | Matches directive geography |

## S11 — Backroom

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S11.1 | Backroom is discovered via a non-descript door (not signposted as content) | #27661 | net-new | New user receives no instruction/prompt naming the backroom or its contents | No tutorial text mentions pool/chess/CRT/warehouse |
| S11.2 | Pool table: functional mini-game, playable solo or with others | #27661 | net-new | Solo game and 2-user game both playable to completion of a rack | Pool physics/rules are the game's own; no score, no leaderboard (S13.10) |
| S11.3 | Pool: balls stay where they are forever (world-persistent) | #27661 | exists* | Move balls, all users leave, restart server, return → balls exactly where left | *Persistence mechanism exists (journal); the pool object itself is net-new. Persistence is world-level, not session-level |
| S11.4 | Pool: users are not instructed (no tutorial) | #27661 | net-new | First interaction shows no instructions | Manual edit mode + rack button are discoverable affordances only |
| S11.5 | Pool: manual edit mode exists | #27661 | net-new | Enter edit mode, move balls by hand, exit; positions persist | Edit actions are recorded like any input |
| S11.6 | Pool: rack button brings all balls to the side; balls auto-tighten/magnetise to each other inside the rack | #27661 | net-new | Press rack button from a scattered state → all balls at the rack side, tightly packed in the rack | Magnet/tighten behaviour is visible and deterministic |
| S11.7 | Chess corner: table with two chairs; sitting gives a persistent chess board | #27661 | partial | Sit at the table → chess board appears/usable; leave, restart, return → board state preserved | Reuses apps/chess rules where possible; packaged chess is vs weak AI — the backroom board is a shared persistent board (new surface) |
| S11.8 | Chess: flip-table button flips the table and shows the persistent chess board (other side) | #27661 | net-new | Flip → table flips, board shown; flip state persists | Flip is a recorded world event, visible to others |
| S11.9 | Backroom geography: left turn from entry → straight hall to the warehouse / 0,0 walk-in; straight ahead = pool table; right = chairs/chess, then L-counter, sink, fridge | #27661 | net-new | Walk all three routes from the door; each landmark is reached in the specified order | Matches floor-plan image 02 read (pool-table rectangle, CRT desk NE corner, L-counter south+east, chairs/cushions) |
| S11.10 | Camera at the backroom door: crossing the threshold smooth-pans over the thin arcade wall; camera stops centring until the backroom wall is the screen edge and avatar+wall are on the far side | GAP | net-new | Cross the door both ways on video/frame capture; pan follows the specified choreography | Exact pan behaviour is not in any child title (geometry generally is #27658) — GAP for the specific choreography |
| S11.11 | Back counter + two folding chairs by it (visible when pool is in full view / interact triggered) | #27661 | net-new | Trigger pool interact with pool fully in view → back counter + 2 folding chairs visible/usable | These plus pool + chess are "the 3 fully world-persistent things" with the counter area per directive — design doc must name the 3 exactly |
| S11.12 | L-counter at the room corner with a large single sink | #27661 | net-new | Counter + sink present at the corner past the chess table | Sink is a prop (interactive only if design doc says so) |
| S11.13 | Fridge: can be opened and closed; there is nothing in it | #27661 | net-new | Open fridge → empty; close; state shared/persistent as a door state | Empty is the spec — items appearing in the fridge fail the test |
| S11.14 | Fridge is plugged in (outlet/cord visible) — contrast with the unplugged CRT (S11.15) | #27661 | net-new | Visual audit: fridge cord reaches an outlet | Detail fidelity item (#27661 title) |
| S11.15 | CRT computer vignette: desk = folding poker table + folding chair; old cream IBM-style tower with monitor on top, Model F/M-style keyboard, ball mouse + mousepad | GAP | net-new | Visual audit against the directive description, item by item | GOAL.md GAP candidate: CRT vignette specifics — GAP even though backroom generally is #27661 |
| S11.16 | CRT computer is unplugged: cord on the ground next to the outlet; little metal trash can present; all of it is interactive | GAP | net-new | Interact with cord, outlet, trash can, chair, desk — each responds | "All that is interactive" per directive; response may be minimal but must exist |
| S11.17 | Sitting at the CRT shows a view of the monitor + keyboard + mouse | GAP | net-new | Sit → CRT view presented | View is a vignette, not a working computer (directive: "all that happens is…") |
| S11.18 | In the CRT view, keys can be clicked and each key depresses | GAP | net-new | Click several keys; each clicked key visually depresses | Per-key depression, not a generic keyboard animation |
| S11.19 | Unused space: right side from door to corner, then until the fridge, is unused | #27661 | net-new | Audit: no interactive/content placed in the unused span | Emptiness is the spec |
| S11.20 | Other backroom furniture: a few chairs, counters, cabinets | #27661 | net-new | Audit against design-doc furniture list | Cabinets are props unless the design doc makes them storage |

## S12 — Warehouse and tube system

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S12.1 | Warehouse exists: vast, warehouse-shaped, wide aisles, easy to walk around | #27660 | net-new | Walk multiple blocks; aisle widths ≥ design minimums; ~10 s walk to a cabinet a bit down the same block | Scale feel is a testable walk-time, not only a tile count |
| S12.2 | Warehouse is secretly continuous forever (unbounded grid in principle) | #27660 | net-new | Generate/reach cells far from origin on demand; no edge of the world is reachable by walking | Sparse/infinite implementation (S12.3); "forever" is never disproven by a found border |
| S12.3 | Sparse storage: only visited/occupied cells cost storage | #27667 | net-new | Visit 100 cells spread over a huge coordinate range; storage grows with visited cells, not with coordinate magnitude | Graph sharding by spatial cell (research §2.3) |
| S12.4 | Start: 0,0 walk-in is the warehouse entry (reached straight from backroom hall, S11.9) | #27660 | net-new | Enter warehouse first time → at the 0,0 walk-in | Origin is (0,0), not (1,1) |
| S12.5 | Warehouse contents: mostly game cabinets, plus boxes and shelves etc. | #27660 | net-new | Audit a sample of blocks: cabinets are the majority; boxes/shelves present as dressing | Dressing does not block aisles |
| S12.6 | A game may exist in more than one place, or not be listed; each map typically indexes only 1 of each game | #27660 | net-new | Place a game at 2 cabinets; map index shows 1; an unlisted cabinet exists and works | Index incompleteness is by design, documented in the design doc (not a bug) |
| S12.7 | Some cabinets are duplicates with different specific settings (variant machines) | #27663 | net-new | Two cabinets for the same game with different settings; each launches with its own settings | Settings are part of the cabinet's identity and of its run log (S13) |
| S12.8 | Iris circles: ground circles with mechanical irises that open; they are destinations | #27660 | net-new | Stand at a destination iris during an arrival: iris opens mechanically before the user rises | Iris locations have a dot after both x and y in their numbering (S12.24) |
| S12.9 | Walk-in pillars: tube entry points with a map beside them | #27660 | net-new | Each walk-in has a map pillar a few steps off-diagonal, walk-around-able, ~2 standard characters of clearance between walk-in and map (per 0,0 description) | Pillar presumably reaches the ceiling (visual); map is on the pillar |
| S12.10 | Tube travel: user walks into the tube system at a walk-in | #27660 | net-new | Enter tube at a walk-in after selecting a destination | Tube is transport only; walking remains possible everywhere the tube goes |
| S12.11 | Tube size = average avatar; larger avatars get smooshed in | GAP | net-new | Large avatar (S5.7) rides: visible smoosh in the tube; small/average ride uncompressed | Smoosh is visual, not a movement penalty. Choreography detail — GAP (parent area #27660) |
| S12.12 | Tube choreography 1: door closes; camera pans along as the character is vacuumed up above the walking area | GAP | net-new | Frame-capture a ride: door close → upward vacuum → camera follows | Choreography is a timed sequence in the design doc. GAP (with S12.11/13/14) |
| S12.13 | Tube choreography 2: 90° turn, avatar laying flat, moving very fast horizontally; another 90° turn, then down | GAP | net-new | Ride shows flat-horizontal fast segment between two 90° turns | Speed reads as "very fast" vs walk/run |
| S12.14 | Tube choreography 3: descent along the nearest row/column intersection, head-first, to the tube outlet closest to the requested cabinet | GAP | net-new | Request a cabinet; descent intersection + outlet are the nearest to that cabinet | "Closest outlet" is computed, testable against grid geometry |
| S12.15 | Tube choreography 4: underground segment — camera pans/follows position as if it can see through the ground | GAP | net-new | During underground travel the camera tracks the (hidden) position continuously | No camera cut/black frame during the underground leg |
| S12.16 | Arrival: iris opens, small delay, head appears, body is slowly raised until the full body is there; then user takes over | GAP | net-new | Arrival timing: iris open → delay → head → slow raise → full body → control returns | Control returns only at full-body point; user cannot move mid-raise |
| S12.17 | Return trip: stand on an iris circle and select the action to go back | #27660 | net-new | Stand on iris, action → tube ride to a walk-in | Iris → walk-in direction works from any iris the user is entitled to use (S12.19) |
| S12.18 | Map at a walk-in: search by game name | #27660 | net-new | Search a game name → its indexed cabinet location shown | Search covers indexed cabinets (S12.6); unlisted cabinets are findable only by exploration |
| S12.19 | Iris/walk-in entitlement: iris circles take you to walk-ins whose map you have opened; walk-ins take you to any iris circle | #27660 | net-new | User who opened map at walk-in A can iris→A; user who never opened A's map cannot; any walk-in → any iris works | Entitlement is per-user, persistent, and recorded |
| S12.20 | Save/bookmark: opening the map next to a walk-in saves that walk-in; any visited place can be saved by opening its map | #27660 | net-new | Open map at a new walk-in → it appears in saved/bookmarks | Save happens on map-open, not on arrival alone |
| S12.21 | Skip-the-map shortcut: at a walk-in, skip the map if you bookmarked the nearest iris and have been there before | GAP | net-new | Eligible user travels without opening the map; ineligible user cannot | Both conditions (bookmarked nearest iris AND visited before) required. Specific rule — GAP |
| S12.22 | Map shows users in the warehouse, Marauder's-map style: small icons = their real 2.5D avatars, with names | #27660 | net-new | Two users in warehouse; map shows both as mini-avatar icons + names, live positions | Icons are the users' actual avatars (miniaturised), not generic dots |
| S12.23 | Map shows active cabinets fully coloured, with their names; inactive ones are not | #27660 | net-new | Start a game at a cabinet → it colours on the map with its name; stop → uncolours | "Active" = a live session at that cabinet |
| S12.24 | Coordinate system: x and y increment as you walk along; iris numbers increment likewise; iris addresses have a dot after both x and y; not every crosspoint has a walk-in | #27660 | net-new | Walk a row/column: coordinates and iris numbers increment monotonically; crosspoints without walk-ins exist | Numbering format (dot after both x and y for irises) is shown in UI exactly as specified |
| S12.25 | Exact grid coordinates can be input to travel | #27660 | net-new | Input a valid (x,y) → travel to it | Coordinates are an input method, never the only method |
| S12.26 | Coordinate input boxes look like they expect 2 digits and show only 2 digits at a time | GAP | net-new | Type 3+ digits: box displays 2 at a time (scrolls/shifts), accepts the full number | Cosmetic constraint is exact. Specific UI easter egg — GAP (GOAL.md candidate) |
| S12.27 | Negative coordinates: allowed as inputs, but return "not found" (like an invalid iris, or a positive x/y that does not exist) | GAP | net-new | Input (-1, 5), an invalid iris, and a nonexistent positive pair → identical "not found" outcome | No distinct negative-coordinate error. GAP (with S12.28/29) |
| S12.28 | >100 warning: first time a user inputs an x or y >100, one "are you sure / great distance" warning; never again for that user | GAP | net-new | First >100 input → warning; second >100 input (any later session) → no warning | Once per user, ever; persistence is per-user and recorded |
| S12.29 | After the warning: entering that location again just says "alrighty" and ships you to "arcade Siberia" | GAP | net-new | Re-enter the warned >100 location → "alrighty" message + travel completes to that far location (Siberia) | Wording "alrighty" is exact; Siberia = the far destination itself, per directive's joke framing. GAP |
| S12.30 | Nothing encourages coordinate entry; a user can play/explore fully without ever entering coordinates | #27660 | net-new | New-user playthrough completes core loop with zero coordinate use; no prompt/tooltip pushes coordinates | Coordinates are atmosphere, not curriculum |
| S12.31 | Coordinates are unexplained atmosphere (no lore text explains the tube/warehouse/coords) | GAP | net-new | Text audit: no in-game writing explains the tube system or coordinates | Silence is the spec. GAP (documentation-of-absence item) |
| S12.32 | Map GO button autopilots the user into the tube | #27660 | net-new | Press GO → avatar autopilots to/into the tube and rides | Autopilot path is the walk-in entry, not a teleport |
| S12.33 | Autopilot cancels if the user holds steady a different direction, or jiggles sufficiently | GAP | net-new | During autopilot: hold opposite direction → cancel; jiggle inputs past threshold → cancel; light touch → no cancel | "Sufficiently" is a documented threshold. Specific rule — GAP |
| S12.34 | Copy location / bookmark a found game or area from the map/search | #27660 | net-new | Copy a cabinet location (clipboard/shareable form); bookmark it; return via bookmark | Copied location is usable by another user to navigate |
| S12.35 | First-visit map messages: first map ever opened says "initialized" (the user was initialized; the game implies it was the map) | GAP | net-new | Brand-new user opens a map → "initialized" shown once | Text is exactly as specified (directive spelling: "intiialized" is a typo in the message transcript; design doc must fix the shipped spelling deliberately and record the choice). GAP — GOAL.md candidate family |
| S12.36 | First time at a *different* walk-in, map says "registered" (again, the user was registered), once, in a preset info area | GAP | net-new | Same user opens map at a second walk-in first time → "registered" once; third walk-in → not again unless design doc says per-walk-in | Directive: "first time different walk in says registered… one time in a preset area that might hold info about the selected person or cabinet" — design doc must pin the exact rule. GAP |
| S12.37 | Any other time, the map/pillar display just says "WELCOME" until an interaction puts other data there | GAP | net-new | Repeat map opens → "WELCOME"; after selecting a person/cabinet, display shows that data instead | "WELCOME" is the idle text, exactly. GAP |
| S12.38 | The pillar display can hold info about a selected person or cabinet | #27660 | net-new | Select a user/cabinet on the map → pillar display shows its info | Info area is the same preset area as S12.36 |
| S12.39 | Tube is dead until the map has been clicked at least once — unless the user spams the action button on their very first walk-in, which also activates it | GAP | net-new | Fresh user: tube action before any map click → nothing; spam action repeatedly on first walk-in → tube activates; after any map click → tube works normally | Inert-tube rule + spam exception are both exact. GAP — specific rule in no child title |
| S12.40 | Canonical first-run route works end-to-end: fresh boot near lobby/front bar → arcade → backroom → left → straight → 0,0 walk-in pillar → spam/action or map → type a coordinate → go | #27660 | net-new | Scripted new-user run of exactly that route succeeds | This is the directive's own acceptance walk; it must pass as one continuous run |

## S13 — Games, run recording, replay, leaderboards

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S13.1 | Full state log for every run of every app/game | #27664 | partial | Run any app; a complete run log exists in the graph | Primitives exist (world journal + web session logs); a *per-run, per-app* log product is the new part |
| S13.2 | Log records start, pause, resume, restart as distinct events | #27664 | net-new | Perform each; log shows four distinct event kinds | No collapsing pause/resume into generic input |
| S13.3 | "Next tick" is distinct from "playing" in the log and controls | #27664 | partial | Step a game with next-tick while paused; log marks tick-steps distinctly from play inputs | Orbit ships manual lockstep ticks (addendum A1) and Cells/Orbit research proposes manual-tick semantics — Super generalises it to all tick-based apps |
| S13.4 | All inputs are recorded, in order | #27664 | exists | Replay a run from its input log → identical final state | Journal model: inputs + host capability answers, in order (census §5.4) |
| S13.5 | All settings are recorded with the run | #27664 | net-new | Change settings (incl. cabinet variant settings, S12.7), run, inspect log → settings present and sufficient to reproduce the run | A run that cannot be reproduced from log+settings fails |
| S13.6 | Replay: any recorded run can be watched back | #27664 | partial | `id world replay` verdict + an in-product watch surface for a Super run | CLI replay/verify exists; "watch a replay of any app run" UI does not (census §5.4) |
| S13.7 | Replay determinism is verified (double-replay) | #27664 | exists | `id world verify` passes on Super runs | Determinism check is run in CI for curated cabinets |
| S13.8 | Leaderboards/scores/rankings exist as a system | #27664 | net-new | Submit a score; it appears ranked | Census §5.5: no leaderboard/ranking/score module, command, route, event kind or app exists — built on `records()` + event store |
| S13.9 | Leaderboards/scores/rankings are generalised to ALL apps | #27664 | net-new | Every app in the catalogue either exposes a score/ranking via the system or declares why it has none | "All pages have leaderboards" per directive question — the answer must be a system property, not per-game hand-work. Guests' ad-hoc `records()` JSON alone does not count |
| S13.10 | Pool is explicitly excluded from score/leaderboard | #27661 | net-new | Play pool (incl. edit mode); no score is created and pool appears on no leaderboard | Exclusion is in the leaderboard system's data, not just pool lacking a submit button |
| S13.11 | Scores are graph-backed and shard correctly (per-game shards, global = merge) | #27664 | partial | Global top-N = exact merge of per-game/per-shard top-N (research §2.3) | Leaderboard snapshots may live in KV/D1 as materialised views; authority is the graph/event log |
| S13.12 | Match audit for competitive runs (export/verify a match log) | #27664 | partial | `id match-audit export-tic-tac-toe` / `verify` pattern extended to curated competitive cabinets | Binary audit log format (`id.match-audit.v0`) or its successor; attestation investigations (#2039 family) are design-only today |
| S13.13 | Session logs (web runs) keep their guarantees in Super | #27664 | exists | Web session: out-of-order input refused (gap/conflict/closed), identical repeat = `repeated` no-effect; replay is a pure function of the log; truncation is signalled (`{truncated, first_retained_seq}`), never silent | Existing `id-web` sessions behaviour (16 MiB/session, 1 h idle TTL — see Limits) is not regressed |
| S13.14 | User positions/activities/chat recording feeds replay of world time (not only game runs) | #27659 | net-new | Scrub world history: avatars move, chat bubbles appear as recorded | World replay and run replay are the same journal discipline |

## S14 — Offline continuity and reconnect reconciliation

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S14.1 | Cached games work offline as well as they would online | #27665 | partial | Disconnect; play each cached curated game start-to-finish | "As well as online" = same rules/state; multiplayer features degrade per S14.3, not crash. Offline primitives exist (ephemeral stores, world `dev`, bundle sideload design) — the guarantee is new |
| S14.2 | Offline bundles are obtainable (single-file / tar.zst / zip) | #27665 | exists | `GET …/bundle` and `bundle.html` for a cached app; run it offline | Existing presentation/bundle routes (census §1.5.3) |
| S14.3 | When offline, other entities freeze and turn greyscale | #27665 | net-new | Go offline mid-room: other avatars/entities freeze + greyscale on the local client | Driven by wire sync state (S3.22). Census: no such behaviour exists; a web-UI TODO ("grey out offline isn't working") is unverified — not evidence |
| S14.4 | Greyscale/frozen entities can be filtered (user choice) | #27665 | net-new | Toggle filter → frozen entities hidden/shown per setting | Filter is a client setting, persisted |
| S14.5 | Tube is in maintenance mode while offline | #27665 | net-new | Offline: attempt tube travel → maintenance mode response, no travel | Maintenance mode is a distinct state, not an error |
| S14.6 | Offline plays are marked with an asterisk | #27665 | net-new | Play offline; run record/score carries the asterisk everywhere it is displayed | Asterisk survives sync to the server |
| S14.7 | Offline transcripts can be audited (if the game supports audit) | #27665 | partial | Offline run transcript passes the game's audit (S13.12) after reconnect | "If the game supports that" — per-game audit support is declared in its manifest |
| S14.8 | Reconnect revalidation: movement validates from past server views + number of ticks + each step | #27665 | net-new | Offline-move, reconnect → server validates the path against its last views/tick count/steps; valid path is accepted and the user is simply online again | Validation inputs are exactly: past server views, tick count, each step (directive wording) |
| S14.9 | Failed revalidation → "go back online" button with a warning that position may change / reset to where the user was when they went offline | #27665 | net-new | Force an invalid offline path; reconnect → button + warning shown; accept → position resets to offline-start position | Warning text states the reset consequence before the user clicks |
| S14.10 | Offline-authored state is distinguishable forever (`offline-authored*` sync state) | #27665 | net-new | Audited offline run remains asterisked in history after acceptance | Acceptance does not launder offline runs into online ones |

## S15 — Instances, access, economy, skins/events, social services

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S15.1 | There is exactly one official persistent world instance | #27668 | partial | Official instance is identifiable and is the default join target | "Officially one" is a product fact (listing/labelling), not a technical limit on others (S15.2) |
| S15.2 | Anyone can run a different instance, including in the hosted environment (it will be a ghost town — accepted) | #27668 | net-new | User creates a hosted non-official instance and joins it | Hosted instance creation is self-serve or it does not count |
| S15.3 | Named instances, Diablo-2-battle.net style (name a game/instance) | #27668 | net-new | Create a named instance; find it by name in the instance list | Names are unique within their scope (scope defined in design doc) |
| S15.4 | Instances may have a password, or none | #27668 | net-new | Passworded instance refuses wrong/no password, admits correct; open instance admits without | Password is never stored/logged in plaintext (directory stores secrets as SHA-256 digests only — existing pattern) |
| S15.5 | Instances support group/user allow lists and block lists | #27668 | partial | Allow-listed user admitted, block-listed user refused, unlisted user gets the design-doc default | Groups system exists (id-groups/id-events GroupView, writer sets); instance access binding is the new part |
| S15.6 | A user's friend list can act as a group for access | #27668 | net-new | Set instance access = my friends group (S5.14); friend admitted, non-friend refused | Friend-list-as-group is a first-class option, not a manual copy |
| S15.7 | Instance creation/access may require currency, proof of coin, achievements, or titles (gating hooks) | GAP | partial | Gate an instance on each credential type the design doc enables; unqualified user refused with reason | Currency registry exists (accounts, supply policy, Postgres ledger allocation); proof-of-coin/achievement/title gates are hooks — which are live must be enumerated. Gate design not explicit in any child title — GAP |
| S15.8 | Users will not be sharded across instances unless forced ("we won't shard players unless we have to") | #27668 | partial | Official world keeps all its users in one instance at tested scale | Sharding players is a documented last resort with a named trigger, not a default (contrast graph sharding, S3.4, which is data sharding) |
| S15.9 | Social services in-world: help/feedback/mail/shop/trade/craft (cross-ref S7.1–S7.10) | #27668 | net-new | Each service completes its S7 test from inside the world | #27668 title is "social services" — services living only on a web page do not count |
| S15.10 | Reskin-ability: tiles are passed as data and can be reskinned for festivals/events/celebrations | #27668 | net-new | Apply a festival tile pack; world renders with it; revert cleanly | No tile is hardcoded in a guest/client binary |
| S15.11 | Reskin-ability: sprites (incl. avatars/cabinets) as data | #27668 | net-new | Festival sprite pack applies + reverts | Same bar as S15.10 |
| S15.12 | Reskin-ability: music as data | #27668 | net-new | Festival music pack replaces room sets (S9.14) + reverts | Track lists are manifests (KV-suitable, S4.10) |
| S15.13 | Reskin-ability: sound effects as data | #27668 | net-new | Festival SFX pack applies + reverts | — |
| S15.14 | Reskin-ability: item names as data | #27668 | net-new | Festival name pack renames items in-world + reverts | Names are a localisation-style table, not string literals |
| S15.15 | Events: special-event room redesigns (S6.7) are driven by the skin/event system | #27668 | net-new | Run a festival event: layout + tiles + music + names change together, then revert together | One event = one pack + one layout, applied atomically |
| S15.16 | Achievements/titles exist as earnable, displayable credentials | #27668 | net-new | Earn an achievement/title; it displays (S5.12) and can gate instances (S15.7) | Titles are data, earnable in-world |

## S16 — NPC-ready design (no NPCs yet)

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S16.1 | No NPCs ship in this phase | GAP | net-new | Cast/character audit: every avatar in the world is a user or a designed mechanism (S10.9) | Shipping an NPC now fails this item |
| S16.2 | Design around various characters and roles (NPC-ready architecture) | GAP | net-new | Design record: character/role model (e.g. bartender, shopkeeper, Resetti-style clearer) expressed in the same identity/presence/capability terms as users | Roles plug into directory tiers/levels + world participants without a second system. NPC design track is a GOAL.md GAP candidate — GAP |
| S16.3 | NPC hooks do not block any S1–S15 item | GAP | unknown | Dependency audit of this breakdown | No item's quality bar requires an NPC to exist |

## S17 — Documentation, floor-plan fidelity, quality process

| ID | Requirement | Cover | State | Test | Quality bar |
|---|---|---|---|---|---|
| S17.1 | This breakdown exists, is granular, and is landed in the code repo doc/ via PR (dated record + index link in doc/README.md) | #27657 | partial | PR merged; doc/README.md links it | Per work-product-landing rule; this hidden_files draft is not the landed record |
| S17.2 | The "Super acceptance ledger" referenced by the epic children is located and used | #27657 | unknown | Ledger path named in-repo; this breakdown reconciles with it | GOAL.md instructs locating it when the census lands; census did not name it — still open |
| S17.3 | Book is updated in the same change as what it documents (DOC-01) | GAP | partial | Book counts re-derived: crates 28 members (book says 25/24), apps 42 (book says 14), web router 66 paths/70 bindings (WEB.md says 54/58) | Census §6.2 staleness is closed, not carried into Super docs |
| S17.4 | Every test in this breakdown names its oracle | #27657 | net-new | Review pass: each Test cell states expected value/source | Standing testing doctrine (PBT/MBT/oracles, 2026-11-04) |
| S17.5 | Quality is re-verified over multiple passes ("go through everything multiple times") | #27657 | unknown | At least two full passes over S1–S17 recorded with dates and diffs of status | One pass is not "multiple" |
| S17.6 | Mistakes/fun/enjoyment directive is honoured in spirit (build something people enjoy and can share/express themselves in) | #27657 | unknown | User-expression surfaces exist and are used: chat bubbles, stickers, achievements, reskins, music wall | Judged by the existence + use of S5.9–S5.12, S7.27, S15.10–S15.16 — not a vibe claim |

---

## GAP summary — items with no covering epic child

Count: 65 items (computed 2026-12-18 by counting table rows marked GAP: `grep -E "^\| S[0-9]+\.[0-9]+ \|.*\| GAP \|"` = 65, out of 289 S-items total by the same method — note the total includes the S-items in all sections; recount on review before quoting). "GAP" means no child among #27658–#27665, #27667, #27668 covers it by title/scope under the interpretation rule in the header. The parent decides per item: fold into an existing child, or file a new issue under epic #27657.

**Process / delivery (no child owns these):**
- S1.10 Ecosystem ladder beyond gallery (#6291/#6293/#6294/#6308 status)
- S1.11 Upstream main tracking (incl. fixing the broken fetch refspec)
- S1.12 Merge-to-main discipline
- S1.13 Regular deployment cadence
- S1.14 Subagent use per stage
- S1.19 Live plan/status tracking
- S1.21 Clone health restoration

**Platform / hosting (children assume a backend; deployment itself is unowned):**
- S4.1 Hosted edition actually deployed (gates #2285/#3403)
- S4.2 R2 jurisdiction buckets provisioned
- S4.3 KV binding decision (none declared today)
- S4.5 UserDO in production
- S4.6 TenantOpsDO in production
- S4.7 PublicPlaneDO + live GC cron in production
- S4.8 D1 tenancy invariant in production (child-adjacent; deployment half is GAP)
- S4.13 Queues for async pipelines
- S4.14 WebRTC scope (voice/video only)
- S4.16 Hosted blob GC (#9935)
- S4.17 Pre-launch cost model
- S4.18 Containers/Hyperdrive/Analytics/Workflows evaluation

**Graph / protocol:**
- S2.9 Shipped general graph query language (triple index + nav-on-snapshot do not satisfy it)
- S3.15 One protocol, four negotiated profiles (as a single owned item)
- S3.16 Microcontroller thin profile (hw-shell spike exists; profile is unowned — #27658 owns phone only)
- S3.18 High-end gaming rich profile
- S3.19 Datacenter/server profile
- S3.21 QoS tiers on the wire

**Specific behaviours / models / easter eggs (parent area exists, specific item does not):**
- S5.6 Avatar-generator style source (generator not found in pkgs/id — locate it)
- S7.10 Shop "official responsibilities" (undefined in the directive itself)
- S7.11 Jukebox in the south/main bar
- S7.27 Make-your-own-music wall (plant area, near arcade)
- S8.6 Chair-jump heavy-fall model (with S8.9, S8.14)
- S8.9 Falling as a state
- S8.14 Alcohol in the input path
- S9.9 Dragon-shadow + ambiguous night-storm rare events
- S9.10 Alcohol impairment model (controls + client visual effect, by degree)
- S9.11 Drunkenness tell for other users, by degree
- S10.8 Future "desirable to leave" lever (design note only)
- S10.9 Mr. Resetti-style clearing mechanism (design note)
- S10.15 Arcade cabinet updates when empty, from usage + featured-online
- S11.10 Backroom-door camera pan choreography (exact)
- S11.15 CRT vignette: desk/chair/tower/monitor/keyboard/ball-mouse/mousepad fidelity
- S11.16 CRT unplugged cord/outlet + metal trash can, all interactive
- S11.17 CRT sit-down monitor view
- S11.18 Clickable keys, each key depresses
- S12.11 Tube smoosh for large avatars
- S12.12 Tube choreography 1 (door closes, vacuum up, camera pans)
- S12.13 Tube choreography 2 (90° → flat/fast horizontal → 90° → down)
- S12.14 Tube choreography 3 (head-first descent at nearest row/column intersection to closest outlet)
- S12.15 Tube choreography 4 (underground camera follow)
- S12.16 Arrival choreography (iris → delay → head → slow raise → control)
- S12.21 Skip-the-map shortcut (bookmarked nearest iris + visited before)
- S12.26 Coordinate boxes show only 2 digits at a time
- S12.27 Negative/invalid coordinates = "not found"
- S12.28 >100 one-time "are you sure / great distance" warning, never again
- S12.29 "Alrighty" + arcade Siberia on re-entering a warned >100 location
- S12.31 Coordinates/tubes are unexplained atmosphere (no lore text)
- S12.33 Autopilot cancel by held direction / sufficient jiggle (threshold)
- S12.35 First map ever: "initialized"
- S12.36 First different walk-in: "registered" (once, preset info area)
- S12.37 Idle map display: "WELCOME"
- S12.39 Tube dead until first map click, unless action-spammed on first walk-in
- S15.7 Instance gating by currency / proof-of-coin / achievements / titles (which gates are live is undefined)
- S16.1 No NPCs in this phase (as an explicit guardrail)
- S16.2 NPC-ready character/role design track
- S16.3 NPC hooks block nothing
- S17.3 Book-staleness closure under DOC-01

Note on count: the summary list above groups some GAP items onto shared lines (e.g. S8.6 with S8.9/S8.14), so its line count is lower than the 65 GAP table rows counted in the section header.

---

## LIMITS register — every cap/limit found in census + research

Convention: **Value** = as recorded in the source · **Issue** = in-repo issue named by census/research for that limit, or "none found in census/research" · **10x path** = how the limit moves 10x (or why it cannot, and what replaces it). Directive rule: every limit gets an issue + a 10x path even when today's capacity is plenty (S3.9).

### A. ID code caps (census §2.5, §1.5, §2.3, addendum)

| # | Limit | Value | Issue | 10x path |
|---|---|---|---|---|
| L1 | World participants / world | 256 (`WorldLimits::default().participants`) | #6304 spine (tiers demand 320 @10x, 3,200 @100x); generator caps at 256 in #13083 record | Named opt-in profile above 256 with requested-vs-attained recorded (scale.md recommendation); then spatial room splitting (S3.4) so a "world" is many 256-participant rooms |
| L2 | Open worlds per serve/hub | 256 (`HubLimits::max_open_worlds`, `--world-max-open`) | #15056 (257th lease fails the 10x run); #13087 (10x run failed 5/5 at this wall) | Tier-sized hub limits (filed ask in #15056); hosted: one DO per room removes the hub as the unit (S4.9) — 10x = 2,560 rooms is a DO-count non-issue |
| L3 | World sessions per serve | 1,024 (`max_sessions`) | Tracker #16266; 100x attempt walled here first (1,025th lease: "server is busy") | Raise per-tier + shard serves; hosted WS: 32,768 hibernatable sockets per DO (L34) changes the unit entirely |
| L4 | World journal size | 64 MiB per world journal | none found in census/research | Checkpoint/compaction + archive cold journal segments to R2 behind a manifest (S2.12); journal-per-tick-batch (S3.14) slows growth ~10–60x at same play time |
| L5 | Guest memory / total world memory | 16 MiB per guest / 64 MiB total; fuel 10,000,000 per call | none found | Native tier already 256 MiB / 10 s CPU / 10,000 ms deadline; raise per-guest with admission budgets (fuel-spin isolation, L11) as the guard |
| L6 | Hosted guest memory ceiling | 64 MiB (`HOSTED_MEMORY_CEILING_BYTES`, `portability=native` refused) | #2057 | Hard-bounded by the 128 MB Worker isolate (L25): 10x is impossible in-isolate — path is Containers/native tier for heavy guests (S4.18), guests stay ≤64 MiB by design |
| L7 | Document size / list | 64 KiB per document; 512 list items | none found | Chunked documents via blob+manifest (S2.12); list paging with continuations (S2.8 pattern) |
| L8 | Compile inputs | 8 files, 256 KiB total | none found | Bundle/program packaging (`.idpb`) for larger programs; raise caps with compile-time quotas in id-caps |
| L9 | SSH surface | 64 connections, 16 tunnel streams | none found | SSH is one transport of five shells; scale path is WS/QUIC, SSH caps stay as a safety limit |
| L10 | Chat rate | 50 messages / 10 s per participant | none found | Per-room/per-role rate classes in id-caps; 10x for moderated/broadcast roles only — the anti-spam value is the point |
| L11 | Fuel-spin isolation ratio | target 1.10, measured 2.517 (2026-11-10), worse under load; `target_met=false` stands | #1067 | Admission/guest-burn budget landed (concurrency = parallelism−2); 10x path = per-guest fuel accounting in the tick batch (S3.14) + re-measure until target_met |
| L12 | Waiting pool (events) | 256 events/author, max age 7 days, 8,192 pool-wide (`DEFAULT_TOTAL = 32×256`) | #1567 (shipped) | Backpressure + range-sync catch-up so waiting is transient; raise pool-wide with memory-bounded spill to disk |
| L13 | Event `after` references | ≤32 hashes (`MAX_AFTER`) | none found | Checkpoint/anchor events (`chat.anchor.v1` pattern) collapse long dependency chains instead of raising the fan-in |
| L14 | Graph scan page | ≤1,000 rows (`ROW_CEILING`, page must be 1..=1000) | none found (slice 9110-09 is the wiring gap, S2.7) | Page size stays; 10x throughput = streaming cursors + covering indexes so scans are rare (S2.11), plus per-shard parallel fan-out (S3.4) |
| L15 | Web session log | 16 MiB per session; 1 h idle TTL (max 24 h) | none found | Session logs spill to R2/blob store behind the same seq addressing; TTL becomes a retention policy (S5.18), not a size wall |
| L16 | Web run output | 8 MiB per stream kept; 300 s run timeout | none found (#10392 is the runs feature) | Stream output to blob storage; keep the 8 MiB as the in-memory window only |
| L17 | Per-world entity/program caps | **None codified — recorded as a gap** | none found (gap recorded in scale-hardening) | Codify caps (that is the fix), then the L1/L2 sharding paths apply |
| L18 | Journal append + fsync (measured) | 5,180 µs median ≈ 193 unbatched appends/s per world | #8239 (group-commit batching landed/closed); #557 (latency programme) | Batched ack mode (1 sync / 64 appends) is the shipped 10x lever; hosted DO SQLite journal removes fsync-per-append from the client path |
| L19 | Many-worlds latency (measured) | p99 target 50 ms missed in every recorded run: 5,650 ms / 4,549 ms / 426 ms (post-#12499, under load; p50 20.125 ms, 1,997/s of 2,000 offered) | #557 (open, pending an unloaded `target_met=true` run) | Scheduler wake-lateness work + batched ack + DO-per-room hosted topology (S4.9); re-run unloaded to close #557 honestly |
| L20 | Memory per world (measured) | 21,834 B/world @1x (1,101 worlds); 18,320 B/world @10x (11,001 worlds); compaction spike +89.34 MiB @100k-entry journal | #13086 (measurement); #13085 (frame cost flat to 1M events) | Already sub-linear; 10x headroom = the 100x tier (#13088, open) on a server-class runner (≥16 threads + NVMe — the 100x attempt's runner was not) |
| L21 | Hosted request body | `MAX_BODY_BYTES` = 100 MiB; test harness `USER_CEILING_BYTES` = 1 GiB | none found | Multipart direct-to-R2 uploads bypass Worker bodies (research §4.1); graph rows never carry bodies (S2.12) |
| L22 | Media ceilings in apps | MediaStream 256 MiB / 64 KiB frame (media-viewer); pixel ceiling guard (image-viewer, value not in census) | none found | Chunked streaming (S2.12) raises the file ceiling; frame ceiling stays as a frame-format constant |
| L23 | Guest `wants` doc | subscribe ≤64, requests ≤64, ≤4 tick intervals, doc ≤64 KiB | none found | Batch/paged capability requests; the caps are protocol hygiene — raise only with a named consumer |
| L24 | Shell contract frame | max frame 1 MiB; media/1 ≤64 items, ≤64 KiB, no embedded bytes/URLs | none found (contract v1 rev 17) | Large payloads go by blob reference + range reads; frame cap stays |
| L25 | Registry/publication text | Tombstone reason ≤200 chars; policy ≤2,000 chars | none found | Long text lives in a blob/document; registry keeps the hash + summary |
| L26 | Event kind / tag display | kind 1–64 B NFC; tag display truncates at 256 B by default | none found | Display-only limits; storage is binary-safe arbitrary length — no raise needed, document as such |
| L27 | id-pg collection rows | `DEFAULT_MAX_LIMIT = 500` when owner declares none | none found (#5805 is the adapter) | Owner-declared limits + cursor paging; id-pg is read-only by design (writes inexpressible) |
| L28 | Turso adapter | connect timeout 5 s; HTTP timeout 30 s; max response 16 MiB; error excerpt 1,024 B | none found | Paged pipeline responses; response cap is a memory guard — stream instead of raising |
| L29 | Event-store caches | roster cache 128 entries / 128 authors; stored-event cache 256 entries / 4 MiB; cached event ≤64 KiB (larger verified on every read) | none found (addendum A2) | Cache sizing is a tuning knob; correctness does not depend on it (verify-on-read above 64 KiB) |
| L30 | Store-trait paging | `PAGE = 64` entries (p2panda LogStore/TopicStore seam) | none found | Internal page size; throughput path is batch pipeline, not page size |
| L31 | Hosted storage contract | `RETENTION_FLOOR_DAYS = 30`; `DeclaredLimits` byte ceilings are `null` (not declared) in `storage-contract.ts`; backends do_sqlite/d1/turso all `offline_append:false` | none found | Declare concrete ceilings (that is the fix); offline append is an S14 design input, not a tuning knob |
| L32 | Hosted KV key (UserDO) | key regex `[A-Za-z0-9._-]{1,128}` | none found | Namespacing by prefix convention; longer keys via hash-suffix encoding |
| L33 | Undocumented caps (absence is the limit) | No in-repo cap found for: single-blob size, total blobs/files per node, total graph triples, total events per author chain | none found | Measure + codify each (S3.9); until codified, treat as unknown, never as unlimited (census §2.5) |
| L34 | Blob GC (hosted) | Does not exist: R2 bytes are never deleted; delete drops only the caller's reference | #9935 family | GC sweep on the PublicPlaneDO pattern (S4.16): reference counting per jurisdiction bucket + scheduled collection |

### B. Cloudflare platform limits (research §4.1, docs fetched 2026-12-18)

| # | Limit | Value | Issue | 10x path |
|---|---|---|---|---|
| C1 | Worker memory / isolate | 128 MB (JS heap + Wasm) | none in-repo | None — hard platform limit. Split across isolates/DOs; stream bodies; guests ≤64 MiB (L6) |
| C2 | Worker CPU per HTTP request | 10 ms Free; 30 s default, 5 min max Paid | none in-repo | `limits.cpu_ms` up to 300,000; game ops are µs–ms, so headroom already >10x |
| C3 | Worker subrequests / invocation | 50 Free; 10,000 Paid (configurable to 10M) | none in-repo | `limits.subrequests`; `db.batch()` counts as one |
| C4 | Simultaneous outgoing connections | 6 per invocation | none in-repo | Fan-out moves into the owning DO (in-process, uncounted); parallelise in waves of 6 |
| C5 | Worker size / startup | 64 MiB uncompressed; startup ≤1 s | none in-repo | Split Workers + service bindings; assets to R2/Static Assets |
| C6 | Request body (platform) | 100 MB Free/Pro, 200 MB Business, 5 GB Enterprise; DO outbound fetch body 100 MiB default | none in-repo | Multipart direct-to-R2 (C10) bypasses Worker bodies |
| C7 | DO objects / account | Unlimited; classes 500 Paid / 100 Free | none in-repo | Consolidate class count; objects themselves are not a ceiling |
| C8 | DO storage per object (SQLite) | 10 GB Paid (account storage unlimited Paid; 5 GB total Free) | none in-repo | **The** graph ceiling: shard per §S3.4; archive cold data to R2. No per-object increase is offered |
| C9 | DO row/value size | 8 MB per row (string/BLOB) | none in-repo | Graph rows are ≤KB by design; larger goes to R2 (S2.12) |
| C10 | R2 object size | 5 TiB per object; single PUT 5 GiB; multipart ≈4.995 TiB, ≤10,000 parts | none in-repo | Already ~50,000x the hosted body cap; chunking (S2.12) is the pattern |
| C11 | DO throughput per object | Soft ~1,000 req/s, single-threaded | none in-repo | Tick-batching (S3.14); spatial room splitting; RPC batching. No config raises single-object serialisation |
| C12 | DO CPU per request | 30 s default, 5 min max (resets per WS message) | none in-repo | `limits.cpu_ms`; per-message reset makes WS rooms effectively unbounded in aggregate |
| C13 | DO hibernatable WebSockets | 32,768 per object; WS message ≤32 MiB received; attachment ≤16,384 B per socket | none in-repo | Rooms are ≤100s of users — >100x headroom; keep attachments tiny (session id + resume token), state in SQLite |
| C14 | DO alarms | 15 min wall time; pending alarm I/O blocks hibernation billing relief (≤15 min) | none in-repo | Client-driven ticks when a room is occupied; alarms for GC/idle work only |
| C15 | D1 size per database | 10 GB Paid / 500 MB Free — "cannot be further increased" | none in-repo | Shard: up to 50,000 DBs / 1 TB per account (raisable on request); per-tenant DB is Cloudflare's own recommendation |
| C16 | D1 concurrency | Single-threaded per DB; ≈1,000 qps at 1 ms avg query | none in-repo | More DBs; D1 stays off the hot path (control plane only, S4.11) |
| C17 | D1 query limits | 30 s max; 100 bound params; 100 KB SQL; 2 MB row; 1,000 queries/invocation Paid (50 Free) | none in-repo | Batch + indexes (rows-read billing punishes scans) |
| C18 | KV value/key | 25 MiB value; 512 B key; 1 KB metadata | none in-repo | Larger payloads to R2; KV is config/catalogue only (S4.10) |
| C19 | KV consistency / write rate | Eventual, ≤60 s global propagation; 1 write/s per key | none in-repo | By design unraisable: never use KV for presence/counters/locks; DOs own strongly consistent state |
| C20 | R2 buckets/objects | 1,000,000 buckets default; unlimited objects per bucket; unlimited storage | none in-repo | Not a ceiling for Super |
| C21 | R2 same-key writes | 1 write/s per key | none in-repo | Immutable content-addressed keys (repo already) make mutable-key writes unnecessary |
| C22 | R2 bandwidth per account | 100 Gbps up + 100 Gbps down default; throttles (not rejects) above | none in-repo | Limit-increase request / reserved bandwidth via Sales; terabit scale = multi-account + CDN cache absorption (most bytes never hit R2 origin) |
| C23 | Queues | Message 128 KB; batch 100 msgs / 256 KB; 5,000 msg/s per queue; backlog 25 GB per queue; retention ≤14 days; ≥10,000 queues; consumer wall 15 min, CPU to 5 min | none in-repo | Shard queues by tenant/game; >128 KB payloads become R2 pointers; consumers idempotent |
| C24 | Realtime SFU (WebRTC) | 50 API req/s per session; ≤64 tracks per request; media-track idle GC 30 s; reconnect window 30 s | none in-repo | Voice/video only (S4.14); game state never depends on it |
| C25 | Realtime TURN | Per allocation: >5 new IPs/s refused, 5–10 kpps, 50–100 Mbps caps; 1,000 GB/mo egress free (shared SFU+TURN), then $0.05/GB; STUN free/unlimited | none in-repo | TURN as fallback only (~10–20% of peers); never relay game state for all users |
| C26 | Physics: light in fibre | ≈204,000 km/s; ≈9.8 µs/km RTT (≈1 ms RTT per 100 km); real paths 1.3–2x the floor | none in-repo (not fileable as a platform bug — it is the S3.12 honesty constraint) | Cannot be raised. 10x path is architectural: local apply (<1 ms), same-metro DO (≤10 ms), prediction elsewhere; hollow-core fibre (≈3.34 µs/km, ~30% saving) is not a design dependency |
| C27 | Planning number: tiny-object cost | ≈1 KB/object all-in (indexes 3–5x payload); 10M objects ≈ 3–10 GB | none in-repo | Tight encoding path in S3.2 (BLOB keys, dictionary-encoded tag keys, no JSON in hot tables); measure the real Super schema (research §5 open question) before promising 10M/shard |
| C28 | Planning number: room DO message rate | 500–2,000 msg/s per room DO planned (CPU-bound, not socket-bound) | none in-repo | Benchmark a realistic room tick (research §5 open question); split hot rooms spatially past the measured ceiling |

### C. Limits whose "issue" is a Super child itself

- Participant/session/hub ceilings (L1–L3) are the operational face of #27667 (capacity) and #27663 (multiplayer rooms); the pre-existing in-repo issues (#557, #15056, #16266, #6304 spine, #13088) remain the trackers of record until a Super child explicitly supersedes them.
- Hosted deployment gates #2285/#3403 and blob-GC #9935 predate Super; S4.1/S4.16 cannot be YES while they stand unresolved.
- No Cloudflare platform limit (C1–C25) has an in-repo issue in census/research — under S3.9 each one that Super actually approaches (C8, C11, C19, C22 first) gets an issue when it is measured within 10x of binding, and the register row is updated with its number.

---

## Draft notes for the parent

1. Spelling choice needed: directive transcript writes the first-map message as "intiialized" — S12.35 flags that the shipped spelling must be chosen deliberately and recorded (presumed "initialized").
2. S10.2 cabinet groupings: the directive gives two overlapping layouts (4 groups of 6, then 2 groups near entrance + 3 groups of 4). The design doc must resolve them into one diagram before any layout audit can pass.
3. S7.10 ("official responsibilities" of the shop) and S15.7 (which instance gates are live) are undefined *in the directive itself* — they cannot be YES until Drew or the design mill enumerates them.
4. The northern oval feature in floor-plan image 03 (oval + inscribed circle + cabled square device SE of it) has no directive text; S6.2 carries it as placed-or-deferred.
5. Recount the GAP summary from the tables on review (see the note inside that section); do not quote a count from prose.
