# Agones (`1.53.0` – `1.63.0`, 2025–2026): CNCF Sandbox Migration, Stable Counters & Lists, Extism Wasm `FleetAutoscaler`, Rust SDK, Restricted Sidecar Security, and Trade-Offs vs. OpenKruiseGame, Colyseus & GGRS for ROC Arcade and `fleet`

- **Catalog Lane**: Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Tracking Reference**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Research Date**: `2026-12-30`
- **Scope**: CNCF **Agones** `1.53.0` (Oct 2025) through `1.63.0` (Dec 2026); December 21, 2025 CNCF Sandbox donation (`agones-dev/agones`); **Counters and Lists** promotion to Stable (`1.62.0`) and removal of legacy `PlayerTracking` (`1.63.0`); **Extism-powered WebAssembly (`type: Wasm`) `FleetAutoscaler`** with SHA-256 hash verification; beta **Rust Counters & Lists SDK** (`1.53.0`) and native Init Sidecar Containers (`1.57.0`); Pod Security `restricted`-compatible SDK sidecar (`1.61.0`); `RollingUpdateFix` / `PortRanges` / `PortPolicyNone` stabilization; Kubernetes version-skew constraints (`1.34`–`1.36` vs. `1.38`); architectural comparison against OpenKruiseGame (`1.0`–`1.1`), Colyseus (`0.16`–`0.18`), Lightyear (`0.28`–`0.31`), and GGRS/Matchbox WebRTC rollback for ROC Arcade (`#28437`) and `fleet`.

---

## 1. Executive Assessment

