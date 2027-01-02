# Research-Inventory Triage — Authority & Trust Part 3: Modules, Federation, & Bridges

- **Snapshot commit**: `84deec1545dadd99c6b1932c19aba97748c154fe`
- **Generated (UTC)**: `2026-12-09T20:25:03Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 13 un-issued `authority-and-trust` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0087`, `IDEA-0088`, `IDEA-0089`, `IDEA-0090`, `IDEA-0092`, `IDEA-0099`, `IDEA-0105`, `IDEA-0106`, `IDEA-0107`, `IDEA-0111`, `IDEA-0112`, `IDEA-0114`, `IDEA-0115`).
- **Dedupe evidence**: Checked live GitHub issues (`#7938`, `#8546`, `#10665`, `#6303`, `#1069`, `#9141`) and `pkgs/id/crates/id-worlds/src/attachment_dispatch.rs:13`, `pkgs/id/crates/id-worlds/src/world/replica.rs:13`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (2026-12-30, verified at `80187f3397`)**: Several compile, bridge, federation, upgrade, and replica slices have landed or partially landed since the `2026-12-09` snapshot (`84deec1545`):
>
> - **Packet `A3-A` (`IDEA-0092`, compile service)**: Admin-only on-the-fly Roc compilation landed in `pkgs/id/crates/id-worlds/src/world_compile.rs` (3,749 lines: `CompileSpec`, `Compiler`, `MAX_COMPILE_FILES = 8`, `MAX_COMPILE_FILE_BYTES = 128 * 1024`, `MAX_COMPILE_TOTAL_BYTES = 256 * 1024`, `COMPILE_TIMEOUT = 120s`, `ADMIN_CACHE_AUTHOR`), alongside `pkgs/id/crates/id-worlds/src/compile_credits.rs` (330 lines); source-only dual provenance and admin trust-list signature checks (`IDEA-0105`, `IDEA-0114`) remain open.
> - **Packet `A3-B` (`IDEA-0115` — `partially-landed`, `#22172`)**: Transactional app upgrade and post-commit downgrade (`pkgs/id/book/research/lifecycle.md`) is now `status = "partially-landed"` in `pkgs/id/book/research/idea-inventory.toml` (normal install verification/activation path landed; reverse-migration / branched-checkpoint downgrade remains open).
> - **Packet `A3-C` (`IDEA-0089`, hosted/native bridge)**: The native Rust `/id-range-sync/1` bridge dialer (`TAG_CHALLENGE`, `TAG_AUTH`, `TAG_HELLO`, `TAG_RANGE`, `TAG_WANT`, `TAG_BATCH`, `TAG_DONE`, `TAG_RESUME`) landed in `pkgs/id/crates/id-sync/src/bridge.rs` (1,873 lines, `#3818`), alongside `pkgs/id/crates/id-sync/src/bridge_http.rs` (3,818 lines) and `pkgs/id/crates/id-sync/src/bridge_export.rs` (524 lines).
> - **Packet `A3-D` (`IDEA-0107`, `IDEA-0111` — `partially-landed`, `#22167`)**: Directional peer-class policy matrix landed in `pkgs/id/crates/id-sync/src/federation/slices/b31_peer_classes.rs` (410 lines, `#10186`: `PeerClass`, `Direction`, `Operation`, `GateEvidence`, `PeerPolicy`, `Decision`, `DenyReason`, `decide`). In `pkgs/id/crates/id-worlds/src/world/replica.rs` (2,262 lines), phase 5 task 15853 landed signed Directory/Module sidecar frames installed by `pkgs/id/crates/id-worlds/src/world/replication_receiver.rs` (1,855 lines), while operator fetch CLI/config and resilience exercises remain open.
> - **Still open**: `pkgs/id/crates/id-worlds/src/attachment_dispatch.rs` (523 lines, `#12640`: `AttachmentDispatch`, `InvocationRefusal`) still defers live verb dispatch, declared-migration execution, and registry persistence (`IDEA-0088`), and the seccomp-confined native Roc tier (`IDEA-0106`) and peer-class inventory greeting scoping (`IDEA-0112`) remain open.

## 1. Entry Accounting Table (13 Entries)

| Entry ID    | Tier | Disposition                            | Target Packet / Existing Issue / Reason                                                                                                   |
| ----------- | ---- | -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0087` | 3    | **Deduped -> open `#7938`**            | Android physical-device parity acceptance criteria belong under `#7938` (native Android client v1).                                       |
| `IDEA-0088` | 3    | **Clustered -> Packet A3-B**           | Attachment dispatch later slices: live verb dispatch, declared-migration execution, registry persistence (`attachment_dispatch.rs:13`).   |
| `IDEA-0089` | 3    | **Clustered -> Packet A3-C**           | Bridge semantics between hosted (HTTPS/WS) edition and native iroh nodes (ordering, conflict, replay/journal interop, trust).             |
| `IDEA-0090` | 3    | **Clustered -> Packet A3-C**           | Cloudflare Workers rendezvous/relay component under verified platform limits with abuse/auth invariants and self-host parity.             |
| `IDEA-0092` | 3    | **Clustered -> Packet A3-A**           | Dedicated compile service turning Roc source into installable world modules so clients never compile untrusted paths.                     |
| `IDEA-0099` | 3    | **Deduped -> open `#10665` / `#6303`** | Hosted agent services, listing registry (`#10662`), hire/attach (`#10663`), presence/wake (`#10664`), and host trust boundary (`#10665`). |
| `IDEA-0105` | 3    | **Clustered -> Packet A3-A**           | Module trust: admin trust list and install-time signature check (`#1069` follow-ups).                                                     |
| `IDEA-0106` | 3    | **Clustered -> Packet A3-B**           | Native Roc tier outside Wasm confined by a seccomp allowlist (no `open`, sockets, `clone`, or `exec` after startup).                      |
| `IDEA-0107` | 3    | **Clustered -> Packet A3-D**           | Peer trust classes for federation with signed-data acceptance rules per class (`#9141`, cluster `#9129–#9148`).                           |
| `IDEA-0111` | 3    | **Clustered -> Packet A3-D**           | Replica phase 5 remainder: operator fetch CLI/config for replication stream + admission lease and resilience exercises (`replica.rs:13`). |
| `IDEA-0112` | 3    | **Clustered -> Packet A3-D**           | Replication metadata entitlement per peer class (prevent native implicit-trust greeting leaking full inventory before scoping offers).    |
| `IDEA-0114` | 3    | **Clustered -> Packet A3-A**           | Source-only world installs with dual provenance (observed runtime provenance + build provenance) + admin trust-list signature check.      |
| `IDEA-0115` | 3    | **Deduped -> open `#8546`**            | Transactional app upgrade and post-commit downgrade flow into worlds is tracked by `#8546`.                                               |

