# `connectrpc/connect-rust` 0.10, `@connectrpc/connect-web` WebSocket Streaming, `tonic` 0.14.11 & Cloudflare Workers Native gRPC (Dec 2026) vs. `capnweb`, `irpc`, and NATS for `id`, `fleet`, and `launchpad` (2026)

- **Catalog Lane**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Research Date**: 2026-12-27
- **Status**: Living Research Reference (`Refs #20785`)
- **Primary Targets**: `id` (browser-to-edge and P2P RPC boundaries), `fleet` (service-to-service Rust RPC & OpenTelemetry OTLP), `launchpad` (Cloudflare Workers + TypeScript/Rust API gateways)
- **Related Catalog Reports**:
  - [Cap'n Proto 1.4, `capnp-rust` 0.25.6 & `capnweb` vs. gRPC and Iroh RPC](./capnp-rust-0256-and-capnweb-vs-grpc-and-iroh-rpc-for-id-fleet-and-cloudflare-2026.md)
  - [`capnweb` vs. `irpc` and `grpc-web` for `id` and Cloudflare Workers (Starter)](./capnweb-vs-irpc-and-grpc-web-for-id-and-cloudflare-workers-starter.md)
  - [Iroh 1.0 & `iroh-blobs` 0.90–1.0: `irpc` Connection Pool & Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [`wtransport` 0.6–0.7.2: Rust WebTransport over HTTP/3 (`quinn`)](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
  - [WebTransport HTTP/3 Draft-17, Safari 26.4 & MoQT Draft-23 vs. WHIP](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
  - [NATS Server 2.11–2.12 JetStream: Atomic Batch Publish & Counter CRDTs](./nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md)

## 1. Executive Summary & Architectural Decision Matrix

December 2026 reshaped the browser-to-edge and Rust-to-Cloudflare RPC landscape across three nearly simultaneous milestones:

1. **Cloudflare Workers shipped native gRPC support (Dec 22–23, 2026)** across **all plans (Free to Enterprise)** directly in `fetch()`—supporting unary, server streaming, client streaming, and bidirectional streaming with zero Containers or Spectrum, alongside outbound `cf.grpcWeb: "convert"` translation—while introducing a critical security caveat (**Cloudflare Access does not protect proxied gRPC, and WAF Managed Rules do not inspect stream contents**).
2. **`@connectrpc/connect-web` shipped native browser WebSocket streaming (Dec 10–11, 2026)**, enabling **client-streaming and bidirectional-streaming Connect RPCs directly from web browsers** (while keeping unary and server-streaming on `fetch`), paired with the official Tower-based **`connectrpc/connect-rust` v0.10.0** (`buffa 0.9` zero-copy views) and **Request Gate** pre-parse auth rejection (`Sep 6, 2026`).
3. **Rust `tonic` `0.14.11` (Dec 16, 2026)**—now hosted under `grpc/grpc-rust` with MSRV Rust 1.88 and split `tonic-prost` codegen—remains the canonical HTTP/2 gRPC and OpenTelemetry (`opentelemetry-proto 0.33`) workhorse, while its `master` branch prepares breaking changes.

| Dimension                               | `connectrpc/connect-rust` 0.10 + `connect-es` (Dec 2026)                                                         | `tonic` 0.14.11 (`grpc/grpc-rust`)                              | Cloudflare Workers Native gRPC (Dec 22–23, 2026)                                                       | `capnweb` / Cap'n Proto                                  | `irpc` (Iroh QUIC)                            |
| :-------------------------------------- | :--------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------- | :------------------------------------------------------- | :-------------------------------------------- |
| **Wire Protocols Spoken**               | **Connect + gRPC + gRPC-Web** (binary & JSON Protobuf over HTTP/1.1, HTTP/2, WebSocket)                          | gRPC over HTTP/2 (`tonic-web` for gRPC-Web)                     | Native gRPC (custom domain + zone toggle, TLS 443) & Connect/gRPC-Web (`workers.dev`)                  | Cap'n Proto / JSON-RPC-like object-capability pipelining | QUIC multiplexed streams (no HTTP framing)    |
| **Browser Bidi Streaming**              | **Yes (Dec 10, 2026)** via `@connectrpc/connect-web` WebSocket streaming (opt-in server)                         | No native browser bidi without proxy/WS bridge                  | Outbound full-duplex via `cf.grpcWeb: "convert"`; inbound `workers.dev` gRPC-Web is half-duplex        | Yes (WebSocket / HTTP batch)                             | Requires WebTransport (`wtransport`) or relay |
| **Rust Codegen & Zero-Copy**            | `protoc-gen-connect-rust` + **`buffa 0.9`** (`view()` zero-copy; watch `json` Cargo feature unification!)        | `tonic-prost-build` + `prost 0.14` (MSRV 1.88, Rust 2024)       | TypeScript (`connect-es` / Fetch API) or Rust `workers-rs`                                             | `capnp-rust` 0.25.6                                      | Native Rust traits + `postcard`               |
| **2026 Security Advisories & Controls** | **`RUSTSEC-2026-0304`** (stalled stream DoS, fixed in `0.8.2`/`0.9.1`/`0.10.0`); **Request Gate** pre-parse auth | HTTP/2 + `rustls`; OTLP lockstep                                | **Cloudflare Access does NOT protect gRPC**; WAF inspects connection headers only; disable compression | Traversal/depth limits                                   | EndpointId Ed25519 mutual auth                |
| **Best Fit in `developing-today/code`** | **`launchpad` & `id` browser-to-Rust HTTP/WS APIs** (one server speaks Connect, gRPC, gRPC-Web)                  | **`fleet` internal HTTP/2 microservices & OTLP/gRPC telemetry** | **`launchpad` edge gateways calling backend gRPC origins** (with in-Worker auth!)                      | **Object-capability pipelined RPC on Workers**           | **`id` P2P node-to-node RPC over Iroh**       |

**Bottom-Line Recommendation**:

1. Use **`connectrpc/connect-rust` (`>= 0.10.0`, `buffa 0.9`)** + **`@connectrpc/connect-web` (`>= Dec 2026`)** when a Rust service in `launchpad` or `id` must serve browsers, CLI clients, and native gRPC callers from a single Tower router without an Envoy `grpc-web` sidecar.
2. Keep **`tonic` `0.14.11`** for internal `fleet` HTTP/2 service meshes and OpenTelemetry (`opentelemetry-proto 0.33` `gen-tonic`) where ecosystem maturity and lockstep OTLP compatibility matter most.
3. When exposing gRPC through **Cloudflare Workers**, enforce authentication **inside the Worker** (never rely on Cloudflare Access or WAF Managed Rules for gRPC stream payloads), disable compression on native gRPC legs, and use `cf.grpcWeb: "convert"` for full-duplex outbound calls to `fleet` origins.

## 2. `connectrpc/connect-rust` v0.10 & `@connectrpc/connect-web` (2025–2026)

### 2.1 Official Tower-Based Rust Implementation (`connectrpc/connect-rust`)

The official [`connectrpc/connect-rust`](https://github.com/connectrpc/connect-rust) repository (pre-1.0, `v0.10.0` as of late 2026) provides a native Tower-based Rust runtime serving **Connect, gRPC, and gRPC-Web** over HTTP with binary or JSON Protobuf messages:

- **Crate Split**: `connectrpc` (Tower runtime), `protoc-gen-connect-rust` (Buf/protoc service stub plugin), `connectrpc-build` (`build.rs` integration), and `connectrpc-health` (`grpc.health.v1`).
- **Zero-Copy Protobuf via `buffa 0.9`**: Instead of `prost`, `connect-rust` pairs with `protoc-gen-buffa` and `buffa 0.9`, exposing zero-copy borrowed message views via `.view()` on `ServiceRequest` and `InboundStream` items (verified in production rollouts such as [`tokeira`](https://github.com/tokeira/tokeira/releases)).
- **Supply-Chain Provenance**: Pre-built `protoc-gen-connect-rust` binaries ship with SHA-256 checksums, Sigstore `.sig`/`.pem` signatures, and GitHub-native build provenance attestations (`gh attestation verify`).
- **Cargo Workspace Feature Unification Trap**: `connect-rust` explicitly documents that **proto-only mode (without `json`/`serde`) is incompatible with mixed workspaces**—if any other crate in the workspace enables `connectrpc`'s `json` feature, Cargo feature unification enables `json` globally and breaks compilation of `serde`-free generated types (`Serialize is not satisfied`). Either enable `json` consistently across the workspace or isolate proto-only leaf binaries.

### 2.2 Security Hardening: `RUSTSEC-2026-0304` & `connect-es` Request Gate

- **`RUSTSEC-2026-0304` (Aug 18, 2026)** ([RustSec DoS Advisories](https://rustsec.org/categories/denial-of-service.html)): In vulnerable `connectrpc` releases, finished streaming calls kept reading a stalled request body indefinitely, enabling connection/resource exhaustion DoS. **Patched in `connectrpc 0.8.2`, `0.9.1`, and `0.10.0`**—pin `>= 0.9.1` or `>= 0.10.0` in all `developing-today/code` workspaces.
- **Request Gate in `connect-es` (Sep 6, 2026, `378bb8f`)** ([`connectrpc/connect-es` Releases](https://github.com/bufbuild/connect-es/releases)): Introduced a server-side `requestGate` hook that runs immediately after HTTP headers arrive—**before** request bodies are read, decompressed, or parsed—closing decompression-bomb and unauthenticated-parse attack surfaces that standard post-parse interceptors leave exposed. Pair with `readMaxBytes` and note `#1717` (blocking protocol header propagation).

### 2.3 Browser Client & Bidirectional Streaming via WebSockets (Dec 10–11, 2026)

In `connect-es` commit `2f46aaf` (Dec 10, 2026, with Node 22 WebSocket error-handling fix `4ecd3c3` on Dec 11, 2026), `@connectrpc/connect-web` added **WebSocket streaming**:

- **Zero Client API Churn**: Callers invoke RPCs identically; unary and server-streaming stay on `fetch`, while client-streaming and bidirectional-streaming automatically negotiate WebSockets.
- **Explicit Server Opt-In & Origin Security**: Off by default on Go, Python, and Rust servers. Because **CORS does not apply to WebSocket upgrades**, servers must explicitly configure an **allowed origins list** (for cross-origin browser apps) and a **request-header allow list** analogous to `Access-Control-Allow-Headers`.

## 3. Cloudflare Workers Native gRPC (Dec 22–23, 2026)

On **December 22–23, 2026**, Cloudflare shipped native gRPC support directly inside Workers `fetch()` across **all plans (Free to Enterprise)** without Containers or Spectrum ([Cloudflare Changelog](https://developers.cloudflare.com/changelog/), [DevelopersIO Hands-On Review, Dec 27, 2026](https://dev.classmethod.jp/en/articles/cloudflare-workers-grpc-streaming/)):

| Flow                                      | Required Configuration                                                                     | Duplex / Protocol Behavior                                 | Operational & Security Caveats                                                                                                                                                                                                                                          |
| :---------------------------------------- | :----------------------------------------------------------------------------------------- | :--------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Inbound Native gRPC -> Worker**         | Custom domain + enable **gRPC** under Zone -> Network; TLS on port `443`                   | Supports unary, server, client, and bidi streaming         | **Disable message compression** on client requests and response trailers. **Cloudflare Access does NOT protect gRPC**; WAF inspects connection headers only (no Managed Rules on stream contents) — **authenticate inside the Worker!**                                 |
| **Inbound gRPC-Web / Connect -> Worker**  | Works directly on `workers.dev` (no zone toggle needed)                                    | Unary & server streaming; bidi degrades to **half-duplex** | Ideal for lightweight `connect-es` browser calls when full-duplex bidi isn't required.                                                                                                                                                                                  |
| **Outbound Worker -> Native gRPC Origin** | Pass `cf: { grpcWeb: "convert" }` in `fetch()` (or enable `auto_grpc_convert` compat flag) | **Full-duplex** bidirectional streaming supported          | If origin is behind Cloudflare proxy without zone gRPC enabled, returns **`403`**. Note `Content-Type` conversion: `application/grpc-web+proto` -> `application/grpc+proto`; if origin only accepts `application/grpc`, send `application/grpc-web` to avoid **`404`**. |

## 4. Rust `tonic` `0.14.11` & gRPC over HTTP/3 (`gRFC G2`)

### 4.1 `tonic` `0.14.11` (Dec 16, 2026) & `grpc/grpc-rust`

`tonic` (`v0.14.11`, Dec 16, 2026; [Docs.rs](https://docs.rs/crate/tonic/latest), [`tonic-types` on Lib.rs](https://lib.rs/crates/tonic-types)) has transitioned to the `grpc/grpc-rust` umbrella, targeting **MSRV Rust 1.88** and **Rust 2024 edition**:

- **Modular Crate Split**: Core `tonic` (Hyper HTTP/2 + Tokio + `rustls`), `tonic-prost` / `tonic-prost-build` (`prost 0.14`), `tonic-types` (gRPC Richer Error Model via `StatusExt`), `tonic-health`, and `tonic-reflection`.
- **OTLP Lockstep**: `opentelemetry-proto 0.33` (`gen-tonic`) aligns cleanly with `tonic 0.14` / `prost 0.14`, making `tonic` the zero-friction choice for `fleet` observability pipelines.
- **Upcoming Churn**: `tonic`'s `master` branch is preparing breaking changes toward unified `grpc-rust`; pin `0.14.x` for production stability.

### 4.2 gRPC over HTTP/3 (`gRFC G2`) & Resource-Limit Lessons (`CVE-2025-68151`)

- **HTTP/3 Trade-Off**: While `gRFC G2` maps gRPC semantics cleanly onto HTTP/3 (eliminating TCP connection-level head-of-line blocking—where datacenter operators have reported 30%+ throughput drops at 0.5% packet loss under HTTP/2), pure browser-to-server native gRPC over HTTP/3 remains blocked by browser `fetch()` protocol-enforcement limits ([`grpc/grpc#19126`](https://github.com/grpc/grpc/issues/19126)). For browser-to-Rust QUIC/HTTP/3 streams, use **WebTransport (`wtransport`)** or **Connect WebSocket streaming** rather than waiting for browser-native gRPC/H3.
- **Unbounded Stream/Message DoS (`CVE-2025-68151`, Jan 2026)**: CoreDNS `< 1.14.0` lacked connection, stream, and message-size limits across its gRPC, HTTPS, and HTTP/3 servers ([CVE-2025-68151](https://koder.com/vulnerabilities/CVE-2025-68151)). Every `tonic`, `connectrpc`, and Workers gRPC endpoint in `fleet` and `launchpad` must explicitly set `max_decoding_message_size` / `readMaxBytes`, concurrency caps, and idle stream timeouts.

## 5. Concrete Architecture Guidance for `id`, `fleet`, and `launchpad`

1. **`launchpad` (Browser <-> Edge <-> Rust APIs)**:
   - Use **`connectrpc/connect-rust` `>= 0.10.0`** (`buffa 0.9`) on Rust backend services so browsers (`@connectrpc/connect-web`), CLIs, and native gRPC clients hit one Tower server with zero Envoy translation layer.
   - If enabling browser bidi streaming via WebSockets, configure an explicit origin allow list and header allow list on the Rust server, and verify `RUSTSEC-2026-0304` is patched.
   - On Cloudflare Workers gRPC gateways, validate tokens/JWTs/UCANs **inside the Worker** (never assume Cloudflare Access or WAF Managed Rules protect gRPC streams), disable compression on native gRPC legs, and set `cf.grpcWeb: "convert"` for full-duplex calls to `fleet` origins.
2. **`fleet` (Internal Service Mesh & Telemetry)**:
   - Keep **`tonic 0.14.11`** for internal HTTP/2 microservices and OTLP (`opentelemetry-proto 0.33`), with explicit message-size and concurrency limits (`CVE-2025-68151` defense-in-depth).
3. **`id` (Local-First P2P vs. Edge Relays)**:
   - Keep **`irpc` over Iroh QUIC** for node-to-node P2P sync and blob transfer; reserve `connectrpc` or `capnweb` strictly for browser/HTTP control-plane APIs where QUIC direct dialing is unavailable.

## 6. Primary References

- [`connectrpc/connect-rust` GitHub](https://github.com/connectrpc/connect-rust) — Tower-based Rust ConnectRPC (`v0.10.0`), `buffa 0.9`, Sigstore/GitHub attestation provenance, and Cargo `json` feature unification rules.
- [RustSec Denial-of-Service Advisories (`RUSTSEC-2026-0304`, Aug 18, 2026)](https://rustsec.org/categories/denial-of-service.html) & [`tokeira` Releases](https://github.com/tokeira/tokeira/releases) — Stalled request-body streaming DoS in `connectrpc`, patched in `0.8.2` / `0.9.1+`.
- [`connectrpc/connect-es` Releases (`2f46aaf`, `4ecd3c3`, `378bb8f`)](https://github.com/bufbuild/connect-es/releases) — Dec 10–11, 2026 browser WebSocket streaming (`@connectrpc/connect-web`) and Sep 6, 2026 Request Gate pre-parse auth defense.
- [Cloudflare Developer Changelogs (Dec 22, 2026)](https://developers.cloudflare.com/changelog/) & [DevelopersIO: Trying Out gRPC Support on Cloudflare Workers (Dec 27, 2026)](https://dev.classmethod.jp/en/articles/cloudflare-workers-grpc-streaming/) — Native gRPC on Workers across all plans, `cf.grpcWeb: "convert"`, compression limits, and Cloudflare Access/WAF security boundary.
- [`tonic` `0.14.11` on Docs.rs (Dec 16, 2026)](https://docs.rs/crate/tonic/latest) & [`tonic-types` on Lib.rs](https://lib.rs/crates/tonic-types) — `grpc/grpc-rust` transition, MSRV 1.88, Rust 2024, `tonic-prost`, and `StatusExt`.
- [`grpc/grpc#19126`: Support gRPC over HTTP/3](https://github.com/grpc/grpc/issues/19126) & [`CVE-2025-68151`](https://koder.com/vulnerabilities/CVE-2025-68151) — `gRFC G2` HTTP/3 HoL trade-offs, browser `fetch` constraints, and gRPC/HTTP3 resource-limit DoS hardening.