**Agones**—co-developed by Google and Ubisoft since 2017 and open-sourced in 2018—is the industry-standard Kubernetes operator for running, allocating, and scaling stateful dedicated game servers (`GameServer`, `Fleet`, `FleetAutoscaler`, `GameServerAllocation`). Between October 2025 and December 2026, Agones shipped a disciplined six-week release cadence from **`1.53.0` through `1.63.0`** while completing four foundational transitions ([Agones Releases Blog](https://agones.dev/site/blog/releases/), [agones-dev/agones Releases](https://github.com/agones-dev/agones/releases)):

1. **CNCF Sandbox Governance (`December 21, 2025`)**: Google donated Agones to the Cloud Native Computing Foundation, moving the repository to `agones-dev/agones` and formalizing vendor-neutral governance backed by production users including Ubisoft, KRAFTON, and managed hosting platforms such as Nitrado's GameFabric ([FAUN Agones vs. OpenKruiseGame](https://faun.dev/toolbox/agones-vs-openkruisegame/), [Edgegap vs. Agones](https://edgegap.com/comparison/edgegap-vs-agones)).
2. **Counters & Lists Stable (`1.62.0`) + Legacy `PlayerTracking` Removed (`1.63.0`)**: After shipping the beta **Rust Counters and Lists SDK** in `1.53.0`, Agones promoted Counters and Lists to **Stable** in `1.62.0` (November 3, 2026) and completely removed deprecated `PlayerTracking` (`status.players`, `PlayerAllocationFilter`, and Go/C#/Unity SDK methods) in **`1.63.0`** (December 2026). All capacity-aware matchmaking and room-packing must now use Counters and Lists.
3. **Extism-Powered WebAssembly (`type: Wasm`) `FleetAutoscaler`**: Agones integrated the **Extism** WebAssembly plugin runtime directly into `FleetAutoscaler`, allowing operators to run custom autoscaling policies compiled to `.wasm` (exporting `scale`, verified via optional `wasm.hash` SHA-256 digest) without deploying external webhook microservices ([Agones Wasm FleetAutoscaler Quickstart](https://agones.dev/site/docs/getting-started/create-wasm-fleetautoscaler/), [Agones Performance Wasm Docs](https://performance.agones.dev/site/docs/getting-started/create-wasm-fleetautoscaler/)).
4. **Hardened Kubernetes Sidecar & Networking Posture**: Native **Init Sidecar Containers** (`1.57.0`), **Stable `PortRanges` and `RollingUpdateFix`** (`1.59.0`), **Stable `PortPolicyNone`** (`1.60.0`), and a **Pod Security `restricted`-compatible SDK sidecar** (`1.61.0`) resolve long-standing friction with hardened Kubernetes clusters (such as Talos Linux in `fleet`).

**Bottom Line for ROC Arcade (`#28437`) & `fleet`**:

- **Do NOT use Agones for 2–4 player retro/arcade rollback matches**: Peer-to-peer WebRTC rollback via [GGRS & Matchbox](./ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026.md) or room-based servers like [Colyseus 0.16–0.18](./colyseus-016-to-018-2025-2026-authoritative-multiplayer-rooms-schema-50-stateview-client-prediction-webtransport-bun-and-vs-ggrs-nakama-rivet-for-roc-arcade-2026.md) avoids dedicated-server host-port sprawl, public node IP requirements, and Kubernetes version-skew coupling.
- **DO use Agones on `fleet` when ROC Arcade adds authoritative dedicated-server titles** (e.g., 8–64+ player physics/arena matches running Bevy/Lightyear headless binaries): pair **Agones `1.63.0`+** (Rust SDK + Counters/Lists + `restricted` SDK sidecar + Extism Wasm `FleetAutoscaler`) with an external matchmaker (e.g., Open Match or a custom `fleet` service) and UDP proxy/DDoS layer (e.g., **Quilkin**), keeping dedicated game-server node pools on an Agones-supported Kubernetes minor version (`1.34`–`1.36` as of `1.60`–`1.63`).

---

## 2. 2025–2026 Release Timeline (`1.53.0` → `1.63.0`)

| Release          | Date         | Headline Changes & Operational Impact                                                                                                                                                                                                                                |
| ---------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`1.53.0`**     | Oct 21, 2025 | Beta **Rust Counters and Lists SDK**; groundwork for **Wasm Fleet Autoscaling** policy type; container startup guarantees ([1.53.0 Release Post](https://agones.dev/site/blog/2025/10/21/1.53.0-rust-counters-and-lists-sdkcontainer-startup-guarantees-and-more/)). |
| **`1.54.0`**     | Dec 2, 2025  | Kubernetes `1.34` support; GKE Autopilot Passthrough Port; simplified autoscaling; Counter state tools ([Agones Releases Blog](https://agones.dev/site/blog/releases/)).                                                                                             |
| **CNCF Sandbox** | Dec 21, 2025 | Accepted into **CNCF Sandbox**; repository migrated to `agones-dev/agones` ([Edgegap vs. Agones](https://edgegap.com/comparison/edgegap-vs-agones)).                                                                                                                 |
| **`1.57.0`**     | Apr 7, 2026  | Kubernetes `1.35` support; Kubernetes native **Init Sidecar Containers**; Grafana Helm chart upgrade.                                                                                                                                                                |
| **`1.58.0`**     | May 19, 2026 | Go `1.26` upgrade; official **Python SDK** for Agones GameServer; GameServer CRD enhancements & PodIP fixes.                                                                                                                                                         |
| **`1.59.0`**     | Jun 30, 2026 | **Stable `PortRanges`** & **Stable `RollingUpdateFix`**; `TotalAllocation` tracking; removed `PlayerAllocationFilter`/`PlayerSelector` from `GameServerAllocation`.                                                                                                  |
| **`1.60.0`**     | Aug 11, 2026 | Kubernetes **`1.36`** support (`1.34`, `1.35`, `1.36`); **Stable `PortPolicyNone`**; Go `1.26.5`; enhanced CRD patching.                                                                                                                                             |
| **`1.61.0`**     | Sep 22, 2026 | **Restricted-compatible Security Context** for the SDK sidecar; GameServer health detection fix; Fleet rolling update stability & memory leak resolution.                                                                                                            |
| **`1.62.0`**     | Nov 3, 2026  | **Counters and Lists promoted to Stable**; `RollingUpdateSurge` alpha (`maxSurge` on Fleets holding `Allocated` GameServers); Fleet `maxSurge`/`maxUnavailable` breaking change; Unreal Engine 5.8 SDK compatibility.                                                |
| **`1.63.0`**     | Dec 2026     | Complete removal of deprecated `PlayerTracking` fields/protos/SDK methods (Go, C#, Unity); signed release attestations (`agones-install-1.63.0.zip`, `agonessdk-1.63.0`) ([agones-dev/agones Releases](https://github.com/agones-dev/agones/releases)).              |

---

## 3. Key Architectural Features & Design Trade-Offs

### 3.1 Counters & Lists (Stable in `1.62.0` / Mandatory in `1.63.0`)

Dedicated game servers rarely map cleanly to binary "empty vs. full" allocation—many arcade lobbies, drop-in arenas, or multi-room server binaries host multiple concurrent sessions per pod. Agones replaced its rigid `PlayerTracking` API with **Counters and Lists**:

- **Counters**: Bounded integer counters (`count` / `capacity`, e.g., `players`, `rooms`, `bots`) atomically updated by the game server SDK or mutated during `GameServerAllocation`.
- **Lists**: Bounded string lists (`values` / `capacity`, e.g., active player IDs or active match tags) filterable by matchmakers at allocation time.
- **Rust SDK Support**: First-class Rust SDK support for Counters and Lists landed in `1.53.0`, letting Rust/Bevy/Lightyear headless servers report live room occupancy directly to the Agones SDK sidecar over gRPC/HTTP without custom wrapper plumbing.

### 3.2 Extism WebAssembly `FleetAutoscaler` (`type: Wasm`)

Previously, custom autoscaling beyond simple buffer ratios required standing up, securing, and scaling an external HTTP `Webhook` autoscaler service. Agones's `type: Wasm` policy embeds **Extism** directly inside the Agones autoscaler controller ([Agones Wasm FleetAutoscaler Quickstart](https://agones.dev/site/docs/getting-started/create-wasm-fleetautoscaler/)):

- **Declarative Policy Spec**: A `FleetAutoscaler` CR points `from.url.url` (or an in-cluster Kubernetes service path) at a `.wasm` binary, configures `function: 'scale'` and startup `config` key-values, and optionally pins **`wasm.hash`** (SHA-256) so tampered or mismatched modules are rejected before loading.
- **Operational Win**: Arcade teams can write deterministic scaling logic in Rust (or Roc/Go/TS compiled to Wasm) that accounts for time-of-day peaks, Counter utilization, or regional burst targets with zero extra pods to operate.

### 3.3 Sidecar Hardening, Rolling Updates & Networking Caveats

- **Native Sidecars (`1.57.0`) & `restricted` Pod Security (`1.61.0`)**: Moving the Agones SDK sidecar to Kubernetes's native init-sidecar lifecycle and making its security context `restricted`-compliant eliminates startup race conditions and lets Agones run cleanly in hardened clusters without privileged overrides.
- **Zero-Disruption Fleet Rollouts (`RollingUpdateFix` Stable `1.59.0`, `RollingUpdateSurge` Alpha `1.62.0`)**: Because `Allocated` game servers cannot be killed mid-match, traditional Kubernetes `Deployment` rolling updates fail for game fleets. `RollingUpdateFix` and alpha `RollingUpdateSurge` ensure new versions surge cleanly while active matches drain naturally.
- **Networking & Non-Goals (Failure Modes)**:
  - **Host-Port Exposure & Public Node IPs**: Default `Dynamic`/`Static` port policies map UDP/TCP host ports directly onto worker nodes; nodes need reachable public IPs (or an external proxy/load balancer paired with `PortPolicyNone`, now Stable in `1.60.0`) ([FAUN Comparison](https://faun.dev/toolbox/agones-vs-openkruisegame/)).
  - **No Built-In Matchmaker, Server Browser, or DDoS Shield**: Agones explicitly omits matchmaking, server browsers, and DDoS mitigation ([Edgegap vs. Agones](https://edgegap.com/comparison/edgegap-vs-agones)). Production deployments pair Agones with an external matchmaker (e.g., **Open Match**) and a UDP edge proxy (e.g., **Quilkin**, co-developed with Embark Studios) ([Omdia Cloud Platforms for Games](https://omdia.tech.informa.com/om128358/omdia-market-radar-cloud-platforms-for-games-asia-amp-oceania--2025)).
  - **Kubernetes Version Skew**: Agones `1.60`–`1.63` explicitly tests and supports Kubernetes `1.34`–`1.36`. Running Agones on bleeding-edge Kubernetes `1.38` clusters requires validating CRD/Pod API compatibility or isolating game-server clusters on a supported minor version.

---

## 4. Comparison: Agones `1.63` vs. OpenKruiseGame, Colyseus, Lightyear & GGRS/Matchbox

| Dimension                  | Agones `1.63.0` (CNCF Sandbox)                                               | OpenKruiseGame `1.1` (CNCF OpenKruise)              | Colyseus `0.16`–`0.18`                        | Lightyear `0.28`–`0.31` / GGRS + Matchbox                                |
| -------------------------- | ---------------------------------------------------------------------------- | --------------------------------------------------- | --------------------------------------------- | ------------------------------------------------------------------------ |
| **Layer / Role**           | K8s dedicated game-server orchestrator                                       | K8s `GameServerSet` controller (`StatefulSet`-like) | Authoritative Node/Bun room server framework  | Rust game netcode (client-server / P2P WebRTC rollback)                  |
| **Matchmaking & Lobbies**  | External (Open Match / custom API)                                           | External (hooks / KubeVela)                         | Built-in rooms & matchmaker                   | Signaling only (Matchbox) or external                                    |
| **Autoscaling**            | Built-in `FleetAutoscaler` (Buffer, Counter, List, Webhook, **Extism Wasm**) | K8s HPA/custom scalers                              | Horizontal Redis/process scaling              | N/A (P2P) or runs _inside_ Agones/K8s                                    |
| **Rust & Wasm Ecosystem**  | First-class Rust SDK (Counters/Lists) + **Extism Wasm** autoscaler           | Language-agnostic (pod probes/annotations)          | TypeScript/JS server; Wasm/web clients        | Native Rust & `wasm32` browser clients                                   |
| **Best Fit in ROC Arcade** | Authoritative 8–64+ player arena/physics matches on `fleet`                  | Only if already standardized on OpenKruise          | Turn-based, card, party, & mid-size web rooms | 2–4 player twitch/arcade rollback (`GGRS`) or Bevy netcode (`Lightyear`) |

Cross-references in this catalog:

- [Colyseus 0.16–0.18 vs. GGRS, Nakama & Rivet for ROC Arcade](./colyseus-016-to-018-2025-2026-authoritative-multiplayer-rooms-schema-50-stateview-client-prediction-webtransport-bun-and-vs-ggrs-nakama-rivet-for-roc-arcade-2026.md)
- [Lightyear 0.28–0.31 (Bevy 0.20 Replicon, Aeronet WebTransport) vs. GGRS](./lightyear-028-to-031-bevy-020-replicon-deterministic-late-join-aeronet-webtransport-and-jsonl-desync-tracing-vs-ggrs-for-roc-arcade-2026.md)
- [GGRS & Matchbox Deterministic Rollback Netcode over WebRTC for Rust & Wasm](./ggrs-and-matchbox-deterministic-rollback-netcode-over-webrtc-for-rust-and-wasm-2026.md)
- [Easel (Dec 2026) 100% Incremental Rollback Netcode vs. GGRS](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)

---

## 5. Concrete Recommendations for ROC Arcade (`#28437`) & `fleet`

1. **Keep Small-Player Arcade Games Serverless / P2P First**: For 2–4 player ROC Arcade cabinet and browser titles, stick with **GGRS + Matchbox WebRTC** (zero dedicated-server fleet bill) or **Colyseus** for lightweight party/turn-based rooms.
2. **Blueprint for Authoritative Dedicated Servers on `fleet`**: When ROC Arcade introduces authoritative Rust/Bevy/Lightyear server matches:
   - Deploy **Agones `1.63.0`+** on a dedicated `fleet` Kubernetes node pool pinned to an Agones-supported K8s version (`1.36`), using the `1.61.0`+ **`restricted`-compatible SDK sidecar** and native init-sidecar mode (`1.57.0`).
   - Model concurrent rooms per server process using **Stable Counters and Lists** via the Agones **Rust SDK** rather than 1-pod-per-2-player allocation.
   - Author the `FleetAutoscaler` policy as a **Rust → Extism `.wasm` module** pinned with `wasm.hash` SHA-256 verification.
   - Terminate public player UDP traffic through **Quilkin** (or Cloudflare Spectrum / `PortPolicyNone`) so worker nodes never expose raw host IPs directly to the internet.

---

## 6. Primary Sources

- [Agones Official Release Blog (`1.50.0` – `1.62.0`, 2025–2026)](https://agones.dev/site/blog/releases/)
- [agones-dev/agones GitHub Releases (`v1.60.0` – `v1.63.0`, CNCF Org)](https://github.com/agones-dev/agones/releases)
- [Agones `1.53.0` Release Post (Beta Rust Counters & Lists SDK, Wasm FleetAutoscaler Groundwork)](https://agones.dev/site/blog/2025/10/21/1.53.0-rust-counters-and-lists-sdkcontainer-startup-guarantees-and-more/)
- [Agones Quickstart: Create a Fleet Autoscaler with Wasm (Extism & SHA-256 Hash Verification)](https://agones.dev/site/docs/getting-started/create-wasm-fleetautoscaler/)
- [Agones Performance Docs: Wasm FleetAutoscaler (Extism Runtime)](https://performance.agones.dev/site/docs/getting-started/create-wasm-fleetautoscaler/)
- [FAUN.dev: Agones vs. OpenKruiseGame Comparison (2026, CNCF Sandbox Dec 2025)](https://faun.dev/toolbox/agones-vs-openkruisegame/)
- [Edgegap vs. Agones: Managed vs. Self-Hosted Dedicated Servers (Dec 2026)](https://edgegap.com/comparison/edgegap-vs-agones)
- [Omdia Market Radar: Cloud Platforms for Games (Agones, Open Match, Quilkin)](https://omdia.tech.informa.com/om128358/omdia-market-radar-cloud-platforms-for-games-asia-amp-oceania--2025)
