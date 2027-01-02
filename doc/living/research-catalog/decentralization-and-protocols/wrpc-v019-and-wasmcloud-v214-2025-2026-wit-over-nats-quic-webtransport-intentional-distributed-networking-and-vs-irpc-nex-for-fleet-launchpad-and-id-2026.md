# `wRPC` (`v0.16`–`v0.19`) & `wasmCloud` (`v1` → `v2.14.1`, 2025–2026): WIT-Over-RPC (NATS, QUIC, WebTransport, WebSocket), Intentional Distributed Networking & Security Hardening for `fleet`, `launchpad`, `super`, `roc`, and `id`

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b244-v1`
- **Status**: `r2` deep-dive reference (verified against `bytecodealliance/wrpc` releases through Nov 25, 2026, `wrpc-transport` / `wrpc-transport-nats 0.31.0` / `wrpc-transport-quic 0.6.0` / `wrpc-transport-web 0.3.0`, and `wasmCloud` v2.0–v2.14.1 release notes through Dec 28, 2026)
- **Scope**: **wRPC (`bytecodealliance/wrpc`)** — the Bytecode Alliance's component-native, transport-agnostic WebAssembly Interface Types (WIT) RPC protocol over NATS, QUIC, WebTransport, WebSocket, HTTP/2, TCP, and Unix Domain Sockets — paired with **wasmCloud's v1 → v2.14.1 architectural pivot** from implicit NATS-for-everything lattices to Kubernetes-native orchestration, in-process host plugins, and explicit distributed networking; contrasted against [`irpc 1.0`](./irpc-10-nov-2026-stable-postcard-over-quic-wire-format-zero-overhead-in-process-channels-structured-rpcsenderror-and-iroh-blobs-0105-esp32-adoption-for-id-and-fleet-2026.md), [Synadia `nex 0.5.0`](./synadia-nex-050-nats-execution-engine-2025-2026-pluggable-nexlets-auction-placement-credential-rotation-and-vs-k8s-cloudflare-workers-for-fleet-and-launchpad-2026.md), [`nats-server 2.15.4`](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md), [`async-nats 0.45`–`0.53`](./async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md), [`wtransport 0.6`–`0.7.2`](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md), and [Cap'n Proto / `capnweb`](./capnp-rust-0256-and-capnweb-vs-grpc-and-iroh-rpc-for-id-fleet-and-cloudflare-2026.md).

---

## 1. Executive Summary & Architectural Verdict

Between late 2025 and December 2026, two closely coupled WebAssembly Component Model technologies diverged in an instructive way:

1. **`wRPC` (`bytecodealliance/wrpc`, Apache-2.0 WITH LLVM-exception)** matured into a standalone, transport-agnostic WIT-over-RPC protocol (`v0.16.0` Nov 2025 → `v0.19` pre-releases Nov 25, 2026) supporting **NATS** (`wrpc-transport-nats 0.31.0`), **QUIC** (`wrpc-transport-quic 0.6.0` on `quinn ^0.11.6`), **WebTransport** (`wrpc-transport-web 0.3.0` on `wtransport ^0.7.0`), **WebSocket** (`#1332`, Oct 2026), **HTTP/2**, **TCP**, and **Unix Domain Sockets**, with native WIT `stream<T>` and `future<T>` wire framing, Rust & Go static binding generators (`wit-bindgen-wrpc`), dynamic `wrpc-wasmtime` polyfilling, and official Nix flake packaging ([`bytecodealliance/wrpc`](https://github.com/bytecodealliance/wrpc); [wRPC Releases](https://github.com/bytecodealliance/wrpc/releases)).
2. **`wasmCloud` (CNCF Incubating, Apache-2.0)** shipped **v2.0** (March 23, 2026, v2.0.1) through **v2.14.1** (December 28, 2026) and officially placed **v1.x into unmaintained status** ([wasmCloud v2.0 announcement](https://wasmcloud.com/blog/wasmcloud-v2-is-here/); [Migration Guide](https://wasmcloud.com/docs/migration/)). The headline lesson is **intentional, explicit networking**: in v1, every component-to-capability call traversed the NATS lattice over wRPC (`~5,000 RPS`, subject to network latency and message loss). In v2, capabilities run as **in-process host plugins** inside `wash-runtime` (`~30,000 RPS`, a **~6x throughput jump**), HTTP data-plane traffic bypasses NATS entirely via Kubernetes Service routing, and NATS/wRPC is reserved strictly for explicit cross-host messaging (`wasmcloud:messaging`, `wasmcloud:nats` in v2.9) and control-plane scheduling ([wasmCloud 2.9](https://wasmcloud.com/blog/wasmcloud-2-9-release/); [wasmCloud 2.14.1](https://wasmcloud.com/blog/wasmcloud-2-14-1-release/)).

### Concrete Verdict for `developing-today/code`

- **Adopt the "intentional distributed networking" rule across `id`, `fleet`, `super`, and `launchpad`**: Never disguise a network RPC hop behind a synchronous-looking local interface. Keep hot-path capabilities in-process (e.g., `irpc 1.0` zero-copy `tokio` channels or native host plugins) and make cross-node boundaries explicit with typed transport error surfaces.
- **Keep `irpc 1.0` (over `iroh`/`noq`) for Rust-to-Rust `id` & `fleet` P2P RPCs**, and evaluate **`wRPC` (`wrpc-transport-quic` / `wrpc-transport-web` / `wrpc-transport-nats`)** strictly where **polyglot Wasm Component Model (WIT) boundaries** exist (e.g., sandboxed `Launchpad` tenant plugins, `Roc` Wasm components calling host/remote WIT interfaces, or out-of-tree Wasmtime plugins).
- **Do not adopt `wasmCloud` v1 (`wadm` + mandatory NATS lattice)**; if evaluating `wasmCloud` v2 for Kubernetes-hosted Wasm sandboxes in `fleet` or `launchpad`, enforce **`v2.14.1+`** as the mandatory security floor (`allowedHosts` port-bypass fix, Wasmtime `48.0.12` async-fiber stack-limit fixes `RUSTSEC-2026-0691`–`0693`, atomic NATS KV increment, and `aws-lc-rs` TLS without `ring`).

---

## 2. `wRPC` Protocol Architecture & Wire Semantics (`v0.16`–`v0.19`)

### 2.1 Core Abstractions & Wire Encoding

`wRPC` (`wrpc-transport 0.29+`, ~5.5K SLoC) defines two transport-agnostic traits over any `AsyncWrite` / `AsyncBufRead` byte stream ([`wrpc-transport` Docs.rs](https://docs.rs/wrpc-transport); [Lib.rs](https://lib.rs/crates/wrpc-transport)):

- **`Invoke` (client handle)** and **`Serve` (server handle)**: Both yield framed `frame::Outgoing` and `frame::Incoming` streams decoupling WIT interface semantics from the underlying network transport.
- **Component Model Value-Definition Encoding**: Values serialize directly using Wasm Component Model wire definitions rather than Protobuf or JSON, including canonical NaN handling (`CanonicalNanF32Codec`, `CanonicalNanF64Codec`), opaque `ResourceBorrow` byte blobs, and `pack` / `pack_ready` / `unpack` helpers.
- **Async Multiplexing (`stream<T>` & `future<T>`)**: Uniquely among mainstream RPC frameworks, wRPC natively supports WASI P3's `stream<T>` and `future<T>` types via `FutureEncoder`/`FutureDecoder`, `ListEncoder`/`ListDecoder`, and structural-path `Index` multiplexing (`Sink` + `Deferred`), allowing nested async values to stream concurrently without blocking parent invocation frames.

### 2.2 Transport Matrix & Concurrency Trade-offs

| Transport Crate / Mechanism   | Latest Verified Release (2026)                            | Underlying Stack                                | Concurrent Multiplexing               | Notes & Caveats                                                                                                                                                                               |
| :---------------------------- | :-------------------------------------------------------- | :---------------------------------------------- | :------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`wrpc-transport-nats`**     | `0.31.0` (Jun 15, 2026)                                   | `async-nats 0.49+ring`, `nuid 0.6` (~6.5K SLoC) | Yes (NATS subjects & queue groups)    | 30 breaking releases out of 49; inherits NATS subject-routing, leaf nodes, and JetStream adjacency ([Lib.rs](https://lib.rs/crates/wrpc-transport-nats)).                                     |
| **`wrpc-transport-quic`**     | `0.6.0` (Sep 7, 2026)                                     | `quinn ^0.11.6`, `wrpc-transport ^0.29`         | **Yes** (QUIC streams per invocation) | Recommended for sustained high-rate native-to-native calls over a single long-lived connection ([Docs.rs](https://docs.rs/wrpc-transport-quic)).                                              |
| **`wrpc-transport-web`**      | `0.3.0` (Sep 7, 2026)                                     | `wtransport ^0.7.0`, `quinn ^0.11.6`            | **Yes** (HTTP/3 WebTransport streams) | Bridges browser/Wasm peers and Rust servers over HTTP/3 WebTransport ([Docs.rs](https://docs.rs/wrpc-transport-web)).                                                                         |
| **WebSocket Transport**       | Added Oct 23, 2026 (`#1332`)                              | `wrpc` v0.19 pre-release train                  | Framed over WS                        | Fallback for corporate firewalls blocking UDP/QUIC ([Releases](https://github.com/bytecodealliance/wrpc/releases)).                                                                           |
| **TCP & Unix Domain Sockets** | Built into `wrpc-transport` (`frame::tcp`, `frame::unix`) | `tokio` async streams                           | **No** (sequential per connection)    | Invocations run one after another per connection; unsuitable for high-concurrency single-socket fan-out without pooling ([`wit-bindgen-wrpc-go`](https://lib.rs/crates/wit-bindgen-wrpc-go)). |

### 2.3 Bindings, Tooling & Cross-Platform Reach

- **Static & Dynamic Modes**: Static codegen ships for **Rust** and **Go** (`wit-bindgen-wrpc`, `wit-bindgen-wrpc-go 0.14.0` / `0.15.0-rc.3` on Rust 2024 edition), tested against the upstream `wit-bindgen` conformance suite. Dynamic mode (`wrpc-wasmtime`) introspects component types at runtime to polyfill WIT imports and serve exports without recompiling guest `.wasm` modules.
- **Android, RISC-V, macOS, Linux & Nix**: Prebuilt `v0.19`-train release assets include `wit-bindgen-wrpc` and `wrpc-wasmtime` for `aarch64-linux-android`, `aarch64-apple-darwin`, `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `riscv64gc-unknown-linux-gnu`, and `x86_64-pc-windows-gnu`, plus first-class Nix installation (`nix shell github:bytecodealliance/wrpc`) ([Releases](https://github.com/bytecodealliance/wrpc/releases)).

---

## 3. `wasmCloud` Evolution: `v1` NATS Lattice → `v2.0`–`v2.14.1` (2025–2026)

### 3.1 Why `wasmCloud` Abandoned Implicit NATS-for-Everything

In `wasmCloud` v1 (CNCF Incubating since November 2024; [CNCF announcement](https://www.cncf.io/blog/2024/11/12/cncf-welcomes-wasmcloud-to-the-cncf-incubator/)), every host formed a flat NATS lattice (`wasmbus.ctl.{lattice-id}.>`, `wasmbus.rpc.{lattice-id}.>`, `wasmbus.evt.{lattice-id}.>`), persisted state in JetStream KV (`LATTICEDATA_{lattice-id}`), and orchestrated workloads via `wadm` (`wadm_commands`, `wadm_events`, `wadm_mirror`, `wadm_notify`, `wadm_status`) ([wasmCloud v1 NATS docs](https://wasmcloud.com/docs/v1/ecosystem/nats/)).

Production deployments exposed three structural failure modes documented in the official v2 migration guide ([Migration Guide](https://wasmcloud.com/docs/migration/)):

1. **Implicit Distributed Fallacy**: A component importing `wasi:keyvalue` experienced what looked like a nanosecond local call, but v1 silently serialized and routed it over NATS wRPC—introducing network latency, transport failures, and message loss.
2. **Throughput Ceiling**: Traversing NATS for every capability call capped v1 throughput at **`~5,000 RPS`** (vendor-reported benchmark in the official migration guide).
3. **Control-Plane Duplication**: Operators running Kubernetes had to run and harden `wadm` StatefulSets, JetStream persistent volumes, and custom reconcilers alongside `etcd`.

### 3.2 `wasmCloud v2` Architecture & 2026 Release Cadence (`v2.0` → `v2.14.1`)

Shipped on March 23, 2026 (`v2.0.1`) and iterated rapidly through December 28, 2026 (`v2.14.1`), v2 reorganized the stack around four pillars:

- **`wash-runtime` Embeddable Crate & In-Process Host Plugins**: Collapsed the host, runtime, and libraries into a single embeddable Rust crate. Built-in host plugins (`wasi:keyvalue`, `wasi:blobstore`, `wasi:config`, `wasi:logging`, `wasmcloud:messaging`) execute in-process at near-native speed, raising vendor-reported throughput to **`~30,000 RPS`** (~6x over v1). Stateful companions run as **Services** scoped to the workload's localhost ([wasmCloud v2.0](https://wasmcloud.com/blog/wasmcloud-v2-is-here/)).
- **Kubernetes-Native Orchestration (`runtime.wasmcloud.dev/v1alpha1`)**: Five CRDs managed by `runtime-operator` store desired state in `etcd`, replacing `wadm` and OAM spread scalers with standard `kubectl`, Helm, ArgoCD/Flux, `WorkloadDeployment`, and `hostSelector`. HTTP ingress routes via standard Kubernetes Services directly to host pods (`#5025` replaced `runtime-gateway`) without touching NATS; NATS remains the optional/explicit messaging bus (`wasmcloud:nats` with JetStream & KV in `v2.9`, Sep 8, 2026) and operator-to-host scheduling channel ([Q2 2026 Roadmap](https://wasmcloud.com/blog/2026-04-15-q2-2026-roadmap-recap/); [wasmCloud 2.9](https://wasmcloud.com/blog/wasmcloud-2-9-release/)).
- **WASI P3 Trajectory**: Native WASI P2 support at launch, followed by `wasi:tls` (first WASI P3 interface in a tagged release) and pluggable `OutgoingHandler` HTTP egress in `v2.2.0` (May 21, 2026), bidirectional host component plugins (`v2.7`), admission control and runaway-guest backstops (`v2.8`), enforceable guest memory budgets (`v2.9`), same-host routing (`v2.10`), policy enforcement (`v2.11`), and DaemonSet/secrets plugins (`v2.12`) ([wasmCloud 2.2.0](https://wasmcloud.com/blog/wasmcloud-2-2-0-release/); [wasmCloud Blog](https://wasmcloud.com/blog/)).
- **Critical Security Release `v2.14.1` (Dec 28, 2026)** ([wasmCloud 2.14.1](https://wasmcloud.com/blog/wasmcloud-2-14-1-release/)):
  - **`allowedHosts` Port-Pinning Bypass (affected `2.3.0`–`2.14.0`)**: Entries with a scheme and no port (e.g., `https://api.example.com`, `https://*.example.com`) or with a default port (`:443`, `:80`) previously allowed `wasi:http` to hit _any_ port on that host, including arbitrary non-HTTP TCP services. `v2.14.1` pins every entry to its explicit port or scheme default (`80` for `http`/`ws`, `443` for `https`/`wss`), including host-plugin grants (e.g., a secrets plugin granted `https://vault.internal` can no longer reach port `8200` unless explicitly declared).
  - **Wasmtime `48.0.12` Upgrade**: Patches `RUSTSEC-2026-0691` (`GHSA-gcf4-4grr-pjg8`, where a nested Wasm entry on an async fiber received a fresh stack limit, allowing a malicious guest to abort the host), `RUSTSEC-2026-0692`, and `RUSTSEC-2026-0693`.
  - **Atomic NATS KV Increment**: Fixes lost concurrent updates in the NATS keyvalue plugin by switching to revision-checked CAS with jittered exponential backoff (`1 ms` doubling to `50 ms`, up to `64` attempts before returning an error).
  - **`ring` Removal**: Standardized `wash-runtime`, `reqwest`, and `tokio-postgres-rustls` on **`aws-lc-rs`** with compiled-in `webpki` roots plus platform stores (`SSL_CERT_FILE`).

---

## 4. Comparative Matrix: Distributed RPC & Wasm Workload Fabrics (Dec 2026)

| System / Protocol           | Wire & Transport                                                             | In-Process Fast Path                         | Orchestration / State           | Primary Trade-off                                                                      | Best Fit in `developing-today/code`                                               |
| :-------------------------- | :--------------------------------------------------------------------------- | :------------------------------------------- | :------------------------------ | :------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------- |
| **`wRPC` (`v0.19` train)**  | WIT Component Model encoding over QUIC, WebTransport, NATS, WS, H2, TCP, UDS | Via `wrpc-wasmtime` or local WIT composition | Transport-only (bring your own) | Pre-1.0 churn (`wrpc-transport-nats` has 30 breaking releases); Rust & Go codegen only | Polyglot Wasm Component Model / WIT plugin RPCs (`Launchpad`, `Roc` Wasm targets) |
| **`wasmCloud v2.14.1`**     | In-process host plugins + K8s Service HTTP; explicit NATS (`wasmcloud:nats`) | **Yes** (`~30k RPS` vendor-reported, 6x v1)  | Kubernetes CRDs (`etcd`)        | Maintainer focus is K8s-first; standalone edge-lattice ergonomics narrowed vs v1       | Multi-tenant untrusted Wasm sandbox clusters on Talos/K8s (`fleet`, `launchpad`)  |
| **`irpc 1.0`**              | Length-prefixed `postcard` over `iroh` / `noq` QUIC                          | **Yes** (0-alloc `tokio` channels)           | None (library)                  | Rust-to-Rust only (no WIT/Go schema)                                                   | **Default** P2P & intra-service RPC for `id` and `fleet`                          |
| **Synadia `nex 0.5.0`**     | NATS subjects + auction placement                                            | Native binary / VM / Wasm `nexlets`          | NATS JetStream                  | NATS-centric operational model                                                         | Edge/homelab non-K8s workload placement over NATS                                 |
| **Cap'n Proto / `capnweb`** | Zero-copy capability RPC + promise pipelining                                | Shared-memory / local vat                    | None (library)                  | Schema discipline; heavier than `postcard`                                             | Cross-language OCap / browser-to-Workers RPC (`Cloudflare`)                       |

---

## 5. Failure Modes, Security Risks & Fact vs. Claim Boundaries

- **Verified Facts**: Crate versions, dependencies (`quinn ^0.11.6`, `wtransport ^0.7.0`, `async-nats 0.49+ring`), release dates (`v2.0` Mar 23, 2026; `v2.14.1` Dec 28, 2026), CVE/advisory IDs (`RUSTSEC-2026-0691`–`0693`, `GHSA-gcf4-4grr-pjg8`), `allowedHosts` port-bypass scope (`2.3.0`–`2.14.0`), and CAS retry parameters (`1 ms` → `50 ms`, `64` attempts) are directly verified from upstream release notes and Docs.rs/Lib.rs metadata.
- **Vendor Claims (Unverified Independently)**: The `~30,000 RPS` vs. `~5,000 RPS` (6x) v2-vs-v1 throughput comparison is reported by the wasmCloud team in the official migration guide without a published hardware/workload harness; treat as directional magnitude pending local benchmarking in `fleet`.
- **Key Failure Modes to Guard Against**:
  1. **Silent Pre-1.0 Wire Churn in `wRPC`**: With 30 breaking releases in `wrpc-transport-nats` and active `v0.19` pre-releases, never expose raw wRPC wire framing as a long-lived public protocol between independently upgraded `id` clients without explicit version/ALPN negotiation.
  2. **Async-Fiber Host Abort Risk in Wasmtime**: Multi-tenant Wasm hosts running untrusted components (e.g., `Launchpad` user extensions or `Roc` arcade sandboxes) must track Wasmtime security patch floors (`>= 48.0.12`) aggressively; patch skew across remote hosts is a host-availability hazard.
  3. **Egress Policy Port Leakage**: Any `allowedHosts`-style allowlist in `id`, `fleet`, or `launchpad` must normalize and pin effective ports (`80`/`443` or explicit) across _both_ guest components and privileged host plugins (e.g., Vault/secrets plugins) to prevent SSRF to adjacent local TCP services.
  4. **Lost Updates on Non-Atomic KV Increments**: Any counter or sequence allocator backed by NATS JetStream KV must use revision-checked CAS with jittered backoff rather than blind read-modify-write.

---

## 6. Concrete Relevance & Actionable Next Steps for `developing-today/code`

1. **`id` & `fleet` (Networking Boundary)**: Codify wasmCloud v2's hard-won rule as an architecture invariant—keep local capability calls in-process (`irpc 1.0` `tokio` channels) and require explicit opt-in + typed error results (never guest panics) whenever crossing a NATS or `iroh` network boundary.
2. **`fleet` & `super` (NATS KV Counters)**: Audit any NATS JetStream KV increment/counter helpers in `fleet` and `super` to ensure revision-checked CAS with jittered exponential backoff (matching `wasmCloud 2.14.1`'s `1–50 ms`, `64`-attempt pattern) or native NATS 2.12+ counter CRDTs.
3. **`launchpad` & `Roc` (Wasm Component Sandboxing)**: Track `wrpc-transport-web 0.3.0` (`wtransport ^0.7.0`) and `wit-bindgen-wrpc` as a candidate polyglot RPC bridge if `Roc` Wasm components need to invoke host or browser capabilities over HTTP/3 WebTransport; pin any embedded `wasmtime` / `wash-runtime` host to **`Wasmtime >= 48.0.12`** and **`aws-lc-rs`** (zero `ring` duplication).
4. **Egress Policy Hardening (`launchpad` / `id`)**: Apply the `v2.14.1` `allowedHosts` effective-port pinning rule to all outbound HTTP allowlists in `launchpad` and `id` plugins so scheme-only grants (`https://host`) cannot probe non-default TCP ports.

---

## 7. Primary Sources & References

- Bytecode Alliance wRPC repository & releases (`v0.16.0`–`v0.19` pre-releases): [github.com/bytecodealliance/wrpc](https://github.com/bytecodealliance/wrpc) · [Releases](https://github.com/bytecodealliance/wrpc/releases)
- wRPC Rust crate documentation & metadata: [`wrpc-transport` Docs.rs](https://docs.rs/wrpc-transport) · [`wrpc-transport` Lib.rs](https://lib.rs/crates/wrpc-transport) · [`wrpc-transport-nats 0.31.0`](https://lib.rs/crates/wrpc-transport-nats) · [`wrpc-transport-quic 0.6.0`](https://docs.rs/wrpc-transport-quic) · [`wrpc-transport-web 0.3.0`](https://docs.rs/wrpc-transport-web) · [`wit-bindgen-wrpc-go`](https://lib.rs/crates/wit-bindgen-wrpc-go)
- wasmCloud v2 architecture, roadmap & security releases: [wasmCloud v2.0 Announcement (Mar 23, 2026)](https://wasmcloud.com/blog/wasmcloud-v2-is-here/) · [Migration to wasmCloud v2 Guide (Sep 2026)](https://wasmcloud.com/docs/migration/) · [Q2 2026 Roadmap Recap (Apr 15, 2026)](https://wasmcloud.com/blog/2026-04-15-q2-2026-roadmap-recap/) · [wasmCloud 2.2.0 (`wasi:tls`, May 21, 2026)](https://wasmcloud.com/blog/wasmcloud-2-2-0-release/) · [wasmCloud 2.9 (`wasmcloud:nats`, Sep 8, 2026)](https://wasmcloud.com/blog/wasmcloud-2-9-release/) · [wasmCloud 2.14.1 Security Release (Dec 28, 2026)](https://wasmcloud.com/blog/wasmcloud-2-14-1-release/)
- wasmCloud v1 NATS lattice & CNCF governance: [wasmCloud v1 NATS Docs](https://wasmcloud.com/docs/v1/ecosystem/nats/) · [CNCF Incubator Announcement (Nov 12, 2024)](https://www.cncf.io/blog/2024/11/12/cncf-welcomes-wasmcloud-to-the-cncf-incubator/)
