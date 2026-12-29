---
slug: holepunch-autobase-and-pear-p2p-app-distribution-lessons-for-launchpad
title: "Extracting Pear P2P Delta App Delivery & Bare Mobile Lifecycle Hooks for Launchpad & id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-01"
related_items:
  - holepunch-hypercore-10-autobase-bare-and-pear-2025-2026-multiwriter-merkle-logs-embeddable-js-runtime-and-p2p-app-delivery-2026.md
---

# Extracting `Pear` P2P Delta App Delivery & `Bare` Mobile Lifecycle Hooks for `Launchpad` & `id`

## 1. Overview & Architectural Context

This synthesis extracts concrete design patterns from Holepunch's P2P application stack—building directly on the ecosystem deep dive in [`Holepunch` `Hypercore 10`, `Autobase`, `Bare`, and `Pear`](holepunch-hypercore-10-autobase-bare-and-pear-2025-2026-multiwriter-merkle-logs-embeddable-js-runtime-and-p2p-app-delivery-2026.md)—and maps them onto `Launchpad` (app bundle distribution & updates) and `id` (desktop/mobile runtime & Iroh networking).

Two architectural pillars from Holepunch stand out as directly transferable without adopting JavaScript or Holepunch's wire protocols wholesale:

1. **`Pear` P2P Delta App Delivery:** Treating an application release as a content-addressed, append-only Merkle drive (`Hyperdrive` over `Hypercore 10`) with a structured `build -> stage -> provision -> seed` pipeline and jittered peer-assisted OTA self-updates.
2. **`Bare` Mobile Lifecycle Hooks:** Treating OS backgrounding/suspension as a first-class runtime state machine (`suspend`, `wake`, `resume`) backed by `bare-kit` native bridges (`react-native-bare-kit`, `bare-kit-golang`) and `Bare.Addon.seal()` native addon locking.

## 2. Mechanics, Protocols & Lifecycle State Models

### 2.1 `Pear` Release Pipeline & Jittered OTA Delivery

`Pear` decouples app authoring from centralized CDN hosting by publishing immutable release snapshots into a peer-replicated Merkle log:

- **Lifecycle Stages (`build`, `stage`, `provision`, `seed`):** Developers build platform assets, `stage` content-addressed file deltas onto a writable core (writing only changed blocks), `provision` target channels, and `seed` the drive over `Hyperswarm` so active clients automatically become partial seeders for subsequent updaters.
- **Thundering-Herd Protection (`Pear OTA`):** When a new release is staged, `Pear`'s embedded OTA updater waits a **random delay of up to an hour** before fetching and applying the update. This jitter prevents every online client from hitting origin seeders simultaneously when a release drops.
- **Garbage Collection & Storage Discipline:** Under the hood, `Hypercore 10` LTS introduces authenticated manifest keys, `truncate` support, `Corestore` multiplexing, and `startMarking()`/`sweep()` garbage collection so superseded app revisions do not leak unbounded disk space on client devices.

### 2.2 `Bare` Mobile Embedding & Thread Suspension Contract

`Bare` (`holepunchto/bare`) is a minimal embeddable JS runtime (`libjs` abstracting V8/JSC/QuickJS over `libuv` with 40+ modular `bare-*` packages) engineered specifically for mobile OS backgrounding constraints:

| Lifecycle Hook                          | Trigger Context                                                                           | Required Runtime Behavior                                                                                                          |
| :-------------------------------------- | :---------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------- |
| **`Bare.suspend()` / `bare_suspend()`** | OS signals app backgrounding (Android `onStop`/Doze, iOS `applicationDidEnterBackground`) | Flush pending state, pause active timers/background loops, quiesce P2P sockets cleanly before the OS freezes or kills the process. |
| **`Bare.wake()`**                       | Transient background work (push notification, scheduled sync, IPC ping)                   | Briefly resume event loop to process bounded work, then return to suspended state without full UI thaw.                            |
| **`Bare.resume()`**                     | App returns to foreground (`onStart`/`onResume`)                                          | Re-establish P2P swarm connections, refresh NAT mappings/relays, and resume normal scheduling.                                     |
| **`Bare.Addon.seal()`**                 | Runtime startup complete                                                                  | Lock native addon loading so dynamic native modules cannot be injected after initialization.                                       |

