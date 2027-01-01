# Design: worlds and the guest runtime

This chapter covers 20 design records: the worlds design, the Roc guest runtime, and the contract between a world host and the shells that connect to it. It describes the system as designed in the programme's design archive. The final section states what runs today.

The worlds programme is tracked as #5955 (Roc libraries, dynamic user functions, presentation assets), with children that include #5973 (world governance), #6006 (threat-list feeds) and #5985/#5986 (licensing and hosting research). Worlds also sit inside the core epic #2056 and inside Phase 12 (#534) and Phase 13 of `pkgs/id`.

## Roc-defined multiplayer worlds

The founding record is `2026-10-07T00-20-00Z_architecture_roc_worlds` (2026-10-07), "Roc-Defined Multiplayer Worlds". The design decision it records is the one the whole programme follows: a world is a multiplayer program written in Roc, compiled to a guest module, and run by a host that owns storage, networking and authority. The guest computes; the host admits, persists and enforces. Guest programs reach the host only through the capability protocol covered in [Design: capabilities and providers](capabilities-providers.md).

The platform world is the reference world. Two records track it: `2026-10-18T00-00-00Z_reference_platform_state` (2026-10-18), "Platform world: current state, findings, and open work", and `2026-10-18T18-40-00Z_report_platform_world_state` (2026-10-18), the state report of the same date. Together they are the design archive's own status record for the first world, distinct from the design records around it.

`2026-11-08T09-10-00Z_research_worlds_conversation_archaeology` (2026-11-08) is the programme's archaeology record: it ties earlier discussions of Second Life and programmable worlds into the #5955 programme, so the design's lineage is recorded rather than reconstructed later.

## Isolation, cross-world access and execution profiles

Three records from 2026-10-10 define how worlds are separated and how they reach each other:

- `2026-10-10T03-56-25Z_feature_world_isolation` (2026-10-10) designs world isolation modes: the set of isolation postures a host can run a world under.
- `2026-10-10T04-59-57Z_feature_cross_world_access` (2026-10-10) designs cross-world access in terms of writes, force, and file scope: a cross-world write is a distinct, named operation with a file scope, not a side effect of holding a capability in the other world.
- `2026-10-14T19-39-30Z_architecture_portable_world_surfaces` (2026-10-14) designs portable world surfaces and controlled execution profiles, so the same world can present on different surfaces under a stated execution profile.

`2026-10-30T19-36-00Z_investigation_world_vm_wasm_portability` (2026-10-30) audits the portability question directly: what of the worlds runtime runs inside a Web Worker. The audit is the design input for the hosted edition's world support, covered in [Design: hosted and serverless editions](hosted-editions.md).

## Module provenance and installs

A host runs code it did not write, so the design gives modules a provenance chain:

- `2026-10-14T20-00-05Z_feature_source_only_world_installs` (2026-10-14) designs source-only world module installation: the install unit is source, and the host compiles it.
- `2026-10-16T09-00-00Z_feature_world_module_provenance` (2026-10-16, 09:00) designs observed world module provenance — the provenance the host observes at runtime.
- `2026-10-16T09-30-00Z_feature_world_module_provenance` (2026-10-16, 09:30) designs world module build provenance — the provenance recorded at build time. The two records share a timestamp prefix and a name; the survey counts them as distinct records, observed provenance and build provenance.
- `2026-11-02T00-31-45Z_design_module_trust` (2026-11-02) designs module trust as an admin trust list plus an install-time signature check. The survey homes this record in the identity chapter; it is cross-linked here because install-time trust is a runtime gate. See [Design: identity, directory, groups and delegation](identity-directory-groups.md).

The implementation separates three facts a launcher or operator may need:

| Fact             | What it means                                                                                                                                                                                         |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Install policy   | Source-only mode is opt-in for world serving. It refuses raw module installation, including streaming uploads.                                                                                        |
| Observed install | The active-module query reports installation provenance. A successful install under a configured trust list reflects that host's policy, not approval by every host or a license statement.           |
| Source build     | A successful source compile can record compiler identity and digest, platform and source digests, target and arguments. Do not infer missing build information from the installed bytes or publisher. |

The existing session tests cover source-only refusal, trust-list decisions and
active provenance readback. They establish host behavior with fixtures, not that
any public listing, hosted environment or third-party artifact was verified. A
separate compiler fixture is required to prove a source build end to end.

