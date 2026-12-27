# Cloudflare Pingora `0.6.0`–`0.9.1` (2025–2026): Rust Programmable Proxy Runtime, Tokio `1.54+` Panic Fix, HTTP Smuggling CVEs, DCZ Caching, `rustls` mTLS, and Release-Cadence Trade-Offs for `fleet` and `launchpad`

- **Catalog Lane**: `languages-apps-runtimes` (Research Library Lane 3)
- **Last Verified**: 2026-12-27
- **Primary Upstream Release Floor**: `cloudflare/pingora` **`0.9.1`** (November 2, 2026; mandatory floor when pairing with `tokio >= 1.54` and to clear `CVE-2026-105298` / `CVE-2026-2833`)
- **Primary Sources**:
  - [`cloudflare/pingora` GitHub Releases (`0.6.0` – `0.9.1`)](https://github.com/cloudflare/pingora/releases)
  - [Zentinel: Three HTTP Smuggling CVEs in Pingora and Upgrade Response (Mar / Oct 2026)](https://zentinelproxy.io/blog/pingora-cve-response/)
  - [Feedly Cloudflare CVE Tracker (`CVE-2026-2833`, `CVE-2026-105298`)](https://feedly.com/cve/vendors/cloudflare)
  - [`GHSA-393W-9X6H-8GC7` (Pingora MadeYouReset HTTP/2 Advisory)](https://www.ox.security/ox-radar/cve/GHSA-393W-9X6H-8GC7/)
  - [Pingora Open-Source Lore & Architectural Timeline (Factory Wiki)](https://factory.com/open-source-wikis/pingora?page=lore.md)
- **Related Catalog Notes**:
  - [Tokio 1.48 to 1.55.0 (2025–2026): `LocalRuntime`, `wasm32-wasip2`, `io_uring`, LIFO Revert, Waker Panic Hardening, and LTS Policy](./tokio-148-to-1550-2025-2026-localruntime-wasm32-wasip2-io-uring-lifo-revert-waker-panic-hardening-and-lts-policy-for-id-and-fleet-2026.md)
  - [Rust Completion I/O (2026): `compio`, `monoio`, `tokio-uring`, Thread-per-Core Tail Latency, and HTTP Arena Trade-Offs](./rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md)
  - [`cloudflare/workers-rs` 0.8–0.9 and `wasm-bindgen` (2026): Panic Recovery and `workerd` ABI](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)
  - [Deno 2.0–2.9 & Oct 2026 Cloudflare Acquisition (`celld`, Self-Hosted `workerd` Sunset, JSR)](./deno-20-to-29-and-oct-2026-cloudflare-acquisition-celld-self-hosted-workerd-runtime-sunset-jsr-migration-and-vs-bun-14-nodejs-for-launchpad-id-and-fleet-2026.md)
  - [`cargo-deny` 0.21–0.22.3 and `cargo-vet` (2026): Rust Supply-Chain Waivers, Feed Lag, and Safe I/O Limits](./cargo-deny-021-to-0223-and-cargo-vet-2026-rust-supply-chain-expiry-waivers-audit-feed-lag-and-safe-io-limits-2026.md)
  - [`tikv-jemallocator` 0.8 (`jemalloc` 5.4.0) & `mimalloc` v3 Allocator API Audit](./tikv-jemallocator-08-jemalloc-540-dec-2026-and-rustfs-mimalloc-v3-allocator-api-audit-2026.md)

---

## 1. Executive Summary

**Cloudflare Pingora** (`0.6.0` → `0.9.1`, Apache-2.0) is Cloudflare's production Rust programmable proxy framework, engineered to replace NGINX with a memory-safe, work-stealing **Tokio**-based L4/L7 proxy supporting HTTP/1.1, HTTP/2, mTLS (`boring-rs` / `rustls` / OpenSSL), graceful binary upgrades, and an alpha HTTP caching layer. Between late 2025 and November 2026, Pingora underwent substantial security and modularity hardening:

- **`0.9.1` (Nov 2, 2026)** fixed an immediate connection-level panic introduced when pairing Pingora with **`tokio >= 1.54`** (which rejects zero-capacity buffered readers, `#1059`).
- **`0.8.0` (Mar 2, 2026)** and **`0.9.0` (late 2026)** patched high-severity HTTP request smuggling and header-mismatch vulnerabilities (**`CVE-2026-2833`**, **`CVE-2026-105298`**, plus **`GHSA-393W-9X6H-8GC7`** in `0.6.0`), removed `CacheKey::default` to eliminate multi-tenant cache poisoning, disabled `CONNECT` proxying by default, bounded default HTTP/2 server limits, stripped hop-by-hop headers by default, and removed `DerefMut` from `RequestHeader`/`ResponseHeader`.
- **Modularity & Caching**: `pingora-prometheus` was split out of `pingora-core` as an optional crate; `tracing` became optional in `pingora-cache`; `pingora-cache` (still marked **alpha**) added **DCZ (Dictionary-Compressed Zstandard)** + `Vary: Available-Dictionary` and `ForceExpiredServeStale`; and MSRV moved to **Rust `1.85`** (`1.88` for `pingora-foundations`).

For **`developing-today/code`** (`fleet`, `id`, and `launchpad`), Pingora `0.9.1+` is a strong fit **only** when we need a custom programmable Rust edge/ingress gateway (e.g., AuthZ/ReBAC PEP hooks, custom mTLS peer routing, or specialized cache-key policies) on Linux/Talos Kubernetes—not as a replacement for standard Envoy/Gateway API or Cloudflare Workers. Any Pingora-based service must treat **`0.9.1` as a hard minimum floor**, wire `cargo-deny` + fast patch-day upgrades (mirroring downstream proxy Zentinel's <24h CVE response discipline), and avoid relying on `pingora-cache` alpha internals without explicit `cache_key_callback` isolation.

---

## 2. Release & Security Timeline (`0.6.0` – `0.9.1`)

| Release     | Date         | Headline Runtime & API Changes                                                                                                                                                                                                                                                                                                                                                                                   | Security / Breaking Impacts                                                                                                                                                                                                                                                                                                                                                                               |
| :---------- | :----------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.6.0`** | 2025         | HTTP/2 reset-flood hardening and cache lock improvements.                                                                                                                                                                                                                                                                                                                                                        | Mandatory floor (`>= 0.6.0`) for **`GHSA-393W-9X6H-8GC7`** (HTTP/2 "MadeYouReset" mitigation).                                                                                                                                                                                                                                                                                                            |
| **`0.7.0`** | Jan 30, 2026 | **Virtual L4 stream abstraction** & Custom HTTP session for encapsulated protocols; `ConnectionFilter` early TCP filter trait; `rustls` `verify_cert`/`verify_hostname` + `SSLKEYLOGFILE`; `HttpProxy::new_mtls`; body-bytes tracking across H1/H2.                                                                                                                                                              | Removed `atty` dependency (RUSTSEC).                                                                                                                                                                                                                                                                                                                                                                      |
| **`0.8.0`** | Mar 2, 2026  | **Service dependency DAG** (ordered service startup instead of unconditional parallel start); proxy service builder; `pipe_subrequest`; client cert verification in mTLS; `tweak_new_upstream_tcp_connection` hook; configurable upstream retry caps & TCP user timeout; Ketama persistence fix.                                                                                                                 | **Fixed 3 HTTP smuggling CVEs** (disclosed Mar 4, 2026), including **`CVE-2026-2833`** (CVSS `9.3`, CWE-444: HTTP/1.0 `Transfer-Encoding: chunked` & HTTP/1.1 connection upgrades). **Removed `CacheKey::default`** (prevents cross-tenant cache poisoning) and **disabled `CONNECT` proxying by default**.                                                                                               |
| **`0.9.0`** | Late 2026    | **MSRV `1.85`** (`1.88` for `pingora-foundations`); upgraded to **`boring-rs 5.x`**; split Prometheus into optional **`pingora-prometheus`** crate; made `tracing` optional in `pingora-cache`; upstream module system; keepalive-pool connection age callbacks; **DCZ dictionary compression** (`Vary: Available-Dictionary`), `ForceExpiredServeStale`, bounded cache-lock retries in `pingora-cache` (alpha). | **Fixed `CVE-2026-105298`** (CVSS `6.3`: HTTP/2 `Host` vs. `:authority` mismatch). **Bounded default HTTP/2 server limits** (memory exhaustion mitigation); stripped hop-by-hop & `Connection`-nominated headers by default; removed `DerefMut` on `RequestHeader`/`ResponseHeader`; removed `async_write_vec` in favor of `tokio::io::AsyncWriteExt::write_all_buf`; removed `CacheKey` namespace param. |
| **`0.9.1`** | Nov 2, 2026  | Patch release fixing `tokio >= 1.54` compatibility and `docs.rs` build failure.                                                                                                                                                                                                                                                                                                                                  | **Fixes panic on every accepted and outgoing connection with `tokio >= 1.54`** (`#1059`, zero-capacity buffered reader rejection).                                                                                                                                                                                                                                                                        |

---

## 3. Architecture, TLS Pluralism & Runtime Trade-Offs

### 3.1 Multi-Threaded Tokio Proxy Core vs. Thread-per-Core Runtimes

Pingora intentionally runs on **work-stealing Tokio** rather than a thread-per-core `io_uring` model (`compio`/`monoio`), prioritizing balanced CPU utilization across heterogeneous long-lived TLS/HTTP/2 streams and ecosystem compatibility.

- **Tokio coupling hazard**: The `0.9.1` `#1059` bug proves that Pingora's internal buffering assumptions can break hard across minor Tokio upgrades (`tokio 1.54+` rejecting zero-capacity buffered readers). Pin `Cargo.lock` tightly and run integration smoke tests on every Tokio bump.
- **Allocator pairing**: Like other high-concurrency Rust proxies, Pingora benefits from pairing with **`tikv-jemallocator` / `jemalloc 5.4.0`** or **`mimalloc v3`** under Linux musl/glibc to avoid arena fragmentation under high connection churn.

### 3.2 TLS Pluralism (`boring-rs 5.x` vs. `rustls`) & Zero-Dependency Slimming

- **TLS backends**: Pingora supports `boring-rs` (upgraded to **`5.x`** in `0.9.0`, matching Cloudflare's production BoringSSL stack) as well as **`rustls`** (which gained `verify_cert`, `verify_hostname`, `SSLKEYLOGFILE`, and `HttpProxy::new_mtls` across `0.7.0`–`0.8.0`). For pure-Rust Nix/cross-compile builds on `fleet`, `rustls` avoids BoringSSL's C++/CMake/Perl build chain while still supporting mTLS.
- **Dependency hygiene (`0.9.0`)**: Extracting `pingora-prometheus` out of `pingora-core` and making `tracing` optional in `pingora-cache` directly reduces compile times and transitive CVE surface for lean services.

### 3.3 Security Hardening Lessons from the 2026 CVE Wave

Pingora's 2026 advisories highlight classic L7 proxy parser traps that any custom Rust proxy must guard against:

1. **`CVE-2026-2833` (CVSS `9.3`, fixed `0.8.0`)**: Accepting `Transfer-Encoding: chunked` on HTTP/1.0 requests and inconsistent HTTP/1.1 connection upgrade parsing enabled request smuggling between Pingora and upstream servers.
2. **`CVE-2026-105298` (CVSS `6.3`, fixed `0.9.0`)**: Accepting HTTP/2 requests where `Host` disagreed with `:authority` allowed filters, cache keys, and logs reading one header to diverge from upstreams reading the other.
3. **Multi-tenant cache-key footgun (fixed `0.8.0`)**: Removing `CacheKey::default` forces every caching proxy to explicitly include host/tenant/scheme dimensions in `cache_key_callback`.
4. **Header invariant protection (`0.9.0`)**: Removing `DerefMut` from `RequestHeader`/`ResponseHeader` prevents user filter code from mutating raw header maps in ways that break wire serialization or security invariants.

### 3.4 Upstream Cadence & Downstream Fork Reality

As documented by downstream proxy **Zentinel** (`zentinelproxy.io`, Oct 2026), Cloudflare's public Pingora release cadence has historically ranged from **6 to 12 months** (with out-of-band security bumps like `0.7.0` → `0.8.0`), and Zentinel ultimately chose to maintain a thin published fork (`zentinel-pingora-*`) for three small feature patches while tracking every upstream security release within 24 hours. Treat Pingora as a **high-leverage library whose upstream prioritizes Cloudflare's internal needs**, not a community-governed general-purpose ingress controller.

---

## 4. Comparison: Pingora `0.9.1` vs. Envoy vs. `hyper` / `axum`

| Dimension            | Pingora `0.9.1` (Apache-2.0)                                          | Envoy (CNCF / C++)                                | `hyper` 1.x / `axum` (MIT)                             |
| :------------------- | :-------------------------------------------------------------------- | :------------------------------------------------ | :----------------------------------------------------- |
| **Primary Role**     | Programmable Rust L4/L7 reverse proxy framework                       | Turnkey K8s Gateway API / service-mesh data plane | General-purpose Rust HTTP server/client library        |
| **HTTP/3 / QUIC**    | Limited / external (`quiche` ecosystem); core focus is H1/H2          | Production H1/H2/H3 + MASQUE                      | H1/H2 (`h3` separate)                                  |
| **TLS Backends**     | `boring-rs 5.x`, `rustls` (mTLS), OpenSSL                             | BoringSSL (built-in)                              | `rustls` / `native-tls`                                |
| **Built-In Caching** | `pingora-cache` (alpha; DCZ, lock coalescing, stale-while-revalidate) | Basic HTTP cache filter                           | None (BYO)                                             |
| **Operational Fit**  | Custom Rust edge/gateway binaries with Rust AuthZ/routing logic       | Standard Talos K8s ingress & Gateway API routing  | Application APIs (`id`, `fleet`, `launchpad` backends) |

---

## 5. Concrete Relevance to `fleet`, `id`, and `launchpad`

1. **Keep Envoy / Cloudflare Edge for Standard Ingress; Reserve Pingora `0.9.1+` for Custom Rust Gateways**:
   - Do not rebuild Kubernetes Gateway API or generic TLS termination in Pingora when Envoy or Cloudflare's managed edge already handles it with zero maintenance burden.
   - Use Pingora `0.9.1+` (with `rustls` mTLS and `pingora-prometheus` opted in only if needed) if `fleet` or `launchpad` needs a dedicated, low-memory Rust programmable proxy—for example, embedding a **SpiceDB/OpenFGA/AuthZEN PEP** or custom **DCZ / R2 origin-shield caching** directly in the request path.
2. **Mandatory Guardrails if Adopted**:
   - Pin **`pingora >= 0.9.1`** (mandatory for `tokio >= 1.54` compatibility and `CVE-2026-105298` / `CVE-2026-2833`).
   - Enforce `cargo-deny` + Renovate/Dependabot fast-track rules on `pingora-*` crates and always implement explicit multi-tenant `cache_key_callback` (including scheme + authority + tenant ID).
   - Keep `CONNECT` disabled (default in `0.8.0+`) and retain bounded HTTP/2 server limits (default in `0.9.0+`).
