# Willow Protocol Ecosystem (Late 2026 Refresh): Codeberg Migration, `willow-go` Android/iOS `gomobile` Port & `iroh-willow` Status

- **Slug**: `willow-protocol-codeberg-migration-willow-go-gomobile-and-test-vectors-2026-refresh`
- **Category**: Local-First Data Models, Capability Protocols & Cross-Language Interop
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Willow `willow_test_vectors` Conformance & `willow_rs` vs. `willow-go` for `id` Starter](./willow-test-vectors-conformance-and-rust-vs-go-for-id-starter.md)
  - [Willow Protocol & Meadowcap Final 2026 (3D RBSR, LCMUX, Drop Format & Willow'25)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
  - [Willow'25, Meadowcap & Drop Format for `id` Offline Sync](./willow25-meadowcap-and-drop-format-for-id-offline-sync.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

In **late 2026**, the **Willow Protocol** ecosystem underwent two concrete operational shifts that matter for dependency pinning and multi-platform tooling: (1) upstream Willow repositories—including `willowprotocol.org` (archived **November 4, 2026**) and `willow_test_vectors` (GitHub copy archived **August 2026**)—officially migrated from GitHub to **Codeberg** (`codeberg.org/worm-blossom/...`) ([earthstar-project/willowprotocol.org](https://github.com/earthstar-project/willowprotocol.org), [Deln0r/willow-go](https://github.com/Deln0r/willow-go)); and (2) multi-language conformance matured via **`Deln0r/willow-go`**, a pure-Go (no cgo) implementation of the Willow data model, Meadowcap capabilities, and Willow'25 bundle validated against all **3,592 official `willow_test_vectors`**, byte-for-byte compatible with **`willow_rs v0.7.0`**, and shipping Android AARs (`arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64` via `gomobile bind` on NDK 27 + OpenJDK 26) and iOS XCFrameworks ([Deln0r/willow-go](https://github.com/Deln0r/willow-go)). Meanwhile, **`n0-computer/iroh-willow`** remains pinned at **`iroh 0.34.0`** (pre-1.0), confirming it is not an active production bridge to `iroh 1.4.2` ([n0-computer/iroh-willow](https://github.com/n0-computer/iroh-willow)).

## 2. Ecosystem Implementation Matrix (Dec 2026)

| Implementation                | Hosting / Status                                   | Scope & Interop                                                                                                                                                                        | Production Caveat                                                                                                                                      |
| ----------------------------- | -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`willow_rs` (`v0.7.0`+)**   | **Codeberg** (`worm-blossom`, EU-sovereign)        | Reference Rust implementation: data model, Meadowcap, Willow'25, `bab_rs` / WILLIAM3, Confidential Sync                                                                                | Source of truth for `developing-today/code` Rust crates; update Nix/Cargo git sources from archived GitHub mirrors to Codeberg                         |
| **`willow-go`**               | GitHub + Codeberg mirror (`Deln0r/willow-go`, MIT) | Pure-Go (no cgo), byte-compatible with `willow_rs v0.7.0`, passes **3,592** upstream test vectors (negative vectors caught 2 decoder bugs); builds 4-ABI Android AAR + iOS XCFramework | **No Confidential Sync yet** (no set reconciliation, fingerprint trees, or channel multiplexing), no persistent store or read/owned-namespace caps yet |
| **`n0-computer/iroh-willow`** | GitHub (`n0-computer/iroh-willow`)                 | Minimal Willow + Meadowcap + Confidential Sync over `iroh`                                                                                                                             | Last upgraded to **`iroh 0.34.0`** (~1 year old); incompatible with `iroh 1.4.2` without a major port                                                  |

## 3. Concrete Relevance to `developing-today/code`

- **Update Upstream Mirrors**: Any Nix flake or git submodule referencing `willowprotocol.org` or `willow_test_vectors` on GitHub must repoint to **Codeberg (`worm-blossom`)** to avoid tracking archived Aug/Nov 2026 snapshots.
- **Conformance Harness for `id`**: Pulling the **3,592 `willow_test_vectors`** (including negative fuzz/decoder vectors that caught huge-component-length panics and out-of-bounds relative areas in `willow-go`) into `id`'s CI gives cheap, deterministic wire-level verification for any Rust Willow/Meadowcap integration.
- **Avoid Stale `iroh-willow`**: Build `id`'s Willow-over-Iroh transport directly on **`willow_rs` + `iroh >= 1.4.2`** rather than depending on the unmaintained `iroh 0.34.0`-era `n0-computer/iroh-willow` crate.

## 4. Primary Citations

- [earthstar-project/willowprotocol.org — Archived Nov 4, 2026, Moved to Codeberg](https://github.com/earthstar-project/willowprotocol.org)
- [Deln0r/willow-go — Pure-Go Willow + Meadowcap + Willow'25, 3,592 Test Vectors & `gomobile` Android/iOS](https://github.com/Deln0r/willow-go)
- [n0-computer/iroh-willow — Repository Status (`iroh 0.34.0`)](https://github.com/n0-computer/iroh-willow)