Licensing constrains hosting: `2026-11-05T15-08-16Z_research_id5986_agpl_gpl_hosting` (2026-11-05) researches AGPL/GPL hosting — inspectable worlds, uploads, and self-hosting (#5986, under #5955). The design position the research supports is that world source stays inspectable when a world is hosted for others.

## The guest runtime: Roc support libraries and the authoring loop

The runtime design includes the libraries a guest author writes against:

- `2026-10-15T09-27-28Z_feature_roc_json` (2026-10-15) designs pure-Roc JSON for portable world programs, so guests do not depend on a host JSON service.
- `2026-10-16T16-00-00Z_feature_roc_cap` (2026-10-16), RocCap, designs shared request bookkeeping for the capability protocol on the guest side. The host side of that protocol is in [Design: capabilities and providers](capabilities-providers.md).
- `2026-11-01T16-09-48Z_feature_world_json_transcript` (2026-11-01) designs the `id world join --command-mode --json` transcript, a machine-readable record of a world session.

The authoring loop has three records that describe one workflow at three dates: `2026-10-16T18-30-00Z_feature_world_authoring_cli` (2026-10-16) designs the authoring CLI (`id world new` and `id world stats`); `2026-11-01_design_id558.md` (2026-11-01) designs the `id world dev` authoring loop; `2026-11-16_id_world_dev_authoring.md` (2026-11-16) documents authoring Roc worlds with `id world dev` as a working practice. The progression in the archive is CLI surface, then loop design, then authoring guide.

## Scheduled events and the host view

Worlds are long-lived, so the design gives them time:

- `2026-10-17T10-00-00Z_feature_scheduled_events` (2026-10-17) designs scheduled events in the minimal form: a world can ask for one fire at a set time.
- `2026-11-03T01-31-11Z_design_recurring_cross_world_schedules` (2026-11-03) extends the design to recurring schedules and cross-world schedules.

`2026-11-02T00-53-51Z_feature_world_host_view` (2026-11-02) records the authenticated, read-only world host view shipped in [#4104](https://github.com/developing-today/code/pull/4104). `GET /api/world/host-view` returns the host snapshot and bounded records pages without joining as a guest or registering guest presence. It accepts the existing world admin secret in `x-world-admin-token` or an `Authorization: Bearer` header, never in the URL. The browser host view does not send guest input or grant new write authority.

### Function host recovery at a tick boundary

The [FunctionHost source](https://github.com/developing-today/code/blob/add151b92c09ca6ef4e9b78ce90728cf0c4640ca/pkgs/id/crates/id-worlds/src/world_function_host.rs) already implements several of the boundaries originally listed as future work in [#22137](https://github.com/developing-today/code/issues/22137). A trap keeps the active version binding but discards the poisoned instance; further calls for that function wait until the next tick can re-instantiate the recorded version and restore its last good state. A failed candidate restore keeps the old instance. Calls on this host are synchronous, so a tick-boundary swap cannot happen mid-call. This is not an asynchronous draining protocol.

Admission checks that the full call allowance fits both the function's and the world's remaining tick budget. Actual fuel spent charges both. A checkpoint carries version coordinates, last good state, budget configuration and crash/recovery logs. It does not contain module binaries, the current tick's accounting, or the pure-call memo. On restore, the loader still needs the exact recorded artifacts. Measure a concurrent-drain or cross-host handoff separately before advertising its guarantees; a synchronous fixture is not that evidence.

## The shell contract's evolution

Worlds are useless without shells, and the design separates the two with a contract. The prose record is `2026-10-25T05-54-40Z_reference_shell_contract` (2026-10-25), "The id shell contract, version 1", which the survey homes in the shells chapter. The normative form lives in `pkgs/id/contract/`: `shell-contract.v1.json` is contract `id-shell`, version 1, currently at revision 30 (56 client frames, 47 server frames). The contract as recorded there:

- ALPN protocol `/id-world/1`, with four transports: an iroh QUIC stream, a WebSocket at `/ws/world`, SSH exec `id-world/1`, and HTTPS sessions (`POST /id/session/{id}`, `GET /id/session/{id}/stream` SSE, `DELETE /id/session/{id}`, added in revision 18 / #18618).
- Maximum frame size: 1 MiB (`1048576` bytes).
- Session phases: opening, query, install, joined.
- Seven frame classes: event, blob (added in revision 28), ephemeral, query, control, admin, delegation.
- A client/server frame vocabulary that includes join, records, documents, blobs (`blob_put` / `blob_stored`), caps, invite, directory, `list_worlds`, `create_world`, isolation, cross-world and file-scope admin frames, and compile/install frames.

The conformance side is `shell-suite.v1.json`, which names six shells — terminal, browser, native, hardware, tui and android — with each shell's presented and sent frame sets. Two shells declare client providers in the suite: `native` declares `client.file.read`, and `android` declares both `client.file.read` (#32203, #32204) and `client.notify` (#31492, #31582). Seven golden session transcripts under `pkgs/id/contract/sessions/` — `terminal.jsonl` (5 frames), `browser.jsonl` (19 frames), `native.jsonl` (7 frames, including scene and audio surface payloads), `hardware.jsonl` (6 frames), `tui.jsonl` (11 frames), `tui-reconnect.jsonl` (5 frames), and `android.jsonl` (24 frames) — record the expected exchanges for the suite to check shells against.

The design chapters for the shells themselves, and for the agents that join worlds through the MCP bridge, are [Design: shells and client surfaces](shells-surfaces.md) and [Design: agents in worlds and the MCP bridge](agents-mcp.md).

### Deprecation notices are not removal

This is an acceptance design for [#22041](https://github.com/developing-today/code/issues/22041), not a shipped lifecycle or a live sunset. The [research gap](../research/research-gaps.md#7-deprecation) identifies the existing capability deprecation flag; it is not a dated notice. Start with a public, versioned developer endpoint, not a world or tenant's private data.

- Record the exact versioned subject, publisher, announcement revision, effective UTC deprecation time, optional live-service sunset, and optional replacement/documentation references. Pin the notice to the subject and compare times as instants, not strings. A missing sunset means no announced shutdown; a sunset earlier than deprecation is invalid.
- Project the same approved notice to discovery and an authoring diagnostic. Neither projection grants authority or changes the response's status or body. Unknown notice state is not a removal or denial. A replacement is a choice the caller makes, not an automatic redirect.
- For the exact HTTP resource, render [RFC 9745 §2.1](https://www.rfc-editor.org/rfc/rfc9745.html#section-2.1) `Deprecation` as a Structured Field date and [RFC 8594 §3](https://www.rfc-editor.org/rfc/rfc8594.html#section-3) `Sunset` as an HTTP-date, only when present. A documentation link can explain migration. Do not stamp a warning on unrelated neighboring resources, infer dates from the boolean flag, or send a Sunset for the archive.

Use this hypothetical pair in an integration fixture, not as a real announcement:

```http
Deprecation: @1798761600
Sunset: Mon, 01 Mar 2027 00:00:00 GMT
```

Compare a deprecated version with and without the optional sunset, a wrong-order schedule, and an unaffected sibling version. Assert exact header bytes, no change to the underlying resource behavior, and the same subject and revision in the diagnostic. Deprecating a live interface does not prove a frozen compatibility shim exists; verify that separately with a pinned offline replay fixture. Retirement for a security flaw still needs an explicit decision; a clock, a zero-usage sample or a notice is not sufficient.

## What exists today

Grounded in the code and contract surveys, not the design records:

- Worlds run today. The default build of the `id` binary includes the world runtime (`default = ["world-state", "sandbox-exec"]` in `pkgs/id/Cargo.toml`, with `world` and `sandbox` retained as compatibility aliases), with world join, administration, journal, dev, measure, replay and verify commands in the shipped CLI surface.
- The shell contract exists as a machine-readable file at revision 30, with the six-shell conformance suite (`shell-suite.v1.json`) and seven golden transcripts under `pkgs/id/contract/sessions/`. That is a shipped contract artifact, not only a design record.
- The hosted runtime proof is a proof of concept, not a production path: `pkgs/id/worker-poc` runs one example world unmodified in a Cloudflare Worker isolate and proves journal equality against the native wasmtime host (acceptance boxes checked 2026-11-01, per the web survey). Nothing in `worker-poc` is a production path.
- The authenticated read-only world host view is a distinct shipped HTTP surface, separate from guest join.
- Recurring and cross-world-targeted `schedule.at` entries (`interval_ms`, `count`, and `world` target) are implemented in `crates/id-worlds/src/world/actor/execution/requests.rs` (`execute_schedule_at`) and `crates/id-worlds/src/world/core/operations.rs` (`check_schedule_targeted`), persisted via `JournalEntry::ScheduleSet`.
- Tier 2 compiled-world cache pins exist in `crates/id-worlds/src/world_cache_pins.rs` (`PinLedger`, `Pin`, `PinRefusal`, `DEFAULT_PIN_GRACE_SECS = 30 * 24 * 60 * 60`, integrated with `WorldCache` in `crates/id-worlds/src/world_cache.rs`; IDEA-0413, #23061 / #31866): quota-checked pins exempt entries from Tier 1 LRU eviction through term plus grace, demote back to Tier 1 on expiry or quota cuts, and always yield to invalidation or admin revocation.
- Compile-credit metering for cache misses exists in `crates/id-worlds/src/compile_credits.rs` (`CreditLedger`, `BucketLimits`, `Admission`, `CreditCharge`, `CompileResult`, `DAY_SECS = 24 * 60 * 60`; IDEA-0413, #23061 / #31884): cache hits cost 0 credits, successful compiles charge rounded-up compiler CPU-seconds (failed compiles charge a quarter, minimum 1 credit), and token-bucket exhaustion delays rather than denies subsequent compiles.
- Outbound HTTP redirect-downgrade protection ships in `crates/id-worlds/src/world/http_fetch.rs` (`validate_redirect_target`) and `crates/id-worlds/src/world/http_request.rs` (`next_hop`; IDEA-0619, #22909, #32191): both `http.fetch` and `http.request` refuse `https`-to-`http` mid-chain redirects with `CapError` detail `redirect_downgrade`, matching `id_caps::fetch_policy::RedirectChain`.
- Threat-list feed publisher cadence and moderator report primitives ship in `crates/id-core/src/threat_feed_ops.rs` (`CadencedPublisher`, `Issued`, `Concern`, `FeedReport`, `feed_report`, `moderator_report`, `conflicts`; #6006, #22850, #32085), handling delta/snapshot/heartbeat scheduling and per-subscription moderation diagnostics.

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for guest capability `wants` declarations, ceilings, and provider contracts enforced by the world runtime.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary between compiled world modules and the `id-worlds` host (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts), [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`), and [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