`bare-kit` (`react-native-bare-kit`, `bare-kit-golang`) isolates the `Bare` runtime in a dedicated worklet thread bridged to the mobile UI over a framed IPC pipe, preventing P2P crypto/storage work from blocking the Android/iOS main thread.

## 3. Trade-Offs & Failure Modes

### P2P Delta Delivery (`Pear` / `iroh-blobs` Comparison)

| Dimension                     | `Pear` (`Hypercore 10` / `Hyperdrive`)              | `Launchpad` Equivalent (`iroh-blobs` + Content-Addressed Manifests)     |
| :---------------------------- | :-------------------------------------------------- | :---------------------------------------------------------------------- |
| **Transport & Discovery**     | `Hyperswarm` DHT + UDX (UDP)                        | `Iroh` QUIC + relay fallback + PKARR/DNS discovery                      |
| **Delta Granularity**         | Block-level Merkle log appends (`Hypercore` chunks) | Chunked BLAKE3 Bao-verified blobs (`iroh-blobs` collections)            |
| **Multi-Writer Coordination** | `Autobase` causal linearization across writer cores | Signed release manifests / append-only `id` catalog logs                |
| **Cold-Swarm Failure Mode**   | Zero online seeders stalls installs/updates         | Mitigated by always-on `Fleet`/`Launchpad` HTTP/Iroh origin seeders     |
| **Disk Bloat Mitigation**     | `Corestore` `startMarking()` / `sweep()` GC         | Reference-counted blob pinning + epoch GC for unreferenced app versions |

### Failure Modes to Engineer Against

1. **Cold-Start Seeder Starvation:** Pure P2P distribution fails for niche or freshly published `ROC Arcade` apps if only 1–2 peers exist. `Launchpad` must pair peer-assisted `iroh-blobs` seeding with deterministic origin seeders (and HTTP/R2 fallback for corporate networks blocking UDP).
2. **Thundering-Herd Origin Spikes:** Without `Pear OTA`-style randomized rollout jitter (e.g., 0–60 min uniform backoff, bypassed only for user-initiated manual checks or critical security patches), a fleet-wide update will saturate origin bandwidth.
3. **Android Doze & Socket Zombie States:** If `id` Android does not explicitly suspend its Iroh endpoint and flush write buffers on `onStop`, the OS will freeze the process mid-handshake, leaving stale NAT bindings and half-open QUIC streams that trigger timeout stalls on foreground resume.
4. **Unbounded Revision Retention:** Retaining every historical delta bundle without `startMarking()`/`sweep()`-style GC will rapidly exhaust mobile flash storage.

## 4. Performance, Cross-Platform, Wasm & Android Implications

- **Bandwidth Amortization:** Peer-assisted delta seeding shifts egress bandwidth from central `Launchpad` infrastructure to active desktop/LAN peers—especially effective for frequent `ROC Arcade` catalog updates where only a small asset or Roc binary changes between versions.
- **Android Battery & Lifecycle Hygiene:** Mirroring `Bare.suspend()`/`wake()`/`resume()` in `id` Android (using an isolated native worker thread bridged to the Android UI/Activity lifecycle) prevents background wakelock abuse, avoids Play Store background-execution kills, and guarantees fast foreground reconnection by explicitly re-probing Iroh relays on `resume()`.
- **Wasm & Web Clients:** Wasm clients cannot participate as raw UDP/QUIC P2P seeders for native peers; they should consume the same BLAKE3 content-addressed manifests over HTTPS/WebTransport while native `id` desktop/Android nodes form the P2P seeding mesh.

## 5. Epistemic Classification

