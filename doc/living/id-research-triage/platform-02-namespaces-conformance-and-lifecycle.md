# Research-Inventory Triage — Platform & Language Part 2: Namespaces, Conformance, Lifecycle, & Localization

- **Snapshot commit**: `2ef13b9bbc30f240ab01d0cdcf7c272167e92957`
- **Generated (UTC)**: `2026-12-09T23:07:08Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 15 un-issued `platform-and-language` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0286`, `IDEA-0303`, `IDEA-0313`, `IDEA-0332`, `IDEA-0451`, `IDEA-0475`, `IDEA-0480`, `IDEA-0482`, `IDEA-0532`, `IDEA-0533`, `IDEA-0539`, `IDEA-0543`, `IDEA-0633`, `IDEA-0641`, `IDEA-0650`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21473`, `#21467`, `#21508`, `#18744`, `#18746`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (15 Entries)

| Entry ID    | Tier | Disposition                             | Target Packet / Existing Issue / Reason                                                                                                                                         |
| ----------- | ---- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0286` | 3    | **Deduped -> open `#21508` / `#21473`** | Plan 9/NDN contextual name resolution and petname resolver chains are covered by `#21508` and `#21473`.                                                                         |
| `IDEA-0303` | 3    | **Clustered -> Packet P2-E**            | Gecko and WebKit engine conformance evidence (extending CDP/Chromium-only suite with per-engine drivers).                                                                       |
| `IDEA-0313` | 3    | **Clustered -> Packet P2-F**            | OCapN comparative interop experiment via Rust-facing Glowcap candidate (sturdy refs, promise pipelining, 3-party handoff).                                                      |
| `IDEA-0332` | 3    | **Clustered -> Packet P2-E**            | Self-hosting and interop stance: conformance proven by executable tests, not Rust library reuse.                                                                                |
| `IDEA-0451` | 3    | **Clustered -> Packet P2-A**            | Declared purity-level taxonomy for apps (`partially-landed` `#18744`; unify into generalized specialization declaration).                                                       |
| `IDEA-0475` | 3    | **Clustered -> Packet P2-A**            | Phase record for gatherer pipelines naming pure core artifact/interface hashes and input/capture/output content IDs.                                                            |
| `IDEA-0480` | 3    | **Deduped -> open `#21473`**            | Platforms as assembled Plan 9 namespaces is covered by `#21473`.                                                                                                                |
| `IDEA-0482` | 2    | **Clustered -> Packet P2-B**            | Presence, chat, and threaded notes as guaranteed platform services over the shell contract.                                                                                     |
| `IDEA-0532` | 2    | **Clustered -> Packet P2-B**            | Component translatability catalogue with named degradations across HTML/web, native, TUI, Gemini/Gopher, hardware.                                                              |
| `IDEA-0533` | 1    | **Clustered -> Packet P2-A**            | One platform-declaration format for specializations unifying `#18746` (`http.fetch` source sets) and `#18744` (purity levels).                                                  |
| `IDEA-0539` | 2    | **Deduped -> open `#21467`**            | Platform conformance kit (honesty, semantics, journal) is verbatim `#21467`.                                                                                                    |
| `IDEA-0543` | 2    | **Deduped -> open `#21473`**            | Plan 9 per-session private namespace mount table (`rfork(RFCNAMEG)`) is verbatim `#21473`.                                                                                      |
| `IDEA-0633` | 2    | **Clustered -> Packet P2-C**            | Five-year runnable archive guarantee: content-addressed ABI/UI compat shims (`shim_hash`), cold-tier offline replay, standing reflection gate.                                  |
| `IDEA-0641` | 2    | **Clustered -> Packet P2-D**            | Decentralized localization bundles (`l10n.bundle/1`, Mozilla Fluent `.ftl` / Unicode MF2 `.mf2`) as signed Track B overlays.                                                    |
| `IDEA-0650` | 2    | **Clustered -> Packet P2-C**            | Five-stage deprecation lifecycle (`experimental` -> `stable` -> `deprecated` -> `frozen-compat-shim` -> `retired`) with RFC 9745/8594 wire signals and `id world doctor` lints. |

## 2. Issue-Ready Packets

### Packet P2-A: Unified platform-declaration format for specializations, purity taxonomy completion, and gatherer phase records

- **Proposed title**: `feat(id-caps,id-worlds): unify platform specialization declarations (#18744/#18746) and add gatherer pipeline phase records`
- **Covers**: `IDEA-0533`, `IDEA-0451`, `IDEA-0475`
- **Problem statement**: Landed declarations (`http.fetch` source sets `#18746`, purity levels `#18744`) use separate manifest shapes, and multi-app gatherer pipelines lack per-phase content-addressed capture records for deterministic replay.
- **Acceptance criteria**:
  1. Define one manifest section (`term`, `platform scope`, `disclosure text`) queryable by clients and operators.
  2. Emit per-phase capture records binding pure-core artifact/interface hashes to input, fetch-capture, and output content IDs.

### Packet P2-B: Component translatability catalogue with named degradations and guaranteed platform services

- **Proposed title**: `feat(id-ui,id-shell): publish component translatability catalogue with named degradations and guarantee presence/chat/notes shell services`
- **Covers**: `IDEA-0532`, `IDEA-0482`
- **Problem statement**: Apps cannot rely on a uniform shell contract for presence, chat, and threaded notes, and cross-platform renderers (HTML/web, native, TUI, Gemini/Gopher, hardware) lack a single normative translatability and degradation matrix.
- **Acceptance criteria**:
  1. Grade every ID component kind per platform family with explicit named degradations.
  2. Wire presence, chat, and threaded notes as guaranteed shell-contract platform services.

