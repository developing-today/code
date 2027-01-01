# Design: shells and client surfaces

This chapter is design. It describes the shell and client-surface system as designed in the programme's design archive: 43 records homed here in the survey of the archive for this book (tracking issue #13332; programme tracker #13240). A shell is a client program that speaks the shell contract to a world host, renders the host's frames, and sends the client's frames back. The design rule that runs through all 43 records is that shells differ in presentation and input, and do not differ in authority: every shell speaks the same contract, and no shell gets a private frame vocabulary. Where a behaviour in this chapter has not shipped, the text says so; the final section states what exists today.

Related chapters: [Design: worlds and the guest runtime](worlds-runtime.md), [Design: capabilities and providers](capabilities-providers.md), [Shells: terminal, browser, native, hardware, TUI and Android](../concepts/shells.md).

## The shell contract is the centre of the design

The contract of record is `2026-10-25T05-54-40Z_reference_shell_contract` (2026-10-25), the prose form of the machine-readable contract in `pkgs/id/contract/shell-contract.v1.json`: contract name `id-shell`, version 1, revision 30 (originally frozen at revision 15 and extended additively through revision 30). The contract fixes these values:

- Protocol: ALPN `/id-world/1`.
- Transports: four — an iroh QUIC stream, WebSocket at `/ws/world`, SSH exec channel `id-world/1`, and the HTTPS session leg (`POST /id/session/{id}` + SSE, added in revision 18, #18618).
- Maximum frame size: 1 MiB.
- Session phases: four — opening, query, install, joined.
- Frame classes: seven — event, blob, ephemeral, query, control, admin, delegation (`blob` added in revision 28).
- Client and server vocabularies (56 client frames and 47 server frames at revision 30) covering join, preflight negotiation, records, documents, blob uploads, caps, invite, directory, list_worlds, create_world, isolation, cross-world and file-scope admin frames, and compile/install frames.

Conformance is a suite, not an opinion. `pkgs/id/contract/shell-suite.v1.json` names six shells — terminal, browser, native, hardware, tui and android — and states, for each shell, the frame sets it presents and sends, its declared providers, and its workflow. Two shells declare providers in the suite: `native` declares `client.file.read` and `android` declares both `client.file.read` (#32203, #32204) and `client.notify` (#31582). Seven golden session transcripts under `pkgs/id/contract/sessions/` pin the expected exchanges: `android.jsonl` (24 frames), `browser.jsonl` (19 frames), `hardware.jsonl` (6 frames), `native.jsonl` (7 frames), `terminal.jsonl` (5 frames), `tui.jsonl` (11 frames), and `tui-reconnect.jsonl` (5 frames). A shell that fails the suite does not join a world; the agents design in [Design: agents in worlds and the MCP bridge](agents-mcp.md) adopts the same rule for agent clients.

## The four shell lineages

### Terminal

The terminal lineage starts before the contract existed. `2026-04-01T00-00-00Z_feature_image_upload` (2026-04-01) covers paste, drag-drop and toolbar insert for images in the early editor surface. The October 2026 records build the world-facing terminal: `2026-10-15T16-00-00Z_feature_world_viewport_and_paste` (per-session viewport and paste policy), `2026-10-15T16-30-00Z_feature_terminal_buffer_capture` (a terminal buffer capture interface), and `2026-10-16T13-00-00Z_feature_world_apps_structured_migration` with `2026-10-16T14-00-00Z_feature_screen_render_alignment`, which move world apps onto the structured Screen presentation instead of raw text.

Input has its own records. `2026-10-24T20-18-37Z_decision_ssh_input_modes` (2026-10-24) fixes SSH input: raw mode is the default, `cmd:` selects line mode, and a username grammar names the target. `2026-11-02T_reference_kitty_disambiguate_v1.md` is the reference for the kitty keyboard disambiguation profile, and the Phase 13 record for the kitty protocol itself is homed with the identity records and cross-linked from here. Output safety is a terminal problem first: `2026-11-01_design_id3455.md` (2026-11-01) states the contract that a value cannot act on the terminal — one shared Unicode format-character (category Cf) set for all plain output in `pkgs/id`, with row renderers escaping, sanitizers stripping only where their output contract calls for stripping, and validators refusing only where their contract calls for refusal. `2026-11-08_design_id5785.md` extends the same line past plain text: markup contexts, safe-plain as a user choice, ingest without evaluation, and a stated disposition for ANSI and OSC sequences. `2026-11-08_design_id5873.md` designs terminal participation in object discussions, so the terminal is a discussion surface and not only a world surface.

### Browser

The browser shell renders the same Screen documents as DOM. `2026-10-16T19-00-00Z_feature_guest_reflow` gives guests a `layout` entry point so a program renders against the actual viewport instead of a fixed grid, and `2026-10-16T19-30-00Z_feature_screen_widgets` adds screen widgets and the `RocText` library. The boards design, `2026-11-01_design_id2054.md`, specifies signed boards with portable themes and playable posts as a browser-first surface. The web rendering decision for the semantic pipeline is `2026-11-09_decision_id5851_assertion_tailwind_mapping.md`: a style assertion maps to Tailwind classes on the web target. The shipped web UI itself — the file browser and collaborative editor — is documented in [The web UI: pages and HTTP API](../reference/web-ui.md); this chapter covers only its place in the shell design: it is one shell among four, bound by the same contract when it joins a world.

### Opening another server is not session migration

**Proposal for [#26243](https://github.com/developing-today/code/issues/26243), not a shipped switcher.**
The current web UI uses relative API requests and opens its world socket against the page's host.
[Identity refresh](../../web/src/identity-refresh.ts) validates a response from that server, and
[offline drafts](../../web/src/draft-store.ts) live in the current browser origin. Changing the
server is therefore not the same as refreshing this identity or reattaching this editor.

Start with **Open another ID server**: show the destination's full origin, offer the existing
save or recovery controls for pending edits, then open the chosen server in a separate tab on
an explicit action. Keep the source tab, identity, IndexedDB drafts and world session untouched.
The destination loads its own assets and uses its own sign-in or registration state.
Treat any draft transfer as a separate, explicit export and import; opening a destination does
not send a document, world ticket, identity token, or local storage.
Do not silently fall back to leaving the current page if the new tab cannot open.

Accept an explicit HTTPS origin, or an HTTP loopback origin for local development.
Do not copy user info, query parameters, fragments, or paths from a pasted address into a
navigation target. Show the normalized host and port before opening; do not probe a typed
address or begin a request on the user's behalf before they choose to open it.
The button can only promise to open the second server, not that it is trustworthy or reachable.

A **move to a replica** is a different operation: it requires a selected, authorized replica,
a verified identity on that route and a saved edit boundary. Follow the
[offline failover work](https://github.com/developing-today/code/issues/22798) for unknown
write outcomes. A later same-identity handoff would need a destination-bound approval and
proof of identity; it must not forward the source bearer or copy cookies. Neither operation
belongs in the first switcher.

**Acceptance for the first slice:** With two isolated origins, sign in and leave an unsent
draft on A. Cancel once, then open B and verify the original tab still shows the edit and
A's socket stays on A. B has only its own account state, receives no application credentials
or private draft data from A, and starts with its own assets. Verify back on A after reload
that the local draft is still available. Repeat with an unreachable B, pending save, blocked
new tab and invalid pasted addresses. A same-origin identity refresh passing its unit tests
is useful baseline evidence, not a substitute for this two-origin browser test.

### Native

The native reference shell is F13.6, designed in `2026-11-01_design_id788.md` (2026-11-01): a desktop client that connects to a world host over the session protocol, renders the host's view frames, and emits only the client frames the contract already names — `input`, `paste`, `resize`, `chat`. It adds no frame kinds and needs no host change. `2026-11-08_design_id5781.md` designs the deeper Bevy incorporation: ID worlds as Bevy applications, with the journal as the only authority and the Bevy world as a materialized projection of journal positions; a Bevy application never writes world state directly, and every mutation becomes an intent submitted to the world's append gate. The native-rendering decisions sit beside it: `2026-11-08_decision_id5852_native_rendering_os_standard_controls.md` (a semantic assertion renders as an OS-standard control on native targets) and `2026-11-08_decision_id5853_custom_gui_rendering_overrides.md` (custom GUI rendering is a first-class override, not a fork of the document).

### Hardware and mobile

`2026-11-10T20-40-00Z_design_more_shells_v1` (2026-11-10) is the first-iteration design for the remaining shells: mobile, native and hardware in one ladder. Its hardware slice reduces the contract to the subset that fits an ESP32-class device: presence, journal-head state in compressed form, and confirm/act through form results. Rich rendering, free text and world hosting are excluded by name. `2026-11-08T22-06-00Z_design_id_android_client` (2026-11-08) designs a native Android client. `2026-11-23T03-17-14Z_design_more_shells_v2` (2026-11-23) is an outline only — it states that no implementation is landed or claimed by the record — and scopes the next rung: native and TUI completion, with a hardware-shell rung (#6298) and a third-party-shells rung (#6299) named as siblings.

## Presentation: one document, many renderers

The presentation design separates what a program means from how a shell draws it.

- `2026-10-31T17-47-20Z_design_world_presentation_and_fuel` (2026-10-31) records the current model of world presentation, rendering and fuel together: presentation work is guest work and is charged against the guest's fuel budget.
- `2026-11-08_decision_id5849_semantic_markup_vocabulary_v1.md` (2026-11-08, from #5679) fixes the semantic markup vocabulary: the element set and the authoring syntax that the rendering decisions consume.
- `2026-11-08_decision_id5854_per_target_composition.md` decides per-target composition: themes, overrides, assets and conditional blocks are selected per target from one source document.
- `2026-11-08_decision_id5855_rendering_pipeline_conformance.md` decides the pipeline split — compile-time and runtime stages — with per-target expected-output tests and author tooling and linting.
- `2026-11-17_design_id6010_semantic_cell_tag_model.md` (2026-11-17) states the presentation model in one line: one tagged state, many renderers — a semantic cell/tag model in which each renderer consumes the same tagged state.
- `2026-11-10_design_id5858.md` decides the portable theme format and its precedence rules.
- `2026-11-08_design_id6012_visual_feature_cost_ranking.md` ranks visual features by cost, so a shell with a small budget can drop features in a designed order instead of failing at random.
- `2026-11-08_decision_id5910_kdl_presentation_surfaces.md` and `2026-11-14_decision_id5907_triple_decomposition.md` cover the KDL presentation surfaces — export, hand upload, agent statements — and the rules for decomposing KDL statements into triples.

A recognized versioned surface has a deterministic, escape-free text projection, so a shell without its specialized renderer can still present readable content. Scene, audio, widget and `media/1` surfaces degrade to text rather than blocking the session. The media projection retains each item's label, closed sort, and any optional dimensions or duration even when a presenter cannot resolve its typed artifact reference; media documents themselves contain no embedded bytes, URLs, scripts or free-form MIME strings. This is the safe fallback contract, not a claim that every shell ships a media renderer. If the host does not recognize a surface kind at all, it drops the document to the legacy text path.

## Query and client parity

Three records make parity a design requirement rather than a hope. `2026-11-08T06-45-00Z_design_id_query_local_remote_v1` designs querying local and remote ID servers under one v1 model. `2026-11-08_design_id5820.md` (2026-11-08) decides that the scripting/API front door, the agent front door and the CLI front door expose one query model, and that parity between the front doors is proven, not asserted; a front-door convenience that would fork the parent query decisions (#5675) is rejected in the record rather than worked around. `2026-11-10_decision_id5818_remote_filtered_query.md` decides server-side filtered remote query execution, and `2026-11-17T15-40-00Z_design_id_federated_query_fanout` (#9144, 2026-11-17) designs fan-out across federated peers. `2026-11-09T01-10-00Z_design_id_search_ranking` is the decision record for personalized search ranking for notes, homed here by the survey and cross-linked from [Design: the knowledge layer](knowledge-layer.md).

## Sessions, topology and program-facing surfaces

`2026-11-01T17-54-35Z_design_id_concurrent_world_sessions` (F13.8) designs the client coordinator for concurrent world sessions: one client holding several world sessions at once. Its sibling, `2026-11-01_design_id790.md`, designs the multi-server and multi-client topology those sessions run in. `2026-11-08T08-10-00Z_design_id5782_graphical_client_tooling.md` is the v1 design for the graphical client and tooling surface. Three records cover how programs reach shells: `2026-11-14T13-50-00Z_design_id_roc_library_imports` (Roc library imports for worlds — platform-requirement representation, subset checking, provenance, import errors), `2026-11-16T13-00-00Z_design_id5964_dynamic_user_functions` (dynamic user functions — interface contract, compile pipeline, v1 placement), and `2026-11-08T10-26-00Z_design_id_per_user_function_mapping` (per-user function mapping — bot battles, strategy hot-switching, human and AI partner composition). `2026-11-08T10-26-00Z_design_id5996_hot_swap_decision` decides the v1 hot-swap mechanism among its alternatives.

## Blobs from shells: no announce frame (#26747)

Decision, 2026-12-16: version 1 of the shell contract has no `blob_announce` client frame, and no shell sends a bare blob hash and size for a host to act on. A host cannot trust a claimed hash it has not checked against the bytes, and fetching unannounced bytes from a client would be a new transport with its own quota, privacy and abuse questions. Every path that puts bytes into a world's blob store therefore carries the bytes and lets the host compute the hash.

- **TUI world mux (in process).** The mux reads an app's Wasm, computes `module_hash` (BLAKE3, 32 bytes, 64 lowercase hex characters) and calls `WorldService::install_wasm(admin, wasm, seed, claimed_hash)`. The service refuses empty bytes, bytes above `MAX_WORLD_MODULE_BYTES` (16 MiB) and any claimed hash that is not exactly the hash of the bytes with `InstallError::InvalidUpload`, before it pins anything. Authorization is the mux's own admin token; nothing crosses a wire. Visibility: the store is an in-memory store owned by the mux process and attached to no endpoint, so no peer can list or fetch from it. Lifecycle: the pin lives as long as the process.
- **Remote shells.** Module bytes reach a world only through `install_begin` (`total_bytes` 1 to 16 MiB, optional `module_hash`), `install_chunk` (`data_hex` up to 12,288 bytes) and `install_end`, under the admin token or a `BUILDER` capability. A mismatched hash ends the upload with `module content hash mismatch`. Reads go through `documents`, `document` and `records_ticket`.
- **Conditions for a later wire frame.** A participant blob reference would need, together and in the same change: a world-scoped admission through `WorldBlobAuthorization` (current JOIN authority, uniform refusal), a world-local reference index rather than a global one, a pin released when the world closes, a per-world byte quota, and host handling in `ClientFrame`. Adding the contract entry alone is not allowed, because the checker would then accept a frame the host cannot act on.

`crates/id-tui-shell/tests/blob_path.rs` pins the decision: the F13.1 checker refuses `blob_announce` in every phase, and the in-process path accepts real module bytes, refuses wrong, uppercase, truncated and malformed hashes, and holds the size bound at exactly 16 MiB.

## What exists today

Grounding, from the code and contract surveys for this book (checkout `1ccb4a19457`, 2026-11-23):

- Shipped: the machine-readable shell contract in `pkgs/id/contract/shell-contract.v1.json` at version `1`, revision `30`, with the conformance suite (`contract/shell-suite.v1.json`) and 7 golden session transcripts under `pkgs/id/contract/sessions/` (`android.jsonl`, `browser.jsonl`, `hardware.jsonl`, `native.jsonl`, `terminal.jsonl`, `tui-reconnect.jsonl`, `tui.jsonl`). The contract is the design's centre and it exists as data, not only as prose.
- Shipped: the terminal (`id-tui-shell`, #12818, including `default_view` and the default-enabled `world-mux` feature) and browser paths of the main `id` program, including the web UI (file browser, ProseMirror collaborative editor) documented in [The web UI: pages and HTTP API](../reference/web-ui.md).
- Shipped in part: the native shell crate `id-native-shell` (plus `id-bevy-bridge` and `id-bevy-presenter` for Bevy projection/presentation). Steps 1 and 2 of design #788 are in the code — the isolated package, identity and connection bootstrap, contract frame builders, view fallback, the transcript fixture checked against the contract, the window and render plugin set, and a live session loop. These are workspace members but not default members, so a plain build of `id` never acquires their Bevy dependencies.
- Shipped as a spike: the hardware shell crate `id-hw-shell` (`src/lib.rs` plus `pub mod thin_profile` in `src/thin_profile.rs`, #27689, implementing the `WireProfile::Thin` postcard-v1 codec and single-room client state machine alongside presence, journal head, and confirm/act form handling). It is transport-free library code; device firmware lives separately under `pkgs/id/firmware/`.
- Shipped in part / still design: client-only Android crates (`id-client` and `id-android-remote`, plus `pkgs/id/android/`) ship remote-only session capabilities including public host directory browsing (`src/directory.rs`: `HostDirectory`, `ListedWorld`, `MAX_LISTED_WORLDS = 200`, `read_host_directory`, #32082), `client.notify` hint delivery (`src/provider.rs`: `CLIENT_NOTIFY`, `NotifyHint`, `HINTS_PER_MINUTE = 30`, `offer_frame`, #31582), dropped-session resume with backoff (`src/resume.rs`: `SessionDropped`, `RESUME_BACKOFF`, `resume_with_backoff`, #31490), and negotiated cell-delta / binary MessagePack screen patches (`binary_patches`, #31815, #32057), while full Android client completion remains ongoing; `id-render` ships the reconciled 39-kind `semantic/1` markup vocabulary (`src/vocabulary.rs`, #5849/#21535), style assertion vocabulary (`src/assertion_vocabulary.rs`, #5850), per-target composition (`src/compose.rs`, #5854), semantic lowerers (`src/lower_semantic.rs`, `src/lower_semantic/protocols.rs`), native/GUI tables (`src/native_table.rs`, `src/gui_table.rs`), and translatability checks (`src/translatability.rs`); the more-shells v2 completion rung (`2026-11-23T03-17-14Z_design_more_shells_v2`, outline only by its own statement), third-party shells (#6299), and federated query fan-out (#9144) remain design.

## Canonical living specifications and CI

- **Machine-readable shell contract & suite:** [`shell-contract.v1.json`](../../contract/shell-contract.v1.json) (`id-shell` v1, revision `30`, `max_frame_bytes = 1048576`, `56` client / `47` server frames) and [`shell-suite.v1.json`](../../contract/shell-suite.v1.json) (`terminal`, `browser`, `native`, `hardware`, `tui`, `android`).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) are the normative wire and manifest specifications for host and client-side capability providers (`client.file.read`, `client.notify`).
- **Host ABI contracts:**
  - **Plaza ABI v1 (`roc-world`):** `16` `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and `8` `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
  - **Web Wasm ABI v1 (`roc-web-wasm`):** `14` `web_*` exports (`12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same `8` `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
  - **Native stdio (`roc-stdio`):** `3`-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts), [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`), and [`.github/workflows/id-launchpad-android-tests.yml`](../../../../.github/workflows/id-launchpad-android-tests.yml) (`29 7 * * *` UTC daily + `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