### Verified Facts

- `Bare` (`holepunchto/bare`) abstracts V8/JSC/QuickJS via `libjs` atop `libuv`, ships modular `bare-*` packages, and documents explicit `suspend()`, `wake()`, and `resume()` lifecycle APIs alongside `bare-kit` mobile bridges (`react-native-bare-kit`, `bare-kit-golang`).
- `Pear` provides a `build`/`stage`/`provision`/`seed` CLI workflow and an embedded `Pear OTA` updater that waits a random delay of up to an hour on staged releases to prevent thundering-herd load spikes on seeders.
- `Hypercore 10` LTS adds authenticated manifest keys, `truncate`, `Corestore`, and `startMarking()`/`sweep()` GC, with `Autobase` providing multi-writer linearization over `Hyperswarm` (recorded in the companion repo deep dive).

### Vendor / Author Claims

- Holepunch documentation positions `Pear` as eliminating centralized cloud hosting costs for desktop/mobile apps through peer-rehosted updates and zero-infrastructure distribution.
- `Bare` documentation presents `bare-kit` worklets as a lightweight, battery-friendly architecture for running full P2P stacks inside mobile apps.

### Open Questions & Speculation

- What exact jitter window (e.g., 15–60 minutes vs. staged percentage rings) best balances fast `ROC Arcade` hotfix propagation against origin load for `Launchpad`'s expected peer count.
- Whether `id` Android should expose an explicit `wake()` hook for silent background `iroh-blobs` delta pre-fetching on Wi-Fi + charging via Android `WorkManager`, or restrict all syncing to foreground `resume()` sessions.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Launchpad`:** Adopt a `Pear`-inspired `stage -> verify -> seed` release pipeline backed by `iroh-blobs` (BLAKE3 Bao-verified chunks) with randomized OTA backoff jitter (up to 60 minutes for routine background updates, immediate for explicit user clicks) and a mark-and-sweep GC pass to prune unpinned historical app versions.
- **`id`:** Model `id` Android's native runtime lifecycle explicitly on `Bare`'s `suspend()` / `wake()` / `resume()` state machine: isolate the Iroh + storage engine off the UI thread, flush pending writes and pause swarm polling on `onStop`, support bounded `wake()` sync bursts, and trigger fast relay/NAT re-probe on `onStart`. Apply a `Bare.Addon.seal()`-equivalent lockdown after startup so native plugin surfaces cannot be mutated dynamically post-boot.
- **`Roc`:** Small, self-contained `ROC Arcade` app bundles benefit disproportionately from content-addressed delta seeding because shared platform runtimes and unchanged assets deduplicate automatically across releases.
- **`Super` & `Fleet`:** `Fleet` nodes can act as always-on anchor seeders for `Launchpad` bundles—solving `Pear`'s cold-swarm problem—while `Super` can coordinate rollout jitter windows and track peer seeding health across the fleet.

## 7. Primary Citations

- [Pear Docs — `bare-kit` Mobile Embedding Reference](https://docs.pears.com/bare/reference/bare/bare-kit/)
- [Pear Docs — `Bare` Runtime Lifecycle Reference (`suspend`, `wake`, `resume`)](https://docs.pears.com/bare/reference/bare/runtime/)
- [Pear Docs — `Bare` How-To Guides](https://docs.pears.com/bare/how-to/)
- [Pear Docs — `Pear` CLI & `Pear OTA` Staged Release Guide](https://docs.pears.com/p2p/getting-started/from-a-template/start-from-hello-pear-qvac-tui/)
- [GitHub — `holepunchto/bare`](https://github.com/holepunchto/bare)
- Internal Repository Cross-Link: [`Holepunch` `Hypercore 10`, `Autobase`, `Bare`, and `Pear` Deep Dive](holepunch-hypercore-10-autobase-bare-and-pear-2025-2026-multiwriter-merkle-logs-embeddable-js-runtime-and-p2p-app-delivery-2026.md)
