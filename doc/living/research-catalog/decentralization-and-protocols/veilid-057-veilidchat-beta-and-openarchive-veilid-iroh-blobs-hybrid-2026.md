# Veilid 0.5.7, VeilidChat Public Beta & OpenArchive's Production veilid-iroh-blobs Hybrid (Late 2026 Refresh)

- **Slug**: `veilid-057-veilidchat-beta-and-openarchive-veilid-iroh-blobs-hybrid-2026`
- **Category**: Privacy-Preserving P2P Overlays, Onion Routing & Hybrid Sync
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Veilid + Iroh Hybrid Maintenance & Readiness-Retry Checklist for id Starter](./veilid-iroh-hybrid-readiness-and-maintenance-checklist-for-id-starter.md)
  - [Veilid 0.5–0.6 Rust Onion-Routed P2P, DHT & Iroh Hybrid (2026)](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
  - [Veilid Private Routes + iroh-blobs Hybrid for id](./veilid-private-routes-plus-iroh-blobs-hybrid-for-id.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By late **2026**, the **Veilid** privacy-first P2P framework reached **`veilid-core 0.5.7`** (July 19, 2026, MPL-2.0, ~138K SLoC) and shipped a **VeilidChat Public Beta** on **September 28, 2026** ([veilid-core on Lib.rs](https://lib.rs/crates/veilid-core), [Veilid Framework](https://veilid.com/)). Most instructively for `id`, **OpenArchive (`save-rust`)** shipped a real-world hybrid architecture in mid-2026 combining **`veilid-core 0.5.5`** with **`veilid-iroh-blobs v0.3.8`**—demonstrating both the viability of pairing Veilid's metadata-hiding overlay with Iroh's BLAKE3 blob engine and the operational maintenance cost of carrying forked crate patches, Android JNI hardening, and transient readiness retries ([OpenArchive/save-rust Releases](https://github.com/OpenArchive/save-rust/releases)).

## 2. Stack Architecture & Real-World Hybrid Evidence

| Component                                      | Observed 2026 State                                                                                                                                                                                                                                                                                                                              | Engineering Takeaway                                                                                                                                        |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`veilid-core 0.5.7`**                        | MPL-2.0, ~138K SLoC, 26 releases (`0.5.1` Dec 2025 → `0.5.7` Jul 19, 2026); `VeilidAPI` + `RoutingContext` for public/private routed operations; runtime features `default-async-std` & `default-wasm` (`wasm-bindgen-futures`) ([Lib.rs veilid-core](https://lib.rs/crates/veilid-core))                                                        | Cross-platform Rust core compiles to desktop, mobile, and `wasm32`, but carries a ~138K SLoC dependency surface and MPL-2.0 file-level copyleft             |
| **VeilidChat Beta**                            | New public beta announced Sep 28, 2026 (Rust core + Flutter UI) ([Veilid](https://veilid.com/))                                                                                                                                                                                                                                                  | Primary reference app exercising private routes and DHT state on real mobile networks                                                                       |
| **OpenArchive `veilid-iroh-blobs` (`v0.3.8`)** | Pairs `veilid-core 0.5.5` with `OpenArchive/veilid-iroh-blobs` and **7 `[patch.crates-io]` Iroh crate overrides**; required Android JNI `0.22.4` init-failure hardening and CI retry guards against transient Veilid local-readiness errors during group/repo setup ([OpenArchive/save-rust](https://github.com/OpenArchive/save-rust/releases)) | Proves Veilid + Iroh blob hybridization works in the field, **at the cost of maintaining fork patches** whenever upstream Iroh moves faster than the bridge |

## 3. Trade-Offs & Failure Modes

- **Fork-Drift Tax**: Carrying 7 `[patch.crates-io]` overrides to bridge `iroh-blobs` over Veilid creates ongoing rebase debt whenever `iroh` or `noq` ships breaking wire/API updates.
- **Startup Readiness Races**: OpenArchive's CI hardening highlights that Veilid nodes experience transient local-readiness windows during bootstrap/group creation—callers must model explicit readiness state machines and bounded retries rather than assuming instant socket availability.
- **License & Footprint**: `veilid-core` is **MPL-2.0** (compatible with linking into Apache/MIT binaries, but modifications to MPL files stay MPL) and weighs ~138K SLoC, making it far heavier than standalone `iroh`.

## 4. Concrete Relevance to `developing-today/code` (`id`)

- **Keep Iroh as Primary, Veilid Strictly Opt-In**: For `id`, standard Iroh (direct QUIC Multipath + relay fallback) remains the right low-latency default; only introduce a Veilid private-route transport plugin for high-anonymity modes where IP-address hiding justifies onion latency and fork-maintenance overhead.
- **Adopt OpenArchive's Hardening Patterns Early**: If `id` prototypes a Veilid bridge, isolate it behind a feature-gated crate boundary with explicit readiness polling and Android JNI init error handling.

## 5. Verification & Epistemic Notes

- **Verified Facts**: `veilid-core 0.5.7` (Jul 19, 2026), MPL-2.0 license, ~138K SLoC, `VeilidAPI`/`RoutingContext`, `default-async-std` / `default-wasm` features, VeilidChat Public Beta (Sep 28, 2026), and OpenArchive `save-rust` (`veilid-core 0.5.5`, `veilid-iroh-blobs v0.3.8`, 7 `[patch.crates-io]` Iroh overrides, Android JNI `0.22.4` init fixes, transient local-readiness CI hardening) are verified directly from `lib.rs`, `veilid.com`, and `github.com/OpenArchive/save-rust`.
