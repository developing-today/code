# Track F Research: Apps — New Graph-Manipulating Kinds, Starter Conformance Library, Fantasy Consoles, User Assets & Roc Expressiveness

- **Date:** 2026-12-02
- **Programme:** ID Project Research Fan-Out — Phase 1, Track F (`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md` §Phase 1 Track F)
- **Tracking Meta-Issue:** `developing-today/code#18437` (`Refs #18437`)
- **Target Repository Path:** `doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`
- **Inspected `main` Baseline:** `developing-today/code` `main` (post-PR `#18429` merge `9108e1ee`, post-PR `#18442` Phase 0 inventory merge `c13aa3d0`, verified via read-only GitHub API on `2026-12-02`)
- **Cross-Referenced Existing Chapters & Records:**
  - `pkgs/id/book/research/research-apps-backlog.md`, `roc.md`, `research-developer.md`, `clients.md`, `research-clients.md`, `research-media.md`, `surface-coverage.md`, `research-idea-inventory.md`, `idea-inventory.toml` (`IDEA-0001..0457`)
  - `doc/2026-11-25T01-25-06Z_design_id5970_user_presentation_assets.md`, `doc/2026-11-24T02-45-34Z_design_roc-platform-composer/`, `doc/2026-11-24T02-50-49Z_design_roc-four-items/`, `doc/2026-11-01_design_id2146.md`, `doc/2026-11-23T22-00-25Z_research_roc-ecosystem/`
- **Provisional Inventory ID Prefix:** `IDEA-TF-01` .. `IDEA-TF-22` (to be assigned permanent `IDEA-0458+` IDs during Phase 2 aggregation)

---

## Executive Summary

Between the November 23, 2026 research chapters (`pkgs/id/book/research/`) and PR `#18429` (`9108e1ee`, merged `2026-12-02T18:04:02Z`), ID's application layer leaped from a handful of prototype examples to **42 packaged multi-platform Roc apps** under `pkgs/id/apps/`, each declaring an `app.toml` manifest, compiling to import-free `wasm32` (`roc-world` + `roc-web-wasm`), and targeting up to eight platform forms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`). However, Phase 0's corpus mine (`pkgs/id/book/research/idea-inventory.toml`, 457 entries) recorded **zero references** to the landed 42-app suite and still lists several already-shipped components (including the `#14731` four-rung presentation fallback resolver `pkgs/id/crates/id-core/src/presentation_fallback.rs` and the six `clients.md` reference apps) as open work.

Auditing the real landed code on `main` alongside external primary specifications (PICO-8 v0.2.7, TIC-80, WASM-4 + `lukewilliamboswell/roc-wasm4`, Pyxel v3.0.5, Libretro, Glulx/Glk, and **Roc `0.1.0` released `2026-11-30`**) exposes six structural gaps that define Track F's engineering agenda:

1. **Apps that manipulate external graph state lack live subscriptions, typed external mutation APIs, and phase-pipeline capture.** Existing apps predominantly hold self-contained session state inside a single Roc `Model`. Live-querying dashboards, external object/link creators, namespace curators, composable moderation labelers, external-protocol bridges, and Track G Level 6 gatherer shells each require distinct, formally scoped Track B/C/D capabilities.
2. **The Starter Conformance Library (`IDEA-0452`) is missing its hardest platform-stressing families.** Our 42 landed apps already cover 12 arcade/board/simulation games (`chess`, `checkers`, `tic-tac-toe`, `territory`, `space-invaders`, `asteroids`, `pacifism`, `orbit`, `burrow`, `colony`, `cells`, `chip8`), leaving **zero calculators**, **zero calendars**, **zero card games**, and **zero dice games**. Card and social-deduction games immediately expose a **hard ABI gap**: `pkgs/id/examples/roc-world/platform.roc:6-7` defines `view : model -> Str` and `layout : model, U64, U64 -> Str` with **no `viewer_id` parameter**, making hidden-information games (Poker, Bridge, Hearts, Codenames, Hanabi, Battleship) impossible without leaking private state to spectators or other seats.
3. **Pico-8 has zero code on `main`; WASM-4 (`roc-wasm4`) and TIC-80 are the concrete fantasy-console targets (`IDEA-0453`).** Verified searches of `developing-today/code` `main` find no Pico-8 implementation or issues; `pkgs/id/apps/chip8` (pure Roc CHIP-8 VM) and `doc/2026-11-23T22-00-25Z_research_roc-ecosystem/platforms.md` (`lukewilliamboswell/roc-wasm4`, compiling _Rocci Bird_ to a 31 KiB `.wasm` cart) are the true baseline. WASM-4's 64 KiB fixed memory map and 11-function ABI, TIC-80's MIT C/WASM/Libretro/Tanmatsu core, Glulx/Glk for interactive fiction, and Libretro's `retro_serialize` ABI provide crisp fixed-capability vectors to stress-test Track D's capability-declaration and composition machinery.
4. **Bidirectional "Website Equivalents" bridges `#2146` and `id-platform-html`.** Serving ID apps as zero-JS semantic websites (`id-platform-html` + optional `<roc-wasm-app>` enhancement) is largely wired, except for `#2146`'s unresolved **explicit public-anonymous capability mode** and clean deep-link routing; the reverse direction (_normal website → ID app_) needs a 3-tier ingestion contract (Static SSG bundle → Sandbox-bridged SPA → `Fetch-impure` wrapper) that never pretends an external website is offline-pure.
5. **User-supplied tilesets and sprites extend `#5970` / `id-core/src/presentation_*.rs` with Slot Contracts and 3-Scope Visibility.** All four `#14731` slices (`presentation_asset.rs`, `presentation_policy.rs`, `presentation_filter.rs`, `presentation_fallback.rs`) already exist on `main`. Closing Track F requires app-declared **Asset Slots** with machine-checkable geometry/byte/alpha/contrast constraints, Track B content-addressed blob backing (`IDEA-0450`), pure opaque handle projection (keeping untrusted bytes out of the Roc guest), and app-declared **`local-only` / `opt-in-peers` / `world-broadcast`** visibility rules.
6. **Roc `0.1.0` shipped `2026-11-30`, while ID still pins `nightly-2026-10-04-130536d`.** Grounded in real pain in `RocCap.roc`, `Ui.roc`, `chess/game/Game.roc`, and `platform.roc`, this report delivers **seven concrete, issue-ready Roc expressiveness proposals (R1–R7)** split cleanly between ID's platform/ABI/composer layer (unblocked immediately) and upstream `roc-lang/roc` RFCs.

Every design below satisfies `PROMPT.md` §0's **Heavy-Use + Local-First P2P Invariant**: identical Roc app logic runs locally between two friends connected over an iroh ticket with zero central infrastructure AND scales to 1,000-spectator tournament hubs backed by terabyte content-addressed blob caches.

---

## 1. New App Kinds Manipulating Data Outside Themselves

Most of the 42 apps landed in PR `#18429` are **session-local reducers**: they parse text or JSON commands into an in-memory `Model`, project `Ui.roc` or `Screen.roc`, and emit `records` only for their own private world state (`pkgs/id/apps/obsidian/core/App.roc:25-32`, `pkgs/id/apps/chess/game/Game.roc:55-73`). Real multi-app computing on a shared graph (`IDEA-0029`, `#13880`) requires **six app archetypes that read, create, curate, moderate, bridge, or pipeline data outside their own world sandbox**.

### 1.1 Capability & Purity Matrix for External-Data App Kinds

Track G (`IDEA-0451`) defines six purity levels (L1 Pure, L2 Reproducible-with-dependencies, L3 Journal-pure, L4 Graph-contained, L5 Fetch-impure, L6 Gatherer/phase pipeline), refining `id-caps`'s current binary `PurityClass::{Pure, Impure}` + `CompositionMode::{Embed, Integrate}`. Each new app kind maps cleanly to a concrete purity level and minimal Track B/C/D capability vector:

| #   | App Kind                                       | Concrete Examples                                                                                                                                                                                                                                | Track G Level                                                                  | Required Track B/C/D Capabilities                                                                                                                                                        | Optional Capabilities (Graceful Degradation)                                                                                    | Refusal / Safety Invariant                                                                                                                                                                                                                                                                                                                                |
| --- | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | **Live-Querying Graph Apps**                   | Ops/community dashboards, dynamic saved-search feeds, spatial canvas graph editors, live backlink monitors                                                                                                                                       | **L4** (Graph-contained)                                                       | `graph.query`, `graph.subscribe` (Track C delta stream), `layout.self`                                                                                                                   | `graph.mutate` (read-only fallback if denied), `graph.analytics.blas` (`IDEA-0442` fallback to bounded BFS)                     | Query results MUST be capability-filtered by viewer's `WriterSet`/read scope (`#13583`, `IDEA-0003`); zero private node/count leakage via ranking or pagination cursors.                                                                                                                                                                                  |
| 2   | **External Object / Entity / Link Creators**   | Web clippers & bookmark managers, structured importers (`IDEA-0370` Obsidian/Evernote/Logseq/Joplin/OneNote, `#6513` Notion), form builders, batch graph ETL tools, AI/automation graph peers (`#6280`, `IDEA-0272`)                             | **L4** (Graph-contained) or **L5** (Fetch-impure for web clipper / API import) | `graph.create_object`, `graph.create_link`, `blob.put_ref` (`IDEA-0450`), `journal.append` (`IDEA-0449`)                                                                                 | `http.fetch:<allowlist>`, `client.file.read`, `exec.python` (ETL transforms)                                                    | Every created object/link carries signed provenance (`producer_app_digest`, `source_uri`, `import_run_id`); re-importing is idempotent by content/source key; AI agents act strictly as ordinary audited world principals (`IDEA-0272`), never holding ambient authority.                                                                                 |
| 3   | **Namespace Curation & Upstream-Opinion Apps** | Curated world/app directories, "best chess" voting & signing authorities, local petname/contact managers, package gallery curators (`IDEA-0049`)                                                                                                 | **L4** (Graph-contained)                                                       | `graph.read`, `namespace.propose` / `namespace.attest` (`IDEA-0009`), `petname.bind` (local override store)                                                                              | `registry.publish` (`#6277`; `#10712` & child slices `#18465`–`#18469` closed `2026-12-02`), `stream.post`                      | Upstream opinions are signed, revocable graph assertions — NEVER global DNS-style monopolies; local petnames always override upstream defaults; disputes surface competing signed attestations rather than silent overwrites.                                                                                                                             |
| 4   | **Moderation-as-Apps**                         | Composable labelers (ATProto/Ozone-style), community review queues (`IDEA-0366` curated-board intake), shared mute/blocklist publishers, delist-transparency & appeals apps (`doc/2026-11-28T08-36-00Z_ops_id16502_delist_transparency_appeals`) | **L4** (Graph-contained)                                                       | `graph.subscribe` (target boards/worlds), `label.emit` (signed moderation assertion), `writer_set.publish` (`IDEA-0008`), `journal.append`                                               | `notify`, `board.intake.admit` / `board.intake.unadmit` (`IDEA-0366`)                                                           | Operates purely atop ID's **accept-all ingest + writer-set trust-filter model** (`IDEA-0005`, `IDEA-0008`): a moderation app publishes signed labels/lists that subscribers opt into composing; it cannot silently delete third-party replicas (`#2091` governs explicit delete policy). Every action emits an auditable signed receipt with appeal link. |
| 5   | **Bridges to External Systems**                | ActivityPub (Mastodon/Lemmy), ATProto (Bluesky firehose/PDS), IRC/Zulip/Slack/Discord relays (`#13926`, `#13929`), Email (IMAP/SMTP/JMAP), RSS/Atom feeds, Git forge (PR/issue mirror), CalDAV/iCalendar sync                                    | **L5** (Fetch-impure)                                                          | `http.fetch:<domain_allowlist>` or `net.bridge:<protocol>`, `graph.create_object`, `graph.subscribe`, `kv.idempotency` (durable outbox `#10214`), `schedule.at`                          | `blob.put_ref` (media mirroring), `secret.credential:<scoped_handle>` (host-held OAuth/API token never visible to guest bytes!) | Outbound effects MUST use durable idempotency keys (`roc.md:67`, `IDEA-0125`/`#10214`) so replay NEVER re-sends emails, tweets, or webhooks; credentials stay host-local behind opaque handles; bridge failures surface explicit `unknown_outcome` rather than silent retry storms.                                                                       |
| 6   | **Gatherers / Phase-Pipeline Shells**          | Daily/weekly community digest compiler, multi-world tournament bracket & Elo rating runner, price/weather/market aggregator, multi-source research indexer                                                                                       | **L6** (Gatherer / phase pipeline)                                             | **Shell:** `graph.query`, `http.fetch:<allowlist>` or `app.read_records:<whitelist>`, `blob.put_ref`, `journal.append`, `pipeline.invoke_pure` · **Inner Phase:** L1/L2 Pure (zero I/O!) | `schedule.at` (cron cadence), `stream.post` (publish compiled artifact), `id-pdf` (PDF newsletter/bracket export)               | Strict two-stage barrier: impure shell gathers inputs into a frozen, content-addressed **Phase Capture Bundle** (`phase_in_blake3`), then invokes an L1/L2 pure Roc reducer whose output (`phase_out_blake3`) is byte-reproducible forever without network/live graph access.                                                                             |

### 1.2 Detailed Design Notes for the Three Highest-Leverage External App Kinds

#### A. Live-Querying Graph Apps vs. Static Graph Viewers

Currently, `pkgs/id/apps/graph-explorer/app.toml` declares `purity = "pure", permissions = []` and operates on snapshot payloads pushed into `update`, while `pkgs/id/apps/core-graph/app.toml` declares `permissions = ["graph", "graph.read"]` (verified on `main`). Neither can subscribe to incremental deltas when _another_ app or peer adds a note, completes a chess match, or tags a file. Supporting live-querying dashboards requires:

- **Typed Subscription Descriptor** (Track C): `graph.subscribe { query_id, path_or_datalog, reader_profile, max_items, cursor }` returning an initial bounded page (`#10235`) plus push deltas (`Added | Updated | Removed | Redacted`) under participant `0`.
- **Anti-Leakage Rule (`#13583`):** When a peer's capability to an object is revoked mid-session, the subscription MUST emit `Removed(object_id)` (never distinguishing "revoked" from "deleted" to unauthorized readers, aligning with D1 URI coalescing in `doc/2026-11-25T01-20-40Z_design_id-apps_d1_id-uri-scheme/`).
- **Scale & Local-First Invariant:** On a 2-peer local node, the in-process `id-store` hook (`IDEA-0007`, `#10192`) evaluates subscriptions synchronously; on a 1,000-user hub, subscriptions fan out from a Redpanda/NATS change stream (`IDEA-0443`, `#10215`) with per-client delta coalescing and bounded backpressure (dropping intermediate frames to emit a resync watermark rather than OOMing the hub).

#### B. Composable Moderation-as-Apps

Traditional shared-world platforms (Second Life, Discord, phpBB) hard-code moderation into server admin roles, creating all-or-nothing censorship or unmoderated chaos. Because ID already commits to **accept-all ingest with writer-set trust views** (`IDEA-0005`, `IDEA-0008`), moderation becomes an ordinary, replaceable, user-chosen app category:

1. **Labeler Apps** subscribe to public boards/streams/assets, run either human review queues (`IDEA-0366`) or deterministic heuristics (e.g., spam link detector, decompression-bomb/epilepsy-strobe asset screener), and emit signed `ModerationLabel { target_id, label: "spam"|"nsfw"|"strobe"|"impersonation", reason, evidence_ref, expires_at? }`.
2. **Policy Composition:** A user or world host subscribes to one or more labelers (`subscribe(labeler_a: hide("spam"), warn("nsfw"))`), which composes monotonically with local mute/blocklists and `#5970` presentation policies.
3. **Appeals & Transparency:** Because labels are signed graph objects linked to the target, a separate **Appeals App** can inspect active labels, file signed counter-evidence, and publish transparent delist logs (`doc/2026-11-28T08-36-00Z_ops_id16502_delist_transparency_appeals`) — usable identically by a 5-friend private hub or a 10,000-member public community.

#### C. Level 6 Gatherer / Phase-Pipeline Shells (Worked Architecture: Tournament Bracket Runner)

A multi-round chess/poker tournament spanning dozens of independent match worlds illustrates why Level 6 pipelines are indispensable:

- **Phase 1 (Gather — Impure Shell):** Queries registered player identities, polls `AppResult` / `match_audit` signed receipts (`pkgs/id/book/research/research-apps-backlog.md:12`) from finished match worlds across local or remote peers, freezes all verified receipts + participant roster + ruleset version into an immutable content-addressed `PhaseInputBundle` blob (`blake3:in_1`).
- **Phase 2 (Compute — L1 Pure Roc App):** Invokes pure Swiss/double-elimination pairing + Elo/Glicko-2 calculator `pair_round(in_1) -> (standings, next_pairings, bracket_ui)` with zero network/clock/RNG impurity.
- **Phase 3 (Act — Impure Shell):** Mints scoped world invites for the next round's matches, posts `AppResult` standings to the global stream, and appends `{ phase: k, input_digest, pure_app_digest, output_digest }` to the tournament's Track B linked-list journal (`IDEA-0449`).
- **Reproducibility Payoff:** Any disputed pairing or rating can be independently replayed months later by feeding `blake3:in_1` into `pure_app_digest` offline on any peer — proving fairness even when original match hosts have gone offline.

---

## 2. Starter Conformance Library (`IDEA-0452`) — Built Over Our 42 Landed Apps

`PROMPT.md` §Track F frames the starter app library as _"the conformance suite in disguise: if the platform can't host a good chess, a good poker, a good Asteroids, and a good solitaire with the same component set, the platform is missing something."_ Before prescribing new apps, we audit what our **42 landed apps on `main`** already prove — and exactly where the platform still breaks.

### 2.1 Complete Verified Audit of the 42 Landed Apps on `main`

Inspected programmatically via GitHub GraphQL across all 42 `pkgs/id/apps/*/app.toml` manifests on `main` (`2026-12-02`, post-PR `#18429`): **42/42 apps** carry valid `app.toml` manifests; **25** default to `semantic`, **11** to `screen`, and **6** to `text`; **18** declare `purity = "pure"` and **24** declare `purity = "impure"`; **39/42** support escape-free `line_mode = true` (`roc-stdio`), with only the 3 real-time `time.tick` arcade games (`asteroids`, `pacifism`, `space-invaders`) setting `line_mode = false`.

