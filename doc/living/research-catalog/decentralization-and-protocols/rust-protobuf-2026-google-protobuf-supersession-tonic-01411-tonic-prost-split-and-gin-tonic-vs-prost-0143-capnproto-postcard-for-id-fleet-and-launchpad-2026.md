# Rust Protocol Buffers in 2026 (`google-protobuf` / `protobuf 4.36.2` Supersession, `tonic 0.14.11` + `tonic-prost` Split & `gin-tonic`) vs. `prost 0.14.3`, Cap'n Proto & `postcard` for `id`, `fleet`, and `Launchpad`

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b205-v1`
- **Status**: `r2` deep-dive reference (verified against `lib.rs/crates/protobuf` `4.36.2-release`, `docs.rs/crate/tonic-build` `0.14.11`, `Pact Docs` `prost 0.14.3`, and `gin-tonic` benchmarks as of December 2026)
- **Scope**: **Rust Protobuf & gRPC codec landscape (2025–2026)** — Google's official `protobuf 4.36.2` (Sep 2026) supersession by **`google-protobuf`** (and end of active `v3` pure-Rust development), **`tonic 0.14.11`** (`grpc/grpc-rust`, Dec 16, 2026) splitting out **`tonic-prost` / `tonic-prost-build`**, and **`gin-tonic`** (May 2026) direct-Rust-type `.proto` codec — contrasted against [ConnectRPC-Rust `0.1.0` & `tonic 0.14.11`](./connectrpc-rust-010-connect-es-websocket-streaming-tonic-01411-and-cloudflare-workers-native-grpc-dec-2026-vs-capnweb-and-irpc-for-id-fleet-and-launchpad-2026.md), [Cap'n Proto `1.4` & `capnp-rust 0.25.6`](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md), and [`bincode` Archival (`RUSTSEC-2025-0141`) & `postcard`](./bincode-archival-rustsec-2025-0141-300-compile-error-and-anza-wincode-vs-postcard-rkyv-08-bitcode-for-id-fleet-and-turso-2026.md) for **`id`**, **`fleet`**, and **`Launchpad`**.

---

## 1. Executive Summary & Architectural Verdict

In 2026, Rust's Protocol Buffers ecosystem underwent two structural shifts that directly impact **`id`**, **`fleet`**, and **`Launchpad`** (which consume Protobuf for OpenTelemetry/OTLP, Talos/Kubernetes gRPC APIs, and ConnectRPC):

1. **`protobuf` Crate (`4.36.2`, Sep 17, 2026) Superseded by `google-protobuf`**: Google's official Rust Protobuf runtime (BSD-3-Clause, beta, backed by the C `upb`/C++ kernel) explicitly announced on `protobuf 4.36.2-release` that **the `protobuf` crate is superseded by `google-protobuf`**, while the legacy pure-Rust `v3` lineage is no longer actively developed ([`Lib.rs protobuf`](https://lib.rs/crates/protobuf)).
2. **`tonic 0.14.11` (`grpc/grpc-rust`, Dec 16, 2026) Decouples Prost**: Now hosted under `grpc/grpc-rust`, `tonic 0.14` moved Prost compilation and codec bindings into dedicated **`tonic-prost`** and **`tonic-prost-build`** crates—paving the way for pluggable Protobuf runtimes (`prost 0.14.3`, `google-protobuf`, or alternatives like `gin-tonic`) ([`Docs.rs tonic-build 0.14.11`](https://docs.rs/crate/tonic-build/latest)).

For **`id`**, **`fleet`**, and **`Launchpad`**:

- **Standardize external gRPC/OTLP/Talos Protobuf crates on `tonic 0.14.11` + `tonic-prost` (`prost 0.14.3`)**: Pure-Rust, zero C/C++ `upb` FFI, hermetic in Nix and Wasm builds, and battle-tested across `opentelemetry-proto` and ConnectRPC.
- **Do NOT adopt `protobuf` v4 or `google-protobuf` yet for hermetic Nix/Wasm builds**: `google-protobuf` remains beta and pulls in C/C++ `upb` kernel dependencies that complicate cross-compilation and Wasm targets.
- **Keep internal `id`/`fleet` RPCs off Protobuf**: Use **`irpc` / `postcard 1.2`** for Rust-to-Rust control frames and **Cap'n Proto / `capnweb`** for zero-copy capability RPCs.

---

## 2. Emerging Pure-Rust Alternative: `gin-tonic` (May 2026)

A perennial pain point of `prost` is boilerplate conversion between wire primitives (`String`, `Vec<u8>`) and idiomatic domain types (`uuid::Uuid`, `IpAddr`, newtypes). **`gin-tonic`** (May 2026) introduces a `Scalar` trait and `.proto` field annotations (`[(gin_tonic.v1.rust_type) = "uuid::Uuid"]`) so domain types serialize directly on the wire without intermediate allocations ([Rust Users Forum — `gin-tonic`, May 17, 2026](https://users.rust-lang.org/t/try-out-gin-tonic-prost-alternative/140124)):

- **Author-reported benchmark** (vs. `prost 0.14.3` + `From` conversions on AMD Ryzen AI 7 350, mixed UUID + 10 IPs + string + 5-entry map):
  - `gin-tonic`: `~1.10 µs` encode / `~2.49 µs` decode
  - `prost 0.14.3` + conversions: `~2.35 µs` encode / `~2.77 µs` decode
- **Trade-off**: Promising for internal Rust-owned `.proto` schemas, but adds custom `.proto` option imports that are non-standard for third-party schemas (Kubernetes, OTLP, Talos).

---

## 3. Comparison Matrix: Rust Protobuf & Cross-Language Wire Codecs (2026)

| Codec / Runtime                          | Pure Rust (No C/C++)    | Schema Evolution       | `tonic 0.14` Integration              | Status (Dec 2026)                                                                                                                                          | Fit for `id`, `fleet` & `Launchpad`              |
| :--------------------------------------- | :---------------------- | :--------------------- | :------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------- |
| **`prost 0.14.3` + `tonic-prost`**       | **Yes**                 | Full proto2/proto3     | **First-class** (`tonic-prost-build`) | Stable, ecosystem standard                                                                                                                                 | **Default** for gRPC, OTLP, Talos & ConnectRPC   |
| **`google-protobuf` (ex-`protobuf` v4)** | No (C `upb`/C++ kernel) | Full incl. Editions    | Emerging                              | Beta; supersedes `protobuf 4.36.2`                                                                                                                         | **Watch**; avoid in hermetic Nix/Wasm until GA   |
| **`gin-tonic`**                          | **Yes**                 | proto3 + custom opts   | Built-in `tonic` codec                | Early (May 2026)                                                                                                                                           | Optional optimization for Rust-owned `.proto`    |
| **Cap'n Proto (`capnp-rust 0.25.6`)**    | **Yes**                 | Schema-evolving + OCap | N/A (own RPC)                         | Production ([sibling](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md))                     | Best for zero-copy capability-pipelined RPC      |
| **`postcard 1.2`**                       | **Yes** (`no_std`)      | Manual version byte    | N/A (`irpc`/custom)                   | Production ([sibling](./bincode-archival-rustsec-2025-0141-300-compile-error-and-anza-wincode-vs-postcard-rkyv-08-bitcode-for-id-fleet-and-turso-2026.md)) | **Default** for compact Rust-to-Rust `id` frames |

---

## 4. Sources & References

1. [Lib.rs — `protobuf` (`4.36.2-release`, Sep 17, 2026)](https://lib.rs/crates/protobuf) — Verified `protobuf` v4 beta status, supersession by `google-protobuf`, and cessation of active pure-Rust v3 development.
2. [Docs.rs — `tonic-build 0.14.11` (`grpc/grpc-rust`, Dec 16, 2026)](https://docs.rs/crate/tonic-build/latest) — Verified `tonic` migration to `grpc/grpc-rust` and split into `tonic-prost-build` for Prost codegen.
3. [Rust Users Forum — `gin-tonic`: Direct-Rust-Type `prost` Alternative (May 17, 2026)](https://users.rust-lang.org/t/try-out-gin-tonic-prost-alternative/140124) — Verified `Scalar` trait design, `.proto` annotation syntax, and author-reported encode/decode benchmarks vs. `prost 0.14.3`.
4. [Pact Docs Changelog (Dec 2026)](https://docs.pact.io/implementation_guides/pact_plugins/drivers/jvm/changelog) — Verified `prost 0.14.3` + `tonic 0.14.6+` production pairing.

### Related Sibling Catalog References

- [ConnectRPC-Rust `0.1.0`, `tonic 0.14.11` & Cloudflare Workers Native gRPC (Dec 2026)](./connectrpc-rust-010-connect-es-websocket-streaming-tonic-01411-and-cloudflare-workers-native-grpc-dec-2026-vs-capnweb-and-irpc-for-id-fleet-and-launchpad-2026.md)
- [Cap'n Proto `1.4` & `capnp-rust 0.25.6` (2025–2026): Zero-Copy OCap RPC & Promise Pipelining](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md)
- [`bincode` Archival (`RUSTSEC-2025-0141`, `3.0.0` `compile_error!`) & Anza `wincode` vs. `postcard`, `rkyv 0.8` & `bitcode`](./bincode-archival-rustsec-2025-0141-300-compile-error-and-anza-wincode-vs-postcard-rkyv-08-bitcode-for-id-fleet-and-turso-2026.md)
