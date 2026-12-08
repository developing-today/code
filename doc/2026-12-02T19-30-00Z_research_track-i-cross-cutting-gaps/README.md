# Track I Research Report: Cross-Cutting Gap Areas Across the ID Platform

- **Programme:** ID Project Research Fan-Out (`developing-today/code#18437`, `PROMPT.md` §Phase 1 — Track I)
- **Target Repository Path:** `doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md` (`Refs #18437`)
- **Date:** `2026-12-02`
- **Verified Code & Inventory Baseline:** `developing-today/code` `main` (inspected read-only via GitHub API on `2026-12-02`, post-PR `#18429` / `#18435` / `#18441` / `#18442`, `pkgs/id/book/research/idea-inventory.toml` = `457` entries `IDEA-0001..IDEA-0457`, live open `app/id` issues = `109`)
- **Scope:** All 10 cross-cutting domains mandated by `PROMPT.md` §Track I — Conformance & Time-Travel/Simulation Testing; Versioning & Live Graph Schema Migration; Identity & Naming Governance; Abuse, Economics, Quotas-as-Capabilities & Moderation-as-Apps; Accessibility & i18n/RTL; Audio, Music Translatability & Streaming Media Blobs; Cross-Namespace Discovery & Capability-Preserving Graph Search; Whole-World Backup, Restore & Hub Disaster Recovery; Author Observability; and Component/Capability/Platform Deprecation Without Stranding Worlds.
- **Sourcing Discipline:** Every internal claim cites verified `main` paths/lines or live GitHub issues; every external system, RFC, W3C/Unicode spec, or open-source repository was verified live on `2026-12-02` unless explicitly labeled `[Bibliographic reference; full text not fetched on VM]`. Every unverified projection, target SLO, or forward estimate is explicitly tagged **`[Speculation]`**.

---

## Executive Summary

Existing `main` research chapters (`pkgs/id/book/research/{lifecycle,federation,releases,research-authority,research-clients,research-developer,research-discovery-search,research-economy,research-measurement,research-media,research-messaging,research-operations}.md` and `pkgs/id/book/operations/backup-and-restore.md`) plus landed Rust crates (`id-caps`, `id-core`, `id-directory`, `id-events`, `id-render`, `id-store`, `id-sync`, `id-worlds`, `id-cli`) already establish strong foundational mechanisms across several cross-cutting boundaries. However, a systematic audit against `PROMPT.md` §0's dual invariant — **heavy multi-tenant use (hundreds to thousands of concurrent users, multi-terabyte graph + blob data, sustained bandwidth)** AND **local-first P2P (a single user hosting a simple server on their laptop and inviting a friend by iroh node ID / ticket with zero central infrastructure)** — exposes sharp, load-bearing cross-cutting gaps across all 10 Track I domains.

### Key Empirical Discoveries on Current `main`

1. **`IDEA-0068` (_Fix cumulative media stream bound_) is ALREADY FIXED on `main`:** `research-media.md` (Nov 23 snapshot at `7310a957`) flagged unbounded assembly buffering in `MediaStream::push_frame`, but current `main` (`pkgs/id/crates/id-store/src/media.rs:417-484`) now enforces `self.ceiling` via `checked_add` before extending `self.buffered` or consuming frame credit. Phase 2 should mark `IDEA-0068` landed rather than filing a duplicate issue.
2. **`id-render`'s `lower_semantic.rs` has concrete WCAG 2.2, i18n/BiDi, and Audio gaps:** Current `main` (`pkgs/id/crates/id-render/src/lower_semantic.rs:246-575`) hardcodes `<html lang="en">` with zero `dir` / BiDi isolation, omits `:focus-visible`, `prefers-reduced-motion`, `forced-colors`, and `24px` target sizing, falls back image `alt` to literal `"image"` (`L393`), drops `dialog`/`tabs`/`menu` and all audio/media elements into a wildcard `<section data-kind="...">`, and uses `char::is_control()` (`Cc`) in `strip_ctrl` (`L571`), which permits raw Unicode BiDi override format characters (`Cf`, e.g., `RLO` `U+202E`) into terminal output.
3. **Whole-world backup & restore has a scalability and usability cliff:** `pkgs/id/book/operations/backup-and-restore.md` explicitly records that no whole-node backup/restore CLI verb exists (`IDEA-0185`), `id host drill` (`pkgs/id/crates/id-worlds/src/host_drill.rs`) requires the target world to be asleep/archived and lacks scheduling/alarming (`#13744`), the hosted Worker exposes `GET /v1/export` with no restore route, and `IDBUNDLE/1` (`pkgs/id/crates/id-core/src/idbundle.rs:58-172`) buffers entire binary payloads inside one in-memory JSON document — completely unsuited to multi-GB/TB worlds.
4. **Author observability lacks pre-flight shortfall and specialization telemetry:** `pkgs/id/crates/id-worlds/src/world_owner_report.rs` establishes an exemplary `Measured<T>` (`Known` vs `Unavailable(UnavailableReason)`) privacy-respecting baseline, but cannot yet tell authors why joiners failed capability pre-flight (`IDEA-0447`), which platform specializations carry traffic, or what host provider/egress costs each app version incurs.
5. **No formal deprecation lifecycle protects 5-year-old saved worlds:** While `IDEA-0004` covers provider declarations and `IDEA-0175` covers old signed bytes, ID currently has no formal multi-stage deprecation policy, declarative component fallback table, or archival platform-shim contract preventing UI/capability evolution from stranding historical worlds.

### Cross-Cutting Domain Synthesis Matrix

|   # | Track I Domain                              | Verified `main` Primitives                                                                                                                          | Sharpest Unresolved Gap                                                                                               | Heavy-Use Invariant                                                                                  | Local-First P2P Invariant                                                               | Key Phase 0 & New IDs                                                                          |
| --: | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
|   1 | Conformance, App Harness, Time-Travel & Sim | `world_dev.rs`, `match_audit.rs`, `research-clients.md`                                                                                             | Cross-platform capability-shortfall matrix, journal time-travel debugger, Turmoil/FDB multiplayer network simulator   | Nightly 100–1,000-player swizzle-clogging + tiered `#5685` CI                                        | Offline 2–8 peer laptop simulator & local journal scrubbing                             | `IDEA-0033`, `IDEA-0456`, `IDEA-TI-01..03`                                                     |
|   2 | Versioning & Live Graph Schema Migration    | `world/upgrade.rs`, `program_update.rs`, `IDEA-0148`                                                                                                | Bidirectional Cambria-style lens graphs for v1↔v2 P2P coexistence + throttled TB expand-contract backfill             | Zero-downtime batched migration with watermark rollback on TB hubs                                   | Friend A (v2) & offline Friend B (v1) collaborate via bundled lens graph                | `IDEA-0115`, `IDEA-0148`, `IDEA-0175`, `IDEA-0196`, `IDEA-0243`, `IDEA-TI-04..05`              |
|   3 | Identity & Naming Governance                | `petname.rs`, `recovery.rs` (Rule R), `namespace_registry.rs`                                                                                       | Jini-leased registries, anti-hijack target-flip diffing, KERI pre-rotation, threshold backup decryption               | High-throughput KERI/CONIKS witnesses, OIDC keyless custody (`#13710`), curated registries           | Offline `petnames.jsonl`, direct friend guardians, hardware/paper recovery              | `IDEA-0009`, `IDEA-0120`, `IDEA-0132`, `IDEA-0146`, `IDEA-TI-06..08`                           |
|   4 | Abuse, Quotas-as-Caps & Moderation-as-Apps  | `account_quota.rs`, `#5685`, `#2091`, `IDEA-0401`, `IDEA-0414`                                                                                      | Attenuatable/leasable 6-vector `QuotaCap` tokens; Ozone-style user-subscribed labeler apps                            | Hub DRF + aggregate `QuotaCap` (`IDEA-0249`) + subscribed threat feeds + `#5685` gates               | Zero-config laptop host `QuotaCap` ceilings + local mute/friend labelers                | `IDEA-0046`, `IDEA-0053`, `IDEA-0195`, `IDEA-0249`, `IDEA-0401`, `IDEA-0414`, `IDEA-TI-09..10` |
|   5 | Accessibility & i18n / RTL                  | `lower_semantic.rs`, `research-clients.md`                                                                                                          | WCAG 2.2 AA lowering, UAX #9 BiDi isolation + Trojan-Source strip, UAX #29/#11 widths, Fluent/MF2 graph overlays      | Multi-locale negotiation, automated axe/BiDi CI gates, CDN-cached l10n overlays                      | Built-in default locale + peer-synced community l10n overlays + screen-reader text mode | `IDEA-0146`, `IDEA-0357`, `IDEA-TI-11..12`                                                     |
|   6 | Audio, Music & Streaming Media Blobs        | `media.rs` (`256 MiB`), `research-media.md`, `#13244`, `#2261`                                                                                      | Declarative audio/music/speech `Ui.roc` primitives; Bao+CMAF ABR streaming manifests; MoQ/Opus live voice             | CDN/swarm Bao-CMAF streaming (`#2261`/`#2262`) + SFU voice (`IDEA-0314`)                             | Direct `iroh-blobs` Bao range seeking + direct QUIC Opus voice + terminal captions      | `IDEA-0024`, `IDEA-0068` (fixed), `IDEA-0076`, `IDEA-0314`, `IDEA-TI-13..15`                   |
|   7 | Cross-Namespace Discovery & Graph Search    | `research-discovery-search.md`, `research-messaging.md`, `#6277`, `#18519` (`#10712` + `#18465`–`#18469` & `#2263` closed `COMPLETED` `2026-12-02`) | 4-layer zero-monopoly discovery; capability-partitioned Tantivy/FTS5/vector search eliminating BM25/ANN leaks         | Sharded capability-scoped Tantivy + vector generation swaps + bounded fan-out                        | Local Tantivy/FTS5 + friend recommendations + `pkarr`/Mainline DHT lookup               | `IDEA-0040`, `IDEA-0222`, `IDEA-0227`, `IDEA-0253`, `IDEA-0382`, `IDEA-TI-16..17`              |
|   8 | Whole-World Backup, Restore & Hub DR        | `backup-and-restore.md`, `host_drill.rs`, `idbundle.rs`, `IDEA-0036`                                                                                | Streaming CARv2-class `IDBUNDLE/2`; online `id backup/restore`; multi-TB PITR + monotonic epoch fencing + live drills | Litestream/Postgres WAL/Redpanda PITR, epoch-fenced failover (`#7572`), continuous drills (`#13744`) | 1-command `id backup` / `IDBUNDLE/2` USB or friend-peer archive + local `id host drill` | `IDEA-0036`, `IDEA-0118`, `IDEA-0168`, `IDEA-0170`, `IDEA-0185`, `IDEA-TI-18..19`              |
|   9 | Observability for World Authors             | `world_owner_report.rs`, `IDEA-0067`, `IDEA-0127`, `#6282`                                                                                          | Pre-flight shortfall & specialization telemetry, cost attribution, k-anonymity + PPM DAP/Prio3 privacy bounds         | OTLP low-cardinality export + k-anonymized `OwnerReport` v2 dashboards                               | Local in-process `id world report` over local journal + live `WorldHub` counters        | `IDEA-0067`, `IDEA-0127`, `IDEA-0252`, `IDEA-0412`, `IDEA-TI-20`                               |
|  10 | Deprecation Policy Without Stranding Worlds | `IDEA-0004`, `IDEA-0175`, `IDEA-0269`, `IDEA-0342`, `#8546`                                                                                         | 5-stage deprecation lifecycle, RFC 9745/8594 metadata, Rust-edition compat shims, declarative component fallbacks     | Edition/UseCounter telemetry across hosted worlds + content-addressed shim caches                    | Self-contained Wasm + shim digest + semantic text replay 5+ years offline               | `IDEA-0004`, `IDEA-0175`, `IDEA-0268`, `IDEA-0342`, `IDEA-TI-21..22`                           |

---

## 1. Conformance, App Test Harnesses, Time-Travel Debugging (`IDEA-0456`) & Multiplayer Simulation Testing

### 1.1 Verified `main` Baseline & Gaps

Current `main` already ships three strong testing pillars:

- **Local authoring & fixture gate (`pkgs/id/crates/id-worlds/src/world_dev.rs:1-54`):** Compiles a Roc app directory into a disposable in-memory scratch world (`DEV_WORLD_ID = "dev-scratch"`), gates candidate promotion on deterministic cross-module regression fixtures (`Phase 3`), supports seeded invariant fuzzing over a declared input alphabet (`Phase 4`), and hot-swaps via transactional state migration probes (`Phase 2`).
- **Cryptographic match audit (`pkgs/id/crates/id-cli/src/match_audit.rs:1-120`, `pkgs/id/crates/id-events/src/attestation/v1.rs`):** Defines versioned Postcard match logs (`HeaderV0`, hash-chained `InputBlockV0`, `EventV0`, `AuditReportV0`) separating cryptographic integrity, deterministic replay, and observed-metadata screening (with a bundled tic-tac-toe reference).
- **Shell & adapter conformance foundations (`pkgs/id/book/research/research-clients.md:39,69-77`, `federation.md:40-54`, `IDEA-0033`):** Specifies focus-stability oracles, six-app transcripts, and `#5814` two-implementation adapter certification matrices.

**Three cross-cutting gaps remain:**

1. There is no unified **App Test Harness** that tests one Roc app across _all_ declared platforms (`roc-world`, `roc-web-wasm`, `roc-html`, `roc-gemini`, `roc-gopher`, `roc-stdio`) while automatically sweeping its **capability-shortfall matrix** (`IDEA-0446`/`IDEA-0447`).
2. `IDEA-0456` (**Time-Travel Debugging from Journals**) is only a one-sentence inferred entry — there is no architecture specifying backward stepping, scrubbing, state diffing, what-if forking, or its strict security boundary against competitive `match_audit.rs` attestation.
3. ID lacks a **Deterministic Multiplayer Network & Storage Simulator** capable of finding multi-peer race conditions, partition desyncs, and Byzantine journal-frame exploits in CI before real users hit them.

### 1.2 Unified Platform Conformance Kit & App Test Harness (`id world test-matrix`)

Track D's platform conformance kit proves that a _platform implementation_ honors ID's contracts (component semantics, capability honesty, pre-flight negotiation, journal durability). Its dual is an **App Test Harness** proving that a _Roc app_ behaves coherently across every platform and capability profile it claims in `app.toml`.

#### Architecture: One Deterministic Transcript, `P × C` Matrix Execution

Given an app directory and a declarative transcript fixture (`fixture.v2.json`: seed, ordered semantic inputs, expected canonical `records` per step, expected `wants` emissions, and optional per-platform specialization assertions):

1. **Platform Sweep (`P`):** The harness executes the identical pure Roc app against simulated deterministic platform drivers for every target declared in `[platforms].supported`:
   - `roc-world` (ANSI 80×24 + narrow 40×12 + escape-free `DisplayMode::Text`)
   - `roc-web-wasm` (import-free Wasmtime/Node `web_*` ABI + semantic DOM projection)
   - `roc-html` (`id-render::lower_semantic_html` verifying zero `<script>` on pure pages, valid form actions, ARIA invariants)
   - `roc-gemini` / `roc-gopher` (`lower_semantic_gemini` / `lower_semantic_gopher` verifying link/input round-trips)
   - `roc-stdio` (newline-delimited stdin/stdout, asserting zero `0x1B` ESC bytes)
   - **Oracle invariant:** Across all non-specialized platforms, canonical `records` and emitted durable journal entries at every step MUST be **bit-identical**; where an app declares a Track D specialization (`IDEA-0447`), the harness explicitly verifies the declared divergence predicate AND confirms non-supporting platforms degrade without crashing.
2. **Capability-Shortfall Matrix Sweep (`C`):** Parsing the app's `IDEA-0446` capability-requirement expression (`required`, `optional`, `all-of`, `any-of`, preference-ordered alternatives), the harness automatically generates:
   - _Minimal-required profile_: grants only `required` capabilities, denies every `optional` capability — asserts clean execution and zero unhandled `wants` panic/loops.
   - _Each `any-of` branch profile_: grants branch `i` while denying branches `j ≠ i` — asserts preference order and functional equivalence.
   - _Each single-required-shortfall negative profile_: denies one `required` capability at a time — asserts pre-flight refuses cleanly with the exact missing capability named (`IDEA-0447`), zero partial world state written, and zero guest invocation.
   - _Mid-session revocation profile_: revokes an optional or leased capability at tick `t` — asserts typed refusal and intact prior state (generalizing the revocation oracle in `lifecycle.md:30`).

### 1.3 Time-Travel Debugging from Track B Journals (`IDEA-0456`)

Inspired by deterministic record-and-replay debuggers — **Mozilla `rr`** (`github.com/rr-debugger/rr`, recording nondeterministic inputs once so reverse execution replays deterministically) and **Elm's time-travel debugger** (pure `init`/`update` state folds over message histories) — ID's import-free Wasm guest model and Track B linked-list journals (`IDEA-0449`) make reverse debugging a _first-class architectural byproduct_ rather than an OS-level hack.

#### Mechanics Over Track B Journals & `ProgramSnapshot` Checkpoints

Because every journal-pure or pure app (Track G Levels 1–3) is a deterministic fold `S_n = update(S_{n-1}, e_n)` over an immutable linked list of graph journal entries `(e_0, e_1, ..., e_N)` (plus recorded provider receipts for Levels 4–6, per `research-developer.md:50`), a developer time-travel session (`id world debug --journal <starting_id> [--latest <latest_id>]`) maintains:

1. **Adaptive Checkpoint Index (In-Memory Scratch):** While streaming from `starting_id` (or nearest persisted `IDWS` v2 checkpoint from `world/upgrade.rs:48`), the debugger retains compressed copy-on-write snapshots at power-of-two / stride intervals (e.g., every `K = 64` entries in the active window, plus sparse logarithmic snapshots over deep history, bounded by a configurable memory cap such as 128 MiB `[Speculation]`).
2. **Navigation Primitives:**
   - `step_forward(k)`: Applies `e_{c+1..c+k}` directly in the scratch Wasmtime sandbox (zero live I/O; external `wants` are satisfied strictly from the journal's recorded receipt entries!).
   - `step_backward(k)` / `scrub(target_seq | entry_id)`: Restores the nearest snapshot at `s <= target` and deterministically replays `target - s` entries (`O(K)` bounded replay latency).
   - `diff(seq_a, seq_b)`: Emits structural JSON/semantic diffs across `records`, `WorldSurface::Semantic` tree, `Screen` cells, emitted `wants`, and Wasmtime fuel consumed per entry.
   - **What-If Branching (`fork(seq)`):** Clones the scratch snapshot at `seq` into an isolated ephemeral timeline (`branch_id`), allowing the author to (a) inject synthetic inputs, (b) drop/reorder a peer event, or (c) hot-swap a recompiled candidate `.wasm` module (reusing `world_dev.rs`'s cross-module relaxation!) and diff the resulting branch side-by-side against the original timeline — **never mutating or signing onto the canonical journal**.

#### Strict Boundary: Time-Travel Debugging (`IDEA-0456`) vs Competitive Match Attestation (`match_audit.rs`)

| Dimension                   | Developer Time-Travel Debugger (`IDEA-0456`)                                                           | Competitive Match Audit (`match_audit.rs`, `#2039`)                                                     |
| --------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------- |
| **Primary Goal**            | Root-cause bugs, inspect state/UI/fuel diffs, run "what-if" forks                                      | Establish verifiable technical match verdict (`AuditReportV0`) for tournaments/registries               |
| **Cross-Module Replay**     | **Allowed** (author can swap candidate Wasm mid-scrub to verify fix, flagged `cross_module = true`)    | **Forbidden** (`program_hash` and `rules_hash` must match `HeaderV0` bit-for-bit)                       |
| **Input & Branch Mutation** | **Allowed on ephemeral fork** (inject/drop/reorder inputs; never signed as real history)               | **Strictly Forbidden** (every `InputRecordV0` verified against Ed25519 `signed_move` & hash chain)      |
| **External Side Effects**   | **Hard-blocked** (mocked/replayed strictly from logged receipts; zero network/currency emission)       | **Hard-blocked** (pure deterministic replay sandbox; zero external effects)                             |
| **Hidden / Private State**  | Visible only within the developer's own read-authority scope (never leaks unauthorized peers' secrets) | Restricted to auditor profile in match agreement (`research-messaging.md:43`)                           |
| **Fuel & Timing**           | Reports per-tick fuel & hot-spot diffs; ignores real-time wall deadlines                               | Enforces pinned engine/profile determinism; never claims real-time anti-cheat from self-reported clocks |
| **Output Artifact**         | Reproducible bug-repro fixture (`fixture.v2.json` stripped of private tokens)                          | Signed `AuditReportV0` / witness judgment / objection graph object                                      |

### 1.4 Deterministic Multiplayer Simulation Testing (FoundationDB / Turmoil Lineage)

Unit tests and single-host `world_dev.rs` fuzzing cannot expose multi-peer race conditions, split-brain lease failovers, message reordering, or Byzantine peer attacks. Following **FoundationDB Simulation** (`apple/foundationdb/documentation/sphinx/source/testing.rst`, which runs an entire distributed cluster inside one deterministic single-threaded discrete-event loop with ~10× virtual-to-real time acceleration and **"swizzle-clogging"** — progressively clogging and randomly unclogging network links of a node subset), **Tokio Turmoil** (`github.com/tokio-rs/turmoil`: `turmoil`, `turmoil-net`, `turmoil-fs`, `turmoil-io-uring` running multiple virtual hosts on one thread with seeded latency, drops, partitions, crashes, and torn writes), and **Antithesis** (`https://antithesis.com/docs/`, autonomous property-guided fault exploration), ID should introduce an **`id-sim` deterministic multiplayer simulation crate**.

#### `id-sim` Architecture

1. **Single-Threaded Virtual Runtime:** Abstract ID's network transport (wrapping iroh QUIC streams/datagrams, relay hops, and HTTP/WS bridges behind a `SimTransport` trait or `turmoil-net`), wall/monotonic clocks (`SimClock`, supporting bounded independent per-peer clock skew `Δt_i`), PRNG (`ChaCha8Rng` seeded by one `u64` simulation seed), and crashable filesystem (`turmoil-fs` injecting torn appends and un-fsynced directory entry loss — directly testing invariants like `host_drill.rs:214-244`!).
2. **Fault & Adversary Injection Catalogue:**
   - _Network faults_: per-link latency/jitter distributions, packet drop/duplication/reordering, asymmetric partitions (A→B open, B→A dropped), **swizzle-clogging**, NAT rebinding, and relay-only fallback toggling.
   - _Host faults_: abrupt `SIGKILL` crash mid-journal-append / mid-migration-commit (`IDEA-0115`), disk full (`ENOSPC`), slow Wasmtime execution stalls, and clock jumps.
   - _Byzantine / Forged Peer Faults_: injecting forged Track B journal frames (claiming a valid `prev_id` with an unauthorized signer or forged sequence), duplicate-sequence equivocating heads (`research-messaging.md:13`), replayed revoked device credentials (`lifecycle.md:15`), and oversize frame / Sybil waiting-pool floods (`IDEA-0116`).
3. **Always-Checked Simulation Oracles (Invariants Verified After Every Virtual Tick):**
   - **Convergence:** All honest, mutually authorized peers sharing the same delivered causal frontier fold to the exact same state hash.
   - **Zero Forgery Admission:** Zero unauthorized/forged journal links or post-revocation writes ever enter honest state.
   - **No Silent Data Loss:** Every write for which an honest peer observed an `accepted` B19 receipt survives simulated crashes and partitions.
   - **Determinism:** Re-running `id-sim --seed <S>` on any developer laptop reproduces the _exact_ failing event trace bit-for-bit, which can then be opened directly in the Section 1.3 time-travel debugger!

### 1.5 Heavy-Use vs Local-First P2P Alignment

- **Heavy Use (100s–1,000s concurrent users, multi-TB, CI scale):** Run tiered deterministic simulation campaigns inside `#5685`/`#5893` CI: Tier A (PR/batched gate `#12229`, 50–100 seeds, 4–16 virtual peers, `< 30s` `[Speculation]`), Tier B (nightly main, 10,000+ seeds, 64–1,000 virtual peers with swizzle-clogging, hub failover `#7572`, and Byzantine adversaries `[Speculation]`), plus optional Antithesis-style coverage-guided exploration.
- **Local-First P2P (laptop host + friend via iroh ticket):** Any world author runs `id world test-matrix` and `id world sim --peers 4 --seed 42` completely offline on their laptop in seconds; if a friend hits a multiplayer bug during a direct ticket session, either peer exports a redacted journal slice and the author scrubs and forks it offline with zero cloud dependencies.

---

## 2. Versioning & Live Graph Schema Migration

### 2.1 Verified `main` Baseline & Gaps

Current `main` already solves **single-program opaque snapshot upgrades**: `pkgs/id/crates/id-worlds/src/world/upgrade.rs:1-150` wraps guest state in versioned `IDWS` envelopes (`SNAPSHOT_FORMAT_V1 = 1`, `SNAPSHOT_FORMAT_CURRENT = 2` with length + FNV-1a checksum, `MAX_PROGRAM_STATE_BYTES = 4 MiB`), runs an optional guest `migrate` export on an isolated probe copy, and commits only after exact round-trip verification — rolling back bit-for-bit on any failure. `pkgs/id/crates/id-worlds/src/program_update.rs:1-120` (`#8546` slice 1) checks `(author, name)` line continuity and flags `AbiChanged`, `CapabilitiesWidened`, and `MigrationFailed` envelope breaches. On the graph side, `research-media.md:32` establishes that `successor` links require equal schema while cross-schema evolution produces signed derivatives, and `IDEA-0148`, `IDEA-0175`, `IDEA-0196` (`#7970`), and `IDEA-0243` sketch pieces of schema evolution.

**The unsolved gap is live, long-lived, multi-TB _graph_ schema evolution under decentralized multi-version P2P coexistence:**

1. A single opaque 4 MiB guest snapshot (`MAX_PROGRAM_STATE_BYTES`) cannot hold a multi-terabyte shared graph; migrating billions of signed immutable graph objects in a stop-the-world transaction would cause hours of downtime and would break cryptographic signatures if objects were rewritten in place.
2. In local-first P2P, there is **no global flag day**: Friend A upgrades to `chess@v2` (or `notes@v2`) while Friend B is offline on an airplane running `v1`, edits their local graph, and reconnects a week later.

### 2.2 Four-Mechanism Architecture for Live Graph Schema Evolution

#### 1. Content-Addressed Type Schemas (`IDEA-0243` + `IDEA-0175`)

Every graph object header carries an immutable `schema_ref = (schema_id, schema_hash)` where `schema_hash` is the BLAKE3 digest of the canonical schema descriptor (field names, types, constraints, and optional compatibility metadata).

- **Zero-loss unknown-schema retention (`IDEA-0009`, `IDEA-0175`):** A node or relay receiving signed objects whose `schema_hash` it does not understand MUST preserve their original signed bytes intact, index them by content hash and generic envelope metadata, and refuse only _local policy-unenforceable mutations_ rather than dropping or mangling them.

#### 2. Bidirectional Schema Lenses (Ink & Switch Cambria)

**Project Cambria** (`https://www.inkandswitch.com/cambria/`, `github.com/inkandswitch/cambria-project`) demonstrates representing schema evolution as a **lens graph**: declarative, composable bidirectional transformations between adjacent schema versions (`v1 <-> v2 <-> v3`). Verified Cambria primitive operations include `rename`, `add` (with default), `remove`, `hoist` (lift nested field), `plunge` (push field into nested object), `wrap`/`head` (scalar ↔ single-element array), and `convert` (reversible value mapping, e.g., boolean ↔ enum).

**How ID Adapts Cambria Safely to Immutable Signed Graphs:**

- Unlike mutable JSON documents in a single database, ID graph objects are **immutable and author-signed**. Therefore, lenses in ID NEVER mutate historical signed objects in place. Instead:
  - **On Read (Projection Lens):** A `v2` app reading a `v1` signed object applies the forward lens path `L(v1 -> v2)` in a deterministic, pure read-projection stage (`IDEA-0148`) to synthesize a `v2` view while keeping the original `v1` `object_id`, author signature, and `schema_hash` attached as provenance.
  - **On Write (Delta / Coexistence Translation):** When Friend A (`v2`) edits an object originally written in `v1` (or collaborates with a `v1` peer), `v2` signs a canonical `v2` object carrying a `derives_from` / `lens_hash` link referencing the `v1` predecessor AND — where a reversible lens `L(v2 -> v1)` exists — Friend B's `v1` client (or a sync bridge) projects the `v2` delta backward into `v1` view semantics!
- **Honest Limits of Bidirectional Lenses (Where Lenses Fail & How ID Handles Them):**
  1. _Lossy removals / narrowing (`v1` field dropped in `v2`, or `v2` rich enum collapsed to `v1` boolean):_ Cambria requires passing the original `base` target document (`cambria_readme.md:40,56`) so untouched fields from `v1` survive round-trips through `v2` edits without being clobbered. In ID, the `base` document is simply the causal parent object's immutable bytes!
  2. _Non-invertible semantic splits (e.g., splitting one integer `score` into multi-currency escrow entries):_ Cannot be auto-lensed safely. Such transitions MUST declare `coexistence = "breaking"` in the schema manifest, forcing `v1` peers to see a read-only archival/upgrade-required notice (`IDEA-0196` / `#7970`) instead of corrupting state!
  3. _Deterministic Lens Sandbox:_ Lenses MUST execute in a **Track G Level 1 Pure** deterministic subset (no network, no wall clock, bounded fuel/memory), content-addressed by `lens_hash` so every peer computes the exact same projection.

#### 3. Expand-Contract (Parallel Change) for Breaking Multi-TB Migrations

For major structural transitions on multi-TB hubs (following Martin Fowler's **Parallel Change / Expand-Contract** pattern, `https://martinfowler.com/bliki/ParallelChange.html`):

1. **Expand:** Register `schema@v2` and publish verified lens `L(v1 <-> v2)`. Deploy dual-capable readers that read both `v1` and `v2` (via lazy lens projection) and writers emitting `v2` (plus optional `v1` projection indexes if active `v1` clients remain).
2. **Migrate (Throttled Background Derivation):** Run a resumable, cursor-checkpointed background materializer over hot indexed subgraphs (`(world_id, object_seq)` cursor), writing `v2` derived-projection rows or signed migration batches at a bounded `QuotaCap` IOPS ceiling so live traffic p99 latency never degrades. Original `v1` signed objects remain untouched and verifiable!
3. **Contract:** Once telemetry (Section 9) shows `v1` active writers at 0% (or after the deprecation window in Section 10), stop maintaining `v1` write-side indexes while **retaining the frozen `L(v1 -> v2)` read lens indefinitely** so cold historical `v1` subgraphs and offline backups remain readable forever.

#### 4. Lazy On-Read vs Background Batched Migration Decision Matrix

| Workload / Storage Tier                                              | Recommended Strategy                                                         | Why                                                                             | Cost & Risk Profile                                                                                             |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Cold historical objects / archived worlds / personal laptops         | **Lazy On-Read Lens Projection**                                             | Zero upfront write amplification; zero disk bloat; instant upgrade              | Small per-read CPU overhead (microseconds per pure lens `[Speculation]`); requires retaining frozen lens chain  |
| Hot indexed fields used in `WHERE` / FTS / vector queries on TB hubs | **Background Batched Materialization**                                       | Queries cannot efficiently index unmaterialized lazy projections at TB scale    | Bounded background IOPS (`QuotaCap`); resumable via watermark; rollback = drop derived index generation         |
| Small opaque per-world Roc program snapshots (`<= 4 MiB`)            | **Eager Probe-and-Commit (`world/upgrade.rs`)**                              | Already transactional with exact round-trip verification & bit-for-bit rollback | Requires reverse lens or retained pre-upgrade checkpoint + branch for post-commit downgrade (`lifecycle.md:44`) |
| Cross-schema breaking transitions (`coexistence = "breaking"`)       | **Explicit Versioned Fork / Signed Derivative + Replication Gate (`#7970`)** | Prevents silent semantic corruption on older peers                              | Rejects incompatible incoming writes at replication accept time (`IDEA-0196`) with actionable upgrade hint      |

### 2.3 Multi-Version P2P Coexistence Protocol (Friend A on v2, Offline Friend B on v1)

```text
Friend B (offline, app v1, schema S1)           Friend A (online, app v2, schema S2 + Lens L[S1<->S2])
  |-- edits doc -> signs Obj_B (schema=S1)         |-- edits doc -> signs Obj_A (schema=S2, lens=L)
  |                                                |
  |<=========== reconnect over iroh ticket ========>|
  |                                                |
  |  1. Exchange heads + schema_hash manifests     |
  |  2. A pulls Obj_B (S1): verifies sig,          |  A projects Obj_B via forward L(S1->S2),
  |     keeps raw S1 bytes intact.                 |  merges cleanly with Obj_A in v2 UI!
  |  3. B pulls Obj_A (S2) + content-addressed L:  |
  |     - If L declares invertible(S2->S1):        |  B verifies L's pure lens bytecode/JSON,
  |       B projects Obj_A -> S1 view & edits!     |  keeps raw S2 bytes intact as base!
  |     - If L declares breaking(S2->S1):          |  B preserves S2 bytes (IDEA-0175), shows
  |       B renders read-only notice + upgrade CTA |  banner: "Friend A upgraded to v2; upgrade to edit"
```

- **Heavy Use vs Local-First P2P:** Multi-TB hubs combine lazy lenses for long-tail history with throttled background materialization for hot indexes and rolling zero-downtime canary deploys; local-first P2P ships the content-addressed Cambria lens bundle alongside app updates so friends on skewed versions collaborate immediately without waiting on a central server or forced lockstep upgrade.

---

## 3. Identity & Naming Governance

### 3.1 Verified `main` Baseline & Gaps

Current `main` already has strong cryptographic building blocks:

- **Private petnames with anti-mimicry (`pkgs/id/crates/id-core/src/petname.rs:1-100`, `IDEA-0146`):** Stored strictly locally in `petnames.jsonl` (never replicated), enforcing NFC normalization, case-fold uniqueness, confusable-skeleton anti-mimicry, and torn-line recovery.
- **Guardian Rule R recovery (`pkgs/id/crates/id-directory/src/recovery.rs:1-120`):** Uses threshold ordinary Ed25519 guardian signatures (`AnnexEntry::RecoveryRequest` / `RecoveryApproval` / `RecoveryCancellation`) with a 72-hour delay (`RECOVERY_DELAY_SECONDS = 259_200`), checkpoint finality, and ordinary-continuation precedence — deliberately refusing secret-share smuggling (`deny_unknown_fields`).
- **Recovery codes & encrypted backup (`lifecycle.md:16-18`, `IDEA-0130`, `IDEA-0132`):** Ten one-use 100-bit recovery codes (72h cancellable claim) and client-side encrypted backup v1 with monotonic upload epochs.
- **Namespace registry (`pkgs/id/crates/id-store/src/namespace_registry.rs`, `IDEA-0009`):** Generation-checked mutations with audit entries and authority-scoped `id://` URIs (`IDEA-0019`).

**Three governance and cryptographic resilience gaps remain:**

1. **Public namespace squatting & dispute resolution** lack lease-expiry rules and decentralized dispute/fork protocols.
2. **Upstream trust ("whose 'best chess' opinion do I accept?")** has no multi-upstream composition model or **anti-silent-hijacking target-flip diffing**.
3. **Key-loss & compromise defense** lacks KERI-style **pre-rotation** (protecting against active key compromise before recovery delay elapses), a clear split between **non-splitting signing recovery vs threshold decryption of historical backups**, and explicit **post-rotation delegated capability survival/revocation rules**.

### 3.2 Namespace Squatting & Decentralized Dispute Resolution

Zooko's Triangle (human-meaningful, decentralized, secure) is solved in ID by **layer separation** (Marc Stiegler, _Introduction to Petname Systems_, `http://www.skyhunter.com/marcs/petnames/IntroPetNames.html`), NEVER by a global blockchain or single ICANN-style monopoly:

| Naming Layer                                                  | Global Uniqueness?              | Authority                          | Squatting Defense                                                          |
| ------------------------------------------------------------- | ------------------------------- | ---------------------------------- | -------------------------------------------------------------------------- |
| **1. Canonical Cryptographic ID (`world_id`, `identity_id`)** | Yes (Ed25519 / BLAKE3)          | Self-certifying math               | Infinite keyspace; squatting impossible                                    |
| **2. Local Petname (`petnames.jsonl`)**                       | Local to one user               | User only                          | Private; UTS #39 confusable skeleton check (`petname.rs`)                  |
| **3. Curated Upstream Namespace (`"chess"` → `world_id`)**    | Scoped to one upstream registry | Upstream curator(s) chosen by user | **Sun Jini Leases + UTS #39 Skeletons + Signed Audit Trail + Forkability** |

**Four Anti-Squatting & Dispute Mechanisms for Curated Upstream Namespaces:**

1. **Sun Jini Leases (Track A):** Public registry name bindings carry an explicit finite lease (`lease_ttl`, e.g., 90–180 days `[Speculation]`) renewed by an active signed heartbeat from the world publisher (and optional liveness/activity check). Unrenewed names expire cleanly back into the curator's pool after a grace period — preventing permanent abandoned-name hoarding while leaving the underlying canonical `id://<world_key>` permanently reachable!
2. **UTS #39 Confusable-Skeleton Admission (`https://www.unicode.org/reports/tr39/`):** Extend `petname.rs`'s confusable-skeleton check to public curated registries so `chеss` (Cyrillic `е` U+0435) cannot register alongside `chess` (Latin `e` U+0065) under the same curator.
3. **Signed Attestation & Dispute Trail (`IDEA-0253`):** A registry curator NEVER silently mutates a name pointer; every bind, lease renewal, dispute challenge, reassignment, or tombstone appends a signed, sequence-numbered `NamespaceAct` citing structured reason categories (`lease_expired`, `trademark_or_impersonation_dispute`, `malware_tombstone`, `publisher_migrated`) and optional evidence hashes.
4. **Non-Centralized Appeal & Registry Forking:** Because every registry is an ordinary signed graph/list (`#6277`; `#10712` & child slices `#18465`–`#18469` closed `2026-12-02`), any user or community disagreeing with a curator's ruling can fork the registry snapshot at generation `g`, override contested entries with signed rationales, and publish their competing upstream namespace with zero permission from the original curator!

### 3.3 Upstream Trust & Anti-Silent-Hijacking Target-Flip Diffing

When a user types _"enter chess"_ (`id://chess`), ID resolves through a deterministic **Multi-Upstream Priority Chain** configured by the user (and never forced globally):

```toml
# User's local namespace resolver policy (example)
[resolver]
precedence = [
  "local:petnames",          # 1. User's own private pins (always wins)
  "upstream:friends-circle", # 2. Signed recommendations from trusted friends
  "upstream:community-games",# 3. Specialized curator for games
  "upstream:host-default",   # 4. Optional operator default (explicitly visible)
]
# Optional k-of-n consensus for high-security names (e.g. financial/identity apps)
require_quorum = { min_agree = 2, from = ["upstream:friends-circle", "upstream:community-games", "upstream:independent-audit"] }
```

**Critical Security Invariant — Anti-Silent-Hijacking Target-Flip Diffing:**
Suppose `upstream:community-games` resolves `"chess"` to `World_A` (published by Key `P1`) on Day 1, and on Day 40 a compromised or sold-out curator flips `"chess"` to malicious `World_B` (published by Key `P2`).

- **Baseline Pinning:** Mirroring ID's capability-change baseline (`#12921` / `IDEA-0060`), the client persists a local **Name-Resolution Pin** `(query_name, upstream_id, resolved_world_id, publisher_key, active_module_hash, registry_seq)` on first use.
- **Halt & Audit Diff on Target Flip:** Whenever subsequent resolution returns a different `world_id` OR different `publisher_key`, the client MUST NOT auto-connect. It displays an explicit **Target-Flip Diff**:
  - Previous target (`World_A`, `P1`, last visited timestamp) vs New target (`World_B`, `P2`)
  - Upstream's signed reason & `NamespaceAct` sequence
  - Capability & purity delta between `World_A` and `World_B` (`cap_diff`)
  - Four explicit user choices: **(1) Stay on `World_A` (create local petname pin)**, **(2) Switch to `World_B` (update pin)**, **(3) Inspect in read-only sandbox**, or **(4) Demote/unsubscribe from upstream**.

### 3.4 Cryptographic Key Loss, Rotation & Recovery (Identities + Delegated Capabilities)

A complete key-lifecycle architecture MUST separate **four distinct cryptographic threats** — conflating them is the #1 security bug in decentralized identity systems:

| Threat / Recovery Goal                                                                 | Recommended Mechanism in ID                                                                                                            | Primary Source & Exact Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Active online key theft (attacker holds signing key right now)**                  | **KERI Pre-Rotation** (`next_key_digest` BLAKE3 commitment inside `keyset.rs` establishment events)                                    | **IETF KERI Draft** (`draft-ssmith-keri`, `github.com/WebOfTrust/ietf-keri`): Each keyset inception/rotation commits to the hash of an offline next-rotation public key. Even if an attacker steals the active key, they cannot rotate custody without revealing the pre-committed offline key (also post-quantum pre-image resistant until revealed!).                                                                                                                                                  |
| **2. Total loss of all devices & pre-rotation key (recover future signing authority)** | **ID Guardian Rule R (`recovery.rs`)** + **One-Time Recovery Codes (`IDEA-0130`)** + **CONIKS Head-Consistency Check (`IDEA-0120`)**   | **ID `recovery.rs:15-24`** & **CONIKS** (Melara et al., USENIX Security 2015, cited in `research-authority.md:28`): `k`-of-`n` guardians sign independent Ed25519 `RecoveryApproval` annex records authorizing a brand-new successor key after `RECOVERY_DELAY_SECONDS = 259_200` (72h), cancellable by any surviving key. No secret is ever split or reconstructed!                                                                                                                                     |
| **3. Recovering historical E2E-encrypted data / backups after key loss**               | **Client-Encrypted Backup v1** wrapped by **Hardware Key (FIDO2 PRF / YubiKey)** OR **Threshold Decryption (`k-of-n` Shamir / FROST)** | **RFC 9591 FROST** (`FROST(Ed25519, SHA-512)`, `https://www.rfc-editor.org/rfc/rfc9591.txt`) & **Shamir (1979)** `[Bibliographic reference; full text not fetched on VM]`: As `research-authority.md:52` proves, rotating to a new signing key _never_ decrypts old ciphertext. Splitting ONLY an archive-wrapping KEK across `k`-of-`n` guardians (or wrapping it in a hardware security key + paper 24-word seed) recovers historical encrypted vaults without weakening signing-authority separation! |
| **4. Lost/stolen daily phone or laptop**                                               | **Scoped Device Delegation (`IDEA-0137`: `device.add` / `device.revoke`)**                                                             | Daily devices hold delegated keys under the root `identity_id` (not the root key itself). Issuing `device.revoke` from another device invalidates future signatures from the lost phone immediately under the refreshed frontier — **without rotating `identity_id` and without losing ownership of existing worlds or namespaces!**                                                                                                                                                                     |

**Delegated Capability Survival vs Revocation Cascade:**

- **Routine / Planned Rotation (device replacement, KERI planned pre-rotation):** World ownership and long-lived graph grants are addressed to the stable self-certifying **`identity_id`** (the inception digest of the KEL/keyset, per KERI), NOT to a raw ephemeral Ed25519 device key! Therefore, planned key rotation preserves 100% of world ownership, namespace leases, and non-compromised capability grants seamlessly.
- **Compromise Rotation (`reason = "compromise"` or Guardian Rule R takeover):** Increments `authority_epoch` in the keyset; all active short-lived agent delegations (`agent_delegation.rs`, 15m–4h TTL) and device delegations signed under the compromised key epoch fail verification automatically under the refreshed frontier, while immutable historical events admitted _prior_ to the compromise cutover remain auditable under `B28` takeover-response rules (`research-authority.md:16`).

- **Heavy Use vs Local-First P2P:** Heavy-use deployments integrate OIDC keyless-custody login (`#13710`), high-availability KERI/CONIKS consistency witnesses, and leased curated namespace registries; local-first P2P works entirely offline/P2P using `petnames.jsonl`, direct 2-of-3 friend guardians over iroh tickets, offline hardware/paper pre-rotation keys, and zero central IdP.

---

## 4. Abuse, Economics, Quotas-as-Capabilities & Moderation-as-Apps

### 4.1 Verified `main` Baseline & Gaps

Current `main` ships:

- Per-account static policy and deterministic fuel-rate ledger (`pkgs/id/crates/id-caps/src/account_quota.rs:1-120`: `DEFAULT_ACCOUNT_MAX_WORLDS = 16`, `1 GiB` storage, `100,000,000 fuel/s`), leaving hub-wide aggregation open (`IDEA-0249`).
- Design lines for the adversarial DoS/benchmark suite (`#5685`, `#5893`, `IDEA-0053`, `IDEA-0055`), waiting-pool total cap (`IDEA-0116`), metered fuel lifecycle (`IDEA-0046`), two-level metering (`IDEA-0410`), versioned host metering schedules (`IDEA-0412`), moderation-as-library (`IDEA-0414`), moderation packs (`IDEA-0401`), and federated deletes (`#2091`, `IDEA-0195`).
- Empirical hardening of ZIP/EPUB and PNM decompression bombs (`pkgs/id/crates/id-web/src/default_home_routes/viewers_docs.rs`, `pkgs/id/crates/id-web/src/default_home_routes/viewers_image.rs`, `pkgs/id/crates/id-store/src/media.rs`).

**Two architectural gaps remain:**

1. **Quotas are still modeled as server-side admin config structs (`AccountQuotas`) rather than first-class attenuatable, leasable capabilities** that flow across guest calls, sub-apps, AI agents, and async host work (`research-economy.md:36`).
2. **Moderation lacks a clean three-tier composable app architecture** separating hosting legal/infra policy, world-owner governance, and user-subscribed third-party labeling services (ATProto Ozone model) while integrating `#2091` federated deletes without eroding local-first sovereignty.

### 4.2 Open-World Abuse Threat Model & `#5685` Defense Matrix

| Abuse Vector                        | Concrete Attack Mechanism                                                                          | Required Defense Layer                                                                                                                                 | `#5685` / Adversarial CI Oracle                                                                                    |
| ----------------------------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| **Sybil Identity Flood**            | Creating 100k cheap Ed25519 keys to exhaust waiting pools or directories                           | Global & per-source waiting-pool caps (`IDEA-0116`), invite/vouch/reputation admission, optional proof-of-burn or stake on public hubs                 | Flood 50k unseen keys; resident memory stays within cap, honest peer admission p99 <= 1.10× calm                   |
| **Zip / Archive / Image Bombs**     | 10 KiB compressed payload expanding to 4 GiB PNG/EPUB/IDBUNDLE                                     | Header dimension/uncompressed-size pre-validation before allocation (`media.rs`, hardened `viewers_image.rs`/`viewers_docs.rs`), per-decode `QuotaCap` | 100k×100k PNM & 1000:1 ZIP bomb rejected in `< 20 ms` with `< 1 MiB` allocated                                     |
| **Graph & Query Bombs**             | Deep cyclic traversals, high-fanout wildcard joins, or regex ReDoS                                 | Bounded hop depth, `rows_visited` & `nodes_expanded` budget charged to caller's `QuotaCap` (`IDEA-0412`), linear-time regex only                       | Cyclic 100k-edge graph query terminates deterministically at exact row cap with typed `budget_exhausted`           |
| **Journal & Blob Amplification**    | High-rate tiny journal appends forcing `fsync` stalls or 256 MiB blob spam                         | Batched group-commit (`IDEA-0070`), per-world & per-principal `journal_append_rate` + `storage_bytes` + `blob_egress` `QuotaCap`s                      | Attacker spamming 10k appends/s throttled at `QuotaCap`; victim world p99 <= 1.10× calm (`research-economy.md:45`) |
| **Cross-App / Async Payer Evasion** | Guest invokes cheap Wasm call that queues expensive async host work (OCR, indexing, relay fan-out) | Attach caller's `QuotaCap` principal to every continuation/outbox/host-effect job (`Resource Containers`, OSDI 1999)                                   | Async host fan-out charges caller's `QuotaCap` and parks cleanly at exhaustion (`research-authority.md:65`)        |

### 4.3 Quotas as First-Class Attenuatable, Leasable Capabilities (`QuotaCap`)

Bolted-on global IP rate limits break behind NAT/CGNAT, fail over iroh/Tor/relays, and violate object-capability discipline (creating confused deputies). Drawing from **KeyKOS Meters** (Norman Hardy, _The KeyKOS Architecture_, ACM SIGOPS OSR 19(4), 1985 `[Bibliographic reference; full text not fetched on VM]` — hierarchical, revocable resource meters passed as capabilities), **Resource Containers** (Banga, Druschel & Mogul, OSDI 1999, cited in `research-economy.md:34`), **Dominant Resource Fairness (DRF)** (Ghodsi et al., NSDI 2011, cited in `research-economy.md:34`), and **Sun Jini Leases**, ID models every resource allowance as a signed, attenuatable **`QuotaCap` token**:

```rust
// Conceptual QuotaCap schema (orthogonal 6-vector resource envelope)
pub struct QuotaCap {
    pub cap_id: Hash,                   // Content-addressed capability ID
    pub parent_cap_id: Option<Hash>,    // Strictly bounded by ancestor grant
    pub issuer: IdentityId,             // Host operator or delegating principal
    pub subject: PrincipalRef,          // Account, world, guest session, or agent
    pub lease_expires_at_ms: u64,       // Jini lease expiry (must renew to continue)
    pub limits: ResourceVector {
        cpu_fuel_per_sec: u64,          // Wasmtime instruction fuel rate (IDEA-0046)
        memory_bytes_peak: u64,         // Resident memory ceiling (#557)
        storage_bytes_total: u64,       // Durable graph + blob + snapshot bytes
        journal_ops_per_sec: u32,       // Append ops/sec (plus bytes/sec)
        blob_egress_bytes_per_sec: u64, // Outbound network/blob bandwidth
        query_rows_per_sec: u64,        // Graph/search fan-out units (IDEA-0412)
    },
    pub metering_schedule_rev: u32,     // Pins host work-unit conversion (IDEA-0412)
    pub revocation_epoch: u64,          // Instant parent-driven revocation
}
```

**Three Load-Bearing Properties:**

1. **Monotonic Attenuation:** Any holder of `QuotaCap` `P` can mint a child `QuotaCap` `C` for an embedded app (`CompositionMode::Embed`), guest player, or MCP agent ONLY when for every resource dimension `d`, `C.limits[d] <= P.limits[d]` and `C.lease_expires_at <= P.lease_expires_at` (with sum-of-reservations accounting so siblings cannot overcommit `P`!).
2. **Pre-Flight Visibility (`IDEA-0447`):** Because `QuotaCap` is a capability, a world can declare minimum required resource ceilings (e.g., _"needs >= 20M fuel/s and 64 MiB RAM"_), and a constrained device or low-tier host refuses cleanly pre-connect instead of trapping mid-game.
3. **DRF Fair Scheduling Across Contending Tenants (`#15577`):** On shared hubs, when aggregate demand exceeds physical capacity across the 6 vectors, the hub scheduler allocates spare capacity using Dominant Resource Fairness over active `QuotaCap` holders while strictly honoring every holder's hard ceiling.

### 4.4 Moderation Tooling as Composable ID Apps (Ozone / Mastodon / LambdaMOO Synthesis)

Historical shared-world moderation fails in two opposite ways: **LambdaMOO** (Pavel Curtis, _Mudding: Social Phenomena in Text-Based Virtual Realities_, 1992 `[Bibliographic reference; full text not fetched on VM]`) demonstrated the governance deadlock when infrastructure wizards are forced to adjudicate every social dispute, while **Mastodon** demonstrated the bluntness of instance-level defederation when hosting policy and user-level content filtering are fused. **ATProto Ozone** (`github.com/bluesky-social/ozone`, verified lexicon `bluesky-social/atproto/lexicons/com/atproto/label/defs.json` — signed `{src, uri, cid, val, neg, cts, exp, sig}` label records) solves this cleanly by **unbundling labeling from hosting**.

ID adopts a **Three-Layer Composable Moderation Architecture** where moderation tools are ordinary, sandboxed ID apps:

| Layer                                             | Authority Holder                                   | Scope & Capabilities                                                     | Concrete Mechanism in ID                                                                                                                                                                                          |
| ------------------------------------------------- | -------------------------------------------------- | ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Hosting & Legal Policy**                     | Host Operator (or user on local laptop)            | What bytes this host agrees to store, relay, or serve                    | Host-local refusal, hard local purge, server delete policies (`#2091` / `IDEA-0195`), residency fences (`IDEA-0020`)                                                                                              |
| **2. World Governance App** (`IDEA-0414`)         | World Owner / Elected World Moderators             | Admission, roles, posting queues, quarantine inside ONE world            | Parameterized Roc moderation app/library (`IDEA-0401` packs + pre-approval queues + world-scoped `mute`/`ban`/`quarantine` events + signed delete requests `#2091`)                                               |
| **3. User-Subscribed Labeler Apps** (Ozone-style) | Independent Third-Party Curators / Community Teams | Advisory signed labels on arbitrary `id://` objects, worlds, or accounts | Ordinary ID apps publishing signed `id.label/1` graph objects (`{src, target_uri, target_hash, val, neg, reason_cat, exp, sig}`). Users subscribe to `0..N` labelers and map each label to local UI policy: `hide | blur | warn | collapse | allow`! |

**Integration with Federated Deletes (`#2091` / `IDEA-0195`):**

- A signed `delete.request` carries `(target_id, requester, reason_cat, scope)` and is evaluated independently by each layer: the author's home server and compliant federated hosts purge/tombstone payloads per policy; world governance apps hide/tombstone the entry from default world views; immutable cryptographic history keeps explicit tombstone markers so sync anti-entropy (`B09`) never resurrects deleted items — while the UI honestly states that already-delivered plaintext on disconnected peers depends on peer compliance (`research-authority.md:54`).

- **Heavy Use vs Local-First P2P:** Heavy-use public hubs enforce hub-wide DRF + `QuotaCap` budgets (`IDEA-0249`), automated spam/malware labeler subscriptions, and `#5685` adversarial CI gates; local-first P2P users get automatic safe default `QuotaCap` ceilings on their laptop host (protecting personal RAM/disk/bandwidth from misbehaving friend sessions!) and choose zero or more friend-curated labeler apps with complete user sovereignty.

---

## 5. Accessibility & Internationalization (i18n / RTL)

### 5.1 Verified `main` Audit of `id-render/src/lower_semantic.rs` & `research-clients.md`

`research-clients.md:29-40` already establishes high-rigor accessibility foundations for native/Android shells: logical control-ID focus persistence across refreshes, separating focus from selection, inspecting both merged and unmerged Android Compose semantics trees with TalkBack, and providing a screen-reader-friendly object index for spatial boards.

However, direct line-by-line inspection of `pkgs/id/crates/id-render/src/lower_semantic.rs` on `main` reveals **six concrete accessibility and i18n defects** that affect every app lowered to HTML, Terminal, Gemini, and Gopher:

1. **Hardcoded English & no text direction (`L246`):** Emits `<html lang="en">` with no `dir` attribute and zero per-span directional isolation (`<bdi>` / `dir="auto"`).
2. **Missing WCAG 2.2 AA CSS & keyboard primitives (`L249-254`):** No skip-to-main link, no `:focus-visible` indicator (WCAG 2.2 SC 2.4.11/2.4.13), no `min-width: 24px; min-height: 24px` target sizing (SC 2.5.8), no `@media (prefers-reduced-motion: reduce)`, and no `@media (forced-colors: active)` high-contrast preservation.
3. **Unlowered interactive ARIA widgets (`L269-567`):** `dialog`, `tabs`/`tab`, `menu`/`menu-item`, and `toolbar` all fall through to `_ => <section data-kind="...">`, losing native modal focus traps, `role="tablist"`, `aria-selected`, and keyboard arrow navigation.
4. **Placeholder image alt text (`L393`):** Defaults missing `alt` to literal `"image"` instead of requiring author alt text or explicit `decorative="true"` (`alt=""` + `aria-hidden="true"`).
5. **BiDi override injection hazard in terminal lowering (`L571-575`):** `strip_ctrl` filters only `c.is_control()` (Unicode General Category `Cc`), allowing untrusted app strings containing unmatched Unicode BiDi override format characters (`Cf`, e.g., `RLO` `U+202E`, Trojan Source attacks) directly into terminal streams!
6. **Byte/char-count width assumption in terminal layout (`L598,634`):** Uses scalar counts without **UAX #29 Extended Grapheme Cluster** or **UAX #11 East Asian Width** measurement, causing CJK wide glyphs (2 cells) and ZWJ emoji to overflow box-drawn borders and split panes.

### 5.2 Accessible Per-Platform Degradation Matrix (`Ui.roc` → All Targets)

Every `Ui.roc` component MUST declare mandatory semantic metadata (`label`/`alt` or `decorative = true`, `role`, `live_politeness?`, `dir?`) and honor these testable per-platform invariants (conforming to **W3C WCAG 2.2 AA** `https://www.w3.org/TR/WCAG22/` and **WAI-ARIA 1.2 / APG** `https://www.w3.org/TR/wai-aria-1.2/`, `https://www.w3.org/WAI/ARIA/apg/`):

| `Ui.roc` Component                      | Web (`roc-html` & `roc-web-wasm`)                                                                                                                                               | Terminal (`roc-world` / TUI / `roc-stdio`)                                                                        | Gemini & Gopher (`roc-gemini` / `roc-gopher`)                                                                  |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| **`page` / `nav` / `section`**          | `<html lang="..." dir="...">`, skip-to-main link, `<main>`, `<nav aria-label>`, single `<h1>` then ordered `<h2>..<h6>`                                                         | Linear reading order; `--display text` omits box-drawing glyphs for Orca/NVDA/BRLTTY screen readers               | Strict `#` / `##` / `###` hierarchy (never skip levels); Gopher `i` info lines with clear section markers      |
| **`button` / `link` / `form`**          | Native `<button>`/`<a>`/`<label for>`; >= 24×24px hit area (SC 2.5.8); 2px `:focus-visible` ring (SC 2.4.13)                                                                    | Numbered actions `[1]..[9]` / `[A1]`; cursor routed to focused widget for braille displays; no color-only states  | Gemini `=>` links + `10`/`11` input prompts with explicit field label & constraints; Gopher `7` search prompts |
| **`dialog` / `tabs` / `menu`**          | Native `<dialog>` modal focus trap + `Escape` focus restore; ARIA APG roving `tabindex` + `aria-selected` + `aria-controls`                                                     | Active modal suppresses background keybindings & announces `[Dialog: title]`; `Tab`/numbered tab switch           | Flattened into explicit sub-route or clearly headed inline section with back-link                              |
| **`alert` / `status-bar`**              | `role="alert"` (`assertive`) / `role="status"` (`polite`); rate-limited updates so screen readers aren't flooded                                                                | Appended single status line (`[ALERT]`, `[STATUS]`); never full-screen redraw on minor status tick                | Rendered at top of next response document as `> Alert: ...` blockquote                                         |
| **`image` / Canvas (`<roc-wasm-app>`)** | Required `alt` (or `decorative` -> `alt=""`); `<roc-wasm-app>` maintains parallel accessible object tree / ARIA live summary (`research-clients.md:37`) + `<noscript>` fallback | Kitty/Sixel/halfblock + selectable `[Image: alt]` caption; Text mode emits `[Image: alt]` only                    | `=> /blob/<h> [Image: alt text]` (Gemini) / `I`/`g` selector with alt label (Gopher)                           |
| **Motion & Contrast**                   | Respects `@media (prefers-reduced-motion: reduce)` and `@media (forced-colors: active)`; >= 4.5:1 text / 3:1 UI contrast                                                        | `--no-color` / `NO_COLOR=1` + `--reduced-motion` (disables animations/spinners); symbol+text cues (`[OK]`, `[!]`) | Inherently static, high-contrast user-styled text                                                              |

### 5.3 Internationalization (i18n), BiDi / RTL & Community Translation Overlays

1. **Unicode UAX #9 BiDi Isolation (`https://www.unicode.org/reports/tr9/`):**
   - Every dynamic/interpolated string (usernames, petnames, board titles, chat lines, error messages) MUST be wrapped in Unicode Explicit Directional Isolates — **`FSI` (`U+2068`) ... `PDI` (`U+2069`)** (or `LRI` `U+2066` / `RLI` `U+2067` when direction is explicitly known) — and emitted inside `<bdi>` / `dir="auto"` in HTML.
   - **Sanitization rule:** `id-render` MUST strip or forcefully terminate unbalanced legacy directional overrides (`LRE` `U+202A`, `RLE` `U+202B`, `PDF` `U+202C`, `LRO` `U+202D`, `RLO` `U+202E`) across ALL targets (HTML, Terminal, Gemini, Gopher) to prevent Trojan Source spoofing of filenames, capability grants, and payment amounts.
2. **Unicode UAX #29 & UAX #11 Terminal Cell Widths (`https://www.unicode.org/reports/tr29/`, `https://www.unicode.org/reports/tr11/`):**
   - `id-render::lower_semantic_terminal`, `id-tui-shell`, and `id-core::layout` MUST measure terminal column width over **Extended Grapheme Clusters** (`unicode-segmentation`) using East Asian Width + Emoji presentation tables (`unicode-width`), never `str::len()` or `chars().count()`. Where terminals advertise Kitty grapheme-clustering mode (DEC private mode 2027), emit exact cluster boundaries; otherwise truncate/wrap conservatively on grapheme boundaries so box frames never tear.
3. **Decentralized Localization Bundles as Track B Graph/Blob Overlays:**
   - **Fluent vs ICU MessageFormat 2.0:** **Mozilla Fluent** (`github.com/projectfluent/fluent`, Rust `fluent-rs`) excels at _asymmetric localization_ (letting a Polish or Arabic translator branch on grammatical gender, case, and plural forms without changing English source code or app signatures). **Unicode MessageFormat 2.0** (`github.com/unicode-org/message-format-wg`, standardized in CLDR **UTS #35**, `https://www.unicode.org/reports/tr35/`) provides an industry-standard interoperable data model with extensible formatting functions (numbers, dates, currencies, speech).
   - **Recommended ID Contract:** Apps emit **message keys + typed argument maps** (`Ui.msg("chess.checkmate", { winner: player_name, moves: 42 })`) alongside a default bundled fallback catalog. Translations live as signed **Track B localization overlay objects (`l10n.bundle/1`)** referencing content-addressed `.ftl` (Fluent, immediate Rust `fluent-rs` support) or `.mf2` (UTS #35 MF2) blobs keyed by `(app_line | app_hash, bcp47_locale, schema_rev)`.
   - **Zero-Fork Community Translation:** Any community or friend can publish a signed Arabic (`ar`, `dir="rtl"`), Hebrew (`he`, `dir="rtl"`), Japanese (`ja`), or Spanish (`es`) overlay for ANY ID world without forking or recompiling the Roc app! Clients resolve translations via the exact same user-chosen upstream trust chain as Section 3 (`local_override > author_signed > subscribed_translators > app_default`), falling back cleanly per individual missing message key (`ar-EG -> ar -> en -> msg_id`) so partial translations are immediately usable.

- **Heavy Use vs Local-First P2P:** Heavy-use hubs perform `Accept-Language` negotiation, cache verified localization blobs at the edge, and enforce automated WCAG 2.2 / `axe-core` + RTL BiDi + CJK terminal-width suites in CI; local-first P2P ships the app's default catalog inline (zero network needed) and syncs community `.ftl`/`.mf2` overlays directly from friends via `iroh-blobs`!

---

## 6. Audio, Music Translatability & Streaming Media Blobs

### 6.1 Verified `main` Baseline & Gaps

Current `main` establishes a solid content-addressed media substrate:

- **`pkgs/id/crates/id-store/src/media.rs:39-115,456-484`:** Implements signed `media.put` / `media.remove` events carrying `MediaRef` (`MediaSort::{Image, Audio, Video}`, BLAKE3 `content`, `size <= MAX_MEDIA_BYTES = 256 MiB`, `MAX_STREAM_FRAME_BYTES = 64 KiB`, `GC_GRACE_MS = 30 days`). **Empirical update on `IDEA-0068`:** Unlike the Nov 23 snapshot in `research-media.md:11`, current `main` (`media.rs:466-477`) ALREADY enforces cumulative `self.ceiling` via `checked_add` before extending `self.buffered`.
- **`pkgs/id/book/research/research-media.md:17-34`:** Adopts integer ticks/timescale (Media Fragments / OpenTimelineIO), WebVTT timed captions inheriting parent read-authority, and IIIF-style approved rendition recipes.
- **`pkgs/id/book/research/releases.md:25`:** Notes that Bevy audio cue scheduling landed (`#13244`), while actual speaker output backend and plain audio-out (`IDEA-0076`), `speech.*` (`IDEA-0024`), and native shell audio (`IDEA-0140`) remain incomplete.
- **Open swarm retrieval work (`#2261`, `#2262`):** Multi-provider chunk-range retrieval and partial-holder re-serving over `iroh-blobs`.

**Three gaps remain:**

1. `Ui.roc` and `id-render/src/lower_semantic.rs` have **zero declarative audio, music, spatial-sound, or speech components** and zero cross-platform audio degradation rules.
2. `MAX_MEDIA_BYTES = 256 MiB` (`media.rs:47`) cannot represent multi-gigabyte HD videos, long podcasts, or multi-bitrate streams as a single monolithic blob without a chunked adaptive manifest layer.
3. Live low-latency voice/audio constraints are not distinguished cleanly from VOD chunked blob streaming.

### 6.2 Declarative Sound & Music Component Vocabulary (`Ui.roc` + `id-render`)

Following **Andrew Plotkin's Blorb** (`research-clients.md:24` — attaching authored text descriptions to every consequential sound resource while keeping decoding out of pure guest state), pure Roc apps NEVER manipulate PCM audio buffers directly. Instead, they emit five declarative semantic audio primitives inside `WorldSurface::Semantic` / `Ui.roc`:

1. **`audio-cue`**: Discrete semantic SFX (`cue_id`, optional `blob_ref`, mandatory `alt_caption`, `priority: low|normal|urgent`, `gain_db`, optional `spatial`).
2. **`music-score`**: Background/interactive music (`format: "midi" | "tracker_xm" | "chiptune_mml" | "audio_blob"`, `blob_ref`, `loop_ticks`, `tempo_bpm`, `alt_description`, `decorative: bool`). Symbolic formats (Standard MIDI, XM/MOD trackers, MML chiptunes) are tiny (kilobytes), scale trivially over P2P, and synthesize deterministically on local hosts!
3. **`ambient-loop`**: Continuous looping soundscape with crossfade duration, ducking priority when `speech-utterance` plays, and automatic suppression under `prefers-reduced-motion` / quiet mode.
4. **`spatial-source`**: Listener-relative 2D/3D source in deterministic integer millimeters `(x_mm, y_mm, z_mm)` + attenuation model (`linear | inverse`) — lowered to Web Audio `PannerNode` / native audio engine or ignored cleanly on mono/text shells.
5. **`speech-utterance` (`IDEA-0024` `speech.*`)**: Spoken narration/TTS (`lang` BCP-47, `text`, safe SSML subset for rate/pitch/pause, optional pre-rendered `audio_blob_ref`, synchronized caption output).

#### Per-Platform Audio Translatability & Degradation Matrix

| Primitive              | Web (`roc-web-wasm` / `roc-html`)                                                                                                                                          | Native GUI / Companion Process                                                                                                          | Terminal (`roc-world` / TUI / SSH)                                                                                                                   | Gemini & Gopher                                                                                                   |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| **`audio-cue`**        | **W3C Web Audio API 1.1** (`https://www.w3.org/TR/webaudio/`) buffer playback (gated on user-gesture autoplay unlock + global mute toggle) + optional visual caption toast | Local audio engine (`rodio`/`kira`) or Track D **companion platform process** streaming cues while terminal renders text/Kitty graphics | Optional BEL (`0x07`) if permitted + visual caption toast (`[SFX: Door opens]`) on status bar; zero-sound screen-reader text mode emits caption only | Inline text description (`[Sound: Door opens]`) + optional download link if `blob_ref` exists                     |
| **`music-score`**      | Web Audio synth/worklet (MIDI/chiptune) or `<audio controls>` element; respects autoplay policy & mute                                                                     | Native SoundFont/tracker synth (e.g., `oxisynth`/tracker player) in host/companion                                                      | Compact now-playing line (`[♪ Forest Theme — looping]`) + optional companion-process offload                                                         | Link `=> /blob/<h> [Music: Forest Theme (MIDI, 14 KiB)]` (omitted when `decorative = true` and audio unavailable) |
| **`spatial-source`**   | Web Audio `PannerNode` (HRTF/equalpower)                                                                                                                                   | Native 3D spatializer in Bevy/companion                                                                                                 | Directional text hint (`[SFX ← Left: Footsteps]`) for consequential cues                                                                             | Directional text cue if gameplay-essential                                                                        |
| **`speech-utterance`** | Web `SpeechSynthesis` API or authorized `audio_blob_ref` + synced `<track kind="captions">`                                                                                | OS native TTS (`speech-dispatcher`/AVSpeech/Android TTS) + synced subtitle banner                                                       | Inline spoken transcript `[Voice (en): ...]` (avoids fighting active screen reader — defers TTS to OS screen reader when detected!)                  | Inline transcript paragraph `> [Spoken]: ...`                                                                     |

### 6.3 Streaming Media as Track B Blobs (Bao + CMAF/HLS/DASH + WebVTT + MoQ/Opus)

ID must cleanly separate **two fundamentally different media workloads**:

#### A. Recorded / VOD & Seekable Streaming Media (`media.manifest/1`)

Instead of raising `MAX_MEDIA_BYTES` arbitrarily (which explodes RAM/DoS exposure), large audio/video streams compose Track B's content-addressed blobs with **BLAKE3 Verified Streaming (`bao-tree`)** and **CMAF / fMP4**:

1. **Verified Byte-Range Streaming via `bao-tree` (`github.com/n0-computer/bao-tree`, `github.com/oconnor663/bao`):** `iroh-blobs` already uses `bao-tree`'s BLAKE3 Merkle trees with runtime-configurable chunk groups (1 KiB leaf chunks, 16 KiB default chunk groups) and non-overlapping multi-range queries (`[0..1000, 5000..6000]` in a single round trip) plus post-order outboards for append-only streams (`baotree_readme.md:10-22`). A peer can seek immediately to minute 47 of a 2 GiB recording and cryptographically verify every 16 KiB group against the root BLAKE3 hash without downloading minutes 0–46!
2. **Adaptive Bitrate (ABR) Manifests as Graph Objects (`media.manifest/1`):** A signed graph object (under the 64 KiB event cap) lists:
   - Rendition tracks (`codec`, `bitrate_bps`, `width`/`height`, `timescale`, `init_segment_blob: Hash`, ordered `segments: [(start_tick, duration_ticks, segment_blob: Hash, bytes)]`) encoded as **CMAF fragmented MP4 (`fMP4`)** — playable natively in browsers via MSE/HLS (**RFC 8216**, `https://www.rfc-editor.org/rfc/rfc8216.txt`) AND **MPEG-DASH** (`https://dashif.org/`) from ONE identical set of deduplicated content-addressed segments!
   - **Timed Captions (`W3C WebVTT`, `https://www.w3.org/TR/webvtt1/`):** Referenced as sibling `media.captions` graph objects carrying `(lang, kind: "captions"|"subtitles"|"descriptions", vtt_blob: Hash)` inheriting parent read authority (`research-media.md:9,19`).
3. **Peer-Assisted Swarm Streaming:** Wires directly into `#2261` (multi-provider chunk-range retrieval) and `#2262` (partial-holder re-serving under bounded serving `QuotaCap`s) so popular world broadcasts offload egress from the host automatically.

#### B. Live Interactive Audio / Voice (Sub-150 ms Latency Class)

Segment-based HLS/DASH introduces 2–6 seconds of buffering — unusable for interactive voice chat or live multiplayer audio cues.

- **Codec & Framing:** **Opus (RFC 6716**, `https://www.rfc-editor.org/rfc/rfc6716.txt`) at 20 ms frames (6–48 kbps speech, 64–128 kbps stereo music) over unreliable QUIC datagrams (avoiding TCP head-of-line blocking) or **IETF Media over QUIC (`MoQ`)** (`https://datatracker.ietf.org/wg/moq/about/`, `github.com/moq-wg/moq-transport`) layered cleanly over iroh QUIC endpoints (with WebRTC bridge for browser clients lacking WebTransport/MoQ).
- **Topology Scaling (`IDEA-0314`):** Direct peer-to-peer mesh for small groups (`<= 6` active speakers, zero server CPU/egress `[Speculation]`), promoting an eligible member or hosted relay into an encrypted **Selective Forwarding Unit (SFU)** for large rooms (100s of listeners, bounded active-speaker forwarding, per-listener `blob_egress` `QuotaCap`).
- **Optional Archival Recording:** Live sessions requiring persistence record signed epoch checkpoints + CMAF/Opus segments into a `media.manifest/1` object with explicit participant recording-consent disclosure (`research-authority.md:53`).

- **Heavy Use vs Local-First P2P:** Heavy-use hubs cache immutable Bao-verified CMAF segments behind S3/R2/CDN edges, offload popular streams via `#2261`/`#2262` peer swarms, and run SFU voice relays; local-first P2P streams chunked multi-GB media directly from a friend's laptop over `iroh-blobs` verified byte ranges and runs direct P2P Opus voice over iroh QUIC with zero media server!

---

## 7. Cross-Namespace Discovery & Capability-Preserving Graph Search

### 7.1 Verified `main` Baseline & Gaps

Current `main` already contributes two major research chapters and active code in this area:

- **`pkgs/id/book/research/research-discovery-search.md:13-53`:** Establishes the four-vector RRF retrieval oracle, proves that **SQLite FTS5 `bm25(chunks_fts)` leaks private-document existence via global term-frequency/IDF statistics** (`L28`), specifies extraction-generation migration for embeddings (`L42-44`), and requires building an authorized subgraph _before_ running graph layout/degree calculations (`L50`).
- **`pkgs/id/book/research/research-messaging.md:7-16`:** Fixes v1 discovery order (_exact invite → pkarr for known key → subscribed registries_), enforces private-world non-disclosure during browse/search (`L13`), and specifies curator accountability (`IDEA-0253`, `L15`).
- **Active Open Issues:** `#6277` (Discovery/registry/federation core topic; `#10712` and all five child slices `#18465`–`#18469` closed `COMPLETED` `2026-12-02`), `#18519` (Mainline DHT per-world announce/resolve, live successor of `#2263` closed `COMPLETED` `2026-12-02`), `#13583` (derived graph & search visibility per reader profile), `#9109` (Atlas/ID search).

**Two cross-cutting architectural gaps remain:**

1. Unifying **cross-namespace, cross-upstream discovery** (worlds, apps, AND people) across all four decentralized layers without re-introducing a central global directory monopoly.
2. Designing a **concrete multi-profile Capability-Preserving Search Architecture** (spanning local Tantivy/FTS5, sharded multi-tenant hub indexes, and federated cross-registry queries) that makes `#13583` and `IDEA-0227` (_disclosure-identical low-visibility projection_) enforceable in production at TB scale.

### 7.2 Four-Layer Zero-Monopoly Discovery Fabric

| Layer                                                   | Mechanism & Verified Spec                                                                                                                                                                                                                                 | What It Finds                                                                                                           | Trust & Privacy Boundary                                                                                                                  |
| ------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Local Petname Web & Friend Recs**                  | `petnames.jsonl` + signed friend recommendation edges (`IDEA-0384`, ACID `dh_reco_edges_v1`)                                                                                                                                                              | People, private/unlisted worlds, friend-vouched apps                                                                    | Highest trust; 100% local/P2P; zero public disclosure of graph or query                                                                   |
| **2. Mainline DHT + `pkarr`**                           | **BEP 5** (`https://www.bittorrent.org/beps/bep_0005.html`), **BEP 44** (`https://www.bittorrent.org/beps/bep_0044.html`), **`pubky/pkarr`** (`pkarr_readme.md`: Ed25519 self-signed `<= 1,000 B` packets over 10M+ DHT nodes + HTTP relays for browsers) | Dialable addresses & signed metadata for a _known_ world/identity key (`#18519` succeeding closed `#2263`, `IDEA-0380`) | Ephemeral TTL (republish heartbeat); zero registrar monopoly; NEVER publish private worlds (`research-messaging.md:11`)                   |
| **3. `iroh-gossip` Public Topic Swarms**                | **`n0-computer/iroh-gossip`** (`iroh_gossip_readme.md`: HyParView + Plumtree epidemic broadcast trees)                                                                                                                                                    | Real-time discovery/freshness hints on opt-in public topic IDs (e.g., `topic:public-arcade-worlds`)                     | Strictly public/unprivileged hints only — **NEVER private membership-gated payloads** (honoring `federation.md:24` pre-1.0 gate finding!) |
| **4. Opt-In Community Indexers & Federated Registries** | `#6277` signed registry lists (`#10712` closed `2026-12-02`) + `IDEA-0253` curator accountability                                                                                                                                                         | Full-text browse/search across public worlds, apps, and opted-in profiles across namespaces                             | Competing independent curators; union/intersection queries cite each curator's key & inclusion basis; users swap or fork indexers freely  |

### 7.3 Capability-Preserving Graph Search (Zero Authority Leaks)

An index built naively over a shared graph store becomes a **covert authority leak** in three distinct ways:

1. **Post-filter recall distortion:** Top-`k` ANN vector search before authorization drops valid authorized results when unauthorized vectors crowd the top-`k` (`research-discovery-search.md:24`).
2. **Corpus-statistics side channel:** Shared BM25 IDF (`SQLite FTS5`, `https://www.sqlite.org/fts5.html#the_bm25_function`) or shared HNSW neighborhood traversal changes the rank order of _visible_ hits when _hidden_ documents are added or edited (`research-discovery-search.md:28`, `#13583`).
3. **Query-exfiltration leak:** Sending a user's private search query (or embedding vector) to a remote public indexer reveals private intent.

#### Concrete Three-Profile Search Architecture (`Tantivy` + `FTS5` + Partitioned Vectors)

1. **Profile A — Personal / Local-First Index (Strict Zero-Leak by Construction):**
   - Each user's node maintains a local **Tantivy** (`github.com/quickwit-oss/tantivy`, Rust Lucene-class inverted index supporting faceted, prefix, phrase, and structured field queries) or **SQLite FTS5** index built strictly over the user's own authorized writer-set projection (`IDEA-0008`).
   - Because ZERO unauthorized objects enter the local index, BM25 IDF, document counts, autocomplete suggestions, and vector neighbors are **mathematically disclosure-identical** (`IDEA-0227`) with respect to every inaccessible subgraph!
2. **Profile B — Multi-Tenant Community Hub (Capability-Partitioned Indexes + Current-Epoch Post-Verify):**
   - Never index `public` and private `world:<id>` / `group:<id>` objects into one shared BM25/HNSW shard! Physically partition Tantivy segments and vector indexes by **visibility scope** (`public`, per-world `world:<id>:members`, per-group `group:<id>`).
   - A caller's search fans out ONLY across the scope partitions their current capability token authorizes (bounded by `QuotaCap.query_rows_per_sec`, Section 4), fuses results via deterministic **Reciprocal Rank Fusion (RRF)** with stable source-ID tie-breaking (`research-discovery-search.md:11,24`), and re-verifies current revocation epoch on every returned object ID before emitting hits.
   - Budget-capped searches return `incomplete_due_to_budget = true` without ever disclosing how many unauthorized rows were skipped (`IDEA-0227`).
3. **Profile C — Federated Cross-Namespace Search (`search.remote` Capability):**
   - Queries across external upstreams/community indexers require an explicit `search.remote(allowed_indexers)` capability — private local-only searches NEVER leave the user's machine.
   - Remote indexers return signed search hits carrying `(object_uri, content_hash, curator_key, registry_seq, snippet)`; the local client re-verifies signatures and read authority before opening any target object.

- **Heavy Use vs Local-First P2P:** Heavy-use hubs scale TB-class search horizontally via scope-partitioned Tantivy + generation-versioned vector shards (`research-discovery-search.md:42-44`) bounded by `QuotaCap` fan-out limits; local-first P2P delivers instant offline full-text + structured graph search over the user's local Tantivy/FTS5 index plus direct `pkarr`/DHT and friend-recommendation discovery with zero central search engine!

---

## 8. Whole-World Backup, Restore & Hub Disaster Recovery

### 8.1 Verified `main` Baseline & Gaps

Building directly on landed `pkgs/id/book/operations/backup-and-restore.md` (updated via PR `#18441`), `pkgs/id/crates/id-worlds/src/host_drill.rs` (`#13744` slice 1), and `pkgs/id/crates/id-core/src/idbundle.rs` (`IDBUNDLE/1`):

- **What ships today:** `id world journal check/backup` (single journal, no restore verb), `id host export/import` (single live hosted world into signed `.idworld`/`.idexport`, atomic verify-before-write), `id host snapshots` (scheduled `.idexport` sets with `--every`/`--keep`/`--max-age`), and `id host drill` (`host_drill.rs:246`, one-shot scratch restore + replay fingerprint diff appending to `.drills.jsonl` with parent-directory `fsync` durability at `L214-244`).
- **Explicitly documented gaps on `main`:**
  1. **No whole-node backup or restore CLI verb (`backup-and-restore.md:3,52,77`, `IDEA-0185`):** Operators must manually stop `id serve` and `cp -a` `.iroh-store/`, `.iroh-key`, `groups.jsonl`, `events/`, `.iroh-meta/registry.json`, `.id-worlds/`, `.id-keyset*.jsonl`, `.iroh-allowed`, plus out-of-directory `directory.jsonl` and gallery files.
  2. **`IDBUNDLE/1` (`idbundle.rs:58-172`) is non-streaming JSON:** Storing raw `bytes: Vec<u8>` inside one in-memory `serde_json` struct inflates binary payloads 3–4× and OOMs on multi-GB worlds; it also lacks graph causal-cut manifests, Track B blob references, journal checkpoints, and provenance receipts.
  3. **Restore drills block on live worlds and lack scheduling/alarming (`backup-and-restore.md:135,139`, `IDEA-0168`, `#13744`):** Today `id host drill` fails on a running world due to the journal lock, and missing-success alarms + cross-host adoption remain follow-ons (note open PR `#18448` adding `id host drill-status` for `#13744` slice 2!).
  4. **Hosted edition has export (`GET /v1/export`) with NO restore route (`backup-and-restore.md:143`)**, and multi-TB hub DR / split-brain failover (`IDEA-0036`, `#7572`–`#7574`) has no unified PITR runbook.

### 8.2 Portable Whole-World Export/Import (`IDBUNDLE/2` Streaming Archive) & Whole-Node CLI

#### `IDBUNDLE/2` Binary Streaming Format (IPLD CARv2 Lineage)

Inspired by **IPLD CARv2** (`https://ipld.io/specs/transport/car/carv2/`: fixed header + streaming length-prefixed content-addressed data payload + trailing sorted random-access offset index `0x0400`/`0x0401`) and optionally wrappable inside **RFC 8493 BagIt** (`https://www.rfc-editor.org/rfc/rfc8493.txt`, `IDEA-0118`) with SHA-256/512 outer fixity manifests:

```text
+---------------------------------------------------------------------------+
| 1. Fixed Header (64 B): magic="IDB2", version=2, flags (zstd|plain|enc),  |
|    data_offset, data_len, index_offset, index_len, manifest_blake3        |
+---------------------------------------------------------------------------+
| 2. Streaming Content-Addressed Block Payload (O(1) RAM write & read):     |
|    [u32 varint len | u8 block_kind | 32B blake3 | raw bytes] ...          |
|    Block kinds:                                                           |
|      0x01 = Causal-Cut World Manifest (world_id, frontier_heads,          |
|             schema_hashes, lens_hashes, program_bundle_refs, B19 receipts)|
|      0x02 = Signed Graph Event / Track B Journal Entry                    |
|      0x03 = ProgramSnapshot (IDWS v2 checkpoint)                          |
|      0x04 = Installed Signed Program Bundle (.idpb + compiler digest)     |
|      0x05 = Track B Media/Asset Blob Chunk (or Bao outboard tree)         |
|      0x06 = Detached Ed25519 Signature / Provenance Receipt               |
+---------------------------------------------------------------------------+
| 3. Trailing Sorted BLAKE3 -> FileOffset Index (O(log N) random seek)      |
+---------------------------------------------------------------------------+
| 4. Signed Archive Footer (Ed25519 sig over header + index + causal cut)   |
+---------------------------------------------------------------------------+
```

**Portability Across All 4 Track H Hosting Shapes (`IDEA-0071`, `IDEA-0455`):**
Because `IDBUNDLE/2` captures one self-consistent **causal-cut snapshot** (`IDEA-0181`) of graph subgraph + journals + checkpoints + referenced blobs + signed `.idpb` programs + schema lenses + B19 provenance receipts, the exact same `.idb2` archive migrates cleanly in EVERY direction without rewriting the app:

- **Local laptop ↔ Friend-ticket host:** Export via `id world export <world> out.idb2` (or stream directly over `iroh-blobs` verified ranges!) and import on a friend's machine.
- **Local/Friend ↔ Community Hub ↔ Large Central Cluster / Hosted Worker:** Add `POST /v1/import` to the hosted Worker (`backup-and-restore.md:143`) consuming `IDBUNDLE/2` with atomic staging + jurisdictional fence verification (`#3899`, `IDEA-0050`), eliminating vendor lock-in permanently!

#### Online Whole-Node Backup & Restore (`id backup` / `id restore`, `IDEA-0185`)

Close `backup-and-restore.md:3`'s gap by introducing `id backup <OUT.idnode>` and `id restore <IN.idnode> --target <DATA_DIR>`:

- **Online Consistent Capture (Zero Downtime):** Uses `redb` read-transaction snapshots (for `events.redb` and `.iroh-store/` metadata), SQLite `VACUUM INTO` / online backup API (where SQLite backends are active), and immutable append-only prefix copy up to the recorded `seq` for `.id-worlds/*` journals — eliminating the unsafe "stop `id serve` and `cp -a`" requirement while deliberately excluding `.iroh-serve.lock` and derivable compile caches!
- **Key Custody Separation:** Prompts/requires explicit `--include-keys-encrypted` (Argon2id + AEAD passphrase or hardware wrap) so keys are NEVER written plaintext into casual backups.

### 8.3 Hub Disaster Recovery: Multi-TB PITR, Continuous Drills & Split-Brain Prevention

#### 1. Store-Specific Point-in-Time Recovery (PITR) Across Track B Plural Backends

| Backing Store Backend                                              | PITR Mechanism                                                                                     | Verified Caveat & Integrity Check                                                                                                                                                                                                |
| ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **SQLite / LibSQL Spokes & Small Hubs**                            | **Litestream** (`github.com/benbjohnson/litestream`) continuous WAL replication to S3/R2           | **Verified caveat (`litestream_readme.md:38-49`):** Litestream creates an internal `_litestream_lock` table mutating raw DB bytes; restore drills MUST compare _logical graph/journal digests_, NEVER raw SQLite file checksums! |
| **PostgreSQL Medium/Large Hubs**                                   | Base snapshots + continuous WAL archiving (`pgBackRest`/Barman) with target LSN/timestamp PITR     | Verify recovered frontier against signed world journal heads; discard uncommitted partial transactions past last signed causal cut                                                                                               |
| **Redpanda / NATS JetStream Event Spines (`IDEA-0443`, `#10215`)** | Redpanda Tiered Storage (immutable S3 log segments) / JetStream stream mirrors & snapshots         | Reconstruct derived projections from immutable event spine + S3/Parquet cold archives (`IDEA-0444`)                                                                                                                              |
| **Track B Blobs (S3/R2/Local `iroh-blobs`)**                       | Content-addressed immutable objects + cross-region object replication + Bao integrity verification | Never delete unreferenced blobs until post-DR grace window (`GC_GRACE_MS = 30d`, `media.rs:51`) + verified causal cut (`IDEA-0181`)                                                                                              |

#### 2. Proposed RPO / RTO Targets Across Track H Hosting Shapes `[Speculation]`

_(The following numeric targets are proposed operational SLOs, not measured production evidence — tagged `[Speculation]`.)_

| Track H Hosting Shape                       | Target RPO `[Speculation]`                                       | Target RTO `[Speculation]`           | Primary Recovery Mechanism                                               |
| ------------------------------------------- | ---------------------------------------------------------------- | ------------------------------------ | ------------------------------------------------------------------------ |
| **1. Local Machine Server**                 | Last manual/scheduled snapshot (e.g., `<= 24h`) + live peer sync | `< 5 min` (local SSD)                | `id backup` / `id restore` + `IDBUNDLE/2` external drive / peer re-sync  |
| **2. Friend via Iroh Ticket (`IDEA-0455`)** | `<= 1 min` (replicated signed journal on >= 2 friends' devices)  | `< 2 min`                            | Either peer promotes local signed journal copy into host role            |
| **3. Community Hub**                        | `<= 1 min` (Litestream/Postgres WAL + S3)                        | `< 30 min`                           | Automated PITR restore + verified `id host drill` before opening traffic |
| **4. Large Central Deployment**             | `<= 5 s` (synchronous standby / replicated Redpanda + S3 WAL)    | `< 5 min` (automated epoch failover) | Spill v2 (`#7572`) lease-epoch failover + read-replica promotion         |

#### 3. Extending `#13744` (`host_drill.rs`) to Continuous Live Restore Drills

1. **Non-Blocking Live-World Drill:** Instead of failing when a world is live (`backup-and-restore.md:135`), `id host drill` requests a read-consistent causal-cut prefix snapshot over the host control socket (copying up to `committed_seq` + latest checkpoint without blocking live appends!), restores into an isolated scratch host, and verifies exact replay parity at `committed_seq`.
2. **Scheduled Cadence & Missing-Success Alarm (`IDEA-0168`, open PR `#18448`):** Run drills on a configured schedule (`--drill-every 24h`), expose `id host drill-status` returning non-zero / Prometheus alert when `now - last_pass_at > max_drill_age` for any hosted world, and run weekly **cross-host cold-metal drills** restoring into a fresh VM/container with zero shared disks to catch missing keys, missing `.idpb` modules, or unbacked-up external blobs!

#### 4. Split-Brain Prevention on Failover (`IDEA-0036`, `#7572`–`#7574`)

Grounded directly in **Martin Kleppmann's Monotonic Fencing Tokens** (`https://martin.kleppmann.com/2016/02/08/how-to-do-distributed-locking.html`):

- Every world write-lease grant (`Spill v2` `#7572`) issues a strictly increasing **`lease_epoch: u64`** signed by the pool consensus / control plane.
- **Storage-Enforced Fencing:** Every append to the backing journal/store port MUST carry `lease_epoch`; the store atomically rejects any append where `append.lease_epoch < store.highest_seen_epoch` (returning `StaleLeaseEpoch`), permanently fencing zombie primaries that wake up after a network partition or long GC pause!
- **Never Parallel Writers (`IDEA-0036`):** Read replicas (`#7573`) serve strictly from verified signed watermarks; failover promotes at most ONE holder at `epoch + 1` after confirming durable quorum persistence of `epoch`'s committed tail.

---

## 9. Observability for World Authors

### 9.1 Verified `main` Baseline & Gaps

`pkgs/id/crates/id-worlds/src/world_owner_report.rs:1-150` (`#11774`, `#6308`) establishes an outstanding engineering standard for privacy-preserving observability:

- Streams one world journal in bounded memory (`ReportLimits::max_participants`).
- Wraps every metric in `Measured<T>` (`Known(T)` vs `Unavailable(UnavailableReason)`), guaranteeing **`null + reason` is NEVER faked as `0`**.
- Tracks `available_since` timestamps across older journal versions (`JOURNAL_VERSION_JOIN_TIMES = 12`) so partial windows stay honestly marked incomplete.
- Complemented by `IDEA-0067` (diagnostic envelope allowlist: operation category, capability class, app version, outcome, evidence source, interval — zero PII/payloads/bearer grants) and `IDEA-0127` (four golden signals at three boundaries without identity/hash/path metric labels).

**What world authors STILL cannot see today (`#6282` Creator Tooling & Insight):**

1. **Why joiners bounced during capability pre-flight (`IDEA-0447`):** An author shipping a world with optional `fs.world_user` and required `http.fetch` has zero visibility into what percentage of terminal or browser users couldn't enter or declined optional features.
2. **Platform & specialization usage distribution:** Authors cannot tell whether 80% of players use the portable semantic surface vs an HTML/WASM or Kitty-companion specialization.
3. **Cost attribution across all 6 `QuotaCap` vectors:** Authors see guest call counts (volatile live snapshot only, `world_owner_report.rs:30`) but lack historical fuel, host-provider work units (`IDEA-0412`), storage breakdown (graph vs blobs vs snapshots), and blob/relay egress attribution per app version.

### 9.2 Privacy-Preserving Author Telemetry Contract (`OwnerReport` v2)

Guided by **OpenTelemetry Specification & Sensitive-Data Handling** (`https://opentelemetry.io/docs/specs/otel/`, `https://opentelemetry.io/docs/security/handling-sensitive-data/`) and **IETF Privacy Preserving Measurement (PPM) — DAP (`draft-ietf-ppm-dap`) & VDAF Prio3 (`draft-irtf-cfrg-vdaf`)**:

#### Five Bounded Author-Facing Signal Surfaces

| Signal Surface                                        | Exact Allowlisted Fields                                                                                                                                                                                                      | Explicitly Forbidden Fields                                                                                                                 | Privacy Enforcement                                                                                                                           |
| ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Active & Historical Sessions**                   | Concurrent count, joins/leaves per bucket, coarse platform family (`web-wasm`, `html-native`, `tui`, `gemini`, `android`, `desktop`), granted capability tier (`minimal`, `standard`, `specialized`)                          | Raw peer IDs (unless world role explicitly requires public roster), IP addresses, user-agent strings, petnames, cross-world correlation IDs | k-anonymity cell suppression (`k >= 10` on public hosted hubs `[Speculation]`, small cells folded into `other`)                               |
| **2. Capability Pre-Flight Shortfalls (`IDEA-0447`)** | Coarse histogram of `(outcome: accepted                                                                                                                                                                                       | missing_required                                                                                                                            | declined_optional, cap_name, platform_family)`                                                                                                | Specific caller identity, client device fingerprint, denied local filesystem paths | Emitted ONLY when client permits `telemetry.preflight_coarse` (opt-outable; zero silent beacon!) |
| **3. Specialization Usage Distribution**              | Counts of active sessions by declared specialization ID (`portable_core`, `html_canvas`, `kitty_companion`, `per_app_fs`) + fallback trigger rate                                                                             | Screen resolution fingerprinting, installed font/plugin lists                                                                               | Coarse declared enum labels only (bounded cardinality <= 32 per world)                                                                        |
| **4. Resource & Cost Attribution**                    | Per-`app_version` / per-world sums & p95 of: Wasmtime guest fuel (`IDEA-0046`), host provider units (`IDEA-0412`), storage bytes (`graph`, `blobs`, `snapshots`), blob/relay egress bytes, `QuotaCap` throttle/refusal counts | Individual user billing details or unrelated sibling worlds                                                                                 | Computed directly from host `QuotaCap` ledger & storage inventory; `Measured<T>` marks unmeasured dimensions `Unavailable`                    |
| **5. Latency & Error SLOs (`IDEA-0127`)**             | Four golden signals (latency p50/p95/p99, traffic, typed error/trap class, saturation) for tick execution, first usable view, sync frontier lag, and restore drills                                                           | Stack traces containing user input payloads, raw graph query strings, private object hashes                                                 | OTLP metric export uses strictly reviewed low-cardinality enums; opt-in local trace correlation stays on-device (`research-operations.md:56`) |

#### Cryptographic & Capability Privacy Boundary

1. **Privacy-Gated Telemetry Capability:** Telemetry collection itself is governed by user privacy capabilities (`telemetry.none` [strict default for private/anonymous browsing] vs `telemetry.coarse_session` [anonymous aggregate counters within the joined world only]). **Zero silent cross-world tracking** — a world author can NEVER link a user's session in World A to World B via telemetry.
2. **Optional Split-Trust Ecosystem Aggregation (IETF PPM DAP / Prio3):** When an operator or platform maintainer wants cross-hub ecosystem telemetry (e.g., _"what fraction of all ID clients still need deprecated `Ui.roc` v1 widgets?"_ — directly feeding Section 10's UseCounters!), clients submit secret-shared **VDAF Prio3** (`draft-irtf-cfrg-vdaf`) histograms through **IETF DAP** (`draft-ietf-ppm-dap`) split across two non-colluding aggregators (Leader + Helper). Neither aggregator learns any individual user's platform or world history; only the aggregate sum (verified zero-knowledge valid!) is released!

- **Heavy Use vs Local-First P2P:** Heavy-use hubs export low-cardinality OTLP metrics to operator Prometheus/Grafana and serve k-anonymized `OwnerReport` v2 dashboards to world authors; local-first P2P computes `OwnerReport` v2 100% locally in-process (`id world report --json` / web & TUI inspector) straight from the local journal + live `WorldHub` counters with zero external telemetry collector!

---

## 10. Component, Capability & Platform Deprecation Policy Without Stranding Worlds

### 10.1 Verified `main` Baseline & Gaps

Current `main` defines:

- Provider declaration lifecycle (`IDEA-0004`: `filed -> admitted -> live -> suspended/superseded/stale -> tombstoned`).
- Old-bytes import contract (`IDEA-0175`: identify profile before interpreting, retain original bytes, store upgraded views strictly as explicit derivatives).
- Compiler/platform digest recording (`IDEA-0269`) and ABI version negotiation (`IDEA-0342`, `research-developer.md:36`).
- Import-free Plaza v1 / `roc-web-wasm` Wasm modules (`PROJECT.md` §1) and escape-free `WorldSurface::Semantic::text_projection()`.

**The critical long-horizon gap (`PROMPT.md` §0's 5-year horizon):** What happens when a user opens a saved 2026 world in 2031 after UI components, capability names, purity definitions, or platform front-ends have evolved across multiple breaking cycles? Without a formal deprecation and archival contract, incremental platform cleanup inevitably strands old worlds!

### 10.2 Formal 5-Stage Deprecation Lifecycle

Synthesizing **Rust's Edition & API Evolution Model** (`https://rust-lang.github.io/rfcs/1105-api-evolution.html`, `https://doc.rust-lang.org/edition-guide/editions/index.html`), **SemVer 2.0.0** (`https://semver.org/`), **HTTP `Deprecation` (RFC 9745)** (`https://www.rfc-editor.org/rfc/rfc9745.txt`) & **`Sunset` (RFC 8594)** (`https://www.rfc-editor.org/rfc/rfc8594.txt`), and **W3C TAG Web Platform Design Principles / Chromium Blink Deprecation** (`https://www.w3.org/TR/design-principles/`, `https://www.chromium.org/blink/launching-features/`), every `Ui.roc` component, capability name, purity level, and platform front-end moves through **five explicit lifecycle states**:

| Stage                       | Visibility & Authoring                                                                                           | Runtime Execution                                                                                                            | Machine-Readable Signal                                                                                                                                                         | Minimum Soak Window `[Speculation]`                                                                                                           |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. `experimental`**       | Opt-in flag (`x-*` prefix); excluded from stable conformance promises                                            | Runs only on hosts opting into experimental feature set; pre-flight tags session `experimental`                              | `stability = "experimental"` in registry/manifest                                                                                                                               | Until >= 2 platforms + conformance tests pass                                                                                                 |
| **2. `stable`**             | First-class in docs, templates, and conformance kit                                                              | Guaranteed backward-compatible across all minor releases within its edition                                                  | `stability = "stable"`, `introduced_in = "<ver>"`                                                                                                                               | Indefinite while healthy                                                                                                                      |
| **3. `deprecated`**         | Allowed for existing apps; linted on `id world dev` / `id world doctor` with exact replacement & migration guide | **100% functional; zero breakage** for existing worlds                                                                       | **RFC 9745 `Deprecation: @<unix_ts>`** + **RFC 8594 `Sunset: <http_date>`** + `Link: <migration_url>; rel="deprecation"` (in HTTP, pre-flight JSON, and `app.toml` diagnostics) | **>= 12 months** (components/caps) / **>= 24 months** (platform ABIs) AND UseCounter below threshold                                          |
| **4. `frozen-compat-shim`** | **Disallowed for new apps** targeting the newest edition; removed from default authoring templates               | **Still runnable indefinitely** via content-addressed compatibility shim / declarative lowering fallback!                    | `stability = "frozen_compat"`, `shim_hash = "<blake3>"`, pre-flight badge: _"Runs via compatibility shim"_                                                                      | **Indefinite (5+ years)** — never deleted for safe surfaces!                                                                                  |
| **5. `retired`**            | Rejected for new apps                                                                                            | **Active execution refused** with deterministic `capability_retired` error; **read-only archival replay remains available!** | Signed Security Advisory ID + `retired_at` + archival-mode fallback flag                                                                                                        | **ONLY reachable for unmitigable security/safety flaws** (broken crypto, unsafe OS primitive, legal hazard) — NEVER merely for code tidiness! |

### 10.3 The 5-Year No-Stranded-World Guarantee (Four Concrete Mechanisms)

1. **Content-Addressed Historical Platform & Shim Preservation (Rust Edition Model):**
   - Just as `rustc` compiles Edition 2015 crates seamlessly alongside Edition 2024 crates by lowering old surface syntax onto a shared core IR, ID separates **authoring editions** (`id-edition = "2026"` vs `"2030"`) from the minimal core execution substrate (import-free WebAssembly + `WorldSurface::Semantic` + Track B graph).
   - Every `frozen-compat-shim` is packaged as a tiny, deterministic, pure Wasm/Rust translation shim addressed by BLAKE3 `shim_hash` and archived in both the platform release bundle and `IDBUNDLE/2` exports. A host opening a 5-year-old world inspects its `app.toml` edition & ABI tag (`IDEA-0342`), loads the matching content-addressed shim, and executes the immutable guest Wasm without recompiling 5-year-old Roc source!
2. **Declarative Component Fallback Lowering Tables:**
   - No `Ui.roc` component may enter `deprecated` without shipping a pure, conformance-tested **fallback lowering rule** translating the old component node into successor `stable` primitives (e.g., `legacy-grid-v1 -> table`, `legacy-ticker -> status-bar`).
   - Consequently, a brand-new platform written in 2031 (say, a new XR shell or hardware terminal) only has to implement the _current_ stable `Ui.roc` core vocabulary — the shared `id-render` compat preprocessor automatically lowers 2026 component trees onto the 2031 vocabulary!
3. **Automated Static Lints, UseCounters & Pre-Flight Transparency:**
   - `id world doctor` and `id world dev` statically scan `app.toml`, `Ui.roc` emitters, and capability declarations against the signed deprecation registry, reporting exact `sunset_date`, replacement symbol, and automated codemod/lens links.
   - Pre-flight negotiation (`IDEA-0447`) cleanly separates **Green** (_native stable_), **Amber** (_runs via `frozen-compat-shim`, zero breakage_), and **Red** (_requires `retired` security-flawed capability → offer offline read-only archival inspection_).
   - Hosted hubs aggregate privacy-preserving **UseCounters** (Section 9, Chromium Blink lineage) showing what fraction of active worlds still depend on a `deprecated` item before advancing it to `frozen-compat-shim`.
4. **Offline Archival Replay Guarantee (`IDEA-0175`):**
   - Even if an external platform front-end (e.g., an abandoned mobile OS or legacy network protocol) is retired, every saved world's `IDBUNDLE/2` archive holds its immutable signed journal, content-addressed Wasm guest, shim digest, and `WorldSurface::Semantic::text_projection()` — guaranteeing that any standard `id` binary (even 5–10 years later, completely offline) can verify, inspect, replay, and export the world's complete history without stranding a single byte!

- **Heavy Use vs Local-First P2P:** Heavy-use hubs track edition/deprecation UseCounters across thousands of hosted worlds, emit RFC 9745/8594 wire headers, and serve verified `frozen-compat-shim` artifacts from content-addressed caches; local-first P2P worlds bundle their immutable guest Wasm + shim hashes inside `IDBUNDLE/2` so two friends can open a 5-year-old saved world offline on a fresh machine with zero central shim server!

---

## Verification & Primary Source Index

All internal sources were inspected read-only via `gh api` against `developing-today/code` `main` on `2026-12-02`; all external URLs and GitHub repositories below were verified live (`HTTP 200` / `gh api`) on `2026-12-02` unless explicitly marked `[Bibliographic reference; full text not fetched on VM]`.

### Verified Internal Repository Sources (`developing-today/code` `main`)

- `doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md` (PR `#18435`)
- `pkgs/id/book/research/idea-inventory.toml` (`457` entries `IDEA-0001..IDEA-0457`, PR `#18442`) & `research-idea-inventory.md`
- `pkgs/id/book/research/{research-media.md,research-discovery-search.md,research-operations.md,research-economy.md,research-authority.md,research-clients.md,research-measurement.md,research-developer.md,research-messaging.md,federation.md,lifecycle.md,releases.md}`
- `pkgs/id/book/operations/backup-and-restore.md` (PR `#18441`)
- `pkgs/id/crates/id-store/src/media.rs` (lines 1–250, 400–520 — verifies `IDEA-0068` cumulative ceiling fix at L456–484)
- `pkgs/id/crates/id-render/src/lower_semantic.rs` (lines 1–650 — verifies WCAG/i18n/BiDi/audio gaps at L246, L249–254, L393, L571)
- `pkgs/id/crates/id-worlds/src/{host_drill.rs,world_dev.rs,world_owner_report.rs,program_update.rs}` & `pkgs/id/crates/id-worlds/src/world/upgrade.rs`
- `pkgs/id/crates/id-core/src/{idbundle.rs,petname.rs}`, `pkgs/id/crates/id-caps/src/account_quota.rs`, `pkgs/id/crates/id-directory/src/recovery.rs`, `pkgs/id/crates/id-cli/src/match_audit.rs`

### Verified External Standards, RFCs, Specs & Open-Source Repositories

1. **Testing & Simulation:** `apple/foundationdb` (`documentation/sphinx/source/testing.rst` — Flow Simulation, ~10× virtual time, swizzle-clogging); `tokio-rs/turmoil` (`turmoil-net`, `turmoil-fs`, `turmoil-io-uring`); Antithesis Docs (`https://antithesis.com/docs/`); Mozilla `rr` (`rr-debugger/rr`).
2. **Schema Evolution:** Ink & Switch Project Cambria (`https://www.inkandswitch.com/cambria/`, `inkandswitch/cambria-project`); Martin Fowler, _Parallel Change_ (`https://martinfowler.com/bliki/ParallelChange.html`).
3. **Identity, Naming & Crypto Recovery:** IETF KERI Draft (`https://datatracker.ietf.org/doc/html/draft-ssmith-keri`, `WebOfTrust/ietf-keri`); IRTF RFC 9591 FROST (`https://www.rfc-editor.org/rfc/rfc9591.txt`, `FROST(Ed25519, SHA-512)`); Marc Stiegler, _Introduction to Petname Systems_ (`http://www.skyhunter.com/marcs/petnames/IntroPetNames.html`); Unicode UTS #39 Security Mechanisms (`https://www.unicode.org/reports/tr39/`); Adi Shamir (1979), _How to share a secret_, Commun. ACM 22(11), 612–613 `[Bibliographic reference; full text not fetched on VM]`.
4. **Abuse, Quotas & Moderation:** ATProto Ozone (`bluesky-social/ozone`, `bluesky-social/atproto/lexicons/com/atproto/label/defs.json`, `https://docs.bsky.app/docs/advanced-guides/moderation`); Norman Hardy (1985), _The KeyKOS Architecture_, ACM SIGOPS OSR 19(4), 8–25 `[Bibliographic reference; full text not fetched on VM]`; Pavel Curtis (1992), _Mudding: Social Phenomena in Text-Based Virtual Realities_, DIAC `[Bibliographic reference; full text not fetched on VM]`; Banga/Druschel/Mogul (OSDI 1999) & Ghodsi et al. (NSDI 2011) (cited in `research-economy.md`).
5. **Accessibility & i18n/RTL:** W3C WCAG 2.2 (`https://www.w3.org/TR/WCAG22/`); W3C WAI-ARIA 1.2 (`https://www.w3.org/TR/wai-aria-1.2/`); W3C ARIA APG (`https://www.w3.org/WAI/ARIA/apg/`); Unicode UAX #9 BiDi (`https://www.unicode.org/reports/tr9/`), UAX #11 East Asian Width (`https://www.unicode.org/reports/tr11/`), UAX #29 Text Segmentation (`https://www.unicode.org/reports/tr29/`), UTS #35 LDML (`https://www.unicode.org/reports/tr35/`); Project Fluent (`projectfluent/fluent`); Unicode MessageFormat WG (`unicode-org/message-format-wg`).
6. **Audio & Streaming Media:** W3C Web Audio API 1.1 (`https://www.w3.org/TR/webaudio/`); W3C WebVTT (`https://www.w3.org/TR/webvtt1/`); RFC 8216 HLS (`https://www.rfc-editor.org/rfc/rfc8216.txt`); DASH-IF (`https://dashif.org/`); RFC 6716 Opus (`https://www.rfc-editor.org/rfc/rfc6716.txt`); IETF MoQ WG (`https://datatracker.ietf.org/wg/moq/about/`, `moq-wg/moq-transport`); `oconnor663/bao` & `n0-computer/bao-tree`.
7. **Discovery & Search:** BitTorrent BEP 5 (`https://www.bittorrent.org/beps/bep_0005.html`) & BEP 44 (`https://www.bittorrent.org/beps/bep_0044.html`); `pubky/pkarr`; `n0-computer/iroh-gossip` (HyParView + PlumTree); `quickwit-oss/tantivy`; SQLite FTS5 (`https://www.sqlite.org/fts5.html`).
8. **Backup, Restore & DR:** IPLD CARv2 (`https://ipld.io/specs/transport/car/carv2/`); RFC 8493 BagIt (`https://www.rfc-editor.org/rfc/rfc8493.txt`); `benbjohnson/litestream`; Martin Kleppmann, _How to do distributed locking_ (`https://martin.kleppmann.com/2016/02/08/how-to-do-distributed-locking.html`).
9. **Observability:** OpenTelemetry Spec (`https://opentelemetry.io/docs/specs/otel/`) & Sensitive Data Handling (`https://opentelemetry.io/docs/security/handling-sensitive-data/`); IETF PPM WG (`https://datatracker.ietf.org/wg/ppm/about/`), DAP (`https://datatracker.ietf.org/doc/draft-ietf-ppm-dap/`), IRTF VDAF (`https://datatracker.ietf.org/doc/draft-irtf-cfrg-vdaf/`).
10. **Deprecation & Compatibility:** RFC 9745 Deprecation HTTP Header (`https://www.rfc-editor.org/rfc/rfc9745.txt`); RFC 8594 Sunset HTTP Header (`https://www.rfc-editor.org/rfc/rfc8594.txt`); Rust RFC 1105 API Evolution (`https://rust-lang.github.io/rfcs/1105-api-evolution.html`) & Rust Editions Guide (`https://doc.rust-lang.org/edition-guide/editions/index.html`); SemVer 2.0.0 (`https://semver.org/`); W3C TAG Web Platform Design Principles (`https://www.w3.org/TR/design-principles/`); Chromium Blink Launching/Deprecation (`https://www.chromium.org/blink/launching-features/`).

---

## Ideas for the inventory

### Updates to Existing Phase 0 Entries (`IDEA-0001..0457`)

Phase 2 aggregation should update these existing entries **in place** (do NOT create duplicate entries):

| Existing ID                                                     | Current Status                                                                                                         | Recommended Phase 2 Update                                                                                                                                                                                                                                                     | Track I Section |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------- |
| `IDEA-0068`                                                     | `recorded` (_Fix cumulative media stream bound_)                                                                       | **Mark `landed` (or verify closure):** Confirmed ALREADY FIXED on `main` at `pkgs/id/crates/id-store/src/media.rs:417-484` (`self.ceiling` checked via `checked_add` before extending `self.buffered` or decrementing credit).                                                 | §6.1            |
| `IDEA-0456`                                                     | `inferred` (_Time-travel debugging from journals_)                                                                     | Upgrade status to `recorded`; link Track I §1.3 architecture (adaptive checkpoint stride, `step_backward`/`scrub`/`diff`/ephemeral `fork`, and explicit boundary separating developer debugging from `match_audit.rs` attestation); link `IDEA-TI-03`.                         | §1.3            |
| `IDEA-0004`                                                     | `recorded` (_Provider registry and declaration lifecycle_)                                                             | Cross-link Track I §10.2 formal 5-stage deprecation lifecycle (`experimental -> stable -> deprecated -> frozen-compat-shim -> retired`) and RFC 9745/8594 signals so provider retirement never strands 5-year-old worlds.                                                      | §10.2           |
| `IDEA-0009`                                                     | `recorded` (_Namespace resolution contract_)                                                                           | Extend with Track I §3.2–3.3: Jini-leased public bindings, multi-upstream priority chains, and client-side anti-silent-hijacking target-flip audit diffing (`IDEA-TI-06`, `IDEA-TI-07`).                                                                                       | §3.2–3.3        |
| `IDEA-0024` & `IDEA-0076`                                       | `recorded` (_Speech capabilities family_ & _Plain audio-out provider_)                                                 | Ground both inside the unified declarative `Ui.roc` audio vocabulary (`audio-cue`, `music-score`, `ambient-loop`, `spatial-source`, `speech-utterance`) and per-platform degradation matrix (`IDEA-TI-13`).                                                                    | §6.2            |
| `IDEA-0033`                                                     | `recorded` (_Adapter certification fixture pack_)                                                                      | Cross-link Track I §1.2 (`id world test-matrix` app/platform conformance harness) and §1.4 (`id-sim` deterministic simulation oracle).                                                                                                                                         | §1.2, §1.4      |
| `IDEA-0036`                                                     | `open-issue` (`#7572`–`#7574`, _Spill v2 failover_)                                                                    | Explicitly bind storage-enforced monotonic `lease_epoch` fencing tokens (Kleppmann lineage) and continuous failover DR drills (`IDEA-TI-19`).                                                                                                                                  | §8.3            |
| `IDEA-0040` & `IDEA-0382`                                       | `recorded` / `open-issue` (`#6277`, `#18519` (`#10712` + `#18465`–`#18469` & `#2263` closed `COMPLETED` `2026-12-02`)) | Link Track I §7.2 four-layer zero-monopoly discovery fabric (petnames + Mainline DHT/`pkarr` + public-only `iroh-gossip` + competing curated registries) and §7.3 capability-partitioned search (`IDEA-TI-16`, `IDEA-TI-17`).                                                  | §7.2–7.3        |
| `IDEA-0046`, `IDEA-0249`, `IDEA-0412`                           | `recorded` (_Metered fuel lifecycle_, _Aggregate per-account hub quota_, _Versioned host metering schedule_)           | Unify under first-class 6-vector attenuatable, Jini-leased `QuotaCap` tokens propagated across async host effects and DRF hub scheduling (`IDEA-TI-09`).                                                                                                                       | §4.3            |
| `IDEA-0053` & `IDEA-0055`                                       | `open-issue` (`#5685`, `#5893`, _DoS suite & tiered CI_)                                                               | Extend `#5685` scenario catalogue with zip/archive/graph-query bombs, async payer evasion, and nightly `id-sim` Byzantine/swizzle-clogging tiers (`IDEA-TI-02`).                                                                                                               | §1.4, §4.2      |
| `IDEA-0115`, `IDEA-0148`, `IDEA-0175`, `IDEA-0196`, `IDEA-0243` | `recorded` (_Upgrade/downgrade, read-projection migration, old-bytes, `#7970`, schema registry_)                       | Synthesize via Track I §2.2–2.3 Cambria bidirectional lens graphs for v1↔v2 P2P coexistence + throttled TB expand-contract background migration (`IDEA-TI-04`, `IDEA-TI-05`).                                                                                                  | §2.2–2.3        |
| `IDEA-0120`, `IDEA-0132`, `IDEA-0137`, `IDEA-0146`              | `recorded` (_CONIKS head consistency, guardian recovery, multi-device delegation, petname skeletons_)                  | Extend with Track I §3.4 KERI pre-rotation commitments (`next_key_digest`), explicit separation of non-splitting Rule R signing recovery vs threshold-encrypted (FROST/Shamir/FIDO2) historical archive recovery, and post-rotation delegated capability rules (`IDEA-TI-08`). | §3.4            |
| `IDEA-0168`, `IDEA-0170`, `IDEA-0185`, `IDEA-0118`              | `recorded` / `open-issue` (`#13744`, `#13748`, _Restore drills, whole-node backup/restore, BagIt_)                     | Refine with live non-blocking restore drills, Litestream `_litestream_lock` logical-digest caveat, streaming CARv2-class `IDBUNDLE/2`, and online `id backup` / `id restore` + Hosted Worker `POST /v1/import` (`IDEA-TI-18`, `IDEA-TI-19`).                                   | §8.2–8.3        |
| `IDEA-0195`, `IDEA-0401`, `IDEA-0414`                           | `open-issue` (`#2091`) / `recorded` (_Federated deletes, moderation packs, moderation-as-library_)                     | Unify into Track I §4.4 three-layer composable moderation architecture (hosting policy vs world governance app vs Ozone-style user-subscribed `id.label/1` labeler apps, `IDEA-TI-10`).                                                                                        | §4.4            |
| `IDEA-0067`, `IDEA-0127`, `IDEA-0252`                           | `recorded` / `open-issue` (`#6282`, _Diagnostic envelope, four-signal monitoring, creator insight_)                    | Extend `world_owner_report.rs` into `OwnerReport` v2 with pre-flight capability shortfall histograms, specialization distribution, 6-vector cost attribution, k-anonymity, and optional IETF PPM DAP/Prio3 aggregation (`IDEA-TI-20`).                                         | §9.2            |
| `IDEA-0222` & `IDEA-0227`                                       | `open-issue` (`#13583`) / `recorded` (_Derived search visibility & disclosure-identical projection_)                   | Map to Track I §7.3 three-profile capability-partitioned Tantivy/FTS5/vector search eliminating global BM25/ANN leakage (`IDEA-TI-17`).                                                                                                                                        | §7.3            |
| `IDEA-0357`                                                     | `recorded` (_Semantic presentation: one tagged state, many renderers_)                                                 | Extend with Track I §5.1–5.3 verified `lower_semantic.rs` WCAG 2.2 AA / UAX #9 BiDi / UAX #29/#11 grapheme fixes, §6.2 audio/music/speech components, and §10.3 declarative deprecation fallback tables (`IDEA-TI-11`, `IDEA-TI-13`, `IDEA-TI-22`).                            | §5, §6, §10     |

### New Candidate Inventory Entries (TOML)

```toml
[[idea]]
id = "IDEA-TI-01"
title = "Unified cross-platform app test harness and capability-shortfall matrix runner"
statement = "Provide `id world test-matrix` to replay one declarative Roc app transcript deterministically across all declared platforms (roc-world, roc-web-wasm, roc-html, roc-gemini, roc-gopher, roc-stdio) while automatically sweeping required, optional, any-of, and mid-session-revoked capability matrices."
area = "operations"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#12-unified-platform-conformance-kit--app-test-harness-id-world-test-matrix"]
depends_on = "IDEA-0033; IDEA-0446; IDEA-0447; id-worlds world_dev"
unblocks = "IDEA-0452; automated cross-platform regression proofs; third-party platform certification"

[[idea]]
id = "IDEA-TI-02"
title = "Deterministic multiplayer network and storage simulator (id-sim)"
statement = "Build a single-threaded seeded discrete-event simulator (FoundationDB Simulation and Tokio Turmoil lineage) simulating N virtual peers over virtual network links and crashable storage to inject latency, jitter, asymmetric partitions, swizzle-clogging, clock skew, torn writes, and Byzantine/forged journal frames in CI."
area = "operations"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#14-deterministic-multiplayer-simulation-testing-foundationdb--turmoil-lineage"]
issues = [5685, 5893]
depends_on = "IDEA-0053; IDEA-0055; IDEA-0449"
unblocks = "reproducible multiplayer desync CI gates; Spill v2 failover proofs; Byzantine journal admission hardening"

[[idea]]
id = "IDEA-TI-03"
title = "Time-travel journal debugger with adaptive checkpoints and what-if branching"
statement = "Implement `id world debug` over Track B journals and IDWS snapshots supporting O(K) backward stepping, scrubbing to any seq or entry ID, structural records/UI/fuel diffing, and isolated ephemeral what-if forks (strictly separated from competitive match_audit.rs attestation)."
area = "operations"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#13-time-travel-debugging-from-track-b-journals-idea-0456"]
depends_on = "IDEA-0449; IDEA-0456; world/upgrade.rs IDWS checkpoints"
unblocks = "offline multiplayer bug reproduction from exported journals; developer authoring ergonomics"

[[idea]]
id = "IDEA-TI-04"
title = "Content-addressed bidirectional schema lens runtime for multi-version P2P coexistence"
statement = "Add a Track G Level-1 pure bidirectional schema lens engine (Ink & Switch Cambria lineage: rename, add, remove, hoist, plunge, wrap, convert) addressed by BLAKE3 lens_hash so v2 peers read and co-edit v1 signed graph objects without mutating historical bytes or forcing flag-day P2P upgrades."
area = "graph-and-query"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#22-four-mechanism-architecture-for-live-graph-schema-evolution"]
depends_on = "IDEA-0148; IDEA-0175; IDEA-0196; IDEA-0243"
unblocks = "offline v1/v2 P2P collaboration; zero-downtime graph schema upgrades"

[[idea]]
id = "IDEA-TI-05"
title = "Throttled background expand-contract migration runner for multi-TB hubs"
statement = "Provide a resumable, watermark-checkpointed background materializer that projects hot indexed subgraphs from schema v1 to v2 under bounded QuotaCap IOPS budgets while preserving original v1 signed bytes and supporting instant rollback by dropping the derived generation."
area = "store-and-data"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#22-four-mechanism-architecture-for-live-graph-schema-evolution"]
depends_on = "IDEA-TI-04; IDEA-TI-09; IDEA-0243"
unblocks = "zero-downtime multi-TB hub schema evolution"

[[idea]]
id = "IDEA-TI-06"
title = "Jini-leased public namespace bindings, UTS #39 registry confusables, and forkable dispute trails"
statement = "Require finite renewable leases on curated public namespace bindings, enforce Unicode UTS #39 confusable-skeleton uniqueness at registry admission, and record every bind, dispute, reassignment, or tombstone as a signed sequence-numbered NamespaceAct so any community can audit or fork an upstream namespace."
area = "identity"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#32-namespace-squatting--decentralized-dispute-resolution"]
depends_on = "IDEA-0009; IDEA-0146; IDEA-0253"
unblocks = "anti-squatting public namespace governance without a central registrar"

[[idea]]
id = "IDEA-TI-07"
title = "Multi-upstream namespace resolver priority chains with target-flip anti-hijack diffing"
statement = "Allow users to compose ordered upstream namespace chains and optional k-of-n quorum rules while pinning `(query_name, upstream_id, world_id, publisher_key)` locally so any upstream target flip halts auto-entry and presents an explicit target-flip and capability-delta audit diff."
area = "identity"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#33-upstream-trust--anti-silent-hijacking-target-flip-diffing"]
issues = [12921]
depends_on = "IDEA-0009; IDEA-0060; IDEA-0146"
unblocks = "safe human-name world entry; silent registry hijack prevention"

[[idea]]
id = "IDEA-TI-08"
title = "KERI pre-rotation key commitments and threshold-encrypted historical backup recovery"
statement = "Add KERI-style BLAKE3 `next_key_digest` pre-rotation commitments to `id-directory/src/keyset.rs` against active key theft, pair non-splitting Guardian Rule R signing rotation with separate threshold (RFC 9591 FROST/Shamir or FIDO2 PRF) archive-KEK recovery for historical ciphertext, and bind long-lived world/namespace ownership to stable inception identity_ids."
area = "identity"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#34-cryptographic-key-loss-rotation--recovery-identities--delegated-capabilities"]
depends_on = "IDEA-0120; IDEA-0132; IDEA-0137; id-directory recovery.rs"
unblocks = "compromise-resilient identity rotation; recoverable encrypted archives; safe device revocation without losing worlds"

[[idea]]
id = "IDEA-TI-09"
title = "Six-vector attenuatable and leasable QuotaCap capability tokens with DRF scheduling"
statement = "Replace static server-only quota structs with signed, Jini-leased, monotonically attenuatable `QuotaCap` tokens spanning CPU fuel, peak memory, storage bytes, journal append rate, blob egress, and query fan-out, propagated across async host effects and scheduled on hubs via Dominant Resource Fairness."
area = "capabilities"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#43-quotas-as-first-class-attenuatable-leasable-capabilities-quotacap"]
issues = [15577]
depends_on = "IDEA-0046; IDEA-0097; IDEA-0249; IDEA-0412"
unblocks = "multi-tenant DoS isolation; safe guest/agent sub-budgets; local laptop host resource protection"

[[idea]]
id = "IDEA-TI-10"
title = "Composable user-subscribed moderation labeler apps (id.label/1) integrated with federated deletes"
statement = "Unbundle moderation into hosting policy, world-governance Roc apps, and ATProto Ozone-style third-party ID labeler apps publishing signed `id.label/1` records (`src`, `target_uri`, `target_hash`, `val`, `neg`, `exp`, `sig`) that users subscribe to locally (`hide|blur|warn|collapse|allow`) alongside `#2091` federated delete requests."
area = "authority-and-trust"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#44-moderation-tooling-as-composable-id-apps-ozone--mastodon--lambdamoo-synthesis"]
issues = [2091]
depends_on = "IDEA-0113; IDEA-0195; IDEA-0401; IDEA-0414"
unblocks = "sovereign community moderation; open-world spam and griefing defense without a central censor"

[[idea]]
id = "IDEA-TI-11"
title = "WCAG 2.2 AA lowering, UAX #9 BiDi isolation + Trojan-Source stripping, and UAX #29/#11 cell widths"
statement = "Fix `id-render/src/lower_semantic.rs` and `id-tui-shell` to emit dynamic `<html lang dir>`, WCAG 2.2 AA focus/target/reduced-motion/forced-colors/ARIA widgets (`dialog`, `tabs`, `menu`, required `alt`/decorative), UAX #9 FSI/PDI isolation stripping unbalanced BiDi overrides (`RLO`/`LRO`), screen-reader text mode, and UAX #29/#11 grapheme terminal cell widths."
area = "clients-and-shells"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#51-verified-main-audit-of-id-rendersrclower_semanticrs--research-clientsmd"]
depends_on = "IDEA-0357; id-render lower_semantic.rs"
unblocks = "WCAG 2.2 AA compliance across web/TUI/Gemini/Gopher; RTL and CJK terminal correctness; Trojan-Source spoofing prevention"

[[idea]]
id = "IDEA-TI-12"
title = "Decentralized localization bundles (l10n.bundle/1, Fluent FTL / MF2) as Track B overlays"
statement = "Store app and world translations as signed Track B graph/blob overlays (`l10n.bundle/1` carrying Mozilla Fluent `.ftl` or Unicode UTS #35 MessageFormat 2 `.mf2` catalogs) keyed by `(app_line|app_hash, bcp47_locale)` so communities translate any world without forking app code."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#53-internationalization-i18n-bidi--rtl--community-translation-overlays"]
depends_on = "IDEA-0450; IDEA-TI-07; IDEA-TI-11"
unblocks = "zero-fork community i18n/RTL localization across all Roc apps"

[[idea]]
id = "IDEA-TI-13"
title = "Declarative audio, music, spatial sound, and speech components in Ui.roc and id-render"
statement = "Add five pure declarative audio primitives (`audio-cue`, `music-score` for MIDI/XM/MML/blob, `ambient-loop`, `spatial-source`, and `speech-utterance`) to `Ui.roc` and `id-render` with deterministic degradation across Web Audio API, native/companion audio engines, terminal captions/BEL, and Gemini/Gopher transcripts."
area = "clients-and-shells"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#62-declarative-sound--music-component-vocabulary-uiroc--id-render"]
depends_on = "IDEA-0024; IDEA-0076; IDEA-0357; IDEA-0448"
unblocks = "accessible sound and music in cross-platform Roc games and worlds; IDEA-0024 speech delivery"

[[idea]]
id = "IDEA-TI-14"
title = "Chunked ABR streaming media manifests (media.manifest/1) over Bao-tree and CMAF/fMP4"
statement = "Overcome the 256 MiB single-blob ceiling by defining signed `media.manifest/1` graph objects referencing deduplicated CMAF/fMP4 segments and capability-scoped WebVTT caption tracks streamed over `bao-tree` BLAKE3 verified byte ranges with HLS/DASH compatibility and peer-assisted swarm offload."
area = "store-and-data"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#63-streaming-media-as-track-b-blobs-bao--cmafhlsdash--webvtt--moqopus"]
issues = [2261, 2262]
depends_on = "IDEA-0215; IDEA-0450; id-store media.rs"
unblocks = "multi-GB seekable video/audio streaming over P2P and hubs without monolithic blob OOM"

[[idea]]
id = "IDEA-TI-15"
title = "Low-latency live audio and voice transport over QUIC Opus / Media over QUIC (MoQ)"
statement = "Specify sub-150 ms interactive voice and live audio using Opus (RFC 6716) 20 ms frames over iroh QUIC datagrams / IETF MoQ (with WebRTC browser bridge), scaling from direct P2P mesh (<= 6 speakers) to encrypted member-SFU forwarding with explicit recording-consent disclosure."
area = "sync-and-transport"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#63-streaming-media-as-track-b-blobs-bao--cmafhlsdash--webvtt--moqopus"]
depends_on = "IDEA-0314; IDEA-TI-09; iroh QUIC endpoints"
unblocks = "real-time P2P and hosted world voice chat"

[[idea]]
id = "IDEA-TI-16"
title = "Four-layer zero-monopoly cross-namespace discovery fabric"
statement = "Compose local petnames and signed friend recommendations, Mainline DHT (BEP 5/44) + pkarr announcements, public-only iroh-gossip freshness topics, and competing curated federated registries (#6277; #10712 closed 2026-12-02) so worlds, apps, and people are discoverable across namespaces with zero single central directory."
area = "discovery"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#72-four-layer-zero-monopoly-discovery-fabric"]
issues = [6277, 10712, 2263]
depends_on = "IDEA-0040; IDEA-0253; IDEA-0380; IDEA-0382"
unblocks = "cross-namespace world/app/people discovery in both P2P and multi-hub deployments"

[[idea]]
id = "IDEA-TI-17"
title = "Capability-partitioned Tantivy, FTS5, and vector graph search with zero authority leakage"
statement = "Eliminate global BM25 IDF and ANN leakage (#13583, IDEA-0227) by building per-user local Tantivy/FTS5 indexes for strict personal search, physically scope-partitioned Tantivy + generation-versioned vector shards on multi-tenant hubs with current-epoch verification, and explicit `search.remote` capability gating for federated queries."
area = "graph-and-query"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#73-capability-preserving-graph-search-zero-authority-leaks"]
issues = [13583]
depends_on = "IDEA-0008; IDEA-0222; IDEA-0227; IDEA-0240; IDEA-TI-09"
unblocks = "safe full-text and semantic graph search on personal laptops and multi-TB shared hubs"

[[idea]]
id = "IDEA-TI-18"
title = "Streaming IDBUNDLE/2 (CARv2-class) whole-world archive and online whole-node id backup/restore CLI"
statement = "Supersede in-memory JSON `IDBUNDLE/1` with streaming binary `IDBUNDLE/2` (causal-cut graph events + journals + checkpoints + Bao blobs + signed .idpb bundles + schema lenses + trailing BLAKE3 offset index, BagIt-wrappable) plus online `id backup` / `id restore` CLI verbs and Hosted Worker `POST /v1/import`."
area = "store-and-data"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#82-portable-whole-world-exportimport-idbundle2-streaming-archive--whole-node-cli"]
depends_on = "IDEA-0071; IDEA-0118; IDEA-0181; IDEA-0185; id-core idbundle.rs"
unblocks = "lossless world portability across all 4 Track H hosting shapes; zero-downtime local backup/restore"

[[idea]]
id = "IDEA-TI-19"
title = "Multi-TB hub disaster recovery: store-specific PITR, live restore drills, and epoch-fenced failover"
statement = "Define store-specific PITR (Litestream with logical-digest verification, Postgres WAL, Redpanda tiered storage), upgrade `host_drill.rs` (#13744) to non-blocking live-world snapshot drills plus scheduled cross-host drills and missing-success alarms, and enforce monotonic `lease_epoch` storage fencing to prevent split-brain on Spill v2 failover (#7572)."
area = "operations"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#83-hub-disaster-recovery-multi-tb-pitr-continuous-drills--split-brain-prevention"]
issues = [13744, 7572]
depends_on = "IDEA-0036; IDEA-0168; IDEA-0170; IDEA-TI-18"
unblocks = "production multi-TB hub resilience and automated failover safety"

[[idea]]
id = "IDEA-TI-20"
title = "Privacy-preserving OwnerReport v2 author observability with pre-flight shortfalls and PPM DAP"
statement = "Extend `world_owner_report.rs` (`Measured<T>`) with privacy-capability-gated aggregates for concurrent platform/tier mix, capability pre-flight shortfall histograms (IDEA-0447), specialization usage, 6-vector QuotaCap cost attribution, k-anonymity cell suppression, OTLP low-cardinality export, and optional IETF PPM DAP/Prio3 ecosystem aggregation."
area = "operations"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#92-privacy-preserving-author-telemetry-contract-ownerreport-v2"]
issues = [6282]
depends_on = "IDEA-0067; IDEA-0127; IDEA-0252; IDEA-0447; IDEA-TI-09"
unblocks = "actionable author insight without silent cross-world tracking; UseCounter input for deprecation"

[[idea]]
id = "IDEA-TI-21"
title = "Five-stage deprecation lifecycle with RFC 9745/8594 wire signals and static id world doctor lints"
statement = "Establish a binding lifecycle (`experimental` -> `stable` -> `deprecated(sunset, replacement)` -> `frozen-compat-shim` -> `retired` for security flaws only) across UI components, capabilities, purity levels, and platforms, surfacing RFC 9745 Deprecation / RFC 8594 Sunset signals, `id world doctor` lints, and UseCounter gates."
area = "platform-and-language"
kind = "proposal"
size = "M"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#102-formal-5-stage-deprecation-lifecycle"]
depends_on = "IDEA-0004; IDEA-0342; IDEA-TI-20"
unblocks = "predictable ecosystem evolution without silent ecosystem breakage"

[[idea]]
id = "IDEA-TI-22"
title = "Five-year no-stranded-world guarantee: content-addressed compat shims and declarative fallback tables"
statement = "Preserve 5-year-old saved worlds runnable offline by archiving content-addressed edition compatibility shims (`shim_hash`), requiring every deprecated `Ui.roc` component to ship a pure deterministic lowering fallback rule into successor primitives, and validating offline archival replay in `IDBUNDLE/2`."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md#103-the-5-year-no-stranded-world-guarantee-four-concrete-mechanisms"]
depends_on = "IDEA-0175; IDEA-0269; IDEA-TI-18; IDEA-TI-21"
unblocks = "long-term cultural and personal preservation of saved ID worlds offline"
```

---

## Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

Every issue below was verified **`OPEN`** in `developing-today/code` on `2026-12-02`. Phase 2 should add a linking comment referencing the relevant Track I section and `IDEA-TI-##` ID — **do NOT file duplicate twin issues**:

| Live Open Issue                                                                                                                 | Title                                                                                         | Track I Link & Comment Payload                                                                                                                                                                                   |
| ------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `#18437`                                                                                                                        | ID research fan-out: corpus mining, research tracks, aggregation, book expansion, build-out   | Programme parent (`Refs #18437`); link landed Track I doc and note `IDEA-0068` verified fixed on `main`.                                                                                                         |
| `#5685` & `#5893`                                                                                                               | DoS suite & benchmark programme; CI tiering for adversarial & benchmark suites                | Link Track I §1.4 (`id-sim` nightly swizzle-clogging + Byzantine tier) and §4.2 abuse catalogue (zip/graph/query bombs + async payer evasion, `IDEA-TI-02`).                                                     |
| `#2091`                                                                                                                         | Delete requests, server delete policies, federated delete replication                         | Link Track I §4.4 three-layer composable moderation architecture (`id.label/1` Ozone-style labeler apps vs hard local purge vs federated delete tombstones, `IDEA-TI-10`).                                       |
| `#6277`, `#18519` _(note: `#10712` + `#18465`–`#18469` and `#2263` closed `COMPLETED` `2026-12-02`; `#18519` succeeds `#2263`)_ | Discovery/registry/federation core topic; Mainline DHT per-world announce/resolve             | Link Track I §3.2–3.3 (Jini-leased namespaces, UTS #39 skeletons, forkable dispute trails, anti-hijack target-flip diff) and §7.2 four-layer zero-monopoly discovery (`IDEA-TI-06`, `IDEA-TI-07`, `IDEA-TI-16`). |
| `#13583`                                                                                                                        | Define and verify visibility of derived graph and search results per reader profile           | Link Track I §7.3 three-profile capability-partitioned Tantivy/FTS5/vector search contract eliminating BM25 IDF & ANN leakage (`IDEA-TI-17`).                                                                    |
| `#13744` & `#13748`                                                                                                             | Hosted worlds v2 Q2 restore drills + drill record; Q4 lifecycle automation + per-world limits | Link Track I §8.3 live non-blocking snapshot drills, cross-host cold drills, Litestream `_litestream_lock` logical-digest caveat, and `QuotaCap` per-world limits (`IDEA-TI-19`).                                |
| `#7572`, `#7573`, `#7574`                                                                                                       | Spill v2 phases 1–3 (failover, read replicas, multi-world admission)                          | Link Track I §8.3 Kleppmann monotonic `lease_epoch` storage fencing against split-brain and §1.4 `id-sim` failover chaos oracle (`IDEA-TI-19`, `IDEA-TI-02`).                                                    |
| `#6282`                                                                                                                         | Creator tooling & insight — core topic                                                        | Link Track I §9.2 `OwnerReport` v2 author telemetry contract (pre-flight shortfalls, specialization mix, 6-vector cost attribution, k-anonymity + PPM DAP, `IDEA-TI-20`).                                        |
| `#2261` & `#2262`                                                                                                               | Multi-provider chunk-range retrieval; partial-holder re-serving under serving budgets         | Link Track I §6.3 `media.manifest/1` Bao-tree + CMAF/fMP4 peer-assisted swarm streaming (`IDEA-TI-14`).                                                                                                          |
| `#12921` & `#14050`                                                                                                             | Capability-change notices & grant-page rendering                                              | Link Track I §3.3 anti-silent-hijacking name target-flip baseline diffing (`IDEA-TI-07`) and §10.3 pre-flight compat-shim vs retired-capability UX.                                                              |
| `#8546`                                                                                                                         | Implement program update channels + update flow into worlds                                   | Link Track I §2.2–2.3 bidirectional schema lenses + post-commit downgrade branching and §10.2 deprecation warnings during channel updates.                                                                       |
| `#15577`                                                                                                                        | Add a hub-level fair guest scheduler                                                          | Link Track I §4.3 6-vector `QuotaCap` tokens + Dominant Resource Fairness (DRF) scheduling (`IDEA-TI-09`).                                                                                                       |
| `#13710`                                                                                                                        | Keyless-custody login (OIDC + OPAQUE over client-held key)                                    | Link Track I §3.4 KERI pre-rotation + separate threshold archive-KEK recovery so SSO loss or active key compromise never strands identity or historical encrypted data (`IDEA-TI-08`).                           |
| `#12821`                                                                                                                        | Shells v2 conformance suite                                                                   | Link Track I §1.2 `id world test-matrix` + §5.2 WCAG 2.2 AA / BiDi / grapheme-width conformance vectors (`IDEA-TI-01`, `IDEA-TI-11`).                                                                            |

### New GitHub Issues to File

Each candidate issue below represents genuinely net-new actionable work with no existing open twin in `developing-today/code` (verified against all `109` live open `app/id` issues on `2026-12-02`):

1. **`feat(id): build id world test-matrix cross-platform app harness and capability-shortfall runner`**
   - **Labels:** `app/id`, `kind/feature`, `kind/test`
   - **Linked Ideas:** `IDEA-TI-01`, `IDEA-0446`, `IDEA-0447`, `IDEA-0452`
   - **Dependencies:** Track D capability-requirement expression parser (`IDEA-0446`), `id-worlds::world_dev`
   - **Acceptance Criteria:** Runs one declarative `fixture.v2.json` across `roc-world` (ANSI/Text), `roc-web-wasm`, `roc-html`, `roc-gemini`, `roc-gopher`, and `roc-stdio`; asserts bit-identical `records` across portable platforms; sweeps minimal-required, `any-of` branches, single-required shortfall refusals, and mid-session revocations with zero guest panics.
   - **Evidence:** Track I §1.2 (`Refs #18437`).

2. **`feat(id): implement id world debug time-travel journal debugger with what-if branching`**
   - **Labels:** `app/id`, `kind/feature`
   - **Linked Ideas:** `IDEA-0456`, `IDEA-TI-03`
   - **Dependencies:** `IDEA-0449` (Track B journals), `world/upgrade.rs` `IDWS` v2 snapshots
   - **Acceptance Criteria:** Supports `step_forward(k)`, `step_backward(k)`, `scrub(seq|entry_id)`, structural `records`/`Ui`/fuel diffing, and isolated ephemeral `fork(seq)` with synthetic input or candidate-module swap; provably emits zero live external side effects and cannot produce or forge `match_audit.rs` `AuditReportV0` signatures.
   - **Evidence:** Track I §1.3 (`Refs #18437`).

3. **`feat(id): add id-sim deterministic multiplayer network and storage simulator`**
   - **Labels:** `app/id`, `kind/test`, `kind/infrastructure`
   - **Linked Ideas:** `IDEA-TI-02`, `IDEA-0053`, `IDEA-0055`
   - **Dependencies:** `IDEA-0449`, transport/clock/storage trait seams (`turmoil`-compatible)
   - **Acceptance Criteria:** Single-threaded seeded simulation of `N >= 16` virtual peers supporting latency/jitter/drops/asymmetric partitions/swizzle-clogging, `SIGKILL` torn-write crashes, clock skew, and Byzantine forged journal frames; 100% bit-reproducible from `--seed <u64>`; integrated into `#5685`/`#5893` tiered CI.
   - **Evidence:** Track I §1.4 (`Refs #18437`).

4. **`feat(id): implement content-addressed bidirectional schema lens runtime (Cambria lineage)`**
   - **Labels:** `app/id`, `kind/feature`
   - **Linked Ideas:** `IDEA-TI-04`, `IDEA-0148`, `IDEA-0175`, `IDEA-0243`
   - **Dependencies:** Content-addressed `schema_hash` registry (`IDEA-0243`), `#7970` (`IDEA-0196`)
   - **Acceptance Criteria:** Pure deterministic lens evaluator (`rename`, `add`, `remove`, `hoist`, `plunge`, `wrap`, `convert`) keyed by BLAKE3 `lens_hash`; proves Friend A (`v2`) and offline Friend B (`v1`) round-trip co-edits without mutating historical signed bytes; rejects `coexistence = "breaking"` incompatible writes cleanly at accept time.
   - **Evidence:** Track I §2.2–2.3 (`Refs #18437`).

5. **`feat(id): add throttled background expand-contract migration runner for multi-TB hubs`**
   - **Labels:** `app/id`, `kind/feature`, `kind/infrastructure`
   - **Linked Ideas:** `IDEA-TI-05`
   - **Dependencies:** `IDEA-TI-04`, `IDEA-TI-09` (`QuotaCap`)
   - **Acceptance Criteria:** Cursor-checkpointed resumable backfill over indexed subgraphs bounded by configurable IOPS/CPU `QuotaCap`; zero live-query downtime; verified rollback by dropping derived generation without touching signed source objects.
   - **Evidence:** Track I §2.2 (`Refs #18437`).

6. **`feat(id): add Jini-leased public namespace bindings, UTS #39 skeletons, and forkable dispute trails`**
   - **Labels:** `app/id`, `kind/feature`
   - **Linked Ideas:** `IDEA-TI-06`, `IDEA-0009`, `IDEA-0146`, `IDEA-0253`
   - **Dependencies:** `id-store/src/namespace_registry.rs`, `id-core/src/petname.rs`
   - **Acceptance Criteria:** Public registry bindings enforce finite renewable `lease_ttl` + publisher heartbeat; reject UTS #39 confusable duplicates within a registry; emit signed `NamespaceAct` audit records for bind/renew/dispute/reassign/tombstone; demonstrate lossless community fork at generation `g`.
   - **Evidence:** Track I §3.2 (`Refs #18437`).

7. **`feat(id): implement multi-upstream namespace resolver chains and target-flip anti-hijack diffing`**
   - **Labels:** `app/id`, `kind/feature`, `kind/security`
   - **Linked Ideas:** `IDEA-TI-07`, `IDEA-0009`, `IDEA-0060`
   - **Dependencies:** `IDEA-0009`, `#12921` baseline store pattern
   - **Acceptance Criteria:** Configurable precedence (`local:petnames > ordered upstreams`) + optional `k-of-n` quorum; persists local `(name, upstream, world_id, publisher_key)` pins; halts auto-entry on target or publisher flip and displays old-vs-new target + capability diff across CLI, TUI, and Web.
   - **Evidence:** Track I §3.3 (`Refs #18437`).

8. **`feat(id): add KERI pre-rotation commitments to keyset.rs and threshold archive-KEK recovery`**
   - **Labels:** `app/id`, `kind/security`, `kind/feature`
   - **Linked Ideas:** `IDEA-TI-08`, `IDEA-0120`, `IDEA-0132`, `IDEA-0137`
   - **Dependencies:** `id-directory/src/{keyset.rs,recovery.rs}`
   - **Acceptance Criteria:** Keyset establishment events commit to BLAKE3 `next_key_digest` blocking unauthorized rotation even under active key theft; separate threshold archive-KEK recovery (RFC 9591 FROST/Shamir or FIDO2 PRF) restores historical encrypted backups without weakening non-splitting Rule R signing recovery; planned rotation preserves world/namespace ownership bound to inception `identity_id`.
   - **Evidence:** Track I §3.4 (`Refs #18437`).

9. **`feat(id): replace static AccountQuotas with 6-vector attenuatable, leasable QuotaCap tokens`**
   - **Labels:** `app/id`, `kind/feature`, `kind/security`
   - **Linked Ideas:** `IDEA-TI-09`, `IDEA-0046`, `IDEA-0249`, `IDEA-0412`
   - **Dependencies:** `id-caps/src/account_quota.rs`, `#15577`
   - **Acceptance Criteria:** Signed, Jini-leased `QuotaCap` tokens covering fuel, peak RAM, storage, journal ops/s, blob egress, and query rows/s; monotonic child attenuation verified by unit/fuzz tests; payer principal propagated across async host effects and hub-wide account aggregation; safe default laptop ceilings active out of the box.
   - **Evidence:** Track I §4.3 (`Refs #18437`).

10. **`feat(id): define id.label/1 composable moderation labeler app protocol (ATProto Ozone lineage)`**
    - **Labels:** `app/id`, `kind/feature`
    - **Linked Ideas:** `IDEA-TI-10`, `IDEA-0401`, `IDEA-0414`, `IDEA-0195`
    - **Dependencies:** `#2091`, `IDEA-0414`
    - **Acceptance Criteria:** Signed `id.label/1` graph record schema (`src`, `target_uri`, `target_hash`, `val`, `neg`, `reason_cat`, `exp`, `sig`); reference Roc labeler app; client subscription stack mapping labels to local `hide|blur|warn|collapse|allow` with zero global censor; clean coexistence with `#2091` host/federated deletes.
    - **Evidence:** Track I §4.4 (`Refs #18437`).

11. **`fix(id-render): remediate WCAG 2.2 AA, UAX #9 BiDi isolation/Trojan-Source, and UAX #29/#11 cell widths`**
    - **Labels:** `app/id`, `kind/bug`, `kind/enhancement`, `kind/security`
    - **Linked Ideas:** `IDEA-TI-11`, `IDEA-0357`
    - **Dependencies:** `pkgs/id/crates/id-render/src/lower_semantic.rs`, `pkgs/id/crates/id-tui-shell/`
    - **Acceptance Criteria:** Replaces hardcoded `<html lang="en">` (`lower_semantic.rs:246`) with dynamic `lang`/`dir`; adds `:focus-visible`, `24px` target sizing, `prefers-reduced-motion`, `forced-colors`, skip-link, `<dialog>`/`tablist`/`menu` ARIA lowering, and strict `alt`/`decorative` handling; strips unbalanced BiDi override `Cf` chars (`U+202A–U+202E`) and wraps untrusted text in `FSI`/`PDI` (`<bdi>`); uses `unicode-segmentation` + `unicode-width` in terminal layout; passes automated WCAG/axe + RTL + CJK/ZWJ regression suite.
    - **Evidence:** Track I §5.1–5.3 (`Refs #18437`).

12. **`feat(id): support community localization overlays (l10n.bundle/1, Fluent FTL / MF2) as Track B blobs`**
    - **Labels:** `app/id`, `kind/feature`
    - **Linked Ideas:** `IDEA-TI-12`
    - **Dependencies:** `IDEA-0450`, `IDEA-TI-07`, `IDEA-TI-11`
    - **Acceptance Criteria:** `Ui.msg(key, args)` helper in `Ui.roc`; signed `l10n.bundle/1` graph/blob schema carrying `.ftl` (Fluent) / `.mf2` (UTS #35) catalogs; zero-fork Arabic (`ar`, RTL) and Japanese (`ja`) community overlay demo for an existing Roc app with deterministic per-key fallback and translator trust-chain resolution.
    - **Evidence:** Track I §5.3 (`Refs #18437`).

13. **`feat(id): add declarative audio, music, spatial sound, and speech primitives to Ui.roc and id-render`**
    - **Labels:** `app/id`, `kind/feature`
    - **Linked Ideas:** `IDEA-TI-13`, `IDEA-0024`, `IDEA-0076`
    - **Dependencies:** `IDEA-0357`, `id-render/src/lower_semantic.rs`, `examples/roc-world/Ui.roc`
    - **Acceptance Criteria:** Adds `audio-cue`, `music-score`, `ambient-loop`, `spatial-source`, and `speech-utterance` with mandatory accessible captions/descriptions; lowers cleanly across Web Audio API / `<audio>` (respecting autoplay/mute), native/companion audio engine, terminal visual captions/BEL, and Gemini/Gopher transcripts/links.
    - **Evidence:** Track I §6.2 (`Refs #18437`).

14. **`feat(id): implement media.manifest/1 chunked ABR streaming over Bao-tree and CMAF/fMP4`**
    - **Labels:** `app/id`, `kind/feature`
    - **Linked Ideas:** `IDEA-TI-14`, `IDEA-0450`
    - **Dependencies:** `id-store/src/media.rs`, `#2261`, `#2262`
    - **Acceptance Criteria:** Signed `media.manifest/1` graph object indexing CMAF/fMP4 rendition segments + capability-scoped WebVTT caption tracks; verified random-access seeking into > 512 MiB media via `bao-tree` byte-range proofs in < 16 MiB RAM; interoperable HLS/DASH browser playback and P2P `iroh-blobs` swarm streaming.
    - **Evidence:** Track I §6.3 (`Refs #18437`).

15. **`feat(id): add low-latency QUIC Opus / MoQ live voice transport with mesh-to-SFU scaling`**
    - **Labels:** `app/id`, `kind/feature`
    - **Linked Ideas:** `IDEA-TI-15`, `IDEA-0314`
    - **Dependencies:** `IDEA-TI-09`, iroh QUIC endpoints
    - **Acceptance Criteria:** Opus (RFC 6716) 20 ms framing over QUIC datagrams / MoQ with browser WebRTC gateway; direct P2P mesh for <= 6 active speakers switching cleanly to encrypted member/relay SFU above threshold; mandatory UI recording-consent badge whenever archival capture is active.
    - **Evidence:** Track I §6.3 (`Refs #18437`).

16. **`feat(id): implement streaming IDBUNDLE/2 archive format and online id backup / id restore CLI verbs`**
    - **Labels:** `app/id`, `kind/feature`, `kind/infrastructure`
    - **Linked Ideas:** `IDEA-TI-18`, `IDEA-0185`, `IDEA-0118`
    - **Dependencies:** `id-core/src/idbundle.rs`, `pkgs/id/book/operations/backup-and-restore.md`
    - **Acceptance Criteria:** Binary streaming `IDBUNDLE/2` format (CARv2-class trailing BLAKE3 offset index, O(1) RAM streaming verification, full causal-cut graph + journals + checkpoints + Bao blobs + `.idpb` + lenses + B19 receipts, optional BagIt outer wrapper); online `id backup` / `id restore` CLI verbs without stopping `id serve`; Hosted Worker `POST /v1/import` closing the hosted restore gap; round-trip portability test across all 4 Track H hosting shapes.
    - **Evidence:** Track I §8.2 (`Refs #18437`).

17. **`feat(id): upgrade OwnerReport to v2 with pre-flight shortfalls, specialization mix, cost attribution, and PPM privacy`**
    - **Labels:** `app/id`, `kind/feature`
    - **Linked Ideas:** `IDEA-TI-20`, `IDEA-0067`, `IDEA-0127`, `IDEA-0252`
    - **Dependencies:** `id-worlds/src/world_owner_report.rs`, `IDEA-0447`, `IDEA-TI-09`
    - **Acceptance Criteria:** Extends `OwnerReport` preserving `Measured<T>` (`null + UnavailableReason` honesty); adds privacy-capability-gated aggregates for concurrent platform/tier mix, pre-flight shortfall histograms, specialization counts, and 6-vector `QuotaCap` cost attribution; enforces k-anonymity cell suppression (`k >= 10` on hubs) and OTLP low-cardinality allowlist with zero PII/hash labels; works 100% locally on laptop P2P hosts.
    - **Evidence:** Track I §9.2 (`Refs #18437`).

18. **`feat(id): codify 5-stage deprecation lifecycle, RFC 9745/8594 signals, and 5-year archival compat shims`**
    - **Labels:** `app/id`, `kind/design`, `kind/feature`
    - **Linked Ideas:** `IDEA-TI-21`, `IDEA-TI-22`, `IDEA-0004`, `IDEA-0175`, `IDEA-0342`
    - **Dependencies:** `IDEA-TI-18`, `IDEA-TI-20`, `id-worlds/src/world_doctor.rs`
    - **Acceptance Criteria:** Formal deprecation registry schema (`experimental|stable|deprecated|frozen-compat-shim|retired`); RFC 9745 `Deprecation` + RFC 8594 `Sunset` wire/pre-flight signals; static `id world doctor` deprecation lints; declarative `Ui.roc` fallback lowering table; conformance proof replaying a pinned historical-edition `IDBUNDLE/2` world completely offline via its content-addressed `shim_hash` and text projection.
    - **Evidence:** Track I §10.2–10.3 (`Refs #18437`).