## 2. Issue-Ready Packets

### Packet A3-A: Source-only world module installs with compile service, dual provenance, and admin trust-list check

- **Proposed title**: `feat(id-worlds): enforce source-only world installs with compile service, dual provenance, and admin trust-list verification`
- **Covers**: `IDEA-0092`, `IDEA-0105`, `IDEA-0114`
- **Problem statement**: World module installation needs a single trust pipeline where modules install as source compiled by a dedicated compile service, recording both build provenance and observed runtime provenance, while enforcing an admin trust list and install-time signature verification.
- **Dedupe evidence**: Checked `#1069` and `#8546`; `#8546` covers update channels/rollout into worlds, while source-only compile-service isolation and dual-provenance trust-list enforcement lack an active implementation issue.
- **Acceptance sketch**:
  1. Define compile-service request/receipt contract producing dual-provenance install artifacts.
  2. Enforce admin trust-list signature verification at install time with fail-closed tests for untrusted or tampered bundles.

### Packet A3-B: Attachment dispatch live wiring and seccomp-confined native Roc tier

- **Proposed title**: `feat(id-worlds): wire attachment-dispatch live verb/migration/registry persistence and seccomp-confined native Roc tier`
- **Covers**: `IDEA-0088`, `IDEA-0106`
- **Problem statement**: `attachment_dispatch.rs:13` currently only checks per-tick invocation permission against a snapshot without wiring live verb dispatch, declared-migration execution, or registry persistence; meanwhile, operator-authored native Roc modules need a seccomp-allowlist sandbox blocking `open`, sockets, `clone`, and `exec` after startup.
- **Dedupe evidence**: Checked open `id-worlds` issues; no open issue covers `attachment_dispatch.rs` live wiring or the native Roc seccomp allowlist.
- **Acceptance sketch**:
  1. Wire live verb dispatch, declared-migration execution, and registry persistence through `attachment_dispatch.rs`.
  2. Implement the Linux seccomp allowlist profile for the native Roc tier with negative tests asserting forbidden syscalls terminate the worker.

### Packet A3-C: Hosted/native bridge sync semantics and Workers rendezvous/relay parity

- **Proposed title**: `design(id-sync): specify hosted/native bridge sync semantics and Workers rendezvous/relay with self-host parity`
- **Covers**: `IDEA-0089`, `IDEA-0090`
- **Problem statement**: Hosted (HTTPS/WS) and native iroh nodes need one canonical bridge sync session shape with explicit ordering, conflict, replay/journal interop, and trust semantics, alongside a Cloudflare Workers rendezvous/relay component with verified platform limits, abuse/auth invariants, and a self-hosted equivalent.
- **Dedupe evidence**: Checked open sync/relay issues; no open issue covers the hosted/native bridge sync contract or Workers/self-host rendezvous parity.
- **Acceptance sketch**:
  1. Specify and test the hosted/native bridge sync session state machine (ordering, conflict, journal replay).
  2. Define the Workers rendezvous/relay protocol and self-hosted parity test matrix under platform limits.

### Packet A3-D: Federation peer trust classes, replication inventory entitlement, and replica phase 5 operator CLI

- **Proposed title**: `feat(id-sync,id-worlds): implement federation peer trust classes, replication inventory entitlement, and replica phase 5 operator CLI`
- **Covers**: `IDEA-0107`, `IDEA-0111`, `IDEA-0112`
- **Problem statement**: Native implicit-trust greetings currently send full object inventory before scoping offers by peer trust class, federation lacks signed per-class acceptance rules, and `replica.rs:13` leaves phase 5 (operator fetch CLI/config for replication stream + admission lease and resilience exercises) unbuilt.
- **Dedupe evidence**: Checked `#9141` and `replica.rs`; no open issue covers peer-class inventory entitlement scoping and replica phase 5 operator tooling.
- **Acceptance sketch**:
  1. Gate replication inventory greetings by signed peer trust class so unauthorized peers cannot learn object IDs/digests.
  2. Add the replica phase 5 operator fetch CLI/config and automated resilience exercises.

## Fleet Schedule & CI Cross-Reference

- Canonical schedule registry: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 4 GitHub Actions schedules L765–L886 re-audited at `352f2fd8cd85`: 104/105 top-level `on.schedule` workflows registered across 199 `.github/workflows/*.yml` files; `.github/workflows/tofu-cloudflare.yml` unregistered in Surface 4).
- Scheduled `id` and drift verification workflows: [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, `workflow_call`, `push` to `main`, cron `17 7 * * *` UTC, `workflow_dispatch`), [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *` UTC, `workflow_dispatch`), and [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *` UTC, `workflow_dispatch`).