| Domain                            | Count | Landed App IDs on `main` (`pkgs/id/apps/*`)                                                                                               | Default Surface                        | Purity (`app.toml`)                                                                       | Conformance Capabilities Already Exercised                                                                                                                                                                                                                                                                                |
| --------------------------------- | ----: | ----------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Games & Simulations**           |    12 | `chess`, `checkers`, `tic-tac-toe`, `territory`, `space-invaders`, `asteroids`, `pacifism`, `orbit`, `burrow`, `colony`, `cells`, `chip8` | 11 `screen`, 1 `text` (`tic-tac-toe`)  | 6 `pure`, 6 `impure` (`players` or `time.tick`)                                           | Deterministic fixed-point physics (`asteroids`, `pacifism`), turn-taking & 2–8 seat rosters (`chess`, `checkers`, `territory`), tick-ordered arcade (`orbit`, `space-invaders`), grid excavation/conserved resources (`burrow`, `colony`), cellular automata (`cells`), pure bytecode VM (`chip8`), `AppResult` emission. |
| **Social & Comms**                |     6 | `irc`, `phpbb`, `twitter`, `instagram`, `sticky-didit`, `lounge`                                                                          | 5 `semantic`, 1 `text` (`lounge`)      | 6 `impure` (`chat.*`, `boards`, `feed`, `media.put`, `document.put`, `players`, `time.*`) | Multi-channel chat, nested forums/polls, microblogging/ATProto DIDs, BLAKE3 photo refs, WriterSet habit evaluation (`sticky-didit`), arrival presence (`lounge`).                                                                                                                                                         |
| **Knowledge & Graph**             |     6 | `notion`, `obsidian`, `jira`, `core-graph`, `mind-map`, `sketch`                                                                          | 6 `semantic`                           | 2 `pure` (`mind-map`, `sketch`), 4 `impure` (`notes`, `graph.*`, `issues`, `layout.self`) | Verbatim YAML frontmatter & wikilinks (`obsidian`), typed block databases (`notion`), Kanban + DAG cycle rejection (`jira`), Rummager/Cobweb transclusion (`core-graph`), tree cross-links (`mind-map`), vector strokes with owner undo (`sketch`).                                                                       |
| **Viewers & Compute**             |     7 | `docs-viewer`, `decks`, `image-viewer`, `media-viewer`, `sheets`, `notebook`, `file-explorer`                                             | 7 `semantic`                           | 4 `pure`, 3 `impure` (`exec.python`, `client.file.read`)                                  | PDF 1.4/EPUB/Markdown + `id-pdf` export, slide decks, EXIF/terminal graphics ladder, WebVTT captions + MediaStream bounds, sandboxed reactive Python DAGs (`sheets`, `notebook`), confined FS + BLAKE3 browsing (`file-explorer`).                                                                                        |
| **Protocol Viewers**              |     5 | `html-viewer`, `gopher-viewer`, `gemini-viewer`, `telnet-viewer`, `ssh-viewer`                                                            | 1 `semantic` (`html-viewer`), 4 `text` | 5 `impure` (`http.fetch`, `net.connect`)                                                  | Sanitized HTML5 + `<embed-slot>`, RFC 1436 Gopher, Gemini TLS TOFU + status codes, RFC 854 Telnet IAC + `#13929 Q4` plaintext gate, SSH-2.0 + `#5902` OSC 133 vs PTY.                                                                                                                                                     |
| **Discovery, Layout & Utilities** |     6 | `graph-explorer`, `qr`, `qotd`, `recommendations`, `layout`, `default-view`                                                               | 6 `semantic`                           | 6 `pure` (`layout` & `default-view` use pure `layout.self`)                               | D5 polar graph (`graph-explorer`), ISO/IEC 18004 QR + D1 URI (`qr`), deterministic QOTD, read-authority recs, pure `Embed`-only recursive layout (12 presets, XL/LG/MD/SM breakpoints), 5-region default home.                                                                                                            |

**Key Audit Finding:** Six apps that `pkgs/id/book/research/clients.md` (Nov 23) framed as future proposals (`colony`, `orbit`, `burrow`, `cells`, `sketch`, `mind-map`) are **already landed as packaged multi-platform Roc apps** on `main` (`IDEA-0365`, `IDEA-0372`, `IDEA-0374`, `IDEA-0377` require Phase 2 reconciliation!). Conversely, the audit exposes **four glaring conformance blind spots**:

1. **Zero Calculators** (missing exact decimal math, stack/journal tape, bit-grid controls, optional live FX fetch, and 2D function plotting across SVG/Kitty/Braille).
2. **Zero Calendars** (missing timezone/recurrence pinned-dependency reproducibility, `schedule.at` alarms, multi-writer CRDT scheduling, and free/busy privacy projection).
3. **Zero Hidden-Information / Card / Dice Games** (missing per-viewer view projection, commit-reveal / verifiable RNG, and private-hand redaction in journals!).
4. **Zero Continuous-Pointer / Multi-Player Real-Time Action Benchmarks** (existing real-time games `asteroids`/`pacifism`/`space-invaders` are single-player keyboard games; none stress 2–4 player real-time lockstep latency or high-frequency mouse/touch paddle/drag precision).

### 2.2 The Calculator Family (5 Distinct Conformance Apps)

One "calculator app" tests almost nothing; a **5-app calculator family** systematically exercises Track G's purity ladder (L1 → L3 → L5), numerical determinism (`research-developer.md:42-51`), and multi-rung visual translatability:

| App ID          | Role & Feature Set                                                                                                                                                                                                                    | Track G Level                                          | Capabilities Required / Optional                                     | Key Platform Capabilities Conformance-Tested                                                                                                                                                                                                                                                                                      | Cross-Platform Rendering Ladder                                                                                                                                                                                                                                                     |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ | -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `calc-basic`    | Four-function + percent/memory (`M+`/`MR`/`MC`), exact base-10 arithmetic via Roc `Dec` (128-bit fixed-point so `0.1 + 0.2 == 0.3`!)                                                                                                  | **L1** Pure                                            | Required: none (`platform-pure.roc`)                                 | Zero-import `wasm32` size baseline (`< 40 KiB` target `[Speculation]`), `Ui.roc` button grid + keyboard numpad parity, `roc-stdio` REPL (`2 + 2` → `4`), `roc-gemini` `10` input prompt, `roc-html` zero-JS form POST.                                                                                                            | Web/HTML: semantic button grid + live display; TUI: box-drawn keypad + expr line; Gemini/Stdio: line prompt + exact answer.                                                                                                                                                         |
| `calc-sci-rpn`  | Dual Algebraic / RPN stack mode, trig/log/exp/complex/stats, persistent scrollable calculation tape, variable bindings, undo/branch                                                                                                   | **L3** Journal-pure                                    | Required: `journal.append`, `journal.read` (`IDEA-0449`)             | Graph-native linked-list journal (`starting_id`/`latest_id`), time-travel undo/replay (`IDEA-0456`), deterministic transcendental math across x86-64/ARM64/WASM (pinned pure-Roc CORDIC/Taylor or canonicalized `F64` NaN policy per `research-developer.md:49`).                                                                 | Web/TUI: split tape + stack + keypad (`id-layout`); Stdio: `push 3`, `push 4`, `hypot` → `5`.                                                                                                                                                                                       |
| `calc-prog`     | Bitwise (`AND`/`OR`/`XOR`/`NOT`/`SHL`/`SHR`/`ROL`/`ROR`), signed/unsigned width selector (`8/16/32/64/128`), simultaneous `BIN`/`OCT`/`DEC`/`HEX` + interactive 64-bit toggle strip + IEEE-754 float bitfield inspector + endian swap | **L1** Pure                                            | Required: none                                                       | Dense interactive `widget/1` toggle controls (64 individually focusable bit switches with keyboard navigation and screen-reader labels per `research-clients.md:35-39`), exact wrapping/overflow integer semantics (`I8..I128`, `U8..U128`).                                                                                      | Web/HTML: interactive bit-grid + multi-base readouts; TUI: 8-bit grouped bit rows `[0..63]` with cursor toggle; Stdio: `set 0xDEAD`, `shl 4`, `bits`.                                                                                                                               |
| `calc-units-fx` | Dimensional analysis & SI/imperial unit conversion (type-checked dimensions catching `meters + seconds`) + multi-currency FX conversion                                                                                               | **L5** Fetch-impure (degrades to **L1** Pure offline!) | Required: none · Optional: `http.fetch:<ecb_or_fx_feed>`, `time.now` | **Canonical Track D optional-capability conformance test (`IDEA-0446`):** when `http.fetch` is granted, fetches timestamped FX rates and records the exact rate snapshot in provenance; when denied or offline, degrades cleanly to bundled pinned rate table with visible staleness banner — zero crash, zero silent fake rates! | Semantic form/select pairs + provenance badge (`"Rates: pinned 2026-12-01 (offline)"` vs `"Fetched 19:30Z"`).                                                                                                                                                                       |
| `calc-graph`    | 2D function plotter (`y = f(x)`, parametric `(x(t), y(t))`, polar `r(θ)`), viewport pan/zoom, root/extrema/intersection/numeric-integral solver, multi-curve legend                                                                   | **L1** Pure                                            | Required: none · Optional: `surface.vector` / `surface.kitty`        | **Canonical visual translatability conformance test (Track D):** proves one pure mathematical curve description renders crisply on EVERY shell without losing numeric insight when pixels are unavailable.                                                                                                                        | Web/HTML: `<svg>` vector plot; Kitty/Native: 120 fps raster/vector canvas; Standard TUI: **Unicode Braille (`U+2800..U+28FF`, 2×4 sub-pixel resolution per cell!)** + ANSI curve colors; Gemini/Stdio/Screen-Reader: ASCII sparkline + exact sampled table + roots/extrema summary! |

### 2.3 The Calendar Family (2 Conformance Apps)

| App ID         | Role & Feature Set                                                                                                                                                                                                                                                                                                                     | Track G Level                       | Capabilities Required / Optional                                                                                                                                     | Key Platform Capabilities Conformance-Tested                                                                                                                                                                                                                                                                                                                                                                                                          |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cal-personal` | Month / Week / Day / Agenda views, event creation/editing, RFC 5545 iCalendar (`.ics`) import/export (`VEVENT`, `RRULE` recurrence expansion, `EXDATE`, `VTIMEZONE`) `[Bibliographic reference: Desruisseaux, RFC 5545, Internet Calendaring and Scheduling Core Object Specification (iCalendar), 2009; full text not fetched on VM]` | **L2/L3** Repro-deps + Journal-pure | Required: `journal.append`, `journal.read`, `dep.tzdb:<iana_version>` · Optional: `schedule.at`, `schedule.cancel`, `notify`, `client.file.read` (for `.ics` import) | Proves **pinned dependency reproducibility** (IANA timezone database version pinned as an explicit content-addressed dependency so recurring event expansion across DST transitions is identical across peers/years!), exercises `RocCap.schedule_at_request` / `schedule_cancel_request` (`RocCap.roc:151-173`) for real alarms, and tests dense semantic `table` (month grid) collapsing cleanly to `list` (agenda) on SM screens, TUI, and Gemini! |
| `cal-shared`   | Group / team / world shared calendar, availability polling, attendee RSVPs (`ACCEPTED`/`TENTATIVE`/`DECLINED`), room/resource booking, cross-world event links (`id://`)                                                                                                                                                               | **L4** Graph-contained              | Required: `graph.query`, `graph.subscribe`, `graph.mutate`, `players`, `view.per_viewer` (Proposal R2!) · Optional: `schedule.at`, `notify`, `bridge.caldav`         | Exercises **multi-writer CRDT conflict resolution** (concurrent edits to event title/time + double-booking detection for exclusive rooms), **capability-filtered free/busy projection** (viewers without `calendar.read_details` see `[Busy 14:00–15:00]` without leaking private titles/attendees!), timezone localization per viewer (without mutating authoritative UTC/tzdb event state), and i18n/RTL week-start preferences (Sun/Mon/Sat).      |

### 2.4 Classic Games Conformance Matrix (32 Games: 12 Landed + 20 New Gaps)

Each game below is selected NOT for novelty, but because it isolates a specific platform, protocol, rendering, or security invariant. Together they form the **32-game Starter Conformance Suite** (`IDEA-0452`):

