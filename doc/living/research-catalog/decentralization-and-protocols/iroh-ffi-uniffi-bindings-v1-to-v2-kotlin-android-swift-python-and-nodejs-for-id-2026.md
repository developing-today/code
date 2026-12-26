# `iroh-ffi` v1.0 to v2.0.0 (Dec 2026): UniFFI 0.33, Post-Quantum `X25519MLKEM768`, Android 16 KiB JNA & Multi-Language Bindings for `id` (2026)

- **Status:** Active Reference (Dec 2026)
- **Lane:** Research Library Lane 2 — Decentralization & Protocols
- **Primary Sources:**
  - GitHub Releases (Dec 21, 2026) — [`n0-computer/iroh-ffi` v2.0.0 Release Notes](https://github.com/n0-computer/iroh-ffi/releases) (commit `ea9c213`, dual Apache-2.0 / MIT)
  - Repository & Build Entrypoint — [`n0-computer/iroh-ffi`](https://github.com/n0-computer/iroh-ffi)
  - PyPI Trusted-Publishing Provenance (Dec 21, 2026) — [`iroh` 2.0.0 on PyPI](https://pypi.org/project/iroh/)
  - Swift Package Index — [`IrohLib` (`n0-computer/iroh-ffi`)](https://swiftpackageindex.com/n0-computer/iroh-ffi)
  - Historical FFI Pause & Architecture Context (Feb 2025) — [Iroh Blog: Update On FFI Bindings](https://www.iroh.computer/blog/ffi-updates)
  - Community React Native Nitro/JSI Counterpart — [`react-native-iroh`](https://www.jsdelivr.com/package/npm/react-native-iroh)

## Executive Summary

On **December 21, 2026**, number0 shipped **`iroh-ffi 2.0.0`**, rebasing the official multi-language bindings onto **`iroh 1.7.0`**, **`iroh-services 2.1.0`**, **`UniFFI 0.33`**, and **`napi 3.17`**. Coming six months after `iroh-ffi 1.0.0` (June 15, 2026) ended the 2025 FFI freeze, `2.0.0` closes the largest production blockers for mobile and non-Rust clients:

1. **Android 15+ 16 KiB Page Alignment Out of the Box:** The Kotlin/Android artifact (`computer.iroh:iroh` on Maven Central) upgrades to **JNA 5.17.0 with 16 KiB page alignment on every ABI** (`#306`), meeting Google Play's mandatory Android 15 target requirement.
2. **Major FFI Throughput & Latency Gains:** UniFFI 0.33's single-step byte copy boosts Python 64 KiB uploads by **15x** (`11 → 169 MiB/s`) and nearly doubles Kotlin 1 KiB write throughput (`56 → 107 MiB/s`) while cutting Kotlin request/response latency from **`195 µs` to `113 µs`** (`#323`); Node.js (`@number0/iroh`) switches byte payloads from `number[]` to **`Uint8Array`** (`#282`).
3. **Post-Quantum & Relay v3 Controls Exposed Across FFI:** Adds `KeyExchange.RequirePostQuantum` (enforcing `X25519MLKEM768`-only TLS), `minRelayProtocolVersion`, rich `RelayStatus` diagnostics, `RelayMap.withAuthToken`, and explicit `Endpoint.networkChange()` triggers (`#327`–`#330`).
4. **Strict Protocol Scope Boundary Remains:** Official `iroh-ffi` deliberately binds **only** the stabilized `iroh 1.x` transport surface (endpoints, connections, paths, tickets, relays, services). **`iroh-blobs`, `iroh-docs`, and `iroh-gossip` remain out of scope** until those crates reach 1.0.

---

## Evolution & Package Matrix

In February 2025, number0 paused `iroh-ffi` updates after `iroh 0.30`–`0.35` due to UniFFI/maturin friction and ecosystem fragmentation concerns ([Update On FFI Bindings](https://www.iroh.computer/blog/ffi-updates)). Once `iroh 1.0` froze the core wire protocol and Rust API in June 2026, `iroh-ffi` resumed on a clean semver cadence (`v1.0.0` June 15 → `v1.1.0` July 16 → `v1.2.0` Oct 22 → **`v2.0.0` Dec 21, 2026**), orchestrated via a single `cargo-make` test/build harness (`cargo make test-all`, `bindgen-kotlin`, `swift-xcframework`).

| Target Language              | Official Package                   | Mechanism                | Key `2.0.0` Platform / Packaging Details                                                                                 |
| :--------------------------- | :--------------------------------- | :----------------------- | :----------------------------------------------------------------------------------------------------------------------- |
| **Kotlin / JVM / Android**   | Maven Central `computer.iroh:iroh` | UniFFI 0.33 + JNA 5.17.0 | **16 KiB page alignment on all Android ABIs** (`#306`); 1 KiB writes `107 MiB/s`, RPC `113 µs`                           |
| **Python**                   | PyPI `iroh` (`2.0.0`)              | UniFFI 0.33 + `maturin`  | 6 wheels with full GitHub Actions PyPI provenance; adds `musllinux` x86_64/aarch64 (`#297`); 64 KiB uploads `169 MiB/s`  |
| **Swift / Apple**            | SwiftPM & CocoaPods `IrohLib`      | UniFFI 0.33 XCFramework  | `IrohLib.xcframework.zip` (`40.3 MB`); shared `IrohLib` scheme for `xcodebuild` (`#319`)                                 |
| **JavaScript / Node.js**     | npm `@number0/iroh`                | `napi 3.17` (`napi-rs`)  | Native `Uint8Array` bytes (`#282`); adds FreeBSD x86_64/arm64 (`#310`) & best-effort macOS Intel (`#314`)                |
| **Go / Dart / Flutter / RN** | Community-maintained               | UniFFI / Nitro JSI       | e.g., `react-native-iroh` bypasses official scope limits to bind `iroh-blobs` & `iroh-gossip` directly via C++ Nitro/JSI |

---

## `iroh-ffi 2.0.0` Security, Diagnostics & Breaking Changes

### New Transport & Post-Quantum Controls

- **`KeyExchange.RequirePostQuantum` (`#328`):** Restricts every TLS handshake to hybrid post-quantum **`X25519MLKEM768`** (while the default configuration already prefers it).
- **`EndpointBuilder.minRelayProtocolVersion` (`#329`):** Allows FFI clients to reject legacy pre-v3 relays during the Dec 2026 relay migration window.
- **`Endpoint.homeRelayStatus()` & `RelayStatus` (`#329`):** Replaces opaque relay URL callbacks with structured status records exposing connection state, last error, denied authentication, and protocol incompatibility.
- **`RelayMap.withAuthToken` (`#330`):** Applies a shared auth token across an entire self-hosted `RelayMap` in one call.
- **`Endpoint.networkChange()` (`#327`):** Explicit imperative hook for host OS network-interface transitions (e.g., Android `ConnectivityManager.NetworkCallback` or iOS `NWPathMonitor`).

### Breaking Migration Checklist (`v1.x` → `v2.0.0`)

1. **All languages:** Remove `watchNetworkChange` / `NetworkChangeCallback`; call `Endpoint.networkChange()` from platform network listeners instead (`#327`).
2. **All languages:** Update `watchHomeRelay` handlers to consume `RelayStatus` structs instead of bare URLs (`#329`).
3. **Kotlin:** `EndpointOptions` inserted `minRelayProtocolVersion` and `keyExchange` _before_ `protocols`—always pass `protocols` as a named argument (`#328`, `#329`).
4. **JavaScript:** Migrate `number[]` call sites to `Uint8Array` (`#282`).
5. **Python:** Rename `uniffi_set_event_loop` to `uniffi_set_default_event_loop` (`#323`).
6. **C Static Libraries:** UniFFI 0.33 altered the C ABI; recompile all downstream C/C++/Swift static consumers (`#323`).

---

## Benchmarks, Trade-Offs & Failure Modes

### Vendor-Reported FFI Microbenchmarks (`iroh-ffi 2.0.0` Release Notes)

_Note: The figures below are upstream maintainer benchmarks from the `iroh-ffi 2.0.0` release notes (`#323`) rather than independent third-party measurements._

| Workload                        | `iroh-ffi 1.x` (Pre-UniFFI 0.33) | `iroh-ffi 2.0.0` (UniFFI 0.33) | Delta                 |
| :------------------------------ | :------------------------------- | :----------------------------- | :-------------------- |
| Python 64 KiB uploads           | `11 MiB/s`                       | `169 MiB/s`                    | **~15.4x faster**     |
| Kotlin 1 KiB writes             | `56 MiB/s`                       | `107 MiB/s`                    | **~1.9x faster**      |
| Kotlin request/response latency | `195 µs`                         | `113 µs`                       | **42% lower latency** |

### Key Failure Modes & Architectural Limits

1. **Missing Higher-Level Protocols (`iroh-blobs`, `iroh-gossip`, `iroh-docs`):** Because official `iroh-ffi` excludes pre-1.0 protocols, an Android/Kotlin app that needs `iroh-blobs` or `iroh-gossip` cannot drop in `computer.iroh:iroh` alone without either writing application-level protocols over raw ALPN streams or building a custom Rust UniFFI/JNI wrapper crate (as `react-native-iroh` does over Nitro/JSI).
2. **JNA Overhead vs. Direct JNI / Rust Core:** Even with UniFFI 0.33's `113 µs` Kotlin RPC and `107 MiB/s` 1 KiB writes, high-frequency tiny-frame protocols (e.g., 60 Hz rollback netplay or streaming CRDT ticks) still pay per-call JNA marshaling overhead unless batched inside Rust.
3. **Silent Network-Transition Stalls After `#327`:** Removing `watchNetworkChange` shifts responsibility onto mobile apps; forgetting to wire Android `ConnectivityManager` into `Endpoint.networkChange()` can leave QUIC sockets pinned to stale interfaces during Wi-Fi ↔ cellular handoff.
4. **Browser Wasm Gap:** `iroh-ffi` targets native runtimes (JVM/Android, Python, Swift, Node.js), not browser Wasm—browser clients still rely on WebTransport/relay bridges (`web-transport-iroh`).

---

## Concrete Relevance to `id`, `fleet` & `developing-today/code`

- **`id` Android & Mobile Architecture:** Do **not** depend directly on `computer.iroh:iroh` for full `id` sync if `id` bundles `iroh-blobs`, `iroh-gossip`, and local CRDT/Willow stores in Rust—continue exporting a coarse-grained, domain-level UniFFI 0.33 crate from our own Rust workspace (capturing the same 16 KiB JNA 5.17.0 alignment and 15x/1.9x UniFFI 0.33 byte-copy speedups without crossing FFI per-packet).
- **`id` & `fleet` Scripting / Ops Tooling:** Adopt PyPI `iroh 2.0.0` (verified provenance + `musllinux` wheels) and `@number0/iroh` (`Uint8Array` + `napi 3.17`) for lightweight Python/TypeScript diagnostic probes, relay health monitors (`Endpoint.homeRelayStatus()`), and post-quantum handshake verification (`KeyExchange.RequirePostQuantum`).
- **Android Handoff Hygiene:** Wire Android `ConnectivityManager.NetworkCallback` explicitly to `Endpoint.networkChange()` and enforce `minRelayProtocolVersion` once our self-hosted relays finish the Dec 31, 2026 relay v3 cutover.

---

## Related Research Catalog Entries

- [Iroh 1.5 to 1.7: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Iroh 1.7 PQ `X25519MLKEM768` & Dec 31 Relay Migration Checklist (Starter)](./iroh-17-pq-x25519mlkem768-and-dec31-relay-migration-checklist-starter.md)
- [Iroh Modular Stack: `gossip 0.10.3`, `blobs 0.10.5` vs `0.35`, `docs` `redb` & `blake3 1.8.9` Production Gate (2026)](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md)
- [`moq-dev` `web-transport` Workspace: `web-transport-iroh`, `noq`, `qmux` & UniFFI vs `wtransport` for `id` (2026)](./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md)
- [`p2panda 0.8.3` (Dec 2026): Supervisor Actors, Unified Core RNG, UniFFI Gaps & `reflection v0.6` Pre-1.0 Gate](./p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md)
