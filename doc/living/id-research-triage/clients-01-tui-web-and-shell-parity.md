# Research-Inventory Triage — Clients & Shells Part 1: Pre-Flight, Packaging, Parity, & App Foundations

- **Snapshot commit**: `1fa949378b2941fc14ec377e250676f6400b8784`
- **Generated (UTC)**: `2026-12-09T23:31:13Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `clients-and-shells` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0348`, `IDEA-0349`, `IDEA-0351`, `IDEA-0353`, `IDEA-0356`, `IDEA-0360`, `IDEA-0361`, `IDEA-0536`, `IDEA-0579`, `IDEA-0631`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21549`, `#21539`, `#21477`, `#4837`, `#3790`, `#12707`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                  |
| ----------- | ---- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0348` | 3    | **Clustered -> Packet C1-E** | Didit app rendering and body persistence (`#4837`, currently library-only projections).                                                  |
| `IDEA-0349` | 3    | **Clustered -> Packet C1-D** | Four phases hidden inside one retry (verify historical bytes, admit write, resume by op ID, resolve unknown external effect).            |
| `IDEA-0351` | 3    | **Clustered -> Packet C1-C** | ID app packaging manifest/folder layout with mandatory TUI/web parity.                                                                   |
| `IDEA-0353` | 3    | **Clustered -> Packet C1-C** | Linux-first installation oracle (clean distro install -> launch -> join local test host -> action -> scoped file-pick).                  |
| `IDEA-0356` | 3    | **Clustered -> Packet C1-D** | Repair provider-registry exit proof asserting 1 client provider when registry declares 2 (`client.file.read`, `client.notify`).          |
| `IDEA-0360` | 3    | **Clustered -> Packet C1-E** | Reconcile sticky-notes/did-it review `#3790` with merged PR `#12707` and expose listed/counts-for-me/satisfies distinctions.             |
| `IDEA-0361` | 3    | **Clustered -> Packet C1-D** | Three-clock separation (input sample time, committed logical ticks, presentation time) so render cadence never perturbs simulation.      |
| `IDEA-0536` | 2    | **Clustered -> Packet C1-A** | Client pre-flight with symmetric server/client capability evaluation yielding `start` / `start-degraded` / `refuse`.                     |
| `IDEA-0579` | 3    | **Clustered -> Packet C1-A** | Four-transport zero-side-effect pre-connect Query API (HTTP `.well-known`, iroh/WS `preflight_query`, CLI) + Pre-Connect Parity Card UX. |
| `IDEA-0631` | 3    | **Clustered -> Packet C1-B** | Zero-install browser WASM join bridge and honest offline-host queue UX for Shape 2 `id://ticket/<base32>` friend invites.                |

## 2. Issue-Ready Packets

### Packet C1-A: Symmetric client pre-flight evaluator, four-transport Query API, and Pre-Connect Parity Card UX

- **Proposed title**: `feat(id-cli,id-web,id-caps): add symmetric client pre-flight evaluation, four-transport preflight Query API, and Parity Card UX`
- **Covers**: `IDEA-0536`, `IDEA-0579`
- **Problem statement**: Clients cannot inspect a world's capability/degradation outcome before joining across HTTP, iroh/WS, and CLI using the exact same evaluator as the server.
- **Acceptance criteria**:
  1. Expose read-only pre-flight endpoints (`/.well-known/id/world/{id}/preflight`, `/id-world/1` `preflight_query`, CLI) returning `start` / `start-degraded` (named losses) / `refuse`.
  2. Render the Pre-Connect Parity Card UX from the symmetric pre-flight response.

### Packet C1-B: Zero-install browser WASM join bridge and offline-host queue UX for Shape 2 invites

- **Proposed title**: `feat(id-web): build zero-install browser WASM join bridge and honest offline-host queue UX for id://ticket/ invites`
- **Covers**: `IDEA-0631`
- **Problem statement**: Recipients of `id://ticket/<base32>` friend invites face native-install friction and unclear status when the hosting friend is offline.
- **Acceptance criteria**:
  1. Provide a browser WASM join flow showing explicit pre-flight diffs vs native and an honest offline-host wait/queue state.

### Packet C1-C: App packaging TUI/web parity requirement and Linux-first installation oracle