|   # | Game                                       | Genre        | Status on `main`              | Purity Level                                           | Hidden Info?                                                                                    | RNG / Verifiable?                          | Timing / Input Class                                                     | Exact Platform & Protocol Capabilities Conformance-Tested                                                                                                                                                                                                                                                                                                      |
| --: | ------------------------------------------ | ------------ | ----------------------------- | ------------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
|   1 | `tic-tac-toe`                              | Board        | **LANDED**                    | L1 Pure                                                | No                                                                                              | None                                       | Turn-based, line-stdio                                                   | Minimal 2-player reducer oracle, zero-import baseline, `match_audit` v0 (`roc.md:103`).                                                                                                                                                                                                                                                                        |
|   2 | `chess`                                    | Board        | **LANDED**                    | L3 (`players`)                                         | No                                                                                              | AI PRNG (seeded)                           | Turn-based, 2P + weak AI + spectators                                    | Complex deterministic rule engine (castling, en passant, promotion, pins), seat handover to AI (`chess/game/Game.roc:42-51`), `#14862` / `#15112` 3-machine play.                                                                                                                                                                                              |
|   3 | `checkers`                                 | Board        | **LANDED**                    | L3 (`players`)                                         | No                                                                                              | AI PRNG (seeded)                           | Turn-based, multi-jump sequences                                         | Multi-step forced-capture turns, shared `AppResult` match records (`#14862`).                                                                                                                                                                                                                                                                                  |
|   4 | `territory`                                | Board        | **LANDED**                    | L3 (`players`)                                         | No                                                                                              | None                                       | Turn/async 8-player grid                                                 | Up to 8 concurrent seats, adjacency rules, `Screen` cursor + border projection (`clients.md:16`).                                                                                                                                                                                                                                                              |
|   5 | `go`                                       | Board        | **NEW GAP**                   | L3 (`players`, `journal`)                              | No                                                                                              | None                                       | Turn-based (9×9 / 13×13 / 19×19)                                         | Large intersection grid (19×19 = 361 points stressing viewport scaling & keyboard/pointer targeting), Ko/superko cycle detection over full journal history, dead-stone scoring agreement negotiation, SGF import/export.                                                                                                                                       |
|   6 | `othello` (Reversi)                        | Board        | **NEW GAP**                   | L3 (`players`)                                         | No                                                                                              | None                                       | Turn-based, 8×8 grid                                                     | Legal-move highlighting without altering rules, forced-pass transitions, custom piece tileset slot test (§5).                                                                                                                                                                                                                                                  |
|   7 | `connect-4`                                | Board        | **NEW GAP**                   | L1/L3                                                  | No                                                                                              | None                                       | Turn-based, 7×6 gravity grid                                             | Column-drop single-axis input (trivially playable via `roc-stdio`, `roc-gemini` numbered links `[1..7]`, ESP32 rotary knob `#13647`!).                                                                                                                                                                                                                         |
|   8 | `mancala` (Kalah)                          | Board        | **NEW GAP**                   | L1/L3                                                  | No                                                                                              | None                                       | Turn-based, cyclic pit sowing                                            | Variable-count pit counters, extra-turn chaining, minimal semantic-list accessibility oracle (zero 2D grid required!).                                                                                                                                                                                                                                         |
|   9 | `backgammon`                               | Board / Dice | **NEW GAP**                   | L3 (`players`, `rng.verifiable`)                       | No                                                                                              | **2d6 Dice (fairness-critical!)**          | Turn-based + doubling cube                                               | Combines deterministic board moves with **verifiable fair dice** (prevents host/peer rigged rolls!), pip-count invariants, doubling-cube offer/accept/drop negotiation protocol.                                                                                                                                                                               |
|  10 | `battleship`                               | Board        | **NEW GAP**                   | L3 (`players`, `view.per_viewer`)                      | **YES** (ship grids!)                                                                           | Optional commit-reveal                     | Turn-based 2P hidden placement                                           | **Simplest hidden-information conformance oracle:** two private 10×10 boards + shared hit/miss radar; proves `view_for(model, viewer)` never leaks opponent ships AND tests hash-commitment (`BLAKE3(layout                                                                                                                                                    |     | salt)`) verification on game end! |
|  11 | `solitaire` (Klondike)                     | Card         | **NEW GAP**                   | L1/L3                                                  | **Partial** (face-down stock/tableau)                                                           | Seeded deck shuffle (deterministic deal #) | Single-player, multi-card drag/select                                    | Drag-and-drop AND accessible keyboard `select-source → move-to-pile` equivalence (`research-clients.md:33`), reproducible daily deal seeds (leaderboard fairness via `AppResult`), custom card-deck asset slots (§5), hint/undo journal.                                                                                                                       |
|  12 | `poker` (Texas Hold'em)                    | Card         | **NEW GAP**                   | L3/L4 (`players`, `view.per_viewer`, `rng.verifiable`) | **YES (CRITICAL)** (2 private hole cards × N seats + undealt deck!)                             | **Verifiable shuffle / fair dealer**       | Turn-based 2–9P + spectators + blinds/side-pots                          | **Flagship Hidden-Information & Multi-Seat Conformance Test:** per-viewer hand projection (`Viewer::Seat(p)` vs `Viewer::Spectator` sees ONLY face-up community cards + masked backs until showdown!), delayed-spectator mode (optional N-hand delay), side-pot exact integer math (`IDEA-0044` token integration ready), timeout auto-fold via `schedule.at`. |
|  13 | `hearts`                                   | Card         | **NEW GAP**                   | L3 (`players`, `view.per_viewer`)                      | **YES** (4×13 hands + simultaneous 3-card pass!)                                                | Fair 52-card deal                          | **Simultaneous commit phase** + trick-taking                             | Tests **simultaneous secret submission** (all 4 players pass 3 cards before any sees what they received!), follow-suit rule enforcement, trick history, multi-hand scoring to 100.                                                                                                                                                                             |
|  14 | `spades`                                   | Card         | **NEW GAP**                   | L3 (`players`, `view.per_viewer`)                      | **YES** (4×13 hands)                                                                            | Fair 52-card deal                          | Partnerships (2v2), bidding + trick-taking                               | Team/partnership seat roles, Nil/Blind-Nil bidding (Blind Nil bids _before_ revealing own hand — proving **conditional self-redaction** in `view_for`!).                                                                                                                                                                                                       |
|  15 | `bridge` (Contract)                        | Card         | **NEW GAP**                   | L3 (`players`, `view.per_viewer`)                      | **YES** (4×13 + **Dummy hand revealed to all** after opening lead!)                             | Duplicate-board seeded deals               | Bidding auction + Dummy control                                          | **Dynamic visibility transition:** Dummy's 13 cards transition from private → public mid-hand AND Declarer submits moves _for Dummy's seat_ (delegated seat input authority!). Duplicate Bridge tournaments also test Level 6 Gatherer cross-table IMP/matchpoint scoring!                                                                                     |
|  16 | `uno` / `crazy-eights`                     | Card         | **NEW GAP**                   | L3 (`players`, `view.per_viewer`)                      | **YES** (variable hand sizes)                                                                   | Fair shuffle + reshuffle discard           | 2–8P turn order reversals, skips, wild color choice                      | Variable participant count, dynamic turn-direction reversal, dynamic `form`/choice prompts (choose wild color), accessibility color-blind symbol redundancy (`#6010` — color alone never conveys suit!).                                                                                                                                                       |
|  17 | `hanabi`                                   | Card         | **NEW GAP**                   | L3 (`players`, `view.per_viewer`)                      | **YES (INVERTED!)** (you see everyone's cards **EXCEPT your own**!)                             | Fair deck deal                             | Cooperative 2–5P, strict information-channel rules                       | **Ultimate `view_for` Inversion Test:** proves per-viewer projection isn't just "show own hand, hide others" — Hanabi hides _your own_ hand while showing _every other seat's_ hand! Also tests constrained clue actions (cannot leak extra bits through UI).                                                                                                  |
|  18 | `codenames`                                | Word / Card  | **NEW GAP**                   | L3 (`players`, `view.per_viewer`)                      | **YES (ROLE-BASED!)** (2 Spymasters see 5×5 color key; Operatives/Spectators see neutral grid!) | Seeded word-pack + keycard                 | Asymmetric team roles (Spymaster vs Operative)                           | Proves **role-based view projection** (`ViewerRole::Spymaster` vs `ViewerRole::Operative`), user-supplied localized word-pack blobs (`IDEA-0450`), team chat scoping (spymaster silence rule), zero-JS `roc-html`/`roc-gemini` playability.                                                                                                                    |
|  19 | `yahtzee`                                  | Dice         | **NEW GAP**                   | L3 (`players`, `rng.verifiable`)                       | No                                                                                              | **5d6 × 3 rolls/turn**                     | Turn-based 1–8P, hold/reroll toggles                                     | Multi-toggle checkbox/button UI (`hold` dice 1..5), deterministic scorecard upper/lower bonus validation, `roc-stdio` & `roc-gemini` effortless play, solo high-score & multiplayer modes.                                                                                                                                                                     |
|  20 | `farkle`                                   | Dice         | **NEW GAP**                   | L3 (`players`, `rng.verifiable`)                       | No                                                                                              | **1–6d6 push-your-luck**                   | Variable dice count, bank-or-roll state machine                          | Subset selection of scoring dice, hot-dice rollover, bust detection, fast turn pacing over REST/HTTP/Gemini.                                                                                                                                                                                                                                                   |
|  21 | `liars-dice` (Perudo)                      | Dice         | **NEW GAP**                   | L3 (`players`, `view.per_viewer`, `rng.verifiable`)    | **YES** (private cup of 1–5 dice per seat until challenge reveal!)                              | Private per-seat dice RNG                  | 2–8P bidding + challenge reveal                                          | Combines hidden per-seat private RNG with atomic reveal-all on `"Dudo!"`/`"Liar!"` challenge — ideal minimal test for commit-reveal dice under P2P without full deck-shuffle complexity!                                                                                                                                                                       |
|  22 | `craps` (Pass/Don't Pass)                  | Dice         | **NEW GAP**                   | L3/L4 (`players`, `rng.verifiable`)                    | No                                                                                              | **2d6 shooter rolls**                      | Multi-bet state machine (Come-Out / Point phases)                        | Concurrent multi-participant wagers on a single shared shooter state machine, exact rational odds payouts, optional currency/token capability seam (`IDEA-0044`).                                                                                                                                                                                              |
|  23 | `asteroids`                                | Arcade       | **LANDED**                    | L3 (`time.tick`)                                       | No                                                                                              | Seeded xorshift                            | Real-time 1P fixed-point toroidal                                        | Fixed-point integer vector physics, wraparound collision (`asteroids/game/Game.roc:5-13`).                                                                                                                                                                                                                                                                     |
|  24 | `space-invaders`                           | Arcade       | **LANDED**                    | L3 (`time.tick`)                                       | No                                                                                              | Seeded                                     | Real-time 1P formation shooter                                           | Classic tick-driven arcade loop, `Screen` sprite projection, `#14938`.                                                                                                                                                                                                                                                                                         |
|  25 | `pacifism`                                 | Arcade       | **LANDED**                    | L3 (`time.tick`)                                       | No                                                                                              | Seeded                                     | Real-time 1P arena + gates                                               | High-entity-count arena collision & gate detonation (`pacifism/app.toml`).                                                                                                                                                                                                                                                                                     |
|  26 | `orbit`                                    | Arcade       | **LANDED**                    | L1/L3 Pure                                             | No                                                                                              | None                                       | Deterministic lockstep tick (`clients.md:70`)                            | Tick-ordered shooting oracle, frame-drop/pause invariance (`IDEA-0374`).                                                                                                                                                                                                                                                                                       |
|  27 | `burrow`                                   | Arcade       | **LANDED**                    | L1 Pure                                                | No                                                                                              | None                                       | Grid digger puzzle/action                                                | Soil excavation vs solid rock collision oracle (`clients.md:71`).                                                                                                                                                                                                                                                                                              |
|  28 | `colony`                                   | Sim          | **LANDED**                    | L1 Pure                                                | No                                                                                              | None                                       | Grid worker simulation                                                   | Conserved ore invariant & duplicate-event idempotence (`IDEA-0365`).                                                                                                                                                                                                                                                                                           |
|  29 | `cells`                                    | Sim          | **LANDED**                    | L1 Pure                                                | No                                                                                              | None                                       | Cellular automaton (B3/S23)                                              | Snapshot-mid-run ECS equivalence oracle (`clients.md:72`).                                                                                                                                                                                                                                                                                                     |
|  30 | `chip8`                                    | VM / Arcade  | **LANDED**                    | L1 Pure                                                | No                                                                                              | Seeded PRNG                                | Bytecode VM (64×32 1bpp)                                                 | Fixed-capability VM running arbitrary ROM hex bytes purely inside Roc (`chip8/game/Game.roc`).                                                                                                                                                                                                                                                                 |
|  31 | `tetris` (Block Stacker)                   | Arcade       | **NEW GAP**                   | L3 (`time.tick`)                                       | No (next-queue 7-bag seeded)                                                                    | 7-bag deterministic permutation            | **Latency-sensitive DAS/ARR** + lock delay + SRS wall-kicks              | Stress-tests **input timing & repeat semantics** (key-down/key-up vs terminal key-repeat, hard-drop determinism, 60 Hz Kitty/Web vs 10 Hz TUI degraded mode), garbage-line multiplayer (1v1 / 99-player battle royale scaling test!).                                                                                                                          |
|  32 | `pong` / `breakout` & `lightcycles` (Tron) | Arcade       | **NEW GAP** (3 tiny variants) | L3 (`time.tick`, `players`)                            | No                                                                                              | None                                       | **2–4P simultaneous real-time** + continuous pointer/paddle (`breakout`) | Tests **multi-player real-time latency budgets** (Track E: why REST polling fails at 30–60 Hz while WS/iroh QUIC succeeds!), continuous pointer coordinate input (`breakout`), and 4-player lockstep / rollback determinism (`lightcycles`).                                                                                                                   |

_(Note: Adding `snake` and `maze-chase` [Pac-Man-class] + `bomber-grid` [4P arena] as quick follow-ons brings the suite cleanly to 35 games; the 32 rows above cover 100% of distinct platform capability axes.)_

### 2.5 Deep Dive: Solving Hidden Information & Fair Randomness Across Local-First P2P AND Heavy Hubs

Card games (`poker`, `hearts`, `spades`, `bridge`, `hanabi`, `codenames`, `uno`), `battleship`, and `liars-dice` expose the single biggest architectural blind spot in ID's current app stack: **every existing world view (`view : model -> Str`) and world record stream (`records : model -> Str`) is broadcast identically to every viewer**, and **journal replay assumes every participant can read every event**.

We prescribe a clean **two-tier architecture** that works both for a hosted hub AND for 2+ friends over an iroh ticket with zero central infrastructure:

#### Tier A — Host-Mediated Per-Viewer Projection (Default for Trusted Host / Friend-Hosted Server / Community Hub)

1. **Plaza ABI v2 Per-Viewer Entrypoints (Proposal R2, §6):**
   - `view_for : model, Viewer -> Str` and `layout_for : model, Viewer, U64, U64 -> Str` where `Viewer := [Seat(U64), Role(U64, Str), Spectator, PublicArchive]`.
   - `records_for : model, Viewer -> Str` splits **public records** (board state, pot size, betting actions, revealed showdown hands) from **private records** (each player's hole cards or private cup).
   - **Host Enforcement:** The authoritative host (`WorldHub`) runs the Roc guest inside Wasmtime, calls `view_for(model, Seat(pid))` per connected seat (for 2–9 active seats) and calls `view_for(model, Spectator)` **exactly once per tick** and fans out that single cached frame to 1,000+ spectators!
2. **Redacted vs. Auditable Replay Journals:**
   - During a live hand, the host journals _sealed_ dealer/private events (`EncryptedEvent { hand_id, ciphertext, commitment_blake3 }` or host-private side-log) while broadcasting only `Viewer::Spectator`-safe public transitions.
   - At **Showdown / Hand Complete**, the host reveals the hand's deterministic RNG seed / commitment preimage into the public journal (excluding folded mucked hands per table rules, or sealing them with per-player reveal keys), enabling full `match_audit` post-hand verification without leaking live cards!
   - **Friend-Hosting Fit:** When Alice hosts a Friday-night Poker world on her laptop and invites Bob, Carol, and Dave via an iroh ticket, Alice's local `id serve` process enforces `view_for` so Bob/Carol/Dave never receive each other's hole cards over the wire. (Alice, as host operator, could inspect her own RAM — which is identical to Alice dealing physical cards in her living room; if players do not trust the host, they opt into Tier B.)

#### Tier B — Trustless Cryptographic Fair Play (Optional Capability Profile for Untrusted Hosts & Pure P2P)

For competitive stakes or peer-to-peer play where **no single peer is trusted as dealer**:

1. **Commit-Reveal for Hidden Placements & Dice (`battleship`, `liars-dice`, `yahtzee`, `backgammon`):**
   - Each player commits `C_i = BLAKE3(secret_i || nonce_i)` as a signed world event before acting; for fair shared dice (`backgammon`, `yahtzee`), all $k$ active seats commit random 256-bit nonces $r_i$, then reveal $r_i$, deriving `seed = BLAKE3(r_1 || ... || r_k || turn_seq)`. No single peer (not even the host!) can bias the roll; withholding a reveal forfeits the turn after a `schedule.at` timeout.
   - This adds **1 extra round-trip** per roll (~20–100 ms over iroh QUIC / WebSocket) — completely imperceptible in turn-based dice/board games!
2. **Mental Poker / Verifiable Shuffles (`poker`, `hearts`, `bridge`):**
   - Uses commutative encryption (Shamir, Rivest, & Adleman 1981, _"Mental Poker"_, in _The Mathematical Gardner_, pp. 37–43 `[Bibliographic reference; full text not fetched on VM]`) or modern curve-based zero-knowledge verifiable shuffles (e.g., Barnett & Smart 2003, _"Mental Poker Revisited"_, Cryptography and Coding LNCS 2898 `[Bibliographic reference; full text not fetched on VM]`, / Bayer–Groth shuffle proofs `[Bibliographic reference; full text not fetched on VM]`) exposed as an **optional host crypto capability** (`crypto.verifiable_shuffle` — NEVER hand-rolled in pure Roc over JSON!).
   - **Tradeoff Honesty:** Multi-party Mental Poker requires $O(N)$ sequential encryption/shuffle rounds per deal (typically 200–800 ms for 6–9 players `[Speculation]`) and aborts a hand if a seated peer disconnects before supplying decryption shares. Therefore, ID should **make Tier A (`view_for` + post-hand seed reveal) the default starter capability** and treat Tier B (`crypto.verifiable_shuffle`) as an opt-in Track D capability profile for trustless competitive tables!

---

## 3. Emulators & Fantasy Consoles as Fixed-Capability Platform Hosts (`IDEA-0453`)

### 3.1 Honest Repository Baseline (Pico-8 Verification)

`PROMPT.md` §Track F notes _"Pico-8 support exists as a reference point."_ A thorough read-only audit of `developing-today/code` `main` (`2026-12-02`) via GitHub Code Search (`pico8 OR pico-8 repo:developing-today/code`), GitHub Issue Search (open + closed), `pkgs/id/book/SUMMARY.md`, and all `pkgs/id/book/research/*.md` chapters found **zero Pico-8 source files, issues, or design records on `main`**. What _does_ exist as verified, concrete prior art in the `developing-today` ecosystem is:

1. **`pkgs/id/apps/chip8/`** (landed on `main` via PR `#18429`, 762 lines of pure Roc in `game/Game.roc`, derived from `developing-today/chip` ChipLox): a pure zero-import CHIP-8 bytecode VM with 4 KiB RAM, 64×32 monochrome framebuffer, 16-key keypad, and deterministic JSON/text step debugger.
2. **`doc/2026-11-23T22-00-25Z_research_roc-ecosystem/{platforms.md,talks-releases-showcases.md}`**: explicitly surveys **`lukewilliamboswell/roc-wasm4`** (UPL-1.0, last pushed `2026-11-25`) and **Rocci Bird**, a WASM-4 Flappy Bird clone in <1,000 lines of Roc that compiled to a **31 KiB** `.wasm` binary as the feature-parity proof for Roc's new Zig compiler!

Treating **PICO-8** as the canonical external design benchmark alongside **WASM-4**, **TIC-80**, **Pyxel**, **Glulx/Glk**, and **Libretro** grounds `IDEA-0453` in real, verifiable specifications.

### 3.2 Verified Hardware & Capability Specification Matrix

Every figure in the table below was verified directly from upstream primary documentation or source headers on `2026-12-02`:

| System                                             | Primary Source & License                                                                                          | Display & Palette                                                                                                                        | Memory & Cart / Storage Limits                                                                                                              | Input & Audio                                                                                                                                                     | Execution / ABI Model                                                                                                                                                                                                                                                                    | Fit as an ID Platform Host                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **PICO-8 v0.2.7** _(reference benchmark)_          | Lexaloffle Official Manual (`lexaloffle.com/dl/docs/pico-8_manual.txt`, proprietary)                              | 128×128 px, fixed 16-color palette; 128+128 8×8 sprites; 128×32 (+shared) tilemap                                                        | 32 KiB `.p8.png` cart (steganographic PNG); 8,192 Lua tokens; 4M VM insts/sec                                                               | 6-btn gamepads (2P+); 4-ch chiptune synth (64 SFX)                                                                                                                | Custom P8 Lua 5.2 VM (`_init`, `_update`/`_update60`, `_draw`), SDL2 host                                                                                                                                                                                                                | **Reference & clean-room cart interop only** — closed-source engine cannot be embedded into open ID; clean-room `.p8` runner (MIT/Rust) or PICO-8-shaped Roc profile is viable.                                                                                                                                                                                                                                                                                 |
| **WASM-4**                                         | `aduros/wasm4` (ISC; `memory.md`, `functions.md`) + `lukewilliamboswell/roc-wasm4` (UPL-1.0; `platform/main.roc`) | 160×160 px, 4-color 2bpp palette (6,400 B framebuffer at `$00a0..$199f`)                                                                 | **64 KiB fixed linear memory** (`$19a0..$ffff` = 58,976 B program RAM); **1,024 B persistent disk** (`diskr`/`diskw`)                       | 4 gamepads (1 B each: D-pad + 2 btns) + mouse (`$001a..$001e`) + **`NETPLAY` byte** (`$0020`, 4P); 4-ch synth (`tone`: pulse1/2, triangle, noise w/ ADSR + sweep) | **Pure WebAssembly!** Exports `start()`, `update()` (60 Hz); imports `env.memory` (64 KiB) + 11 tiny drawing/sound/disk functions (`blit`, `blitSub`, `line`, `hline`, `vline`, `oval`, `rect`, `text`, `tone`, `diskr`, `diskw`, `trace`). **Runs Roc natively today via `roc-wasm4`!** | **TIER-1 PRIMARY TARGET.** Tiny 64 KiB deterministic state = trivial 64 KiB snapshots, instant rollback netcode over iroh, direct `Wasmtime` execution with an 11-import fixed allowlist, and immediate Roc compatibility!                                                                                                                                                                                                                                      |
| **TIC-80**                                         | `nesbox/TIC-80` (MIT; `README.md`, `include/tic80.h`, `src/tic.h`, `src/api.h`, `src/api/wasm.c`)                 | 240×136 px (`TIC80_WIDTH`/`HEIGHT`), 16-color 4bpp (`TIC_PALETTE_SIZE = 16`, 2 palettes); 512 8×8 sprites (2 banks); 240×136 map         | **96 KiB RAM** (`16 KiB` VRAM + `80 KiB` RAM); 4 WASM pages (`256 KiB`); **1 KiB persistent** (`TIC_PERSISTENT_SIZE`); up to 8×64 KiB banks | 4 gamepads × 8 btns + mouse + keyboard; 4-ch 44.1 kHz synth (64 SFX, 8 tracks, 60 patterns)                                                                       | Multi-language (14 scripting langs incl. Lua/Fennel/JS/Scheme/Forth + WASM via `wasm3`); `BOOT`, `TIC` (60 fps), `SCN`/`BDR` scanline callbacks. **Ships official Libretro core AND Tanmatsu (ESP32-P4, `#13643`) build!**                                                               | **TIER-1 SECONDARY TARGET.** MIT-licensed, richer 240×136 16-color palette, built-in cartridge editors, WASM cart support, and direct overlap with ID's `#13643` Tanmatsu hardware target!                                                                                                                                                                                                                                                                      |
| **Pyxel v3.0.5**                                   | `kitao/pyxel` (MIT; `crates/pyxel-core/src/settings.rs`, `python/pyxel/__init__.pyi`)                             | Configurable viewport (classic 256×256); 16 default colors (`MAX_COLORS = 256`); 3× 256×256 image banks; 8× 256×256 tilemaps (8×8 tiles) | `.pyxapp` / `.pyxres` v4 (`pyxel_resource.toml`) resource bundle; host Python heap                                                          | Keyboard, mouse, gamepads; 4-ch audio (22.05 kHz, NTSC NES APU clock `1_789_773 Hz`, 64 sounds, 8 musics, MML parser)                                             | **Pure Rust engine core (`pyxel-core`)** + Python API (runs in browser via Pyodide WASM); `30 fps` default (`DEFAULT_FPS = 30`)                                                                                                                                                          | **TIER-2 TARGET (via `pyxel-core` Rust/WASM or `exec.python`).** Hosting full Pyodide per world is heavy (~10+ MB RAM/download `[Speculation]`), but extracting `pyxel-core`'s fixed-capability surface or bridging Python carts through ID's existing `exec.python` sandbox gives Python game authors an immediate on-ramp.                                                                                                                                    |
| **CHIP-8 / XO-CHIP**                               | `pkgs/id/apps/chip8/game/Game.roc` (landed) + `developing-today/chip`                                             | 64×32 monochrome 1bpp (XO-CHIP: 128×64, 4-color)                                                                                         | 4 KiB RAM (XO-CHIP: 64 KiB)                                                                                                                 | 16-key hex pad; single buzzer timer                                                                                                                               | Pure Roc bytecode interpreter (0 WASM imports!)                                                                                                                                                                                                                                          | **ALREADY LANDED.** Reference proof that a tiny VM can run as an L1 Pure Roc app across all 8 ID platforms!                                                                                                                                                                                                                                                                                                                                                     |
| **Glulx + Glk + Blorb** _(Interactive Fiction VM)_ | Andrew Plotkin (`eblong.com/zarf/glulx/glulx-spec_1.html`, `research-clients.md:24`)                              | Text grids, styled story windows, optional graphics windows w/ mandatory Blorb text descriptions                                         | Variable ROM + RAM (`RAMSTART..EXTSTART..ENDMEM`), Quetzal portable save format                                                             | Line & char input, hyperlinks, coalesced timers, optional sound                                                                                                   | **Zero built-in I/O!** Every I/O op routes through the `glk` opcode capability dispatcher (`IOSystem` gestalt check).                                                                                                                                                                    | **TIER-1 TEXT/ACCESSIBILITY TARGET.** Cleanest possible match for `roc-stdio`, `roc-gemini`, `roc-html`, `roc-world`, and screen readers — unlocks the entire Inform 7 / Dialog / Z-machine interactive fiction ecosystem!                                                                                                                                                                                                                                      |
| **Libretro Retro Cores** _(GB/NES/SNES/GBA/DOS)_   | `libretro/RetroArch` (`libretro-common/include/libretro.h`, MIT header; cores vary MIT/GPL/BSD)                   | Core-reported `retro_system_av_info` (e.g., GB 160×144, NES 256×240, SNES 256×224)                                                       | Core-specific deterministic RAM + `RETRO_MEMORY_SAVE_RAM` (SRAM)                                                                            | Standardized `RetroPad` (up to N ports) + pointer/keyboard; stereo PCM batch callback                                                                             | Deterministic C ABI: `retro_run()`, `retro_serialize_size()`, `retro_serialize()`, `retro_unserialize()`, `retro_set_video_refresh()`, `retro_set_audio_sample_batch()`, `retro_set_input_state()`.                                                                                      | **TIER-2/3 TARGET.** Deterministic `retro_serialize` maps 1:1 to ID snapshots & GGPO-style rollback netplay! Lightweight cores (GB/NES) compile cleanly to `wasm32`; heavy cores (SNES/N64/DOSBox) belong in **Track D's two-process companion server (`IDEA-0448`)** rendering via Kitty 120 fps / WebRTC! _(Legal rule: never bundle copyrighted commercial ROMs; host homebrew/FOSS ROMs or private user-owned ROM blobs strictly behind capability gates.)_ |

### 3.3 Why Fantasy Consoles Are the Ideal Stress Test for Track D Capability Machinery

A fantasy console strips away the ambiguity of general-purpose web/OS APIs and reduces an entire platform to a **5-tuple fixed capability vector**:

```toml
# Proposed Track D capability-expression profile for a WASM-4 fantasy-console world (IDEA-0446 + IDEA-0447)
[platform_profile]
host_abi = "wasm4-v1"           # Fixed 11-import Wasmtime profile + 64 KiB linear memory
purity = "journal-pure"         # L3: deterministic given seed + admitted gamepad/mouse ticks + 1 KiB disk

[capabilities.required]
all_of = [
  "fb.indexed(w=160, h=160, bpp=2, palette=4)",
  "input.gamepad(ports=1..4, buttons=6)",
  "tick.fixed(hz=60)",
]

[capabilities.optional]
any_of = [
  "audio.synth4(channels=4, adsr=true)",
  "input.mouse(x=0..160, y=0..160, buttons=3)",
  "storage.save_ram(max_bytes=1024)",          # Maps to ID host kv/journal; zero filesystem paths!
]

[presentation.degradation]
preferred = ["web.canvas", "term.kitty_graphics", "term.sixel", "term.halfblock", "term.braille"]
unsupported_surfaces = ["roc-gemini", "roc-stdio", "roc-gopher"]
unsupported_notice = "Pixel framebuffer game (160x160 @ 60Hz); requires graphical web or Kitty/halfblock terminal client."
```

This single profile simultaneously stress-tests **four Track D mechanisms**:

1. **Honest Pre-Flight Refusal (`IDEA-0447`):** A Gemini or line-stdio client inspects `[capabilities.required]` before connecting and immediately tells the user _"Cannot run `rocci-bird`: client lacks `fb.indexed(160x160)` and `tick.fixed(60Hz)`"_ instead of connecting and emitting garbage!
2. **Graceful Optional Degradation (`IDEA-0446`):** A muted terminal without audio output declines `audio.synth4`, and the game runs identically at 60 Hz with visual feedback; a guest spectator without `storage.save_ram` still plays/watches without crashing on `diskr`/`diskw` (returning `0` bytes cleanly).
3. **Zero-Import vs. Fixed-Import Sandbox Discipline:** Today `pkgs/id/crates/id-worlds/src/sandbox.rs` enforces **strict zero imports** (`roc.md:65`) for Plaza v1 guests. Hosting standard WASM-4 cartridges (including `roc-wasm4` outputs from `lukewilliamboswell/roc-wasm4/platform/main.roc:6-36`) tests whether ID's sandbox can safely admit a **named, closed, versioned import profile** (`wasm4-v1`, 11 pure-memory/audio/1 KiB-disk imports, fixed 1-page 64 KiB `import_memory: Zeroed`, fuel-metered per `update()` call) without weakening zero-import guarantees for standard Plaza worlds!
4. **Netplay & Snapshot Unification:** Because WASM-4's entire machine state is literally its **64 KiB linear memory** (and TIC-80's is 96 KiB RAM), snapshotting a live multiplayer game for mid-match join, succession saves (`IDEA-0375`), or time-travel debugging (`IDEA-0456`) is a single `memcpy` + BLAKE3 digest! Mapping WASM-4's 4-byte `GAMEPADS` (`$0016..$0019`) and `NETPLAY` (`$0020`) registers onto ID's admitted world journal + iroh transport gives every WASM-4 game free 4-player P2P multiplayer!

---

## 4. Everyday Utilities Audit & Bidirectional "Website Equivalents"

### 4.1 Everyday Utility Gap Audit Against Our 42 Landed Apps

`PROMPT.md` §Track F asks for _"the everyday tools a user expects (notes, lists, chat, file drop, whiteboard, polls, wikis…)"_. Cross-checking against our verified 42-app audit (§2.1):

| Everyday Utility                         | Status on `main` (`pkgs/id/apps/`)                                                                         | Concrete Gap / Next Step                                                                                                                                                                                                                                   |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Notes & Wikis                            | **LANDED** (`obsidian`, `notion`, `sticky-didit`, `core-graph`)                                            | Wire to live Track C graph storage (`IDEA-0018`, `#5678`) + remaining importers (`IDEA-0370`).                                                                                                                                                             |
| Chat & Forums                            | **LANDED** (`irc`, `phpbb`, `twitter`, `lounge`)                                                           | Add durable anchors (`IDEA-0364`) & message-level causal history (`IDEA-0363`).                                                                                                                                                                            |
| File Explorer & Docs/Media               | **LANDED** (`file-explorer`, `docs-viewer`, `decks`, `image-viewer`, `media-viewer`, `sheets`, `notebook`) | Connect `media-viewer` to bounded streaming (`research-media.md:11`) and `IDEA-0450` blob objects.                                                                                                                                                         |
| **Lists / Checklists / Outliner**        | **NEW GAP** _(only heavy `jira`/`notion` exist)_                                                           | Lightweight offline-first CRDT checklist/outliner (shopping, packing, sprint checklists) with L4 shared graph items, 1-tap toggle on mobile/TUI/Gemini, and `roc-stdio` CLI pipe (`check 3`, `add milk`).                                                  |
| **File Drop / Ephemeral Peer Share**     | **NEW GAP**                                                                                                | Drag-and-drop / CLI peer-to-peer file drop generating an iroh ticket + QR (`id-qr`) with **Sun Jini-style leasing** (TTL expiration + download count limit + BLAKE3 integrity + zero central server!).                                                     |
| **Collaborative Whiteboard**             | **PARTIAL GAP** (`sketch` landed, single-canvas strokes)                                                   | Extend `sketch` into a real-time multiplayer spatial board: live ephemeral peer cursors (un-journaled presence), sticky-note & live graph-object transclusion (`#14037`), Sutherland symbol instancing (`research-clients.md:22`), and pointer coalescing. |
| **Standalone Polls & Voting**            | **PARTIAL GAP** _(embedded inside `phpbb`/`twitter` only)_                                                 | Reusable embeddable `polls` app supporting single-choice, approval, ranked-choice (IRV/Schulze), and secret-ballot commit-reveal voting; embeds via `<embed-slot>` into any chat/board/layout!                                                             |
| **Timers, Pomodoro & Shared Countdowns** | **NEW GAP**                                                                                                | Exercises `schedule.at`, `time.tick`, `notify`, audio cues, and **background-session persistence** in `SessionPool` (timer keeps ticking and fires notification while backgrounded in another layout tab!).                                                |
| **Pastebin / Code Snippet Share**        | **NEW GAP**                                                                                                | Immutable content-addressed text/code snippets (`IDEA-0450` blobs), optional TTL lease, syntax/diff view, raw `curl`/Gemini/Gopher/stdio read parity (`echo hi                                                                                             | id paste`). |
| **RSS / Atom / JSON-Feed Reader**        | **NEW GAP**                                                                                                | Canonical **L5 Fetch-impure + L6 Gatherer** utility: fetches declared external feeds, normalizes articles into graph objects, supports read/unread sync across peers, offline reading, and sharing items into `irc`/`phpbb`/`obsidian`.                    |
| **Bookmark Manager & Web Clipper**       | **NEW GAP**                                                                                                | External graph-object creator (§1.1 #2): saves URL + archived readable snapshot blob (so link rot never destroys bookmarks!), tags, full-text search, and shared curated linkrolls.                                                                        |
| **Contact Book & Petname Manager**       | **NEW GAP**                                                                                                | Manages human petnames over cryptographic ID node/user keys (Track B `IDEA-0009`), QR key-verification ceremonies (`id-qr`), writer-set group editing (`IDEA-0008`), and vCard import/export.                                                              |

### 4.2 Bidirectional "Website Equivalents" Architecture

Existing design record `doc/2026-11-01_design_id2146.md` (`IDEA-0320`, closed design `#2146`) established how `id serve` exposes a world-backed program on program-only listeners, mixed ports, or canonical path mounts while strictly prohibiting guest-injected HTML/CSS/JS. Since `#2146` was written, PR `#18429` landed **`pkgs/id/crates/id-platform-html/src/lib.rs`** (`roc-html`), `WorldSurface::Semantic`, `id-render::lower_semantic_html`, `/native/{app}`, and `<roc-wasm-app>` (`embed.mjs`). Reconciling both gives ID a rigorous **bidirectional Website Equivalents architecture**:

#### Direction 1: Normal Website → ID App (Three Honest Ingestion Tiers)

Can a normal website become an ID app? **Yes — if and only if its purity level, capability ceiling, and platform specialization are declared honestly rather than faked:**

| Tier                                          | Input Website Shape                                                                            | ID Representation & Purity Level                                                                                                        | Capability & Sandbox Boundary                                                                                                                                                                                                                                                                                         | Non-Web Client (TUI / Gemini / Stdio) Behavior                                                                                                                                                                                                     |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1A. Static Site / SSG Bundle**              | HTML5 + CSS + images/fonts (e.g., mdBook, Zola, Hugo, `basic-ssg`, exported documentation)     | **L1 Pure / L2 Repro-deps** content-addressed blob tree (`id://site/<root_blake3>`) with `site.toml` manifest                           | Zero network, zero JS execution by default (`CSP: default-src 'self'; script-src 'none'; connect-src 'none'`); syncs completely offline via iroh or `IDBUNDLE` sneakernet!                                                                                                                                            | `html-viewer` / `id-render` extracts semantic document outline, links, headings, tables, and image `alt` text — **100% readable natively in TUI, Gemini, Gopher, and screen readers!**                                                             |
| **1B. Client-Side Web App (SPA / JS / WASM)** | Interactive HTML+CSS+JS/WASM web app (e.g., Excalidraw-class tool, WASM game, local-first PWA) | **L4 Graph-contained** (or **L5 Fetch-impure** if external APIs declared), declaring **Track D specialization `web.dom`** (`IDEA-0447`) | Rendered inside an opaque-origin sandboxed frame (`sandbox="allow-scripts"`, NO `allow-same-origin` to host!); ambient `fetch`/`localStorage`/`IndexedDB` blocked by CSP and replaced with a narrow `postMessage` **ID Capability Bridge** exposing only granted `kv`, `blob`, `graph`, and allowlisted `http.fetch`! | Pre-flight (`IDEA-0447`) honestly warns TUI/Gemini clients: _"Requires `web.dom` specialization."_ Optional authored fallback summary or Accessibility-Tree text mode if author provides one; otherwise clean refusal (never broken blank screen). |
| **1C. Dynamic External Website Wrapper**      | Live external web service (news site, forum, web API)                                          | **L5 Fetch-impure** bridge/clipper app (`http.fetch:<exact_domain_allowlist>`)                                                          | Read-only sanitized HTML reader (`html-viewer`) or scoped API client; credentials held strictly host-side; never claims offline determinism or pure replay.                                                                                                                                                           | Renders extracted semantic article/form view in TUI/Gemini/HTML via `Ui.roc` + `html-viewer` sanitizer.                                                                                                                                            |

#### Direction 2: ID App → Normal Website (Progressive-Enhanced Public & Private Web Serving)

Every ID app emitting `WorldSurface::Semantic` (`Ui.roc`) already compiles to zero-JS HTML5 via `pkgs/id/crates/id-platform-html/src/lib.rs` (`lower_semantic_html`) and supports embedded WASM via `<embed-slot kind="wasm">` → `<roc-wasm-app>` + `<noscript>` fallback. To make any ID app indistinguishable from a first-class normal website while upholding `#2146`'s security invariants:

1. **Clean Shareable URLs & Deep Links:** Map `GET /` (program-only listener per `#2146`) or `GET /apps/<world>/<route>` (path mount) to a deterministic read-only view invocation `view_route(model, viewer, route_path, query_params)` — so every forum thread, wiki note, calendar month, or live chess game has a clean, bookmarkable, cacheable HTTP URL!
2. **Declarative Web Metadata (Zero Raw Guest HTML):** Extend `Ui.Doc` (`pkgs/id/examples/roc-world/Ui.roc:51-55`) with typed, host-escaped metadata fields (`description`, `canonical_path`, `og_image_slot`, `feed_items`, `lang`, `dir`). The trusted `id-platform-html` host emits `<title>`, `<meta name="description">`, OpenGraph/Twitter cards, `<link rel="alternate" type="application/atom+xml">`, and `robots` headers — **preserving `#2146` Invariant 7** (guests NEVER inject arbitrary `<script>`, `<style>`, or raw HTML).
3. **Zero-JS Progressive Enhancement → `<roc-wasm-app>` Upgrade:** Initial HTTP `GET` returns complete server-rendered semantic HTML5 + ARIA + standard `<form method="POST">` action endpoints (working in `curl`, Lynx, Tor Browser Safest mode, search crawlers, and screen readers). When JavaScript + WebAssembly are available and the user enables rich mode, `<roc-wasm-app>` (`embed.mjs` + `WasmSessionPool`) hydrates smoothly over WebSocket/SSE for 60 Hz interactivity without changing the URL!
4. **Answering `#2146`'s Open Question — Explicit Public-Anonymous Capability Mode:** `#2146` (`doc/2026-11-01_design_id2146.md:111`) explicitly left open whether a published program website may serve anonymous visitors without an invite token. We recommend **explicit opt-in `public_guest_policy` per published binding**:
   - **Default (Private):** Invite guest capability required (preserving `#2146` Invariant 6).
   - **Opt-In Public Read (`public_mode = "spectator"`):** The listener mints a bounded, least-privilege `Viewer::Spectator` session capability (zero write/chat/external-fetch caps, strict per-IP rate & guest-fuel ceiling, cacheable CDN/HTTP `ETag` responses for 1,000+ concurrent readers!).
   - **Opt-In Public Interactive (`public_mode = "ephemeral_guest"`):** Allows anonymous visitors to play public demos (e.g., Calculator, Chess vs AI, Solitaire) in isolated ephemeral or rate-limited sessions — while keeping `--web-token`, host `--world-admin-token`, and authenticated user keys strictly segregated!

---

## 5. User-Supplied Assets: Tilesets, Sprites & Generalized Blob Substitution

### 5.1 Reconciling Landed `#5970` / `#14731` Machinery on `main`

Our inspection of `main` confirmed that **all four slices of `#14731`** (`doc/2026-11-25T01-25-06Z_design_id5970_user_presentation_assets.md`) are **already implemented in `id-core`**:

- `pkgs/id/crates/id-core/src/presentation_asset.rs` (19 KB): immutable `asset-id@revision` references and declared named parts.
- `pkgs/id/crates/id-core/src/presentation_policy.rs` (26 KB): `PresentationPolicy` (`user_uploads`, `max_rung`, `FilterPattern`, closed `ShaderFormat::ShadertoyGlslFragmentV1`, `fallback` overrides), `Rung::{Rich, Static, Tileset, Glyph}` (`L59-68`).
- `pkgs/id/crates/id-core/src/presentation_filter.rs` (18 KB): named composable filter registry with cost inputs to `#6012`.
- `pkgs/id/crates/id-core/src/presentation_fallback.rs` (13 KB): four-rung deterministic fallback resolver (NOTE: Phase 0's `IDEA-0267` mistakenly listed this as unshipped by reading a stale doc-comment at `presentation_policy.rs:35`!).

**What `#5970` intentionally left open** (explicitly noted in `doc/2026-11-25T01-25-06Z_design_id5970_user_presentation_assets.md:38`) is the **app-authoring and user-substitution layer** that Track F needs:

1. How a pure Roc app declares named **Asset Slots** with machine-checkable constraints and default packs;
2. How user-supplied tilesets, sprites, card decks, and sound packs live as **Track B graph-referenced blobs (`IDEA-0450`)** rather than deployment-local opaque IDs;
3. How the app declares **3-scope visibility rules** (`local-only`, `opt-in-peers`, `world-broadcast`) enforced by the platform;
4. How the Roc guest remains **L1 Pure / L3 Journal-pure** by emitting opaque slot handles without ever decoding untrusted user bytes!

### 5.2 The Platform-Enforced Asset Slot Contract

#### 1. App-Declared Asset Slots (`app.toml` + Pure Roc Manifest)

An app declares its customizable asset slots declaratively in `app.toml` (and mirrors slot IDs as typed constants in Roc):

```toml
# Example: pkgs/id/apps/chess/app.toml (or colony / poker / tetris)
[assets]
default_pack = "id://blob/blake3:9f8e...#chess-classic-v1"   # Content-addressed Track B blob pack (IDEA-0450)

[[assets.slots]]
id = "board_tileset"
kind = "tileset_grid"               # Closed enum: sprite_sheet | tileset_grid | single_image | audio_cue | palette | word_pack
visibility = "local-only"           # App-declared rule: local-only | opt-in-peers | world-broadcast
mime_allow = ["image/png", "image/webp"]
max_encoded_bytes = 262144          # 256 KiB compressed ceiling
max_decoded_bytes = 4194304         # 4 MiB uncompressed RGBA ceiling (anti-decompression-bomb!)
tile_width = [16, 64]               # Exact or [min, max] pixel bounds
tile_height = [16, 64]
aspect_ratio = "1:1"
grid_cols = 6                       # Exact sprite-sheet / tileset grid layout
grid_rows = 2                       # Row 0 = White K,Q,R,B,N,P; Row 1 = Black k,q,r,b,n,p
required_frames = ["wk","wq","wr","wb","wn","wp","bk","bq","br","bb","bn","bp"]
min_alpha_coverage = 0.15           # Prevents invisible/1-pixel griefing sprites!
min_wcag_contrast = 3.0             # Optional accessibility contrast check vs board background
fallback_rung = "glyph"             # #6010 total table guarantees Unicode/ASCII piece letters (K/Q/R/B/N/P)

[[assets.slots]]
id = "player_avatar"
kind = "sprite_sheet"
visibility = "world-broadcast"      # Peers in room see each player's custom avatar (subject to world policy & mute!)
mime_allow = ["image/png", "image/webp"]
max_encoded_bytes = 65536           # 64 KiB
frame_width = [16, 32]
frame_height = [16, 32]
required_frames = ["idle", "move_0", "move_1"]
min_alpha_coverage = 0.20
disguise_check = true               # Rejects oversized hitboxes / misleading UI chrome per #5970 §6
fallback_rung = "glyph"
```

#### 2. Pure Handle Substitution — Keeping Untrusted Bytes Out of the Roc Guest

A critical architectural rule of Track F is **pure separation of gameplay identity from pixel bytes**:

- **Inside the Roc App:** The app NEVER calls `blob.get` on a user's sprite PNG, NEVER parses PNG/WebP headers, and NEVER branches game logic on which tileset a user equipped. Instead, `Screen.roc` / `Ui.roc` emits an **inert semantic slot reference**:
  ```roc
  # Pure Roc data — identical regardless of what custom sprites users upload!
  Ui.sprite_slot({
      slot: "player_avatar",
      owner: Seat(player_id),       # Resolves binding for this participant
      frame: "move_1",
      alt: "Player ${seat.name} at (${x.to_str()}, ${y.to_str()})",
      fallback_glyph: "@",
  })
  ```
- **Inside the Platform / Presentation Adapter (Rust/JS):**
  1. Looks up the active **Asset Binding** (`SlotBinding { slot_id, owner_key, blob_uri: id://blob/<blake3>, revision_link, license_meta }`) according to the slot's visibility rule and viewer's local overrides.
  2. Runs the **Admission & Constraint Validator** _once per content hash_ (cached by `BLAKE3` digest!): verifies magic bytes, decodes image header/pixels under strict memory/CPU caps (`research-media.md:34`), checks `tile_width`/`height`, `grid_cols`×`grid_rows`, `min_alpha_coverage`, `min_wcag_contrast`, and world `PresentationPolicy::admit` (`presentation_policy.rs:23`), plus `#6012` cost rank!
  3. If valid, hands the renderer an opaque validated `AssetHandle(SlotId, Blake3Digest, Rung::Rich)`; if invalid, unfetched, denied by policy, or unsupported by the client's surface (e.g., terminal/Gemini), deterministically steps down `presentation_fallback.rs`'s 4-rung chain (`Rich → Static → Tileset → Glyph`) and records the exact diagnostic!
- **Purity & Determinism Payoff:** Changing tilesets, swapping a custom high-contrast accessibility chess set, or replacing an avatar produces **zero change** to guest fuel, world journal events, `records` digests, or snapshot hashes!

#### 3. App-Declared Visibility & Substitution Rules (3 Scopes + Per-Viewer Override)

| Visibility Scope      | Who Resolves & Sees Custom Asset?                                                                                                                    | Graph & Network Behavior                                                                                                                                                                                                                        | Typical Use Cases                                                                                                                      | Abuse & Moderation Controls                                                                                                                  |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| **`local-only`**      | **Only the local user** who configured the binding.                                                                                                  | Stored solely in local user profile/preferences; **zero network broadcast**, zero peer fetches.                                                                                                                                                 | Personal chess piece themes, colorblind/high-contrast tilesets, custom solitaire card backs, custom UI sound packs.                    | Zero peer abuse surface; local constraint validator still enforces decompression-bomb & grid bounds so corrupt files never crash the client. |
| **`opt-in-peers`**    | Local user + **peers whose `WriterSet` / petname trust policy explicitly opts in** to that user's asset channel (e.g., "friends", "guild art pack"). | User publishes a signed `AssetBinding` graph object (`IDEA-0450`) pointing to `id://blob/<blake3>`; trusting peers fetch the blob lazily via `iroh-blobs` or CDN mirror; non-trusting peers/spectators deterministically render `default_pack`! | Friend-group custom RPG tilesets, shared club card decks, streamer/subscriber sprite packs.                                            | Inherently spam-proof: strangers' assets are never fetched or decoded; revoking trust immediately reverts rendering to `default_pack`.       |
| **`world-broadcast`** | **All connected participants & spectators** in the world (subject to world policy & viewer mute).                                                    | User submits a signed `AssetBinding` to the world's presentation registry; host verifies admission constraints (`max_encoded_bytes`, `disguise_check`, `PresentationPolicy`) _before_ advertising the blob ref to the room.                     | Multiplayer player avatars (`territory`, `colony`, `lightcycles`), custom board themes (`#13816`), custom poker table felt/card backs. | **Three-layer defense:** (1) Host enforces `PresentationPolicy` (`user_uploads: allow                                                        | deny`, `disguise: deny`) and constraint bounds; (2) Moderation-as-apps (§1.1 #4) can emit signed `hide_asset` labels; (3) **Every viewer has a client-side master switch** (`"Force default assets"` / per-user mute) for accessibility, bandwidth conservation, or instant anti-griefing! |

#### 4. Generalizing Beyond Sprites to Any Graph-Referenced Blob (`IDEA-0450`)

Because the slot contract is parameterized by `kind`, the exact same validation, visibility, and fallback machinery generalizes cleanly to:

- **Audio packs (`audio_cue`):** Custom move chimes, card-shuffle SFX, or chiptune tracks (validated duration/sample-rate/dB-normalization bounds; degrades to captions/text cues on silent terminals per `research-media.md:31`).
- **Word / trivia / puzzle packs (`word_pack`, `level_pack`):** Custom Codenames dictionaries, crossword/Sudoku packs, CHIP-8/WASM-4 homebrew cartridges (validated schema/UTF-8/byte bounds; content-addressed via `successor`/`derives-from` links so remixing a pack preserves provenance!).
- **Portable themes & fonts (`theme_pack`, `font_pack`):** Unifying `#13816` board theme rendering and `IDEA-0345` native shell bold fonts under one content-addressed asset pipeline!

---

## 6. Concrete Roc Language & Platform Expressiveness Proposals

### 6.1 Ground Truth: ID's Current Roc Pin vs. Upstream Roc `0.1.0`

Verified directly from `developing-today/code` `main` and `roc-lang/roc` on `2026-12-02`:

- **ID's current pin:** `nightly-2026-10-04-130536d` (`pkgs/id/nix/roc-version`, `PROJECT.md:265`), carrying two documented `wasm32` memory-corruption bugs that every app author must manually dodge (`PROJECT.md:266-269`: never reuse a `Str` after `Str.to_utf8`; never call `List.get` past index `1` on `Str.split_on`).
- **Upstream Roc status:** **`Roc 0.1.0` shipped on `2026-11-30T02:25:48Z`** (`github.com/roc-lang/roc/releases/tag/0.1.0`, following `0.1.0_RC1` on Nov 21 and `0.1.0-RC2` on Nov 25). The new Zig compiler (464K LOC) reached feature parity in July 2026, delivers sub-second `roc check` / `<100 ms` warm rebuilds, compiles unmodified functional code to within ~3% of hand-tuned C via its Morphic-successor memory manager (`roc#13090`), produces 31 KiB `--opt=size` WASM binaries (_Rocci Bird_), and introduces `!`-suffixed effectful functions (`=>`), `Try`, method syntax, `Iter`/`Stream`, `for` loops, and function-scoped mutable `var $x` (`roc-lang/roc` `docs/mini-tutorial-new-compiler.md`; `doc/2026-11-23T22-00-25Z_research_roc-ecosystem/the-new-compiler.md`).
- **Upstream design boundaries (explicitly respected below):** Richard Feldman has formally ruled **against linear types** (Nov 22–23 Zulip: FBIP is Roc's answer), maintains Roc's **"one platform per app"** rule (which `doc/2026-11-24T02-45-34Z_design_roc-platform-composer` solves cleanly via build-time platform composition), and is cautious about exposing unstable internal compiler IR APIs (`roc_zulip.md:40-72`).

### 6.2 Seven Issue-Ready Proposals (R1–R7)

Each proposal below cites exact real code pain in `developing-today/code` `main`, shows the concrete target design, and assigns ownership cleanly between **ID's Platform/ABI/Composer Layer** (immediately buildable) and **Upstream `roc-lang/roc`** (RFC/collaboration).

---

#### Proposal R1 — Composable Typed Capability & Purity Profiles (Replacing Stringly-Typed `RocCap` JSON)

- **Owner:** **ID Platform & Composer Layer** (`pkgs/id/crates/id-caps`, `roc-platform-composer` `#14056`, `pkgs/id/examples/roc-world/`)
- **Motivating Apps:** `lounge`, `irc`, `calc-units-fx` (optional `http.fetch`), `cal-personal` (`schedule.at` + `journal`), `bridge-rss`, and all Level 1–6 apps.
- **What Hurts Today (Verified Code):**
  - `pkgs/id/examples/roc-world/RocCap.roc:12-203` forces every impure app to manage a stringly-typed `pending : List({ id : Str, cap : Str, document : RocJson })`, manually invoke `RocCap.issue` + hand-build `RocJson.Object([{ key: "cap", value: RocJson.String("chat.say") }, ...])` + `RocCap.attach`, emit `wants : model -> Str`, and manually route raw JSON replies in `update(model, 0, ev)` via `RocCap.answered`/`RocCap.done`.
  - Only 7 of 36 registry capabilities (`roc.md:36-60`) even have `RocCap` constructors; typos in `"cap"` or `"args"` fail only at runtime with `unknown_cap` / `bad_args`!
  - Purity enforcement (`pkgs/id/examples/roc-world/platform-pure.roc:1-83`) is a hand-maintained binary duplicate of `platform.roc` that cannot express Track G's 6 purity levels or Track D's `optional` capabilities (`IDEA-0446`).
- **Proposed Design:**
  - Extend `roc-platform-composer` (`doc/2026-11-24T02-45-34Z_design_roc-platform-composer`, `#14056`) to **generate typed capability modules directly from `PROVIDER_REGISTRY.entries()`** (`IDEA-0069`) for any declared Track D capability-requirement expression + Track G purity level:
    ```roc
    # Composer-generated for purity = "fetch-impure", required = [Journal], optional = [HttpFetch]
    CapReq : [
        JournalAppend({ journal : JournalId, payload : Bytes }),
        HttpFetch({ url : AllowedUrl, timeout_ms : U32 }),   # Present ONLY if declared!
    ]
    CapResult : [
        JournalAppended({ entry_id : EntryId }),
        HttpFetched({ status : U16, body : Bytes }),
        CapUnavailable({ cap : Str, reason : RefusalCode }), # Exhaustive match forces graceful degradation!
    ]
    # Pure data-out reducer keeps full replay determinism — ZERO runtime string keys!
    step : Model, Input -> (Model, List(CapReq))
    on_cap : Model, ReqToken, CapResult -> (Model, List(CapReq))
    ```
  - Because `CapReq` is a closed tag union generated strictly from the app's manifest, calling an undeclared capability is a **compile-time type error** (the omission property of `roc-platform-composer` §3.1), while matching `CapUnavailable` forces apps like `calc-units-fx` to implement graceful degradation at compile time!

---

#### Proposal R2 — Per-Viewer Projection Types (`Viewer` / `Secret(a)`) in Plaza ABI v2 for Hidden-Information Worlds

- **Owner:** **ID Plaza ABI v2 & Platform Layer** (`pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/crates/id-worlds/`)
- **Motivating Apps:** `poker`, `hearts`, `spades`, `bridge`, `hanabi`, `codenames`, `battleship`, `liars-dice`, `cal-shared` (private vs. free/busy slots).
- **What Hurts Today (Verified Code):**
  - `pkgs/id/examples/roc-world/platform.roc:6-10` defines `view : model -> Str`, `layout : model, U64, U64 -> Str`, and `records : model -> Str` with **no viewer identity parameter**. `roc-web-wasm/platform.roc:6-8` and `roc-html/platform.roc:11-13` mirror the exact same viewer-blind signature.
  - Consequently, an app has **no way** to return Seat 1's hole cards to Seat 1 while hiding them from Seat 2 and spectators.
- **Proposed Design:**
  - Introduce **Plaza ABI v2** (negotiated cleanly via `plaza_abi_version()`, closing `IDEA-0342`!) adding optional viewer-scoped exports (while keeping v1 guests 100% backward-compatible):
    ```roc
    Viewer := [
        Seat(U64),
        Role({ pid : U64, role : Str }),
        Spectator,
        PublicArchive,
    ]

    # Opaque wrapper in shared `roc-world` package: cannot be serialized to Str/JSON
    # except via `Secret.reveal_to(secret, viewer, policy)`!
    Secret(a) := { value : a, visible_to : Viewer -> Bool }.{
        hide : a, (Viewer -> Bool) -> Secret(a)
        reveal_to : Secret(a), Viewer -> [Visible(a), Masked]
    }
    ```
  - Platform `requires` adds optional `view_for : model, Viewer -> Str`, `layout_for : model, Viewer, U64, U64 -> Str`, and `records_for : model, Viewer -> Str`.
  - **Example (Hanabi vs. Poker):** In Poker, `Secret.hide(hole_cards, |v| v == Seat(owner))`; in Hanabi, `Secret.hide(hand, |v| match v { Seat(p) => p != owner, _ => Bool.True })`! Because `Secret(a)` is nominal/opaque and exposes no `to_str` or `encode_json` without a `Viewer` witness, accidental cross-seat leaks in `view_for` become structurally impossible!

---

#### Proposal R3 — First-Class Typed Graph Query, Live Subscription & Linked-List Journal Primitives

- **Owner:** **ID Platform & Pure SDK Layer** (`pkgs/id/packages/id-graph/`, `pkgs/id/examples/roc-world/`); **Upstream `roc-lang/roc`** long-term (typed reflection/reification).
- **Motivating Apps:** Live-query dashboards (§1.1 #1), `obsidian`, `core-graph`, `cal-personal`, `cal-shared`, `calc-sci-rpn`, moderation labelers, and Level 6 gatherers.
- **What Hurts Today (Verified Code):**
  - `pkgs/id/apps/obsidian/core/App.roc:17-32` stores all notes in an in-memory `List(Note)` inside a single session `Model`, and `pkgs/id/apps/layout/core/App.roc:78-115` manually encodes/parses JSON trees and colon-delimited strings because no typed graph-query, live-delta, or linked-list journal SDK exists in Roc.
- **Proposed Design:**
  - Ship pure `id-graph` and `id-journal` Roc packages paired with Track B/C host capabilities:
    ```roc
    # Track B Graph-Native Journal (IDEA-0449)
    JournalHandle(entry) := { starting_id : ObjId, latest_id : Try(ObjId, [Genesis]) }
    Journal.open : ObjId, Try(ObjId, [Genesis]) -> CapReq
    Journal.append : JournalHandle(e), e -> CapReq where [e.encode_cbor : e -> Bytes]

    # Track C Capability-Filtered Live Query (Falcor path-set / Datalog AST)
    GraphSub(row) : {
        query : GraphQuery(row),    # Typed AST (path or predicate), NOT raw SQL/Datalog strings!
        limit : U32,
        cursor : Str,
    }
    GraphDelta(row) : [Snapshot(List(row), Str), Added(ObjId, row), Updated(ObjId, row), Removed(ObjId)]
    ```
  - **Short-term schema binding (no upstream compiler wait):** A tiny `id schema gen-roc` build step (analogous to `concave`'s codegen or WIT bindings) generates typed `decode`/`encode` + `GraphQuery(Row)` builders from KDL/TOML graph schemas (`#5753`). **Long-term upstream watch:** track Karakatiza's `reify` fork (`github.com/Karakatiza666/roc/tree/reify`, `roc_zulip.md:53-62`) for native type-safe query builders if reflection enters mainline Roc post-0.1.0.

---

#### Proposal R4 — Ergonomic Typed Declarative Component, Layout & Asset-Slot DSL (`Ui` v2)

- **Owner:** **ID Pure Library Layer** (`pkgs/id/examples/roc-world/Ui.roc` → `pkgs/id/packages/id-ui/`)
- **Motivating Apps:** All 25 `semantic` apps (`obsidian`, `notion`, `jira`, `default-view`, `calc-*`, `cal-*`, `poker`, `codenames`).
- **What Hurts Today (Verified Code):**
  - `pkgs/id/examples/roc-world/Ui.roc` is **1,456 lines** of manual JSON string escaping and untyped `Element({ kind : Str, attrs : List(Attr), ... })` (`Ui.roc:40-49`). Forbidden `#5849` attributes (`class`, `style`, `width`, `color`, `align`) and heading levels are only silently dropped or clamped at **runtime** (`Ui.roc:120-208`).
  - Actions are raw string tokens (`Ui.action("save", "SaveNote", "Save")`), forcing verbose `if kind == "SaveNote" or kind == "save"` dispatch ladders in every app (`pkgs/id/apps/obsidian/core/App.roc:91-109`).
- **Proposed Design:**
  - Replace string-tagged `Node` with a **typed closed union** parameterized by the app's own `msg` type (`Ui.Node(msg)`), uniting `#5849` semantic components, `id-layout`, and §5 `AssetSlot` references:
    ```roc
    # Compile-time checked: impossible to emit forbidden `style`/`class` attrs or invalid heading levels!
    # Typed `on_click : msg` eliminates string action dispatch bugs!
    Ui.page({
        title: "Personal Calendar",
        meta: { description: "March 2027 agenda", canonical: "/cal/2027-03" },
        body: Ui.split_h([
            Ui.table({ caption: "March 2027", headers: days, rows: grid_rows }),
            Ui.panel({
                heading: Ui.h2("Selected Day"),
                children: [
                    Ui.sprite_slot({ slot: "weather_icon", owner: Global, frame: "sunny", alt: "Sunny", fallback: "*" }),
                    Ui.button({ id: "add-ev", label: "New Event", on_press: OpenNewEventForm }),
                ],
            }),
        ]),
    })
    ```
  - The thin platform glue maps `msg` variants to deterministic action IDs (`a0`, `a1`, …) via an index table emitted alongside the semantic tree — eliminating string-parsing boilerplate in 100% of semantic apps while keeping `semantic/1` / `semantic/2` wire compatibility!

---

#### Proposal R5 — Deterministic Tick Stepping, Fixed-Size Grid/Bitboard Primitives & ECS Ergonomics

- **Owner:** **ID Pure Library Layer** (`pkgs/id/packages/id-sim/`) + **Upstream `roc-lang/roc` RFC** (fixed-length stack arrays).
- **Motivating Apps:** `chess`, `chip8`, `asteroids`, `pacifism`, `cells`, `go`, `tetris`, `lightcycles`, and 1,000-player Track D ECS worlds (`IDEA-0457`).
- **What Hurts Today (Verified Code):**
  - Look at `pkgs/id/apps/chess/game/Game.roc:145-160`: because Roc lacks fixed-size stack arrays (`[U8; 64]`), Chess stores its 8×8 board as a 64-byte `Str` and runs `Str.to_utf8(board)` → `List.set(cells, index, value)` → `Str.from_utf8(updated)` on **every single square read and write**!
  - Look at `pkgs/id/apps/chip8/game/Game.roc:12-26`: CHIP-8 stores 4 KiB RAM and a 2,048-byte framebuffer in heap `List(U8)`s, writing custom `set_u8` wrappers around `List.set` + `match Ok/Err` on every VM opcode!
  - Real-time games (`asteroids/game/Game.roc:104-115`) hand-parse `"time.tick"` JSON events inside `update` with no structured fixed-timestep accumulator or entity-table iteration helpers.
- **Proposed Design:**
  - **ID-Side Immediate SDK (`id-sim`):** Leveraging Roc `0.1.0`'s `var $x`, `for` loops, and FBIP in-place `List` mutation (`roc#13090`, ~3% of C speed!), provide:
    - `BitBoard` (`U64`-backed O(1) board masks for Chess/Checkers/Othello/Connect-4) and `DenseGrid(cell)` (flat `List(cell)` with O(1) unchecked-after-bounds-check `mutate_in_place` loops using `var $grid`).
    - `SparseSet(comp)` / `EntityId(U32, Gen)` pure-Roc structure-of-arrays (SoA) ECS container for deterministic simulation stepping (`step_fixed(world, tick_dt, inputs)`), matching `clients.md:93-96` stable-ID replay rules.
    - Pure fixed-point math (`Fx32_32` / `Fx16_16` deterministic trig lookup tables & `sqrt` — zero platform-dependent `F64` drift!).
  - **Upstream `roc-lang/roc` RFC:** Propose **fixed-length stack value arrays** (`Array(U8, 64)` or `[U8; 64]`, const-generic length) for unboxed register files, framebuffers, game boards, and 32-byte BLAKE3 hashes without heap allocation or `Try` index ceremony when indexed by bounded types.

---

#### Proposal R6 — Upgrade Roc Toolchain Pin to `Roc 0.1.0` + Plaza ABI v2 Binary Codec (Postcard/CBOR)

- **Owner:** **ID Toolchain & Runtime Layer** (`pkgs/id/nix/roc-version`, `pkgs/id/examples/roc-world/host/`, `pkgs/id/crates/id-worlds/src/sandbox.rs`, `IDEA-0342`).
- **Motivating Apps:** ALL 42 landed apps + high-tick-rate games (`asteroids`, `pacifism`, `tetris`, `chip8`, WASM-4 bridge, `calc-graph`).
- **What Hurts Today (Verified Code):**
  - ID pins `nightly-2026-10-04-130536d`, nearly two months behind **`Roc 0.1.0` (`2026-11-30`)**. Every app and library (`Ui.roc`, `chess`, `obsidian`, `layout`) carries defensive workarounds for two confirmed `nightly-2026-10-04` wasm32 memory-corruption bugs (`Str.to_utf8` reuse corruption, `Str.split_on` past index 1 — `PROJECT.md:266-269`)!
  - Every `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` crosses the Zig/Wasmtime boundary as a freshly allocated **UTF-8 JSON `Str`** (`roc-world/platform.roc:4-11`, `roc-web-wasm/platform.roc:4-11`). At 60–120 Hz for 100 concurrent worlds (`#557`, `IDEA-0457`), JSON string encoding/decoding dominates guest fuel `[Speculation — verify with id world measure]`.
  - `plaza_abi_version()` is exported by all guests but ignored by `sandbox.rs` (`IDEA-0342`, `roc.md:26`).
- **Proposed Design:**
  1. **Rehearsed Pin Bump to `Roc 0.1.0` (following `roc-platform-composer` §3.8 discipline):** Rehearse compiling and running all 42 landed apps + `roc test` (3,925+ tests) + `wasm-tools validate` + zero-import checks + E2E live suites on `Roc 0.1.0`; add regression tests specifically targeting `Str.to_utf8` reuse and `Str.split_on` >1 on `wasm32` to confirm the October memory bugs are eradicated.
  2. **Activate `plaza_abi_version()` Negotiation (`IDEA-0342`):** Version `1` = existing JSON `Str` ABI (preserved forever for legacy worlds); Version `2` = adds optional `plaza_view_for` / `plaza_records_for` (Proposal R2) + **length-prefixed binary frames (`List(U8)` encoded in canonical Postcard or deterministic CBOR)** for `update`, `view`, `snapshot`, and `restore` — aligning with `#5674` (`IDEA-0218` Postcard wire format) and cutting per-tick serialization fuel by an estimated 5–10× `[Speculation — requires id world measure benchmark]`.

---

#### Proposal R7 — Upstream `roc-lang/roc`: Stable Platform Introspection CLI (`roc inspect`) & Effect-Tag Granularity

- **Owner:** **Upstream `roc-lang/roc` Proposal** (co-motivated with ID's `roc-platform-composer` `#14056` and community platforms like `concave`).
- **Motivating Apps:** Dynamic platform composition (Track D `IDEA-0446`), automated capability auditing (`id-caps/src/used_caps.rs`), 6-level Track G purity verification (`IDEA-0451`), and reactive backend platforms (`concave`, `doc/2026-11-24T02-50-49Z_design_roc-four-items`).
- **What Hurts Today (Verified Code & Upstream Record):**
  - Roc's type system distinguishes only **binary purity** (`->` pure vs. `=>` effectful using _any_ hosted function of the single bound platform; `roc_mini_tutorial.md:625-638`). An app cannot statically prove _"this helper function only uses `JournalAppend` and never calls `HttpFetch`"_ inside a platform that provides both!
  - ID's `id-caps/src/used_caps.rs` and `concave` both need to know an app's exact exported signatures and transitively referenced hosted functions, yet Roc exposes no stable introspection CLI — forcing fragile source-text scanning or `--introspect` hacks (`roc_zulip.md:64-72`).
- **Proposed Design (Two Incremental Upstream RFCs Respecting Feldman's Guardrails):**
  1. **RFC 7A — Stable Narrow `roc inspect --json` CLI (Zero Internal-IR Exposure):** Rather than exposing compiler-internal AST/IR (which Feldman rightly rejected to avoid freezing internals, `roc_zulip.md:69-72`), propose a tiny, versioned JSON output listing ONLY public boundary facts: `{ schema_version: 1, module_kind, exports: [{ name, type_sig, is_effectful }], referenced_hosted_fns: [Str], imported_packages: [{ alias, hash }] }`. This directly powers ID's `library_gate` (`#5956`), `roc-platform-composer` (`#14056`), and `concave` with zero IR coupling!
  2. **RFC 7B — Optional Effect/Capability Tag Annotations on `=>` (Post-0.1.0 Exploratory RFC):** Explore open tag-union effect rows on thick arrows (`a => [Journal, Http] b`, defaulting to `=> _ b` when omitted so beginners never write annotations!), letting Roc's own HM+tag-union type inference statically verify that a Level 3 Journal-pure module cannot transitively call a Level 5 `Http` hosted function even inside a composed platform! _(Until/unless upstream adopts RFC 7B, Proposal R1's pure data-out `CapReq` unions + composer omission provide 100% of this guarantee inside ID today.)_

---

## 7. Heavy-Use Scale + Local-First P2P Invariant (`PROMPT.md` §0)

Every app kind, starter game, fantasy console, website equivalent, and user-asset pipeline designed above MUST run identically across both ends of ID's deployment spectrum without rewriting a single line of Roc app code:

### 7.1 Local-First P2P Shape (2–8 Friends Over an Iroh Ticket, Zero Central Infrastructure)

```text
Alice's Laptop (id serve --world poker --ticket)
 ├── Authoritative WorldHub (Wasmtime + Plaza ABI v2 view_for)
 ├── Local redb Store + Graph-Native Journal (IDEA-0449)
 ├── Local iroh-blobs Cache (default card deck + custom avatar blobs)
 └── Direct QUIC P2P via iroh Node ID / QR Ticket (IDEA-0455)
        │
        ├── Bob (TUI / Web / Mobile shell): receives ONLY view_for(Seat(2)) + BLAKE3 blob refs
        └── Carol (Gemini / HTML / WASM-4 client): pre-flight checks capabilities, joins cleanly
```

- **Zero central DNS, zero relay requirement on LAN, zero central asset CDN:** Alice runs `id serve`, shares a QR/iroh ticket (or local mDNS), and her friends join directly.
- **User assets over P2P:** If Bob equips a custom `opt-in-peers` card deck or `world-broadcast` avatar (`<= 64 KiB`), Alice's host validates the blob constraints once, pins the BLAKE3 hash for the session, and peers fetch the bytes directly from Alice or Bob via `iroh-blobs` — degrading instantly to `default_pack` or `#6010` glyphs if a peer is on a constrained link!
- **Offline continuity:** Pure/Journal-pure apps (`calc-*`, `cal-personal`, `solitaire`, `obsidian`, `chip8`, WASM-4 single-player carts) execute 100% locally in browser WASM (`roc-web-wasm`) or local `id` with zero network packets, syncing journals and blobs opportunistically when peers reconnect.

### 7.2 Heavy-Use Hub Shape (1,000+ Concurrent Users / Spectators, TB Graph + Blob Caches)

```text
1,000+ Spectators & Players (Web / HTML / Kitty TUI / Gemini / Mobile)
 ├── Edge HTTP/WS + id-platform-html CDN Cache (Viewer::Spectator rendered ONCE per tick!)
 ├── Partitioned WorldHub Fleet (1 Wasmtime Actor per active table/room; fair guest_burn scheduler #15577)
 ├── Replication & Live-Query Spine (Redpanda/NATS change feed -> capability-filtered delta fan-out)
 ├── Tiered Blob Store (S3/R2/local NVMe content-addressed mirror for TB tilesets/sprites/media, #9935)
 └── Level 6 Gatherer Pipeline (Tournament bracket runner + Elo/Glicko-2 compiler + Moderation labelers)
```

- **Eliminating $O(N)$ Spectator Compute:** Because Proposal R2 distinguishes `Viewer::Seat(1..9)` from `Viewer::Spectator`, a 1,000-spectator championship Poker or Chess table executes `view_for(model, Spectator)` **once per state transition** (not 1,000 times!) and fans out the single validated semantic/screen frame (or HTTP `ETag` HTML page) across WebSocket/SSE/iroh gossip! `[Speculation: at ~150 µs per Wasmtime view_for call and ~2 KiB per compressed binary delta, 1 table + 1,000 spectators requires <1% of one CPU core and ~2 MB/s egress at 1 Hz turn updates, or ~20 MB/s at 10 Hz arcade updates — validate with #5685 / #13088 world_bench!]`
- **Terabyte Asset Caches Without Hub RAM Bloat:** Because Roc guests hold only 32-byte BLAKE3 handles (§5.2) and never load asset bytes into Wasm linear memory, a hub hosting 10 TB of user-supplied tilesets, sprites, PDFs, and videos keeps per-world guest RAM under 8 MiB (`#557`: 1,000 idle / 100 active worlds per node) while serving immutable content-addressed blobs from S3/R2/disk (`IDEA-0444`, `#9935`) with immutable `Cache-Control` headers and multi-provider swarm fetch (`#2261`).
- **Zero-Rewrite Migration (`IDEA-0021`):** Exporting a world's journal head + pinned Roc module digest + referenced blob closure (`IDBUNDLE` v1 / `id world export`) moves a tournament or community world seamlessly from Alice's laptop to a 1,000-user hub — or back home to a laptop — with bit-identical state!

---

## 8. Ideas for the inventory

### Updates to Existing Phase 0 Entries (IDEA-0001..0457)

Phase 2 aggregation MUST update/reconcile these existing entries in `pkgs/id/book/research/idea-inventory.toml` rather than creating duplicates:

| Existing ID                                                        | Current Phase 0 Status / Area                                                                   | Required Phase 2 Update & Evidence                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`IDEA-0267`**                                                    | `recorded` (`worlds-and-runtime`) — _"Presentation fallback resolver choosing between rungs"_   | **Mark `landed`!** Verified on `main`: `pkgs/id/crates/id-core/src/presentation_fallback.rs` (13,279 B) and all 4 slices of `#14731` (`CLOSED` `2026-11-27`) already landed; Phase 0 mined a stale comment at `presentation_policy.rs:35`.                                                                               |
| **`IDEA-0351`**                                                    | `recorded` (`clients-and-shells`) — _"ID app packaging with TUI/web parity"_                    | **Update to `partially-landed` (reconcile PR `#18429`):** All 42 apps under `pkgs/id/apps/` now ship `app.toml` + `program/` + `web/` + `stdio/` parity; remaining gap is Track D specialization & capability-expression fields (`IDEA-0446`, `IDEA-0447`).                                                              |
| **`IDEA-0352`**                                                    | `recorded` (`clients-and-shells`) — _"id-render first consumer"_                                | **Mark `landed` (PR `#18429`):** `id-render` is actively consumed by `id-platform-html`, `id-platform-gopher`, `id-platform-gemini`, `id-web` (`/native/{app}`), and `id-tui-shell`.                                                                                                                                     |
| **`IDEA-0357`**                                                    | `recorded` (`clients-and-shells`) — _"Semantic presentation: one tagged state, many renderers"_ | **Update to `partially-landed`:** `WorldSurface::Semantic` + `Ui.roc` + 4 lowerers (`html`, `terminal`, `gopher`, `gemini`) landed in PR `#18429`; Track F adds typed `Ui` v2 (`IDEA-TF-19`) and `sprite_slot` / vector plotting (`IDEA-TF-08`, `IDEA-TF-14`).                                                           |
| **`IDEA-0365`**, **`IDEA-0372`**, **`IDEA-0374`**, **`IDEA-0377`** | `recorded` (`apps`) — _Colony, Mind Map, Orbit Arcade, Sketch proposals_                        | **Update to `partially-landed` (PR `#18429`):** Packaged multi-platform Roc apps `colony`, `mind-map`, `orbit`, and `sketch` (plus `burrow` and `cells`) are now landed under `pkgs/id/apps/`; retain open follow-ups for multiplayer CRDT merge / Android physical-device / Bevy headless parity.                       |
| **`IDEA-0018`**                                                    | `open-issue` (`#5678`, `apps`) — _Knowledge layer_                                              | **Cross-link Track F §1.1 & §4.1:** Landed `obsidian`, `notion`, `core-graph` apps currently hold session-local state; connect them to `#5678` stable notes + external graph-creator capabilities (`IDEA-TF-02`).                                                                                                        |
| **`IDEA-0031`**                                                    | `recorded` (`store-and-data`) — _Roc-defined multiplayer worlds_                                | **Extend dependency/unblocks:** Link Plaza ABI v2 per-viewer projection (`IDEA-TF-17`) and binary codec (`IDEA-TF-21`) as prerequisites for hidden-information and 60 Hz multiplayer worlds.                                                                                                                             |
| **`IDEA-0043`**, **`IDEA-0049`**                                   | `recorded` (`discovery` / `economy`) — _Program ecosystem v1 & v2/v3 gallery_                   | **Cross-link Track F §1.1 #3:** Namespace curation & upstream-opinion apps (`IDEA-TF-03`) and content-addressed asset packs (`IDEA-TF-14`) feed directly into v1 bundles and v2/v3 curated galleries.                                                                                                                    |
| **`IDEA-0261`**, **`IDEA-0378`**                                   | `open-issue` (`#14862`, `#15112`) — _Roc checkers/chess multiplayer & 3-machine demo_           | **Reconcile:** `chess` and `checkers` are now multi-platform (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`); `#15112` 3-machine live proof remains open and generalizes to the Track F tournament bracket runner (`IDEA-TF-06`).                            |
| **`IDEA-0296`**                                                    | `open-issue` (`#14056`, `platform-and-language`) — _Feature-composition plan and Roc composer_  | **Expand scope:** Incorporate Track F Proposal R1 (`IDEA-TF-16` composer-generated typed `CapReq`/`CapResult` modules from `PROVIDER_REGISTRY`) and `Roc 0.1.0` pin rehearsal (`IDEA-TF-21`).                                                                                                                            |
| **`IDEA-0320`**                                                    | `recorded` (`platform-and-language`) — _Programs as websites in `id serve`_                     | **Update & extend with Track F §4.2:** Reconcile `#2146` with landed `id-platform-html` (`roc-html`) + `<roc-wasm-app>`; track remaining gaps in `IDEA-TF-13` (Bidirectional Website Equivalents + explicit public-anonymous capability mode).                                                                           |
| **`IDEA-0342`**                                                    | `recorded` (`platform-and-language`) — _Use Roc platform ABI version to negotiate versions_     | **Elevate priority:** Directly unblocks Plaza ABI v2 (`view_for`, binary Postcard/CBOR frames — `IDEA-TF-17`, `IDEA-TF-21`) without breaking v1 guests!                                                                                                                                                                  |
| **`IDEA-0344`**                                                    | `open-issue` (`#13816`, `clients-and-shells`) — _Board theme rendering follow-ups_              | **Cross-link:** Unify board theme assets with the generalized Asset Slot Contract (`IDEA-TF-14`, `IDEA-TF-15`).                                                                                                                                                                                                          |
| **`IDEA-0451`**                                                    | `inferred` (`platform-and-language`) — _Declared purity-level taxonomy_                         | **Reconcile:** Cross-link landed `id-caps` `PurityClass` + `CompositionMode::{Embed, Integrate}` + `platform-pure.roc`, and wire Level 1–6 profiles directly into composer-generated Roc platforms (`IDEA-TF-16`).                                                                                                       |
| **`IDEA-0452`**                                                    | `inferred` (`apps`) — _Starter app library as conformance suite_                                | **Promote to structured programme (Tier 2 candidate) anchored on 42 landed apps:** Decompose into concrete Track F slices `IDEA-TF-07` (Calculators), `IDEA-TF-08` (Calendars), `IDEA-TF-09` (Hidden-info Card/Deduction Games), `IDEA-TF-10` (Board/Dice/Real-time Arcade Gaps), and `IDEA-TF-12` (Everyday Utilities). |
| **`IDEA-0453`**                                                    | `inferred` (`clients-and-shells`) — _Further fantasy consoles as platforms_                     | **Refine baseline & decompose:** Correct Pico-8 assumption (zero Pico-8 code on `main`; `chip8` + `roc-wasm4` are the actual baseline) and decompose into `IDEA-TF-11` (WASM-4 + TIC-80 + Glulx/Glk + Libretro fixed-capability hosts).                                                                                  |

---

### New Candidate Inventory Entries (TOML)

```toml
[[idea]]
id = "IDEA-TF-01"
title = "Live-querying graph apps (dashboards, saved feeds, spatial graph editors)"
statement = "Build Level 4 graph-contained apps that subscribe to capability-filtered Track C live graph deltas (initial bounded page plus Added/Updated/Removed updates) rather than operating on static session snapshots."
area = "apps"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0003, IDEA-0015, IDEA-0029, IDEA-0222, IDEA-0223, IDEA-TF-18"
unblocks = "reactive dashboards, live backlink monitors, collaborative spatial graph editors"
issues = [13880, 14037, 10235, 13583]

[[idea]]
id = "IDEA-TF-02"
title = "External graph object, entity, and link creator apps (clippers, ETL, form builders, peer agents)"
statement = "Define and ship Level 4/5 apps that create signed, provenance-tagged graph objects, typed links, and content-addressed blob refs outside their own world sandbox, with idempotent re-import and audited non-ambient agent execution."
area = "apps"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0018, IDEA-0272, IDEA-0449, IDEA-0450, IDEA-TF-18"
unblocks = "web clippers, bookmark managers, structured importers (#6513), batch graph ETL, peer AI agents"
issues = [5678, 6513, 6280]

[[idea]]
id = "IDEA-TF-03"
title = "Namespace curation, upstream-opinion voting, and local petname manager apps"
statement = "Build Level 4 apps for curating human-readable namespaces (signed upstream 'best chess' recommendations, community directories, and local cryptographic petname overrides) backed directly by graph namespace assertions."
area = "apps"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0009, IDEA-0019, IDEA-0049"
unblocks = "human-friendly world discovery, decentralized curation, contact/petname management"

[[idea]]
id = "IDEA-TF-04"
title = "Moderation-as-apps: composable labelers, review queues, and appeals"
statement = "Implement moderation as ordinary replaceable Level 4 apps (composable signed labelers, board intake review queues, shared mute/blocklists, and delist-transparency appeal feeds) operating over ID's accept-all ingest and writer-set trust-filter model."
area = "apps"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md", "doc/2026-11-28T08-36-00Z_ops_id16502_delist_transparency_appeals"]
depends_on = "IDEA-0005, IDEA-0008, IDEA-0366, IDEA-TF-01"
unblocks = "composable community safety, asset-upload screening, transparent appeals across local and public hubs"

[[idea]]
id = "IDEA-TF-05"
title = "External-system bridge app pattern (ActivityPub, ATProto, Email, RSS, Git, CalDAV)"
statement = "Standardize Level 5 fetch-impure bridge apps using domain-allowlisted outbound capabilities, host-held opaque credential handles, and durable outbox idempotency keys so replay never duplicates external side effects."
area = "apps"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0125, IDEA-0450, IDEA-0451, IDEA-TF-16"
unblocks = "fediverse/ATProto/email/RSS/Git/calendar interoperability without compromising world determinism"
issues = [10214, 13926]

[[idea]]
id = "IDEA-TF-06"
title = "Level 6 gatherer / phase-pipeline shell apps (tournament runner, digest compiler)"
statement = "Build reference Level 6 gatherer shells (multi-world tournament bracket & Elo runner, daily community digest compiler, feed/price aggregator) that freeze gathered inputs into content-addressed Phase Capture Bundles before invoking L1/L2 pure Roc compute phases."
area = "apps"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0449, IDEA-0450, IDEA-0451"
unblocks = "verifiable cross-world tournaments, reproducible digests, auditable external data aggregation"

[[idea]]
id = "IDEA-TF-07"
title = "Starter conformance calculator family (5 apps across L1, L3, and L5)"
statement = "Ship five conformance calculator apps—calc-basic (L1 Dec), calc-sci-rpn (L3 journal tape), calc-prog (L1 64-bit widget toggle grid), calc-units-fx (L5 optional http.fetch degrading to L1 offline), and calc-graph (L1 SVG/Kitty/Unicode-Braille/ASCII plotting)—under pkgs/id/apps/."
area = "apps"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0446, IDEA-0449, IDEA-0452"
unblocks = "optional-capability conformance, numeric determinism proof, multi-rung 2D vector/Braille translatability"

[[idea]]
id = "IDEA-TF-08"
title = "Starter conformance calendar family (personal iCalendar + shared CRDT free/busy)"
statement = "Ship cal-personal (L2/L3 pinned IANA tzdb, RFC 5545 .ics import/export, schedule.at alarms) and cal-shared (L4 multi-writer CRDT scheduling with capability-filtered free/busy per-viewer projection) under pkgs/id/apps/."
area = "apps"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0449, IDEA-0452, IDEA-TF-17"
unblocks = "pinned dependency reproducibility, alarm scheduling conformance, private-vs-busy multi-writer CRDT testing"

[[idea]]
id = "IDEA-TF-09"
title = "Hidden-information card and social-deduction starter games + verifiable shuffle/commit-reveal"
statement = "Ship the hidden-information game conformance suite (poker Texas Hold'em, hearts, spades, bridge, uno, solitaire, hanabi, codenames, battleship, liars-dice) exercising Plaza ABI v2 per-viewer projections, post-hand reveal journals, commit-reveal dice/placements, and an optional cryptographic verifiable-shuffle host capability."
area = "apps"
kind = "proposal"
size = "XL"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0452, IDEA-TF-17"
unblocks = "hidden-information security proof, role-based & inverted view projections, fair P2P card/dice play"

[[idea]]
id = "IDEA-TF-10"
title = "Board, dice, and real-time multiplayer arcade conformance gap games"
statement = "Complete the 32-game starter conformance matrix beyond the 12 landed games by adding Go, Othello, Connect-4, Mancala, Backgammon, Yahtzee, Farkle, Craps, Tetris (DAS/ARR input timing), Breakout (pointer precision), Pong, and Lightcycles (2-4P real-time lockstep)."
area = "apps"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0452, IDEA-TF-20, IDEA-TF-21"
unblocks = "input-timing conformance, multi-player real-time transport latency validation, full 32-game starter suite"

[[idea]]
id = "IDEA-TF-11"
title = "Fixed-capability fantasy console and retro VM platform hosts (WASM-4, TIC-80, Glulx/Glk, Libretro)"
statement = "Implement closed fixed-capability sandbox profiles for WASM-4 (11-import 64 KiB ABI hosting roc-wasm4 carts with 4P iroh netplay), TIC-80 (240x136 MIT core + Tanmatsu alignment), Glulx/Glk (zero-I/O interactive fiction across stdio/Gemini/web), and Libretro cores (wasm32 for GB/NES; Track D companion process for SNES/DOS)."
area = "clients-and-shells"
kind = "proposal"
size = "XL"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md", "https://github.com/aduros/wasm4", "https://github.com/lukewilliamboswell/roc-wasm4", "https://github.com/nesbox/TIC-80", "https://eblong.com/zarf/glulx/glulx-spec_1.html"]
depends_on = "IDEA-0446, IDEA-0447, IDEA-0448, IDEA-0453"
unblocks = "fixed-capability pre-flight proof, Roc WASM-4 game hosting, interactive fiction & homebrew retro worlds"
issues = [13643]

[[idea]]
id = "IDEA-TF-12"
title = "Everyday utility gap apps (checklists, file drop, whiteboard, polls, timers, pastebin, RSS, bookmarks, contacts)"
statement = "Close the everyday utility gaps beyond the 42 landed apps: offline CRDT checklists, iroh-ticket leased file drop, real-time collaborative whiteboard (extending sketch), standalone embeddable polls/ranked voting, background-persistent Pomodoro/timers, content-addressed pastebin, RSS/Atom gatherer reader, archiving web-clipper bookmarks, and petname contact book."
area = "apps"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0009, IDEA-0449, IDEA-0450, IDEA-TF-02, IDEA-TF-05, IDEA-TF-06"
unblocks = "daily-driver personal & community utility completeness across all 8 platform forms"

[[idea]]
id = "IDEA-TF-13"
title = "Bidirectional website equivalents: SSG/SPA ingestion tiers and public-anonymous ID web serving"
statement = "Complete bidirectional website equivalents: (1) ingest normal websites via 3 honest tiers (L1/L2 static SSG blob bundle, L4/L5 opaque-origin sandboxed SPA declaring web.dom specialization, L5 fetch-impure wrapper); (2) serve any semantic ID app as a normal website via id-platform-html with deep-link routes, declarative SEO/OpenGraph/Atom metadata, <roc-wasm-app> progressive enhancement, and explicit opt-in public-anonymous spectator/guest capability ceilings."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md", "doc/2026-11-01_design_id2146.md"]
depends_on = "IDEA-0320, IDEA-0447, IDEA-0450, IDEA-0451"
unblocks = "publicly browsable ID app websites, offline-syncable static sites, safe web-app wrapping with honest pre-flight"

[[idea]]
id = "IDEA-TF-14"
title = "Platform-enforced Asset Slot Contract over graph-referenced blobs (tilesets, sprites, packs)"
statement = "Extend landed #5970/#14731 presentation assets with app-declared named Asset Slots (app.toml + pure Roc SlotRef) carrying content-addressed default packs (IDEA-0450) and machine-checkable format, dimension, grid, byte-ceiling, alpha-coverage, and WCAG-contrast constraints validated by the host before passing opaque handles—keeping Roc guests pure and deterministic."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md", "doc/2026-11-25T01-25-06Z_design_id5970_user_presentation_assets.md"]
depends_on = "IDEA-0450, IDEA-0344"
unblocks = "pure user-customizable tilesets, avatars, card decks, sound packs, and word packs across P2P and TB hubs"
issues = [13816]

[[idea]]
id = "IDEA-TF-15"
title = "Three-scope asset substitution visibility rules (local-only, opt-in-peers, world-broadcast) and viewer overrides"
statement = "Enforce app-declared visibility scopes for user-supplied asset slot bindings—local-only (zero broadcast), opt-in-peers (WriterSet trust-filtered P2P fetch), and world-broadcast (host-admitted room visibility)—paired with moderation-app hide labels and a universal per-viewer force-default-assets accessibility/anti-griefing switch."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md", "doc/2026-11-25T01-25-06Z_design_id5970_user_presentation_assets.md"]
depends_on = "IDEA-0008, IDEA-TF-04, IDEA-TF-14"
unblocks = "safe multiplayer cosmetic customization without griefing, unauthorized leaks, or involuntary bandwidth burn"

[[idea]]
id = "IDEA-TF-16"
title = "Roc Proposal R1: Composer-generated typed capability & purity profiles replacing stringly-typed RocCap JSON"
statement = "Extend roc-platform-composer (#14056) to generate closed typed CapReq/CapResult Roc unions directly from PROVIDER_REGISTRY.entries() per declared Track D capability expression and Track G purity level, eliminating untyped RocCap JSON construction and enforcing optional-capability refusal handling at compile time."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md", "doc/2026-11-24T02-45-34Z_design_roc-platform-composer/"]
depends_on = "IDEA-0069, IDEA-0296, IDEA-0446, IDEA-0451"
unblocks = "compile-time capability omission, ergonomic impure Roc apps, graceful degradation guarantees"
issues = [14056, 5955]

[[idea]]
id = "IDEA-TF-17"
title = "Roc Proposal R2: Plaza ABI v2 per-viewer projections (view_for, records_for) and opaque Secret(a)"
statement = "Add negotiated Plaza ABI v2 optional viewer-scoped entrypoints (view_for, layout_for, records_for taking Viewer = Seat | Role | Spectator | PublicArchive) and an opaque Secret(a) wrapper in roc-world so hidden-information games and private-busy calendars cannot leak private state and hubs render spectator views once per tick."
area = "platform-and-language"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0031, IDEA-0342"
unblocks = "hidden-information card/deduction games (IDEA-TF-09), free/busy calendars (IDEA-TF-08), 1000-spectator O(1) fan-out"
issues = [5955]

[[idea]]
id = "IDEA-TF-18"
title = "Roc Proposal R3: Typed graph-query, live-subscription, and linked-list journal SDK + schema codegen"
statement = "Provide pure id-graph and id-journal Roc packages plus schema-to-Roc codegen (id schema gen-roc) exposing typed JournalHandle(entry), GraphQuery(row), and GraphDelta(row) descriptors without blocking on upstream compiler reflection."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0015, IDEA-0449, IDEA-TF-16"
unblocks = "live-querying graph apps (IDEA-TF-01), external creators (IDEA-TF-02), journal-pure calculators/calendars"
issues = [7612, 13880]

[[idea]]
id = "IDEA-TF-19"
title = "Roc Proposal R4: Typed declarative component, layout, and asset-slot DSL (id-ui v2)"
statement = "Replace Ui.roc's 1,456-line string-keyed Element builder with a closed typed Ui.Node(msg) DSL that enforces #5849 attribute rules at compile time, binds typed action messages instead of string dispatch ladders, and integrates id-layout and AssetSlot references natively."
area = "platform-and-language"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0357, IDEA-TF-14"
unblocks = "concise zero-boilerplate semantic Roc apps, compile-time accessibility/attribute guarantees"

[[idea]]
id = "IDEA-TF-20"
title = "Roc Proposal R5: Deterministic simulation SDK (BitBoard, DenseGrid, SparseSet ECS, fixed-point) + upstream fixed-array RFC"
statement = "Ship a pure id-sim Roc library using Roc 0.1.0 var/for FBIP in-place updates for O(1) bitboards, dense grids, SoA SparseSet ECS stepping, and fixed-point math (replacing Str.to_utf8 board hacks in chess/chip8), and track an upstream Roc RFC for fixed-length stack arrays Array(T, N)."
area = "platform-and-language"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md"]
depends_on = "IDEA-0457, IDEA-TF-21"
unblocks = "fast 60-120 Hz Roc games, clean board/VM state updates, large-scale deterministic simulations"

[[idea]]
id = "IDEA-TF-21"
title = "Roc Proposal R6: Upgrade toolchain pin to Roc 0.1.0 + Plaza ABI v2 binary Postcard/CBOR host codec"
statement = "Rehearse and bump ID's Roc compiler pin from nightly-2026-10-04-130536d to released Roc 0.1.0 (eliminating wasm32 Str.to_utf8 and Str.split_on memory-corruption bugs), activate plaza_abi_version() negotiation, and add an optional binary Postcard/CBOR host ABI alongside JSON v1 for high-frequency ticks."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md", "https://github.com/roc-lang/roc/releases/tag/0.1.0"]
depends_on = "IDEA-0218, IDEA-0342"
unblocks = "safe wasm32 string handling, 31 KiB --opt=size WASM modules, 60-120 Hz low-fuel tick throughput"
issues = [5674]

[[idea]]
id = "IDEA-TF-22"
title = "Roc Proposal R7 (Upstream RFC): Stable roc inspect --json CLI and exploratory effect-row granularity"
statement = "Engage upstream roc-lang/roc on two narrow proposals: (1) a stable, non-IR-exposing `roc inspect --json` boundary dump (exports, effectfulness, referenced hosted functions, package hashes) powering platform composers and import gates; (2) exploratory post-0.1.0 open capability tags on `=>` arrows."
area = "platform-and-language"
kind = "open-question"
size = "M"
tier = 3
status = "recorded"
sources = ["doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md", "doc/2026-11-23T22-00-25Z_research_roc-ecosystem/community-and-zulip-digest.md"]
depends_on = "IDEA-0296, IDEA-TF-16"
unblocks = "compiler-verified capability sets and zero-hack platform introspection across ID and the wider Roc ecosystem"
```

---

## 9. Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

Verified live `OPEN` on `developing-today/code` (`2026-12-02`) — Phase 2 should add a linking comment referencing Track F (`Refs #18437`) rather than filing duplicates:

| Open Issue                               | Live Title                                                                                                                    | Track F Link / Reconciliation Note                                                                                                                                                      |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`#18437`**                             | _ID research fan-out: corpus mining, research tracks, aggregation, book expansion, build-out_                                 | Programme parent meta-issue (`Refs #18437` on all Track F docs & child issues).                                                                                                         |
| **`#14056`**                             | _id: implement the feature-composition plan — cargo-feature catalogue, named build profiles, Roc composer as a feature_       | Link Proposal R1 (`IDEA-TF-16`: composer-generated typed `CapReq`/`CapResult` modules + 6-level Track G purity profiles) and `Roc 0.1.0` family pin bump (`IDEA-TF-21`).                |
| **`#5955`**                              | _id: design program: worlds — advanced Roc libraries, capabilities, permissions, dynamic user functions, licensing_           | Link Track F Roc Proposals R1–R7 (`IDEA-TF-16..22`) and the User Asset Slot Contract (`IDEA-TF-14`, `IDEA-TF-15`).                                                                      |
| **`#14862`**, **`#15112`**               | _id-world: Rock checkers and chess with weak AI and id-network multiplayer_ / _three-machine demonstration_                   | Record multiplatform parity already landed on `main` (PR `#18429`); link `#15112` to the 32-game Starter Conformance Matrix (`IDEA-0452`) and Level 6 Tournament Runner (`IDEA-TF-06`). |
| **`#13880`**, **`#14037`**               | _epic(id-apps): ID apps on one graph_ / _app(id-apps): the core graph app_                                                    | Link Live-Querying Graph Apps (`IDEA-TF-01`), External Object/Link Creators (`IDEA-TF-02`), and Typed Graph SDK (`IDEA-TF-18`).                                                         |
| **`#5678`**, **`#6513`**                 | _Knowledge layer feature program_ / _implement Notion importer_                                                               | Reconcile landed `obsidian`/`notion`/`core-graph` apps and link External Creator provenance & idempotence contract (`IDEA-TF-02`).                                                      |
| **`#7612`**, **`#10235`**, **`#13583`**  | _native graph navigation API v1_ / _Bounded graph viewer over query pages_ / _visibility of derived graph and search results_ | Link Track F Live-Querying Graph Apps (`IDEA-TF-01`) and capability-filtered revocation delta rule (§1.2 A).                                                                            |
| **`#13816`**                             | _Board theme rendering follow-ups (post-#6163)_                                                                               | Link generalized Asset Slot Contract & 3-scope visibility rules (`IDEA-TF-14`, `IDEA-TF-15`) and note `#14731` (all 4 slices) already landed.                                           |
| **`#13643`**                             | _embedded presenter slice (Tanmatsu class A) — world presenter as an AppFS app on ESP32-P4_                                   | Note upstream TIC-80 already maintains a native Tanmatsu build (`nesbox/TIC-80/README.md:68`), making TIC-80 (`IDEA-TF-11`) a high-leverage hardware-shell synergy!                     |
| **`#6280`**, **`#6282`**, **`#8546`**    | _Agents in worlds (MCP bridge)_ / _Creator tooling & insight_ / _program update channels_                                     | Link peer-agent external creators (`IDEA-TF-02`), namespace curation (`IDEA-TF-03`), and `Roc 0.1.0` toolchain provenance (`IDEA-TF-21`).                                               |
| **`#13926`**, **`#10214`**, **`#5674`**  | _epic: Multi-transport reach_ / _durable outbox recovery_ / _Wire format & transport adapters_                                | Link Level 5 External Bridge pattern (`IDEA-TF-05`) and Plaza ABI v2 Postcard binary frames (`IDEA-TF-21`).                                                                             |
| **`#12921`**, **`#14050`**, **`#15022`** | _capability-change notices_ / _Grant-page rendering_ / _first Bevy application slice_                                         | Link fantasy-console pre-flight refusal UX (`IDEA-TF-11`), Asset Slot policy disclosure (`IDEA-TF-15`), and Libretro heavy-core companion host synergy (`IDEA-0448`).                   |

---

### New GitHub Issues to File

Actionable, non-duplicate issues ready for Phase 2 filing (each carries its provisional `IDEA-TF-##` placeholder ID and `Refs #18437` per `PROMPT.md` §Phase 0 Placeholder-ID protocol):

1. **`feat(id): upgrade Roc toolchain pin to 0.1.0 and activate plaza_abi_version negotiation + binary ABI v2`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`, `priority/high`
   - **Links:** `IDEA-TF-21`, `IDEA-0342`, `Refs #18437`, `Refs #5674`
   - **Acceptance Criteria:** Rehearse all 42 `pkgs/id/apps/*` + `roc test` + zero-import `wasm-tools validate` on `Roc 0.1.0` (`2026-11-30`); add `wasm32` regression tests proving `Str.to_utf8` reuse and `Str.split_on` >1 work without memory corruption; negotiate `plaza_abi_version()` in `sandbox.rs` (v1 JSON backward-compatible, v2 adding binary Postcard/CBOR frame codec); benchmark `asteroids` & `chip8` fuel before/after via `id world measure`.
2. **`feat(id): add Plaza ABI v2 per-viewer projections (view_for, layout_for, records_for) and opaque Secret(a)`**
   - **Labels:** `app/id`, `kind/feature`, `effort/m`, `priority/high`
   - **Links:** `IDEA-TF-17`, `IDEA-0031`, `IDEA-0342`, `Refs #18437`, `Refs #5955`
   - **Acceptance Criteria:** Extend `roc-world` + `roc-web-wasm` + `roc-html` + `WorldHub` with negotiated ABI v2 `Viewer::{Seat, Role, Spectator, PublicArchive}` entrypoints and nominal opaque `Secret(a)` module; prove `WorldHub` evaluates `Viewer::Spectator` once per tick regardless of spectator count; prove Seat 1 never receives Seat 2's masked fields in wire frames or public records.
3. **`feat(id): generate typed Roc CapReq/CapResult capability modules from PROVIDER_REGISTRY in platform composer`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`, `priority/high`
   - **Links:** `IDEA-TF-16`, `IDEA-0069`, `IDEA-0296`, `IDEA-0446`, `IDEA-0451`, `Refs #18437`, `Refs #14056`
   - **Acceptance Criteria:** Generate typed Roc capability request/result modules directly from `PROVIDER_REGISTRY.entries()` for a manifest's declared Track D requirement expression and Track G purity level; negative compile fixture proves referencing an omitted capability fails at compile time; optional-capability fixture proves exhaustive refusal handling compiles and degrades cleanly.
4. **`feat(id): typed declarative semantic UI, layout, and asset-slot DSL (id-ui v2 replacing stringly-typed Ui.roc)`**
   - **Labels:** `app/id`, `kind/feature`, `effort/m`, `priority/normal`
   - **Links:** `IDEA-TF-19`, `IDEA-0357`, `Refs #18437`
   - **Acceptance Criteria:** Ship `pkgs/id/packages/id-ui/` with closed `Ui.Node(msg)` types rejecting forbidden `#5849` presentation attributes at compile time, typed action message routing, `id-layout` composition, and `Ui.sprite_slot`; migrate 2 representative apps (`obsidian`, `calc-basic`) and prove byte-compatible `semantic/1` lowering across HTML, TUI, Gopher, and Gemini.
5. **`feat(id): pure Roc graph-query, live-subscription, and linked-list journal SDK (id-graph, id-journal) + schema codegen`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`, `priority/high`
   - **Links:** `IDEA-TF-18`, `IDEA-TF-01`, `IDEA-TF-02`, `IDEA-0449`, `Refs #18437`, `Refs #13880`, `Refs #7612`
   - **Acceptance Criteria:** Ship pure `id-graph` (`GraphQuery`, `GraphDelta`) and `id-journal` (`JournalHandle(starting_id, latest_id)`) Roc packages plus schema-to-Roc codegen; verify capability-filtered revocation emits `Removed` without leaking existence; prove journal forgery rejection with negative fixtures.
6. **`feat(id): pure Roc deterministic simulation SDK (BitBoard, DenseGrid, SparseSet ECS, fixed-point math)`**
   - **Labels:** `app/id`, `kind/feature`, `effort/m`, `priority/normal`
   - **Links:** `IDEA-TF-20`, `IDEA-0457`, `Refs #18437`
   - **Acceptance Criteria:** Ship `pkgs/id/packages/id-sim/` utilizing Roc `0.1.0` `var`/FBIP mutation for `BitBoard`, `DenseGrid`, `SparseSet` ECS, and deterministic `Fx32_32` trig/sqrt; migrate `chess` board storage off `Str.to_utf8` round-tripping and benchmark guest fuel delta via `id world measure`.
7. **`research(roc): upstream Roc RFC tracking — stable roc inspect --json CLI, fixed-length stack arrays, and effect-row tags`**
   - **Labels:** `app/id`, `kind/research`, `effort/m`, `priority/low`
   - **Links:** `IDEA-TF-22`, `IDEA-TF-20`, `Refs #18437`
   - **Acceptance Criteria:** Produce concise, self-contained upstream RFC drafts (with motivating ID examples from `roc-platform-composer`, `chess`, and `id-caps`) for (a) non-IR `roc inspect --json`, (b) `Array(T, N)` fixed stack arrays, and (c) optional capability tags on `=>`; record upstream community feedback without blocking ID's internal delivery.
8. **`feat(id): platform-enforced Asset Slot Contract and 3-scope visibility rules (local-only, opt-in-peers, world-broadcast)`**
   - **Labels:** `app/id`, `kind/feature`, `effort/l`, `priority/high`
   - **Links:** `IDEA-TF-14`, `IDEA-TF-15`, `IDEA-0450`, `Refs #18437`, `Refs #13816`
   - **Acceptance Criteria:** Extend `app.toml` + `id-core/src/presentation_*.rs` with `[[assets.slots]]` constraint schemas (format, dimensions, frame grid, byte ceilings, `min_alpha_coverage`, WCAG contrast), Track B BLAKE3 blob resolution, 3-scope visibility enforcement, and universal per-viewer `"force default assets"` switch; prove guest replay hash is invariant under custom tileset substitution across `chess` and `colony`.
9. **`feat(id-apps): Starter Conformance Library Slice 1 — 5-app Calculator Family (L1/L3/L5 + Braille/SVG plotting)`**
   - **Labels:** `app/id`, `kind/feature`, `effort/m`, `priority/normal`
   - **Links:** `IDEA-TF-07`, `IDEA-0452`, `Refs #18437`
   - **Acceptance Criteria:** Land `calc-basic`, `calc-sci-rpn`, `calc-prog`, `calc-units-fx` (optional `http.fetch` degrading cleanly to offline pinned rates), and `calc-graph` (SVG/Kitty/Unicode-Braille/ASCII) under `pkgs/id/apps/`, each passing `roc test`, zero-import `wasm-tools validate`, `roc-stdio`, `roc-html`, and `roc-gemini` conformance probes.
10. **`feat(id-apps): Starter Conformance Library Slice 2 — Personal iCalendar & Shared CRDT Free/Busy Calendar Family`**
    - **Labels:** `app/id`, `kind/feature`, `effort/l`, `priority/normal`
    - **Links:** `IDEA-TF-08`, `IDEA-0452`, `IDEA-TF-17`, `Refs #18437`
    - **Acceptance Criteria:** Land `cal-personal` (pinned IANA tzdb dependency, RFC 5545 `.ics` round-trip, `schedule.at` alarms) and `cal-shared` (multi-writer CRDT conflict convergence + `view_for` private-vs-free/busy redaction fixture) across web, TUI, HTML, and Gemini.
11. **`feat(id-apps): Starter Conformance Library Slice 3 — Hidden-Information Card & Deduction Games (Poker, Hearts, Spades, Bridge, Hanabi, Codenames, Solitaire, Battleship, Liar's Dice)`**
    - **Labels:** `app/id`, `kind/feature`, `effort/xl`, `priority/high`
    - **Links:** `IDEA-TF-09`, `IDEA-0452`, `IDEA-TF-17`, `Refs #18437`
    - **Acceptance Criteria:** Land core hidden-information conformance apps starting with `battleship`, `solitaire`, `poker`, `hanabi`, and `codenames` (followed by `hearts`, `spades`, `bridge`, `uno`, `liars-dice`); include automated leak-oracle tests proving zero cross-seat/spectator secret exposure, deterministic post-hand reveal audit, commit-reveal verification for `battleship`/`liars-dice`, and custom card-deck `AssetSlot` substitution.
12. **`feat(id-apps): Starter Conformance Library Slice 4 — Board, Dice & Real-Time Multiplayer Arcade Gap Games`**
    - **Labels:** `app/id`, `kind/feature`, `effort/l`, `priority/normal`
    - **Links:** `IDEA-TF-10`, `IDEA-0452`, `IDEA-TF-20`, `Refs #18437`
    - **Acceptance Criteria:** Land `go`, `othello`, `connect-4`, `mancala`, `backgammon`, `yahtzee`, `farkle`, `craps`, `tetris`, `breakout`, `pong`, and `lightcycles` completing the 32-game conformance matrix; prove commit-reveal fair dice, 2–4P real-time latency measurement across WS/iroh vs REST polling, and `AppResult` emission.
13. **`feat(id): fixed-capability fantasy console & retro VM hosts (WASM-4 + roc-wasm4 first, then TIC-80, Glulx/Glk, Libretro)`**
    - **Labels:** `app/id`, `kind/feature`, `effort/xl`, `priority/normal`
    - **Links:** `IDEA-TF-11`, `IDEA-0453`, `IDEA-0446`, `IDEA-0447`, `Refs #18437`, `Refs #13643`
    - **Acceptance Criteria:** Implement `wasm4-v1` closed 11-import 64 KiB Wasmtime sandbox profile hosting `roc-wasm4` (_Rocci Bird_ / _Snake_) with 60 Hz Web/Kitty/halfblock rendering, 1 KiB host-kv persistence, 4-player iroh netplay, and Gemini/stdio pre-flight refusal; follow with Glulx/Glk interactive-fiction host, TIC-80 MIT adapter, and Libretro wasm32/companion adapter.
14. **`feat(id): bidirectional Website Equivalents — 3-tier site ingestion + explicit public-anonymous id-platform-html mode`**
    - **Labels:** `app/id`, `kind/feature`, `effort/l`, `priority/normal`
    - **Links:** `IDEA-TF-13`, `IDEA-0320`, `IDEA-0447`, `Refs #18437`
    - **Acceptance Criteria:** Implement Tier 1A static SSG blob bundle serving (offline-syncable + TUI/Gemini readable) and Tier 1B opaque-origin sandboxed SPA bridge (`web.dom` specialization); add deep-link routing, declarative SEO/OpenGraph/Atom metadata, and explicit opt-in `public_mode = "spectator" | "ephemeral_guest"` capability ceilings to `id-platform-html` / `id serve` while keeping admin/web tokens strictly isolated.
15. **`feat(id-apps): new graph-manipulating app kinds (Moderation Labeler, Namespace Curator, Live Dashboard, Level 6 Tournament Gatherer, External Bridge)`**
    - **Labels:** `app/id`, `kind/feature`, `effort/xl`, `priority/normal`
    - **Links:** `IDEA-TF-01`, `IDEA-TF-02`, `IDEA-TF-03`, `IDEA-TF-04`, `IDEA-TF-05`, `IDEA-TF-06`, `Refs #18437`, `Refs #13880`
    - **Acceptance Criteria:** Deliver one verified reference app per external-data archetype (live-query dashboard, bookmark/web-clipper, namespace/petname curator, composable moderation labeler + appeals feed, RSS/ActivityPub L5 bridge with durable outbox, and L6 tournament bracket gatherer with replayable Phase Capture Bundle) passing both local-first iroh-ticket and multi-user hub fixtures.
16. **`feat(id-apps): everyday utility gap suite (checklists, iroh file drop, collaborative whiteboard, standalone polls, timers, pastebin, RSS reader, contact book)`**
    - **Labels:** `app/id`, `kind/feature`, `effort/l`, `priority/low`
    - **Links:** `IDEA-TF-12`, `Refs #18437`
    - **Acceptance Criteria:** Land the remaining daily-driver utilities under `pkgs/id/apps/` with multi-platform `semantic` + `roc-stdio` parity, proving leased iroh-ticket file drops, background-session timer notifications in `SessionPool`, and embeddable ranked-choice polls.

---

## Verified Primary Sources & Citations

1. **ID Repository `main` (`developing-today/code`, verified read-only via GitHub API `2026-12-02`):**
   - `doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md` (PR `#18435`)
   - `pkgs/id/book/research/idea-inventory.toml` & `research-idea-inventory.md` (PR `#18442`, 457 `IDEA-0001..0457`)
   - `pkgs/id/book/research/{research-apps-backlog,roc,research-developer,clients,research-clients,research-media,surface-coverage}.md`
   - `pkgs/id/apps/*/app.toml` (all 42 manifests verified via GraphQL batch), `pkgs/id/apps/{chess,asteroids,chip8}/game/Game.roc`, `pkgs/id/apps/{obsidian,layout}/core/App.roc`
   - `pkgs/id/examples/roc-world/{package.roc,platform.roc,platform-pure.roc,Ui.roc,RocCap.roc}`, `pkgs/id/examples/{roc-web-wasm,roc-html,roc-gemini,roc-stdio}/platform.roc`
   - `pkgs/id/crates/id-core/src/{presentation_asset,presentation_policy,presentation_filter,presentation_fallback}.rs` (all 4 slices of closed `#14731`), `pkgs/id/crates/id-platform-html/src/lib.rs`
   - `doc/2026-11-25T01-25-06Z_design_id5970_user_presentation_assets.md`, `doc/2026-11-24T02-45-34Z_design_roc-platform-composer/`, `doc/2026-11-24T02-50-49Z_design_roc-four-items/`, `doc/2026-11-01_design_id2146.md`, `doc/2026-11-23T22-00-25Z_research_roc-ecosystem/{the-new-compiler,platforms,talks-releases-showcases,community-and-zulip-digest}.md`, `doc/2026-11-27T11-35-00Z_design_board_game_runtime/`
   - Live GitHub issues checked on `developing-today/code` (109 open `app/id` issues + live state verification of `#14731`, `#2146`, `#5970`, `#6010`, `#13240`, `#13926`) and `developing-today/chip` README.
2. **External Primary Technical Specifications (verified via `gh api` / `curl` `2026-12-02`):**
   - **PICO-8 v0.2.7 Manual:** Lexaloffle Games LLP, `https://www.lexaloffle.com/dl/docs/pico-8_manual.txt`
   - **TIC-80 (MIT):** `https://github.com/nesbox/TIC-80` (`README.md`, `include/tic80.h`, `src/tic.h`, `src/api.h`, `src/core/core.h`, `src/api/wasm.c`)
   - **WASM-4 (ISC):** `https://github.com/aduros/wasm4` (`site/docs/reference/memory.md`, `site/docs/reference/functions.md`)
   - **roc-wasm4 (UPL-1.0):** `https://github.com/lukewilliamboswell/roc-wasm4` (`platform/main.roc`, `README.md`)
   - **Pyxel v3.0.5 (MIT):** `https://github.com/kitao/pyxel` (`crates/pyxel-core/src/settings.rs`, `python/pyxel/__init__.pyi`)
   - **Libretro C API:** `https://github.com/libretro/RetroArch` (`libretro-common/include/libretro.h`)
   - **Glulx VM Spec:** Andrew Plotkin, `https://eblong.com/zarf/glulx/glulx-spec_1.html`
   - **Roc Upstream (`0.1.0`, released `2026-11-30T02:25:48Z`):** `https://github.com/roc-lang/roc` (`releases/tag/0.1.0`, `docs/mini-tutorial-new-compiler.md`)
3. **Bibliographic References (authoritative historical papers/standards; full text not fetched on VM):**
   - Desruisseaux, B. (Ed.) (2009). _Internet Calendaring and Scheduling Core Object Specification (iCalendar)_. IETF RFC 5545. `[Bibliographic reference; full text not fetched on VM]`
   - Shamir, A., Rivest, R. L., & Adleman, L. M. (1981). _Mental Poker_. In D. A. Klarner (Ed.), _The Mathematical Gardner_, pp. 37–43. `[Bibliographic reference; full text not fetched on VM]`
   - Barnett, A., & Smart, N. P. (2003). _Mental Poker Revisited_. Cryptography and Coding, LNCS 2898, pp. 370–383. `[Bibliographic reference; full text not fetched on VM]`
   - Bayer, S., & Groth, J. (2012). _Efficient Zero-Knowledge Argument for Correctness of a Shuffle_. EUROCRYPT 2012, LNCS 7237, pp. 263–280. `[Bibliographic reference; full text not fetched on VM]`
