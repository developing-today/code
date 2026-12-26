# Design: capabilities and providers

This chapter covers 44 design records: the capability model, ceilings, and the provider system that gives guest programs and shells their effects. It describes the system as designed in the programme's design archive. The final section states what runs today.

The provider model is tracked as #5686, with children that include #5900 (grants), #5902 (terminal and website host providers), #5904 (offline providers), #5905 (security model), #5898 (declaration model) and #5899 (discovery and negotiation). The first provider implementations are #1062, under Phase 12 (#534): #1061 is the provider registry, #1062 the first providers, #1063 the audit log, #1067 fair scheduling and quotas.

## The capability model

The core design record is `2026-11-08T09-15-00Z_design_id_capability_model` (2026-11-08): the capability model stated as requested sets versus discovered-used sets, a registry schema, and custom-compiled platforms. The distinction the record fixes is the chapter's spine: what a program asks for and what it actually uses are two different sets, and the system records both.

The derivation of the used set has two records, written a day apart as a spec and then a design: `2026-11-11T02-55-00Z_design_used-capability-derivation` (2026-11-11), the used-capability derivation tool spec, and `2026-11-11T08-50-24Z_design_used_capability_derivation` (2026-11-11), the design of the tool as a static call-graph scan producing the registry used-set (#5998).

The earliest record in the chapter is also the model's root: `2026-10-09T09-59-07Z_design_attenuated_capabilities` (2026-10-09), "Attenuated capabilities for world access". A capability in this design can be passed on only in a weaker form: delegation narrows, it never widens. `2026-11-01_design_id2028.md` (2026-11-01) sets the floor for the whole model: ID core v1, the app model and the minimum capabilities every app can assume.

Admission is part of the model, not an implementation detail: `2026-11-01_design_id2898.md` (2026-11-01) designs reconstruction-is-admission for `pkgs/id` (#2898) — an object or program is admitted by reconstructing and verifying it. The foundation chapter covers the same record from the graph side; see [Design: foundations — objects, graph and the file core](foundations.md).

## Ceilings

A ceiling is the upper bound on what a world, a program or a client may hold, set by an authority above it. The design records:

- `2026-10-16T11-00-00Z_feature_world_capability_ceilings` (2026-10-16) designs world capability ceilings.
- `2026-10-16T12-00-00Z_feature_world_cli_controls` (2026-10-16) designs the world operator CLI controls for capability ceilings and resource profiles — the ceiling is an operator surface, not a config file only.
- `2026-10-25T05-37-57Z_design_client_capability_providers` (2026-10-25) designs client-side capability providers under the ceiling model (F13.7, Phase 13), and `2026-11-01_design_id789.md` (2026-11-01) is the Phase 13 F13.7 design for the same subject (#789, with the rollout under #5532).
- `2026-11-17_runbook_id5532_f13-7_client_file_read_rollout.md` (2026-11-17) is the rollout runbook for `client.file.read`, the first client-side capability provider: the ceiling model's first concrete client provider is a file-read provider scoped by the shell, recorded again in [Design: worlds and the guest runtime](worlds-runtime.md) because the shell contract's conformance suite names it as the native shell's only declared provider.

Change and visibility are designed, not improvised. `2026-11-08T10-12-00Z_design_id_capability_diff_semantics` (2026-11-08) designs capability-change diff semantics: user-meaningful change classes and the changes that trigger re-approval. `2026-11-08T10-40-00Z_design_id_capability_observability` (2026-11-08) designs capability observability: who can see which capability facts, and where. `2026-11-08T01-10-24Z_design_id_capability_certification_exceptions` (2026-11-08) designs the capability-certification exception policy — exceptions exist, and they are a policy with records, not a bypass. `2026-11-23T07-06-00Z_design_id_capability_class_assignments` (2026-11-23) assigns capability classes for the post-#5999 registrations.

### Evidence for a client-side provider

For [#22118](https://github.com/developing-today/code/issues/22118), distinguish a provider name in the registry from a supported shell and a live consent decision. The [provider registry](https://github.com/developing-today/code/blob/eeab2ed8fb6d6a49805a19ab86fea121aa012559/pkgs/id/crates/id-caps/src/world_caps.rs) has both `client.file.read` and `client.notify` on the client side, excluded from the default ceiling. The native file-read runbook does not make every registered provider available on every client.

For an acceptance fixture, use synthetic inputs and an instrumented provider rather than a real camera, file path, or notification. A world without the grant refuses before any local provider request. With a world grant and no participant grant, report refusal without reading data. With both grants, a supported device may return a bounded result; a disconnected device or unsupported shell reports unavailable rather than success. Revoke either grant between dispatch and reply and check that an outstanding result cannot be used as a new effect. Record the request identity and the public result or refusal; replay reads the recorded outcome and does not call the device again. These are proposed cross-shell checks, not evidence of rollout, physical-device support, or a change to default grants.

## The provider registry and provider families

Providers are the named implementations behind capabilities. The registry design starts at `2026-11-03T10-06-40Z_architecture_provider_registry_slice1` (2026-11-03), "F12.4 Provider Registry — Slice 1" (#1061). The declaration lifecycle the design gives a provider is filed, admitted, live, then suspended, superseded or stale, then tombstoned; the declaration records are `2026-11-11T00-18-00Z_decision_id5898_provider_declaration_model.md` (2026-11-11, manifest contents, signing, versioning, dynamic versus static capabilities; surveyed into the identity chapter) and the security model is `2026-11-09_decision_id5905_provider_security_model.md` (2026-11-09, identity, admission, impersonation, rogue providers, bridge compromise, capability confusion, ceiling composition; also surveyed into the identity chapter). Grants for providers are decided in `2026-11-09T00-16-56Z_decision_id5900_provider_capability_grants.md` (2026-11-09): grant form, sensitivity classes and approval flows (#5900).

The first provider family (#1062) has one design record per provider, all dated 2026-11-22:

- `2026-11-22_design_id1062-kv-provider.md` — the `kv` provider, first slice of #1062.
- `2026-11-22_design_id1062-blob-provider.md` — the `blob` provider, second slice.
- `2026-11-22_design_id1062-http-fetch-provider.md` — the `http.fetch` provider, third slice.
- `2026-11-22_design_id1062-notify-provider.md` — the `notify` provider, fourth slice.

Its successor for programs that call APIs is `http.request` (v2, #21545), designed in `2026-12-09T21-30-00Z_feature_http_request_v2`. It adds a method, a short list of safe request headers, a bounded body and filtered response headers. Credentials are bound to allowlist entries by the operator and resolved on the host, so they never reach the program. The request contract lives in `crates/id-caps/src/http_request.rs`, and the async host executor (`execute_http_request`) runs in `crates/id-worlds/src/world/actor/execution/requests.rs`.

Outbound sockets follow the same allowlist. `ws.connect` and `net.connect` (#21547) are designed in `2026-12-09T22-10-00Z_feature_ws_connect`. A WebSocket URL is matched as its HTTP twin, and a raw socket needs an entry that names its port. The request contracts live in `id-caps/src/ws_connect.rs`. `ws.connect` runs in id-worlds (`world/ws_client.rs`): its result names a socket that `ws.send` and `ws.close` take, and server messages arrive as `{"cap":"ws",...}` events. `net.connect` runs beside it, over TLS by default or plain TCP: `net.send` writes base64 bytes, `net.close` closes, and bytes read arrive as `{"cap":"net",...}` events. Both kinds share one limit of eight open sockets per world.

Host-side instantiations of the #5686 model are decided in `2026-11-16T09-03-20Z_decision_id5902_terminal_website_host_providers.md` (2026-11-16): terminal and website host providers (#5902). Embedded instantiation is decided in `2026-11-08T09-10-00Z_design_embedded_providers_decision.md` (2026-11-08): engine and smartphone instantiation of the provider model. Offline behaviour is decided in `2026-11-08_decision_id5904_offline_degraded_providers.md` (2026-11-08): offline and degraded operation for capability providers (#5904).

The remaining provider families in the design:

- `2026-11-04T06-40-00Z_feature_loc-capability.md` (2026-11-04) designs the `loc.*` location capabilities, with an accuracy ceiling and per-use consent as part of the capability itself.
- `2026-11-20T07-30-11Z_feature_speech-capabilities.md` (2026-11-20) designs the `speech.*` conversational audio capabilities.
- `2026-11-09T05-00-00Z_feature_mqtt_device_bridge_id_device_v1` (2026-11-09) designs the `id.device.v1` MQTT device bridge, schema and proof of concept (#2343); the speech thread pairs with #2344 in the programme's early trackers.
- `2026-10-16T18-00-00Z_feature_records_readback` (2026-10-16) designs records readback as a capability: `records.read`.
- `2026-10-16T16-00-00Z_feature_roc_cap` (2026-10-16), RocCap, is the guest-side bookkeeping library for the same protocol; see [Design: worlds and the guest runtime](worlds-runtime.md).

Discovery and negotiation between a consumer and a provider are designed in `2026-11-08T09-10-14Z_design_id5899_provider_discovery_negotiation` (2026-11-08), surveyed into the sync chapter because negotiation is a wire concern; see [Design: sync, replication and FileOps](sync-fileops.md). Routing across providers is supplemented by `2026-11-13T09-26-00Z_design_pool_effort_system` (2026-11-13): per-capability routing, failover, and pools treated as models.

### Discovery, terms, and permission are separate

The [provider negotiation decision](https://github.com/developing-today/code/pull/7603) defines three separate boundaries. A local registry entry describes a built-in provider; it does not prove a remote device is visible or reachable. The discovery design only exposes a scope-filtered declaration view, with no card outside scope and a minimal card to a member without a grant.

Negotiation is a bounded, pre-grant exchange that can narrow the declared version, encoding, rate, quality and lifetime. Its concluded terms are not permission to invoke the provider. A later grant may be issued against those terms, without widening them. A stale declaration drops out of discovery and invalidates its terms; existing grants are not rewritten, but cannot be used against that stale epoch. Reappearance requires a new declaration epoch and fresh terms.

This is the chosen wire design, not evidence that a live negotiation, failover pool, or provider market is available on any particular surface.

## Audit, admission and quotas

`2026-11-01T20-45-00Z_feature_admin_audit` (2026-11-01) designs F12.6 slice 1: administrative and provider-use audit (#1063's audit thread). Provider use is auditable by design; the audit record is part of the grant, not a log added later.

Fair use has two records under #1067, both dated 2026-11-22/23: `2026-11-22_design_id1067-admission.md` (2026-11-22), guest-burn admission, the second slice of #1067, and `2026-11-23_design_id1067-account-quotas.md` (2026-11-23), per-account quotas, the ownership slice of #1067.

## Taxonomy, sensitivity and capability-bearing claims

- `2026-10-29T14-05-00Z_investigation_capability_taxonomy` (2026-10-29) is the capability taxonomy v0 investigation: interface specialization across web, ESP32/MQTT and text/audio surfaces.
- `2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems` (2026-11-09) records the prior art: capability systems, object-capability design, Spritely Goblins and OCapN, and CRDT shared worlds.
- `2026-11-11_decision_id5817_sensitivity_classification.md` (2026-11-11) decides the sensitivity classification model for ID table queries (#5817).
- `2026-11-08_decision_id5909_sql_pgq_capability.md` (2026-11-08) decides the SQL/PGQ capability boundary for ID triples: graph query access is a capability with a boundary, not a store login.
- `2026-11-08T17-12-39Z_design_id_package_import_policy` (2026-11-08) designs pure-package imports and package classes across capability tiers.
- `2026-11-08_design_id6015.md` (2026-11-08) designs land/parcel capability domains: per-parcel policy granularity without tokenized land.
- `2026-11-01_design_id786.md` (2026-11-01) designs F13.4 presentation capability tiers with in-band terminal detection (#786): presentation itself is tiered as a capability.

Three claim systems are capability-bearing in the design and are recorded here. Tag claims: `2026-11-06_decision_id_tagging_triples.md` (2026-11-06) decides ID tag claims as atomic-triple projections, and `2026-11-08T06-25-00Z_design_tag_scope` (2026-11-08) designs tag scope, local-only versus shared claims (#1793). Licensing: `2026-11-05T17-24-09Z_design_id_license_detection_pipeline` (2026-11-05) designs the upload-time license detection pipeline; `2026-11-06_design_id5985.md` (2026-11-06) designs the license combination checker (combination events, v1 incompatibility rules, override versus exception-request flows, audit records); `2026-11-10_design_id5977_license_taxonomy.md` (2026-11-10) designs the license taxonomy and classifier: the enumerated set, the warning ladder, and the tag format.

## What exists today

Grounded in the code surveys, not the design records:

- The requested/derived disclosure boundary exists in `crates/id-caps/src/cap_disclosure.rs` (#22045 / IDEA-0001): it pairs requested names with `UsedCaps`, rejects certified under-declarations, and distinguishes unknown or uncertified scans from certified-empty usage. This is a serialize-only fragment, not a persisted release registry or an admission hook. See the [slice record](../../../../doc/2026-12-11T15-44-00Z_feature_id22045_capability_disclosure/2026-12-11T15-44-00Z_feature_id22045_capability_disclosure.md).
- The provider declaration lifecycle exists in code: `crates/id-caps/src/declaration.rs` implements the states filed, admitted, live, suspended, superseded, stale and tombstoned, with signing domains `id.provider-manifest.v1` and `id.provider-withdrawal.v1`. Suspension in the shipped code is registry state; the provider's contents do not change.
- The ceiling model exists in code at the MCP bridge policy point: `crates/id-caps/src/mcp_policy.rs` enforces a capability ceiling (tools, worlds, object classes, program allowlist), charges quota before execution, and writes exactly one hash-chained audit event per action, refusals included. That is the design's ceiling-plus-audit rule running in one place; it is a library policy point, not a deployed MCP server.
- Graph queries have an additive graph-wide classification policy: `crates/id-caps/src/query_policy.rs` intersects existing graph authority with S0–S3 clearance (unclassified defaults to S2; remote S3 is denied). Direct evaluator callers and the explicit `query_cap::serve_classified` / `serve_path_classified` bearer-cap entry points can compose it with their existing authority; ordinary `serve` / `serve_path` remain grant-only. This is still a library seam, not application-endpoint wiring or mixed-class row/field filtering. See the [classification slice](../../../../doc/2026-12-11T15-45-00Z_feature_graph_query_classification/README.md) and [cap-serving slice](../../../../doc/2026-12-13T10-15-54Z_design_graph_query_cap_serving/2026-12-13T10-15-54Z_design_graph_query_cap_serving.md) for the trust boundary and remaining work (#22047).
- The configuration contract carries ceilings as hard invariants: the `id-config` crate's document requires a `ceilings` object (`max_hops`, `max_bytes`, `max_time_ms`, `max_fan_out`, each at least 1), and scoped overrides may only narrow a ceiling; a widening override is rejected with `CeilingWidened`, never clamped.
- Client provider rollouts are real as runbooks and shell-contract entries: the shell conformance suite (`pkgs/id/contract/shell-suite.v1.json`) declares `client.file.read` for the native shell and both `client.file.read` (`crates/id-android-remote/src/file_read.rs`, scoped to a user-picked folder via Android's Storage Access Framework, #32203, #32204) and `client.notify` (#31492, #31582) for the Android shell.
- The #1062 provider families (`kv.get`, `kv.set`, `kv.delete`; `blob.put`, `blob.get`, `blob.delete`; `http.fetch`, plus `http.request` under #21545; and `notify`), along with `loc.position` and `loc.watch` (enforcing `MAX_LOC_WATCHES = 4` and `MIN_LOC_WATCH_INTERVAL_MS = 5000` in `crates/id-caps/src/world_caps.rs`), are dispatched in `crates/id-worlds/src/world/actor/execution/requests.rs` and registered in `crates/id-caps/src/world_caps/catalog.rs`. Both `http.fetch` (`crates/id-worlds/src/world/http_fetch.rs`, `validate_redirect_target`) and `http.request` (`crates/id-worlds/src/world/http_request.rs`, `next_hop`) refuse `https`-to-`http` redirect downgrades with `CapError::bad_args_with("redirect_downgrade")` so an allowlisted host cannot downgrade transport or resend bound credentials in plaintext (IDEA-0619, #22909, #32191).
- Registered contracts, not verified execution: [#12095](https://github.com/developing-today/code/pull/12095) added `speech.transcribe`, `speech.capture`, and `speech.synthesize` to the capability registry. Microphone input stays out of default ceilings. The world-actor request dispatcher in `crates/id-worlds/src/world/actor/execution/requests.rs` does not dispatch these contracts; the registry alone does not establish a working provider, microphone permission, or client support.
- Twenty-seven cartridge-machine and retro-hardware host capabilities (`display.framebuffer`, `input.gamepad`, `input.keypad`, `input.pointer`, `input.keyboard`, `audio.tone`, `audio.beep`, `storage.disk`, `program.cartridge`, `timer.delay`, `timer.sound`, `netplay.rollback`, `display.text-stream`, `display.tile-text`, `input.controller`, `input.keyboard-text`, `program.bundle`, `program.gba`, `program.rom`, `program.story`, `program.world`, `step.frame`, `step.instruction`, `step.turn`, `storage.memory-card`, `storage.snapshot`, and `storage.sram`) are registered in `crates/id-caps/src/world_caps/catalog.rs` with `DefaultCeiling::Excluded` so registration never widens existing world ceilings. Under `#32083`, these capabilities govern fixed-capability **cartridge-machine profiles** (`pkgs/id/platforms/fantasy-console/*.toml`, `roc_app_platform = false`) and do not make those consoles ID/Roc app execution platforms (promotion requires `#21467` `id-platform-conformance`).
- Level 2 pinned content-addressed dependency closure and verified URL imports exist in `crates/id-caps/src/pinned_deps.rs` (`PinnedDeps`, `DepRead` for `dep.read`, `VerifiedClosure::closure_key`, `UrlImport`, `MAX_PINNED_DEPS = 512`, `MAX_DEP_NAME_BYTES = 128`; IDEA-0620 / IDEA-0297, #23058 / #31597).
- Versioned host metering schedules, per-function burst metering, and explicit platform contexts for pure libraries exist in `crates/id-caps/src/metering_schedule.rs` (`MeteringSchedule`, `ScheduleHistory`, `Calibration`, `FunctionMeter`, `HostUnits`, `WorkDimension`; IDEA-0412 / IDEA-0410, #23061 / #31833) and `crates/id-caps/src/platform_context.rs` (`CeilingTable`, `PlatformContext`, `check_library`; IDEA-0405, #23139 / #31833).
- Platform-operand composition and Level 5 declarative fetch policy exist in `crates/id-caps/src/platform_operand.rs` (`OptionalSpecialization`, `Fallback`; IDEA-0526, #22891 / #31843) and `crates/id-caps/src/fetch_policy.rs` (`FetchAllowRule`, `FetchPolicy::admit`, `strip_credential_headers`, `RedirectChain::follow` with `MAX_REDIRECT_HOPS = 5`, and `RecordingStore`; IDEA-0619, #22909 / #31843).
