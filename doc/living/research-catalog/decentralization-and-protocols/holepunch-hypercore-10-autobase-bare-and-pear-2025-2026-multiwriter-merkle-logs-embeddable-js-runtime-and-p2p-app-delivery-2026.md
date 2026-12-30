---
slug: holepunch-hypercore-10-autobase-bare-and-pear-2025-2026-multiwriter-merkle-logs-embeddable-js-runtime-and-p2p-app-delivery-2026
title: "Holepunch Stack (Hypercore 10 LTS, Autobase, Bare & Pear Runtime, Apr 2025 – Nov 2026): Event-Sourced Multi-Writer Merkle Logs, Multi-Engine Embeddable JS & P2P App Distribution"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - holepunch-autobase-and-pear-p2p-app-distribution-lessons-for-launchpad.md
  - rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md
---

# `Holepunch` Stack (`Hypercore 10` LTS, `Autobase`, `Bare` & `Pear` Runtime, Apr 2025 – Nov 2026): Event-Sourced Multi-Writer Merkle Logs, Multi-Engine Embeddable JS & P2P App Distribution

## Summary

**`Holepunch`** (`holepunch.to`, powering the E2EE P2P messenger `Keet`) offers an alternative, JavaScript-first local-first P2P stack built on four tightly integrated layers: **`Hypercore 10` LTS** (forward-compatible append-only Merkle logs with `truncate` and mark-and-sweep GC), **`Autobase`** (event-sourced multi-writer linearization over `Hyperswarm`), **`Bare`** (launched Apr 2025; a minimal, embeddable multi-engine JS runtime over `libjs` + `libuv` with mobile suspension and `Bare.Addon.seal()`), and **`Pear`** (zero-server P2P app distribution where peers re-host delta app updates).

## Architecture & Key Capabilities

- **Data & Multi-Writer Sync (`Hypercore 10` LTS & `Autobase`)**:
  - **`Hypercore 10` LTS** (`github.com/holepunchto/hypercore`): Forward-compatible storage & wire format; keys hash an internal **auth manifest**; supports `truncate`, `Corestore` multiplexing, local-only `setUserData`, and `startMarking()` / `sweep()` garbage collection for pruning unmarked blocks.
  - **`Autobase`** (`github.com/holepunchto/autobase`): Combines multiple single-writer `Hypercore` logs into an eventually consistent linearized view via `open(store)` + `apply(nodes, view, host)`, replicated across peers via `Hyperswarm`.
- **Embeddable Mobile/Desktop Runtime (`Bare`, Apr 2025 – Nov 2026)**:
  - Abstracts JS engines (**V8, JavaScriptCore, QuickJS**) via **`libjs`** and platform I/O via **`libuv`**, with `40+` opt-in `bare-*` stable modules (`bare-fs`, `bare-crypto`, `bare-dgram`, `bare-rpc`, `bare-bundle`, `bare-worker`) and bidirectional CJS/ESM resolution.
  - Built specifically for mobile lifecycles: **`bare_suspend()` / `Bare.suspend()`** emits process-suspension hooks, **`bare-kit`** (`react-native-bare-kit`) runs isolated IPC worklets on Android/iOS (`bare.android.jvm.v1` context hook), and **`Bare.Addon.seal()`** freezes allowed native addons before running untrusted JS.
- **P2P App Delivery (`Pear`)**:
  - Ships delta app updates directly from developer laptops to peers; every peer downloading an app also re-hosts changed chunks for others without centralized app-store/CDN ops.

## Design Trade-Offs & Failure Modes

- **JS Ecosystem Gravity vs. Rust/Wasm Safety**: `Holepunch` maximizes JS/web developer velocity, but lacks Rust/Wasm's static memory safety and compiles native addons via `bare-make` (which requires explicit Tier 1 prebuilds vs. Tier 2 untested targets).
- **Linearization Rewinds in `Autobase`**: Because `Autobase` linearizes concurrent writers into an eventually consistent order, views must be strictly deterministic and handle re-linearization cleanly on concurrent edits.

## Cross-Platform, Wasm & Android Implications

- `Bare`'s explicit **`bare_suspend()`** mobile lifecycle hook and **`Bare.Addon.seal()`** native-boundary freeze are standout patterns for **`id` Android** and **`Launchpad`** mobile hosts, even when the core stays in Rust/Roc.

## Concrete Relevance to `developing-today/code`

- **`Launchpad` & `ROC Arcade` Delta Distribution**: Study **[`Pear`'s peer-rehosted delta app updates and `Bare`'s `suspend`/`seal` mobile hooks for `Launchpad` & `id` Android](holepunch-autobase-and-pear-p2p-app-distribution-lessons-for-launchpad.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Hypercore 10` LTS (incompatible with v9, forward-compatible storage/wire format, `truncate`, auth manifests, `setUserData`, `startMarking`/`sweep`), `Autobase` (`open`/`apply` linearized multi-writer views over `Hyperswarm`), `Bare` (Apr 2025 launch, `libjs` for V8/JSC/QuickJS, `libuv`, bidirectional CJS/ESM, `Bare.Addon.seal()`, `bare_suspend()`, `bare.android.jvm.v1`, `bare-kit`/`react-native-bare-kit`, `bare-make` Tier 1/Tier 2 support, `40+` `bare-*` stable modules), and `Pear` delta P2P app distribution are verified directly from `github.com/holepunchto/hypercore`, `github.com/holepunchto/autobase`, `github.com/holepunchto/bare`, `github.com/holepunchto/pear-docs`, `bare.pears.com`, and `holepunch.to`.
- **Vendor Claims**: Marketing claims that Bare makes Node.js servers "obsolete" or delivers "unstoppable, zero-infrastructure" apps reflect vendor positioning; real-world mobile NATs and cold peers still require bootstrap/DHT relays.

## Primary Citations

- [GitHub — `holepunchto/hypercore` (`Hypercore 10` LTS, Auth Manifests, `startMarking`/`sweep`)](https://github.com/holepunchto/hypercore)
- [GitHub — `holepunchto/autobase` (Event-Sourced Multi-Writer `Hypercore` Linearization)](https://github.com/holepunchto/autobase)
- [GitHub — `holepunchto/bare` (`libjs`, `libuv`, `Bare.Addon.seal()`, `bare_suspend()`, Nov 2026)](https://github.com/holepunchto/bare?&aid=recD84oNwIfWBNxLn)
- [GitHub — `holepunchto/pear-docs` (`Pear` & `bare-*` Stable Module Matrix)](https://github.com/holepunchto/pear-docs/blob/main/README.md)
- [Pear — `Bare` Runtime Overview & `Bare Kit` Mobile Worklets](https://bare.pears.com/)
- [Holepunch — Platform & `Pear` Overview](https://holepunch.to/)