- **Proposed title**: `feat(id-cli,packaging): enforce TUI/web app packaging parity and add clean-distro Linux installation oracle`
- **Covers**: `IDEA-0351`, `IDEA-0353`
- **Problem statement**: App packaging lacks an enforced TUI/web parity gate, and the first Linux release lacks a clean-distro end-to-end installation oracle.
- **Acceptance criteria**:
  1. Validate manifest/folder packaging with TUI/web parity checks.
  2. Automate the clean-distro Linux oracle (install -> launch -> join test host -> perform action -> scoped file-pick).

### Packet C1-D: Provider-registry exit-proof fix, four-phase retry semantics, and three-clock separation

- **Proposed title**: `fix(id-caps,id-worlds): repair provider-registry exit proof, codify four-phase retry semantics, and enforce three-clock separation`
- **Covers**: `IDEA-0356`, `IDEA-0349`, `IDEA-0361`
- **Provider-registry prerequisite landed.** The [current exit proof](https://github.com/developing-today/code/blob/main/pkgs/id/tests/provider_registry_exit_proof.rs) uses the assembled host segment, declared client segment and test-only probe. It checks that the client segment is exactly `client.file.read` then `client.notify`, resolves both version-1 manifests, and keeps both out of default ceilings and the legacy host catalogue. See [the earlier count correction](https://github.com/developing-today/code/issues/11016). This is registry evidence, not proof of execution on any individual shell.
- **Remaining acceptance**:
  1. Verify the four distinct retry phases separately: historical-byte verification, write admission, resume by operation ID, and resolving an uncertain external effect.
  2. Use a manual-Step conformance witness to show that input sample time and render cadence cannot change the sequence of committed simulation ticks.

### Packet C1-E: Didit app rendering/body persistence (`#4837`) and first-app review reconciliation (`#3790`/`#12707`)

- **Proposed title**: `feat(didit): implement app rendering and body persistence (#4837) and reconcile #3790/#12707 event-view semantics`
- **Covers**: `IDEA-0348`, `IDEA-0360`
- **Problem statement**: `didit` remains library-only without rendering/body persistence (`#4837`), and `#3790` needs reconciliation with `#12707` to expose `listed` vs `counts for me` vs `satisfies the expectation`.
- **Acceptance criteria**:
  1. Implement `didit` rendering and body persistence and surface the three event-view states cleanly.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0348` | 3 | **Clustered -> Packet C1-E** | Didit app rendering and body persistence (`#4837`, currently library-only projections). |
     | `IDEA-0349` | 3 | **Clustered -> Packet C1-D** | Four phases hidden inside one retry (verify historical bytes, admit write, resume by op ID, resolve unknown external effect). |
     | `IDEA-0351` | 3 | **Clustered -> Packet C1-C** | ID app packaging manifest/folder layout with mandatory TUI/web parity. |
     | `IDEA-0353` | 3 | **Clustered -> Packet C1-C** | Linux-first installation oracle (clean distro install -> launch -> join local test host -> action -> scoped file-pick). |
     | `IDEA-0356` | 3 | **Clustered -> Packet C1-D** | Repair provider-registry exit proof asserting 1 client provider when registry declares 2 (`client.file.read`, `client.notify`). |
     | `IDEA-0360` | 3 | **Clustered -> Packet C1-E** | Reconcile sticky-notes/did-it review `#3790` with merged PR `#12707` and expose listed/counts-for-me/satisfies distinctions. |
     | `IDEA-0361` | 3 | **Clustered -> Packet C1-D** | Three-clock separation (input sample time, committed logical ticks, presentation time) so render cadence never perturbs simulation. |
     | `IDEA-0536` | 2 | **Clustered -> Packet C1-A** | Client pre-flight with symmetric server/client capability evaluation yielding `start` / `start-degraded` / `refuse`. |
     | `IDEA-0579` | 3 | **Clustered -> Packet C1-A** | Four-transport zero-side-effect pre-connect Query API (HTTP `.well-known`, iroh/WS `preflight_query`, CLI) + Pre-Connect Parity Card UX. |
     | `IDEA-0631` | 3 | **Clustered -> Packet C1-B** | Zero-install browser WASM join bridge and honest offline-host queue UX for Shape 2 `id://ticket/<base32>` friend invites. |
- **Problem statement**: The provider-registry exit proof expects one client provider instead of both (`client.file.read`, `client.notify`), retry logic conflates four distinct phases, and simulation tests need enforced three-clock separation.
  1. Fix the provider-registry exit proof to assert both ordered provider names and resolved manifests.
  2. Add conformance tests for four-phase retry semantics and three-clock manual-Step determinism.