### Packet P2-C: Five-year runnable archive guarantee and five-stage deprecation lifecycle

- **Proposed title**: `feat(id-worlds,id-cli): implement five-year runnable archive compat shims and five-stage RFC 9745/8594 deprecation lifecycle`
- **Covers**: `IDEA-0633`, `IDEA-0650`
- **Problem statement**: Long-lived saved worlds risk bit-rot across ABI/UI changes without content-addressed `plaza_*`/`web_*` compat shims, a binding 5-stage deprecation lifecycle, RFC 9745/8594 wire signals, and static `id world doctor` lints.
- **Acceptance criteria**:
  1. Archive content-addressed compat shims (`shim_hash`) and verify cold-tier offline replay in CI.
  2. Enforce the 5-stage lifecycle with `Deprecation`/`Sunset` wire headers and `id world doctor` static diagnostics.

### Packet P2-D: Decentralized localization bundles (`l10n.bundle/1`, Fluent FTL / MF2)

- **Proposed title**: `feat(id-l10n): add decentralized l10n.bundle/1 signed Track B localization overlays (Fluent FTL and Unicode MF2)`
- **Covers**: `IDEA-0641`
- **Problem statement**: Apps and worlds lack decentralized, community-authored localization overlays decoupled from core app releases.
- **Acceptance criteria**:
  1. Define `l10n.bundle/1` signed Track B overlays supporting `.ftl` (Mozilla Fluent) and `.mf2` (Unicode UTS #35).
  2. Resolve locale fallback chains cleanly in clients without mutating core app content IDs.

### Packet P2-E: Multi-engine conformance evidence (Gecko & WebKit) and test-proven interop stance

- **Proposed title**: `test(conformance): add Gecko and WebKit conformance drivers and codify test-proven self-hosting interop stance`
- **Covers**: `IDEA-0303`, `IDEA-0332`
- **Problem statement**: Browser conformance evidence is currently CDP/Chromium-only, and self-hosting interop requirements need explicit test-proven conformance gates independent of Rust library reuse.
- **Acceptance criteria**:
  1. Run engine-neutral conformance vectors on Gecko and WebKit via per-engine drivers.
  2. Document supported self-hosting shapes and require passing the conformance corpus as the sole interop proof.

### Packet P2-F: OCapN comparative interop experiment (Glowcap)

- **Proposed title**: `spike(ocapn): run OCapN comparative interop experiment via Glowcap (sturdy refs, pipelining, 3-party handoff)`
- **Covers**: `IDEA-0313`
- **Problem statement**: Capability interop with OCapN (sturdy references, promise pipelining, certified three-party handoff) has not been empirically evaluated against ID's capability model.
- **Acceptance criteria**:
  1. Execute a bounded comparative spike using Glowcap, clearly labelled `OCapN-inspired` until independent interop vectors pass.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0286` | 3 | **Deduped -> open `#21508` / `#21473`** | Plan 9/NDN contextual name resolution and petname resolver chains are covered by `#21508` and `#21473`. |
     | `IDEA-0303` | 3 | **Clustered -> Packet P2-E** | Gecko and WebKit engine conformance evidence (extending CDP/Chromium-only suite with per-engine drivers). |
     | `IDEA-0313` | 3 | **Clustered -> Packet P2-F** | OCapN comparative interop experiment via Rust-facing Glowcap candidate (sturdy refs, promise pipelining, 3-party handoff). |
     | `IDEA-0332` | 3 | **Clustered -> Packet P2-E** | Self-hosting and interop stance: conformance proven by executable tests, not Rust library reuse. |
     | `IDEA-0451` | 3 | **Clustered -> Packet P2-A** | Declared purity-level taxonomy for apps (`partially-landed` `#18744`; unify into generalized specialization declaration). |
     | `IDEA-0475` | 3 | **Clustered -> Packet P2-A** | Phase record for gatherer pipelines naming pure core artifact/interface hashes and input/capture/output content IDs. |
     | `IDEA-0480` | 3 | **Deduped -> open `#21473`** | Platforms as assembled Plan 9 namespaces is covered by `#21473`. |
     | `IDEA-0482` | 2 | **Clustered -> Packet P2-B** | Presence, chat, and threaded notes as guaranteed platform services over the shell contract. |
     | `IDEA-0532` | 2 | **Clustered -> Packet P2-B** | Component translatability catalogue with named degradations across HTML/web, native, TUI, Gemini/Gopher, hardware. |
     | `IDEA-0533` | 1 | **Clustered -> Packet P2-A** | One platform-declaration format for specializations unifying `#18746` (`http.fetch` source sets) and `#18744` (purity levels). |
     | `IDEA-0539` | 2 | **Deduped -> open `#21467`** | Platform conformance kit (honesty, semantics, journal) is verbatim `#21467`. |
     | `IDEA-0543` | 2 | **Deduped -> open `#21473`** | Plan 9 per-session private namespace mount table (`rfork(RFCNAMEG)`) is verbatim `#21473`. |
     | `IDEA-0633` | 2 | **Clustered -> Packet P2-C** | Five-year runnable archive guarantee: content-addressed ABI/UI compat shims (`shim_hash`), cold-tier offline replay, standing reflection gate. |
     | `IDEA-0641` | 2 | **Clustered -> Packet P2-D** | Decentralized localization bundles (`l10n.bundle/1`, Mozilla Fluent `.ftl` / Unicode MF2 `.mf2`) as signed Track B overlays. |
     | `IDEA-0650` | 2 | **Clustered -> Packet P2-C** | Five-stage deprecation lifecycle (`experimental` -> `stable` -> `deprecated` -> `frozen-compat-shim` -> `retired`) with RFC 9745/8594 wire signals and `id world doctor` lints. |
