# Research-Inventory Triage — Capabilities Part 3: Surfaces, Devices, Media, & Network

- **Snapshot commit**: `fda11789d8be868630ee3c46b8b3ef4e1776a406`
- **Generated (UTC)**: `2026-12-09T19:05:29Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 13 un-issued `capabilities` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0024`, `IDEA-0058`, `IDEA-0066`, `IDEA-0068`, `IDEA-0074`, `IDEA-0075`, `IDEA-0076`, `IDEA-0077`, `IDEA-0082`, `IDEA-0083`, `IDEA-0590`, `IDEA-0592`, `IDEA-0596`).
- **Dedupe evidence**: Checked GitHub issues (`capability id`, `id-caps OR certification OR attenuation`, `MediaStream`, `#20421`, `#21545`, `#21547`, `#5783`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (13 Entries)

| Entry ID    | Tier | Disposition                            | Target Packet / Existing Issue / Reason                                                                                                                                                |
| ----------- | ---- | -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0024` | 2    | **Clustered -> Packet C3-A**           | `speech.*` conversational audio capability family verification in shipped catalog (relates to `#20421` routed speech).                                                                 |
| `IDEA-0058` | 3    | **Clustered -> Packet C3-B**           | Three-axis capability taxonomy across web, ESP32/MQTT, and text/audio surfaces (`device.info`, `form.*`, `loc.*`, `media.*`, `speech.*`).                                              |
| `IDEA-0066` | 3    | **Clustered -> Packet C3-B**           | Client-side capability providers (camera, location, speech) under a default-excluded ceiling and two-key grant rule.                                                                   |
| `IDEA-0068` | 3    | **Clustered -> Packet C3-C**           | Concrete bug/bound fix: `MediaStream::push_frame` must reject frames before exceeding cumulative artifact ceiling instead of only checking at finalization.                            |
| `IDEA-0074` | 3    | **Clustered -> Packet C3-B**           | `loc.*` location capabilities with accuracy ceiling and per-use consent.                                                                                                               |
| `IDEA-0075` | 3    | **Clustered -> Packet C3-D**           | MQTT device bridge `id.device.v1` (`#2343`, relates to `#5783` ESP32 hardware line).                                                                                                   |
| `IDEA-0076` | 3    | **Clustered -> Packet C3-A**           | Plain audio-out provider in capability catalog (stop overloading `speech.synthesize` for Bevy presenter audio).                                                                        |
| `IDEA-0077` | 3    | **Clustered -> Packet C3-E**           | Presentation capability tiers via local TTY probe with safe fallback (not `$TERM` or in-band negotiation).                                                                             |
| `IDEA-0082` | 3    | **Clustered -> Packet C3-E**           | Shared `world-terminal` module for SSH and iroh adapters.                                                                                                                              |
| `IDEA-0083` | 3    | **Flagged: stale/broad TODO umbrella** | "Web UI 1:1 capability parity with the CLI, plus web REPL (`TODO.md`)" is an unbounded multi-epic umbrella rather than an issue-ready packet; split per CLI command family if pursued. |
| `IDEA-0590` | 2    | **Deduped -> open `#21545`**           | Async `http.request` v2 world capability is already filed as `#21545`.                                                                                                                 |
| `IDEA-0592` | 3    | **Deduped -> open `#21547`**           | Outbound `ws.connect` world capability and `net.connect` executor is already filed as `#21547`.                                                                                        |
| `IDEA-0596` | 3    | **Clustered -> Packet C3-F**           | Machine-readable `[platforms.transport]` suitability declarations in `app.toml` and pre-flight upgrade advisories.                                                                     |

## 2. Issue-Ready Packets

### Packet C3-A: Add plain `audio.out` provider and verify `speech.*` catalog entries

- **Proposed title**: `feat(id-caps): add plain audio.out capability provider and verify speech.* family in catalog`
- **Covers**: `IDEA-0024`, `IDEA-0076`
- **Problem statement**: The Bevy presenter currently borrows `speech.synthesize` for plain audio output because the catalog lacks a dedicated `audio.out` provider, and the `speech.*` conversational audio family remains unverified in the shipped catalog (related to `#20421` routed speech).
- **Dedupe evidence**: `#20421` covers routed speech format translation and `#9399` wiring; no open issue adds a plain `audio.out` provider or verifies the full `speech.*` catalog entries.
- **Acceptance sketch**:
  1. Register `audio.out` in `id-caps` catalog and migrate Bevy presenter audio output off `speech.synthesize`.
  2. Add catalog verification tests for all `speech.*` capability entries and refusal codes.

### Packet C3-B: Client-side sensor/device capability providers under default-excluded ceilings (`loc.*`, camera, speech)

- **Proposed title**: `impl(id-caps): implement client-side capability providers under default-excluded ceilings with two-key grants and loc.* consent`
- **Covers**: `IDEA-0058`, `IDEA-0066`, `IDEA-0074`
- **Problem statement**: Client-hosted capabilities (`device.info`, `form.*`, `loc.*`, `media.*`, `speech.*`) span web, ESP32/MQTT, and text/audio surfaces and must remain default-excluded under a ceiling model, granted via a two-key rule with per-use consent and accuracy ceilings for `loc.*`.
- **Dedupe evidence**: Checked open issues for `capability id` and `id-caps`; `#21464` covers platform specialization manifests, not client-side two-key sensor ceilings or `loc.*` per-use consent.
- **Acceptance sketch**:
  1. Implement the three-axis taxonomy namespaces and extended refusal codes in `id-caps`.
  2. Enforce default-excluded client ceilings, two-key grant validation, and `loc.*` accuracy-ceiling / per-use consent checks.

### Packet C3-C: Enforce cumulative artifact ceiling eagerly in `MediaStream::push_frame`

- **Proposed title**: `fix(id): enforce cumulative artifact byte ceiling on MediaStream::push_frame before buffering`
- **Covers**: `IDEA-0068`
- **Problem statement**: `MediaStream::push_frame` validates per-frame size and credit, but checks the total cumulative artifact ceiling only at finalization — allowing an adversarial or buggy sender to buffer past the ceiling before rejection.
- **Dedupe evidence**: Checked open issues for `id-caps` and `MediaStream`; no open issue tracks this specific buffer-ceiling defect.
- **Acceptance sketch**:
  1. Track cumulative bytes in `MediaStream::push_frame` and reject any frame that would exceed the ceiling before allocating/appending.
  2. Add a regression test asserting memory/buffer never grows past the configured ceiling.

### Packet C3-D: MQTT device bridge (`id.device.v1`) as capability provider

- **Proposed title**: `feat(id): implement MQTT device bridge (id.device.v1) exposing physical devices as capability providers`
- **Covers**: `IDEA-0075`
- **Problem statement**: Physical IoT/ESP32 devices need a bounded capability-provider bridge (`id.device.v1`, Refs `#2343`, `#5783`) so hardware sensors and actuators obey ID's capability ceilings and refusal semantics.
- **Dedupe evidence**: `#5783` is the broad ESP32 hardware platform line design issue; no dedicated implementation issue tracks the `id.device.v1` MQTT capability bridge.
- **Acceptance sketch**:
  1. Specify and implement the `id.device.v1` MQTT topic/payload bridge mapping device endpoints to capability declarations.
  2. Enforce capability ceilings and refusal codes on all device commands.

### Packet C3-E: Shared local-TTY presentation probe and `world-terminal` module for SSH and iroh

- **Proposed title**: `refactor(id-worlds): extract shared world-terminal module with local-TTY presentation capability probe`
- **Covers**: `IDEA-0077`, `IDEA-0082`
- **Problem statement**: Terminal presentation tiers should be detected via a local TTY probe with safe fallback (rather than trusting `$TERM` or in-band negotiation), and shared cleanly across the SSH and iroh terminal adapters.
- **Dedupe evidence**: `#21541` covers Kitty graphics fast-path extensions and `id-companion/1`, not shared SSH/iroh `world-terminal` tier probing.
- **Acceptance sketch**:
  1. Extract shared `world-terminal` capability probing and adapter glue used by both `world_ssh` and iroh terminal sessions.
  2. Add unit tests verifying safe fallback when TTY probing is unavailable or times out.

### Packet C3-F: Machine-readable `[platforms.transport]` suitability declarations in `app.toml`

- **Proposed title**: `feat(id-caps): add [platforms.transport] suitability declarations in app.toml and pre-flight upgrade advisories`
- **Covers**: `IDEA-0596`
- **Problem statement**: Apps with real-time or asymmetric transport needs have no machine-readable way in `app.toml` to declare `latency_class`, `target_tick_hz`, `max_comfortable_rtt_ms`, `min_carrier_tier`, or preferred carriers for pre-flight advisories.
- **Dedupe evidence**: `#21464` covers platform specialization manifests and 4-transport pre-connect; `[platforms.transport]` in `app.toml` is a small, complementary additive manifest schema (`size=S`).
- **Acceptance sketch**:
  1. Add optional `[platforms.transport]` parsing to `app.toml` manifest schema (backward-compatible).
  2. Emit non-blocking pre-flight upgrade advisories when the active transport degrades below declared thresholds.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0024` | 2 | **Clustered -> Packet C3-A** | `speech.*` conversational audio capability family verification in shipped catalog (relates to `#20421` routed speech). |
     | `IDEA-0058` | 3 | **Clustered -> Packet C3-B** | Three-axis capability taxonomy across web, ESP32/MQTT, and text/audio surfaces (`device.info`, `form.*`, `loc.*`, `media.*`, `speech.*`). |
     | `IDEA-0066` | 3 | **Clustered -> Packet C3-B** | Client-side capability providers (camera, location, speech) under a default-excluded ceiling and two-key grant rule. |
     | `IDEA-0068` | 3 | **Clustered -> Packet C3-C** | Concrete bug/bound fix: `MediaStream::push_frame` must reject frames before exceeding cumulative artifact ceiling instead of only checking at finalization. |
     | `IDEA-0074` | 3 | **Clustered -> Packet C3-B** | `loc.*` location capabilities with accuracy ceiling and per-use consent. |
     | `IDEA-0075` | 3 | **Clustered -> Packet C3-D** | MQTT device bridge `id.device.v1` (`#2343`, relates to `#5783` ESP32 hardware line). |
     | `IDEA-0076` | 3 | **Clustered -> Packet C3-A** | Plain audio-out provider in capability catalog (stop overloading `speech.synthesize` for Bevy presenter audio). |
     | `IDEA-0077` | 3 | **Clustered -> Packet C3-E** | Presentation capability tiers via local TTY probe with safe fallback (not `$TERM` or in-band negotiation). |
     | `IDEA-0082` | 3 | **Clustered -> Packet C3-E** | Shared `world-terminal` module for SSH and iroh adapters. |
     | `IDEA-0083` | 3 | **Flagged: stale/broad TODO umbrella** | "Web UI 1:1 capability parity with the CLI, plus web REPL (`TODO.md`)" is an unbounded multi-epic umbrella rather than an issue-ready packet; split per CLI command family if pursued. |
     | `IDEA-0590` | 2 | **Deduped -> open `#21545`** | Async `http.request` v2 world capability is already filed as `#21545`. |
     | `IDEA-0592` | 3 | **Deduped -> open `#21547`** | Outbound `ws.connect` world capability and `net.connect` executor is already filed as `#21547`. |
     | `IDEA-0596` | 3 | **Clustered -> Packet C3-F** | Machine-readable `[platforms.transport]` suitability declarations in `app.toml` and pre-flight upgrade advisories. |
