# Buf CLI `v1.68`–`v1.74+`, Protobuf LSP (`buf lsp serve`), Edition 2026, Native `Protovalidate` (`485x` Python / `33x` Java), and `connect-go v2` (2026) for `id`, Fleet, and Launchpad

- **Category**: Decentralization & Protocols (`decentralization-and-protocols`, Research Library Lane 2)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane2-b209-v1`
- **Refs**: `#20785`

---

## Executive Summary

Across **2026**, the **Buf** Protobuf and ConnectRPC ecosystem shipped four structural upgrades that close long-standing schema-tooling, validation-latency, and Go/browser RPC ergonomics gaps:

1. **Full Protobuf LSP (`buf lsp serve`, Jan 2026) & Edition 2026 (`buf v1.68`–`v1.74+`)**: Buf shipped the first spec-compliant Language Server for `.proto` files—adding CEL hover/semantic tokens for Protovalidate, clickable BSR links, `buf.yaml`/`buf.gen.yaml` code lenses, **Protobuf Edition 2024 & Edition 2026** support (Well-Known Types `v36.2`), a 1 GiB WASM check-plugin limit, and a **3x faster `PROTOVALIDATE` lint rule** (`v1.74.0`, Oct 2026), all inside the backwards-compatible `v1.x` CLI ([Protobuf LSP](https://buf.build/blog/protobuf-lsp), [buf CHANGELOG](https://github.com/bufbuild/buf/blob/main/CHANGELOG.md), [Buf CLI Docs](https://buf.build/docs/cli/)).
2. **Native-Code `Protovalidate` (`Sep 17, 2026`)**: Go (`2.4x`–`3.3x`), Java `v1.3.0` (`6.4x`–`33.2x`, `93%`–`99%` fewer allocations, validator build `15 ms -> 37 us`), and TypeScript now bypass CEL interpreters for standard rules while proving parity against CEL in CI on every commit; **`protovalidate-py 2.0.0`** replaced its pure-Python CEL interpreter with a native `protovalidate-cc` extension on `protobuf-py`, cutting complex-schema validation from **`36 ms` to `75 us` (`485x` faster)** ([A faster Protovalidate](https://buf.build/blog/faster-protovalidate)).
3. **`connect-go v2` (`Oct 7, 2026`)**: Wire-compatible with Connect v1, but drops `connect.Request[T]`/`connect.Response[T]` generic wrappers (~10% smaller stripped binary on `buf` CLI), detaches from `net/http` for pluggable transports (`connectinprocess`, WebSockets, stdin/stdout), unifies unary/streaming interceptors with pre-decode rejection, and stops leaking raw Go errors to clients ([connect-go v2](https://buf.build/blog/connect-go-v2)).
4. **Browser Bidirectional Streaming over WebSockets (`Dec 10, 2026`)**: Coordinated across `connect-es v2.4.0`, `connect-go v2.2.0`, `connect-rust v0.10.0`, and `connect-py v0.14.0` using debuggable one-letter wire markers (`M`/`B`/`C`/`S`) and default-deny header allowlists—while explicitly deferring WebTransport until end-to-end HTTP/3 proxy support matures ([Bidirectional streaming Protobuf RPC](https://buf.build/blog/streaming-protobuf-in-the-browser)).

---

## 1. Architecture & 2026 Ecosystem Matrix

| Component                        | 2026 Milestone                                                                                               | Core Architectural Change                                                                                                                       | Measured Impact / Trade-Off                                                                                                                                         |
| :------------------------------- | :----------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Buf CLI (`v1.68`–`v1.74+`)**   | `buf lsp serve` (Jan 2026); Edition 2024/2026; `v1.74.0` (Oct 2026)                                          | Single-binary compiler + LSP + WASM check plugins (1 GiB RAM cap) + `buf.yaml`/`buf.gen.yaml` code lenses                                       | `PROTOVALIDATE` lint rule **3x faster**; CLI commits to no breaking `v2`; skips removed `cc_enable_arenas` in Edition 2026                                          |
| **`Protovalidate` Native Rules** | Sep 17, 2026 (`protovalidate-java v1.3.0`, `protovalidate-go`, `protovalidate-es`, `protovalidate-py 2.0.0`) | Standard rules execute as native code (Go/Java/TS) or C++ `protovalidate-cc` extension (Python) while custom rules stay on CEL                  | Go `2.4x`–`3.3x`; Java `6.4x`–`33.2x` (`-93%` to `-99%` allocs); Python `485x` complex (`36 ms -> 75 us`), `856x` repeated message                                  |
| **`connect-go v2`**              | Oct 7, 2026 (`v2.2.0` Dec 2026)                                                                              | Removed generic wrappers (`*connect.CallInfo` in `context.Context`); pluggable transports (`connectinprocess`, WS, stdio); unified interceptors | ~10% stripped binary reduction on `buf` CLI; safer error handling (only local `*connect.Error` messages exposed); `connect-go-v2-migrate` CLI                       |
| **ConnectRPC Browser Bidi**      | Dec 10, 2026 (`connect-es v2.4.0`, `connect-rust v0.10.0`, `connect-go v2.2.0`, `connect-py v0.14.0`)        | Opt-in WebSocket transport with readable `M`/`B`/`C`/`S` frames; zero allowed headers by default                                                | Replaces maintenance-mode `gRPC-Web` without Envoy gateways; defers WebTransport due to proxy HTTP/3 gaps                                                           |
| **BSR & Ecosystem**              | May–Dec 2026                                                                                                 | CoreWeave acquired Bufstream (May 8, 2026); BSR added hourly NDJSON audit-log export to S3/GCS/Azure (`2026-11-03`) & webhooks (`2026-12-15`)   | Narrower Buf focus on Protobuf/BSR/ConnectRPC; self-hosted BSR auditability improved ([BSR release notes](https://buf.build/docs/bsr/admin/on-prem/release-notes/)) |

_Verification note_: All benchmarks, version numbers, dates, and architectural details are verified directly from Buf's official engineering blog, `buf/CHANGELOG.md`, and BSR release notes as of December 2026.

---

## 2. Deep Technical Trade-Offs & Failure Modes

### 2.1 Native `Protovalidate` Conformance & Rust Gap

- **Dual-run conformance safety**: To prevent silent semantic drift between native rule implementations and the canonical `validate.proto` CEL definitions, Buf runs the full conformance suite twice per commit (native enabled vs. pure CEL) and fails CI on any divergence ([A faster Protovalidate](https://buf.build/blog/faster-protovalidate)).
- **Python `protobuf-py` migration caveat**: `protovalidate-py 2.0.0` switches its default runtime from `google.protobuf` to Buf's `protobuf-py` (eliminating process-wide descriptor registry collisions) and drops `protobuf` as a transitive dependency—services still needing `google.protobuf` must declare it explicitly, and returned `Violation` objects are now `protobuf-py` messages.
- **Rust gap**: While Go, Java, TypeScript, C++, and Python (`protovalidate-py` builds with Rust + C++ toolchains) have official Buf runtimes, native Rust `protovalidate` coverage lags behind Go/Java/TS; Rust services in `developing-today/code` should validate schemas at the Buf CI/lint layer (`buf lint` `PROTOVALIDATE` rule) and evaluate whether edge validation sits in Go/TS gateways or Rust `prost`/`google-protobuf` handlers.

### 2.2 `connect-go v2` Security & Transport Lessons

- **Pre-decode interceptor rejection**: In `connect-go v1`, unary interceptors ran _after_ unmarshaling (skewing latency metrics and forcing auth checks into outer HTTP middleware), and returning a raw `error` could leak internal SQL/storage messages to clients. `connect-go v2` fixes both by unifying unary/streaming interceptors ahead of decompression/decoding and stripping non-`*connect.Error` messages ([connect-go v2](https://buf.build/blog/connect-go-v2)).
- **WebSockets vs. WebTransport**: Buf's December 2026 decision to ship browser bidirectional RPC over WebSockets rather than WebTransport reflects real-world proxy/CDN friction (HTTP/3 end-to-end to origin is still uneven), whereas **`id`**'s direct P2P browser-to-Rust datagram paths continue to benefit from `wtransport` / HTTP/3 where we control the edge.

### 2.3 Cross-Platform, Wasm, and Android Implications

- **Wasm & Nix CI**: `buf` CLI ships static Go binaries (Linux, macOS, Windows, FreeBSD, OpenBSD on `amd64`/`arm64`) and executes custom lint/breaking check plugins inside a **WASM sandbox** (memory limit raised to 1 GiB in `v1.69.0`), making `buf lint` + `buf breaking` hermetic inside Nix flakes and CI without installing `protoc` plugin binaries.
- **Android / Mobile**: ConnectRPC provides native Kotlin and Swift clients sharing the exact `.proto` contracts and `Protovalidate` schemas used by web (`connect-es`) and backend (`connect-go` / `connect-rust`), complementing `irpc` (`postcard` over Iroh QUIC) for public HTTP/WebSocket APIs vs. P2P node links.

---

## 3. Concrete Relevance to `developing-today/code`, `id`, Fleet, and Launchpad

1. **Unified `.proto` DX (`buf lsp serve` + Edition 2026)**: Enabling `buf lsp serve` in Neovim/VSCode alongside `buf v1.74+` in Nix devshells gives instant go-to-definition, CEL `Protovalidate` diagnostics, and breaking-change checks across `id`, **Fleet**, and **Launchpad** schema packages.
2. **Adopt `connect-go v2` for Go Control-Plane Services**: For any Go service in **Fleet** (or Kubernetes operators exposing RPCs), start directly on `connect-go v2` (`v2.2.0+`) to get `connectinprocess` unit tests, pre-decode auth interceptors, default-safe error redaction, and opt-in browser bidirectional streaming without a `gRPC-Web` Envoy proxy.
3. **Clear Protocol Boundary (`ConnectRPC` vs. `irpc`)**: Use **ConnectRPC + `Protovalidate`** for public HTTP/WebSocket browser, mobile, and third-party APIs (where `curl`-ability, OpenAPI/JSON Schema generation, and schema evolution matter), and reserve **`irpc` over Iroh QUIC** for internal P2P node-to-node and embedded (`ESP32`/`RP2350`) links.

---

## 4. Related Catalog Articles (Verified Siblings)

- [ConnectRPC Rust `0.10`, `connect-es` WebSocket Streaming, `tonic 0.14.11`, and Cloudflare Workers Native gRPC vs. `irpc`](./connectrpc-rust-010-connect-es-websocket-streaming-tonic-01411-and-cloudflare-workers-native-grpc-dec-2026-vs-capnweb-and-irpc-for-id-fleet-and-launchpad-2026.md)
- [Rust Protobuf 2026: `google-protobuf` Supersession, `tonic 0.14.11` / `tonic-prost` Split, and `gin-tonic` vs. `prost` / `postcard`](./rust-protobuf-2026-google-protobuf-supersession-tonic-01411-tonic-prost-split-and-gin-tonic-vs-prost-0143-capnproto-postcard-for-id-fleet-and-launchpad-2026.md)
- [`rkyv 0.8`, FlatBuffers `26.12`, and `postcard 1.2`: Zero-Copy Wire Serialization & Verifier Floors](./rkyv-08-flatbuffers-2612-and-postcard-12-2025-2026-zero-copy-wire-serialization-rustsec-2026-0233-0235-0575-verifier-floors-and-vs-capnp-for-id-iroh-and-fleet-2026.md)
- [`irpc 1.0` (Nov 2026): Stable `postcard`-over-QUIC Wire Format, Zero-Overhead Channels, and ESP32 Adoption](./irpc-10-nov-2026-stable-postcard-over-quic-wire-format-zero-overhead-in-process-channels-structured-rpcsenderror-and-iroh-blobs-0105-esp32-adoption-for-id-and-fleet-2026.md)
- [`wtransport` `0.6`–`0.7.2`: Rust WebTransport over HTTP/3 (`quinn`) and Browser-to-Rust Streams](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- [WebTransport HTTP/3 draft-17, Safari 26.4, and MoQT draft-23 vs. WHIP RFC 9725](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
