# `ngtcp2` v1.22–v1.26 & `nghttp3` v1.14–v1.20 (Dec 2026): Sans-I/O C11 QUIC/HTTP/3, QPACK Header Accordions Enforcement, `quictls` Deprecation, `X25519MLKEM768` & QMux Readiness

- **Slug:** `ngtcp2-122-to-126-and-nghttp3-114-to-120-dec-2026-sans-io-c-quic-qpack-header-accordions-enforcement-quictls-deprecation-x25519mlkem768-and-qmux-vs-quinn-quiche-and-h3-2026`
- **Category:** `decentralization-and-protocols`
- **Lane:** `research-library-lane2`
- **Status:** `completed`
- **Last Researched:** `2026-12-29`
- **Next Refresh:** `2027-03-29`
- **Tracking:** `Refs #20785`
- **Related Catalog Articles:**
  - [Hyperium `h3` (2025–2026): Rust HTTP/3, QPACK Header Accordions DoS & WebTransport Gaps](./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md)
  - [Cloudflare `quiche` 0.26–0.30.2: BoringSSL PQ, Zero-Copy Datagrams & FFI Hardening](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [`quinn-rs` (`quinn-proto`) QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [AWS `s2n-quic` 1.93: Rust QUIC, Kani Formal Verification & Dec 2026 DoS Advisories](./aws-s2n-quic-193-2025-2026-rust-quic-kani-formal-verification-and-dec-2026-dos-advisories-2026.md)
  - [Mozilla `neqo` 0.20–0.37: Sans-I/O Rust QUIC/HTTP/3, NSS & `RESET_STREAM_AT`](./mozilla-neqo-020-to-037-2025-2026-sans-io-rust-quic-http3-nss-reset-stream-at-and-nesquic-qlog-overhead-vs-noq-quinn-quiche-and-s2n-quic-2026.md)
  - [`msquic` v2.5–v2.6: Cross-Platform C QUIC, Windows Kernel & DPDK](./msquic-v25-to-v26-2025-2026-cross-platform-c-quic-windows-kernel-smb-over-quic-and-noms-2026-dpdk-2026.md)
  - [HTTP/3 MASQUE, Cloudflare Privacy Proxy Mesh & Envoy Hardening (Late 2026)](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)

## 1. Executive Summary

**`ngtcp2`** (IETF QUIC, RFC 9000/9001/9002) and **`nghttp3`** (HTTP/3 & QPACK, RFC 9114/9204/9218), both MIT-licensed C11 libraries authored by Tatsuhiro Tsujikawa (`tatsuhiro-t`, creator of `nghttp2`), form the dominant **sans-I/O, crypto-pluggable C/C++ HTTP/3 stack** in production today. Notably, `curl` treats `ngtcp2 + nghttp3` as its **primary supported HTTP/3 backend** (while keeping Cloudflare `quiche` experimental), and `curl 8.21.0` (June 2026) shipped HTTP/3 proxy `CONNECT` and **MASQUE `CONNECT-UDP`** on top of `ngtcp2`.

Between December 2025 and December 2026 (`ngtcp2` `v1.19.0` → **`v1.26.0`** on Nov 2, 2026; `nghttp3` `v1.14.0` → **`v1.20.0`** on Dec 20, 2026), three major developments reshaped the stack:

1. **Closing the QPACK "Header Accordions" Gap (`nghttp3 v1.20.0`, Dec 20, 2026):** After FoxIO's October 2026 "Header Accordions" disclosure highlighted that `nghttp3 v1.14.0` (`#445`, Dec 2025) treated `max_field_section_size` as signaling-only, `nghttp3 v1.20.0` reversed course and **enforced `max_field_section_size` directly inside the library (`#577`)**, charged the **glitch rate limiter** on violations (`#597`), capped unacked QPACK encoder/decoder stream lengths (`#582`, `#584`, `#627`), capped streams created by `PRIORITY_UPDATE` (`#586`), and fixed a 32-bit QPACK table index overflow (`#583`).
2. **Post-`quictls` Crypto Transition & Post-Quantum Key Exchange (`ngtcp2 v1.22.0`–`v1.26.0`):** `ngtcp2 v1.22.0` formally **deprecated `quictls` (`#2033`)** in favor of native OpenSSL `4.0.x` (`ngtcp2_crypto_ossl`), `aws-lc v5.4.0`, BoringSSL, LibreSSL `v4.4.0` (with **`X25519MLKEM768`** enabled in `#2162`), wolfSSL `5.9.2`, and `picotls`, while patching **CVE-2026-40170** (`v1.22.1`, Apr 2026) and zeroing secrets via `ngtcp2_secure_clear` (`#2144`, `#2145`).
3. **Transport Hardening & IETF QMux Readiness:** `nghttp3 v1.19.0` (`#546`) extended minimum unsent bytes in anticipation of **IETF QMux** (HTTP/3-like framing over non-QUIC/TLS transports), while `ngtcp2 v1.26.0` tightened path validation, DCID retirement, BBR/CUBIC congestion control, and Linux UDP **GSO** packet aggregation (`#2068`, `#2270`).

For `developing-today/code`, our Rust services (**`id`**, **`Launchpad`**, **`Super`**, **`Fleet`**) should remain on native Rust QUIC (`quinn-proto` via Iroh, `cloudflare/quiche` for edge proxies), **not** wrap C `ngtcp2` via FFI—but `nghttp3 v1.20.0`'s glitch-counter and QPACK budget design is a direct blueprint for hardening our Rust HTTP/3 surfaces (especially while `hyperium/h3` lags on default `max_field_section_size` enforcement), and `ngtcp2`-backed `curl 8.21+` is our go-to CLI interop oracle for testing MASQUE `CONNECT-UDP` and HTTP/3 endpoints.

## 2. Architecture & Design Philosophy

Both libraries strictly separate protocol state machines from OS I/O and cryptography:

- **Pure Sans-I/O C11 Core:** Neither `ngtcp2` nor `nghttp3` opens sockets, runs an event loop, or allocates threads. Callers feed raw UDP datagrams into `ngtcp2_conn_read_pkt` and drain outbound packets via `ngtcp2_conn_writev_stream` / `ngtcp2_conn_write_aggregate_pkt2` (designed for Linux UDP GSO batching). `nghttp3` consumes QUIC stream bytes and emits HTTP/3 frames + QPACK instructions via callbacks (`nghttp3_callbacks`).
- **Pluggable TLS 1.3 Crypto Backends (`ngtcp2_crypto_*`):** Unlike `quiche` (tightly coupled to BoringSSL) or `neqo` (NSS), `ngtcp2` ships thin crypto helper libraries (`ngtcp2_crypto_ossl`, `ngtcp2_crypto_boringssl`, `ngtcp2_crypto_wolfssl`, `ngtcp2_crypto_picotls`, `ngtcp2_crypto_gnutls`, and `--disable-crypto` in `v1.24.0` `#2206` for custom adapters). `v1.22.0` deprecated the legacy `quictls` OpenSSL fork (`#2033`) now that OpenSSL `3.5+`/`4.0` exposes native QUIC TLS APIs.
- **Explicit Glitch Rate Limiter (`ngtcp2_ratelim` / `nghttp3` glitch counter):** Introduced in `nghttp3 v1.12.0` (`#389`) and expanded across `v1.20.0` (`#587`, `#595`, `#597`, `#598`, `#599`, `#604`), a token-bucket glitch counter tracks protocol-legal but suspiciously wasteful peer behavior (empty unidirectional streams, repeated `GOAWAY`/`MAX_PUSH_ID`, `ORIGIN` frame floods, rejected streams, removed headers, exceeded `max_field_section_size`) and terminates abusive connections before CPU/memory exhaustion.
- **Build & Memory Hygiene:** Core libraries remain pure C11 (zero C++ required for lib-only builds per `nghttp3 #387`), while examples/simulators modernized to C++23 (`std::expected`, `std::print` in `ngtcp2 v1.22.0` `#2072`). `ngtcp2 v1.23.0` added `ngtcp2_secure_clear` (`#2144`, `#2145`) to scrub cryptographic key material before `free()`.

## 3. 2025–2026 Release Evolution (`ngtcp2` & `nghttp3`)

| Release                          | Date                  | Key Changes (Verified from GitHub Releases)                                                                                                                                                                                                                                                                                                                                                        |
| -------------------------------- | --------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`nghttp3 v1.14.0`**            | Dec 23, 2025          | Clarified `max_field_section_size` as signaling-only (`#445`); fixed `ENABLE_CONNECT_PROTOCOL` handling (`#440`); ARM64 Ubuntu CI (`#415`); UB-safe frame union rework (`#427`).                                                                                                                                                                                                                   |
| **`ngtcp2 v1.22.0` / `v1.22.1`** | Mar 29 / Apr 16, 2026 | Deprecated `quictls` (`#2033`); Docker switched to `aws-lc` (`#2058`); Handshake packet padding for coalesced 1-RTT GSO (`#2068`); TLS handshake continuation API (`#2104`); **`v1.22.1` patched CVE-2026-40170**.                                                                                                                                                                                 |
| **`ngtcp2 v1.23.0`–`v1.25.0`**   | May–Jul 2026          | `ngtcp2_secure_clear` (`#2144`, `#2145`); LibreSSL `X25519MLKEM768` PQ key exchange (`#2162`); absolute `CRYPTO` offset cap (`#2182`) & `64 KiB` Initial `CRYPTO` cap (`#2245`); OpenSSL `4.0.1`, `aws-lc v5.4.0`, wolfSSL `5.9.2`; BBR spurious-loss & window-filter rewrite (`#2216`, `#2232`).                                                                                                  |
| **`ngtcp2 v1.26.0`**             | Nov 2, 2026           | UDP GSO pseudocode/docs (`#2270`); CUBIC CWND & undo fixes (`#2287`, `#2375`); `NEW_CONNECTION_ID` validation rework (`#2294`); strict DCID retirement guards (`#2286`, `#2366`, `#2369`, `#2371`); reset max UDP payload on peer IP change (`#2323`); path-validation timeout & `PATH_RESPONSE` PTO fixes (`#2343`–`#2345`, `#2374`); 32-bit long-header length check (`#2280`).                  |
| **`nghttp3 v1.19.0`**            | Nov 2, 2026           | Extended minimum unsent bytes in anticipation of **QMux** (`#546`); ported `ngtcp2_ratelim` (`#563`); early priority-field buffer cap (`#565`); ASAN fuzzer fixes (`#552`).                                                                                                                                                                                                                        |
| **`nghttp3 v1.20.0`**            | Dec 20, 2026          | **Enforced `max_field_section_size` (`#577`) + glitch counter (`#597`)**; capped unacked QPACK encoder & decoder stream lengths (`#582`, `#584`, `#627`); capped `PRIORITY_UPDATE`-created streams (`#586`); fixed 32-bit QPACK index overflow (`#583`); `204` response for `CONNECT` tunnels (`#617`); fixed incremental stream starvation (`#630`); cancelled QPACK stream ID tracking (`#632`). |

## 4. Security Analysis: QPACK "Header Accordions" & Failure Modes

### The Oct 2026 FoxIO "Header Accordions" Class of Bugs

In October 2026, FoxIO published _Header Accordions: QPACK Amplification Attacks Against HTTP/3 Servers_, demonstrating how compact RFC 9204 QPACK `HEADERS` frames can expand into hundreds of thousands of decoded header objects in memory before application middleware executes. Common root causes included capping only compressed wire bytes, checking limits _after_ decoding, defaulting limits to unlimited, or advertising `SETTINGS_MAX_FIELD_SECTION_SIZE` without enforcing it.

- **Ecosystem Patch Status (Oct–Dec 2026):**
  - `quic-go`: Patched `CVE-2025-64702` in `0.57.0` (trailers fixed in `0.59.1`).
  - Cloudflare `quiche`: Patched `CVE-2026-12523` in `0.29.3`.
  - `lsquic`: Patched in `4.9.0` (OpenLiteSpeed `1.9.2+`).
  - Wireshark: Patched `CVE-2025-13945` in `4.6.2` / `4.4.12`.
  - Netty (`io.netty:netty-codec-http3 4.2.0`): Separate QPACK state-retention DoS (`GHSA-495p-pchh-r4mc`, Sep 2026) when clients withhold acknowledgments.
  - **`nghttp3`**: Initially documented `max_field_section_size` as signaling-only (`v1.14.0`, Dec 2025), leaving enforcement to callers; **`v1.20.0` (Dec 20, 2026)** closed the gap natively via `#577`, `#582`, `#584`, `#597`, and `#627`.
  - **Still exposed by default (as of Oct 20, 2026):** `hyperium/h3` (Rust — requires explicit `max_field_section_size` configuration by the caller), `Bun 1.4.3`, and `aioquic` / `mitmproxy`.

### Additional Transport & FFI Failure Modes

1. **Unbounded QPACK Stream State:** Without capping unacknowledged encoder/decoder stream bytes (`#582`, `#584`, `#627`) and tracking cancelled blocked streams (`#593`, `#632`), a malicious peer can stall dynamic-table eviction and pin per-stream memory indefinitely.
2. **Path Migration & DCID Exhaustion:** Subtle RFC 9000 edge cases—retiring a still-active fallback DCID (`#2286`, `#2366`), forgetting to reset path MTU when a peer's IP changes (`#2323`), or dropping `PATH_RESPONSE` when DCID/credit is exhausted (`#2374`)—cause silent stalls during mobile Wi-Fi/cellular handoffs.
3. **32-Bit & C Memory Safety Surface:** Even with continuous OSS-Fuzz/ASAN fuzzing and C11 discipline, `ngtcp2`/`nghttp3` remain C libraries; `v1.20.0` fixed pointer arithmetic in `nghttp3_buf` (`#611`), memory leaks on direct QPACK API usage (`#608`, `#610`), and 32-bit QPACK index overflow (`#583`), while `ngtcp2 v1.22.1` fixed `CVE-2026-40170`.

## 5. Comparison vs. Rust & C QUIC/HTTP/3 Stacks (Late 2026)

| Stack                                       | Language & License    | Architecture                     | Crypto Backend                                                          | HTTP/3 & QPACK DoS Hardening                                                               | Primary Production Role                                       |
| ------------------------------------------- | --------------------- | -------------------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------- |
| **`ngtcp2` `1.26` + `nghttp3` `1.20`**      | C11 (MIT)             | Pure sans-I/O                    | Pluggable (OpenSSL 4, AWS-LC, BoringSSL, LibreSSL PQ, wolfSSL, picotls) | Native `max_field_section_size` (`#577`) + glitch counter + enc/dec stream caps (Dec 2026) | `curl` primary H3 + MASQUE, HAProxy, NGINX/Apache `mod_http3` |
| **`quinn` (`quinn-proto`) + `hyperium/h3`** | Rust (MIT/Apache-2.0) | Sans-I/O `quinn-proto` + Tokio   | `rustls` (`aws-lc-rs` / `ring`)                                         | `h3` requires manual `max_field_section_size` tuning; lacks `nghttp3`-grade glitch limiter | **Iroh**, **`id`**, Rust async services                       |
| **Cloudflare `quiche` `0.30.x`**            | Rust + C FFI (BSD-2)  | Sans-I/O                         | BoringSSL (PQ `X25519MLKEM768`)                                         | Patched `CVE-2026-12523` (`0.29.3`)                                                        | Cloudflare edge, `tokio-quiche`, Pingora                      |
| **AWS `s2n-quic` `1.93`**                   | Rust (Apache-2.0)     | Tokio / Kani-verified            | `s2n-tls` / `rustls`                                                    | Separate H3 layer; strong transport formal verification                                    | AWS services, formal-verification reference                   |
| **Mozilla `neqo` `0.37`**                   | Rust (MIT/Apache-2.0) | Sans-I/O                         | NSS                                                                     | Integrated H3 + `RESET_STREAM_AT`                                                          | Firefox browser client                                        |
| **`msquic` `v2.6`**                         | C (MIT)               | I/O-integrated (epoll/IOCP/DPDK) | Schannel / OpenSSL                                                      | Transport only (no built-in H3)                                                            | Windows kernel SMB-over-QUIC, .NET                            |

## 6. Cross-Platform, Wasm & Android Implications

- **Android & Embedded Linux:** `ngtcp2 + nghttp3` compiles cleanly for `arm64-v8a` and 32-bit targets (with `v1.26.0` `#2280`/`#2330` and `nghttp3 v1.20.0` `#583` specifically hardening 32-bit bounds), making it attractive for C/C++ mobile engines or `libcurl`-based Android clients—though our Android `id` apps already ship Rust/Iroh (`quinn`).
- **WebAssembly:** Not applicable inside browser Wasm (browsers do not expose raw UDP sockets; browser apps use WebTransport / Fetch over browser-managed HTTP/3). In WASI-preview2/native sandboxes, Rust `quinn-proto` avoids C/OpenSSL cross-compilation friction.
- **Linux Performance:** `ngtcp2 v1.26.0` pairs cleanly with Linux UDP GSO (`UDP_SEGMENT`) and Handshake+1-RTT packet coalescing (`#2068`, `#2270`), matching `quinn` and `quiche` on modern Linux kernels while avoiding `quictls` fork maintenance.

## 7. Concrete Relevance to `developing-today/code` (`id`, `Launchpad`, `Super`, `Fleet`, Cloudflare)

1. **Keep Rust Native (`quinn-proto` / `quiche`), Port `nghttp3 v1.20.0`'s Defense-in-Depth:** Do **not** add C `ngtcp2`/`nghttp3` FFI dependencies to `id` or `Fleet`. Instead, audit every Rust HTTP/3 server (`hyperium/h3`, `wtransport`, `tokio-quiche`) in `id`, `Launchpad`, and `Super` to ensure:
   - Explicit `max_field_section_size` enforcement (never relying on `h3` defaults).
   - Bounded QPACK encoder/decoder unacked stream state and stream-creation caps (mirroring `nghttp3 v1.20.0` `#577`, `#582`, `#584`, `#586`, `#597`).
2. **Interop & MASQUE Testing Oracle:** Use `curl >= 8.21.0` built against `ngtcp2 >= 1.26.0` + `nghttp3 >= 1.20.0` (with `aws-lc` or OpenSSL 4.0) in Nix devshells and CI to test Cloudflare edge HTTP/3, MASQUE `CONNECT-UDP`, and `X25519MLKEM768` post-quantum handshakes against our Rust endpoints.
3. **Track IETF QMux (`nghttp3 v1.19.0` `#546`):** As QMux matures for carrying HTTP/3-style multiplexed streams over TCP/TLS fallback paths, watch how `nghttp3` abstracts stream buffering—useful if `id` or `Super` ever needs a unified HTTP/3-over-QUIC and HTTP/3-over-TLS fallback framing layer behind restrictive corporate firewalls.

## 8. Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts:** All `ngtcp2` (`v1.18.0`–`v1.26.0`) and `nghttp3` (`v1.12.0`–`v1.20.0`) release dates, PR numbers (`#577`, `#582`, `#583`, `#584`, `#586`, `#597`, `#617`, `#627`, `#630`, `#546`, `#2033`, `#2144`, `#2162`, `#2270`), `CVE-2026-40170`, and FoxIO's Oct 2026 QPACK Header Accordions advisories (`CVE-2025-64702`, `CVE-2026-12523`, `CVE-2025-13945`, `GHSA-495p-pchh-r4mc`) are verified directly from GitHub release notes and FoxIO/Safeguard security reports.
- **Third-Party / Community Claims:** `curl`'s designation of `ngtcp2` as its supported HTTP/3 backend vs. `quiche` as experimental and `curl 8.21.0`'s MASQUE `CONNECT-UDP` milestone are verified from the October 2026 `curl` release history summary.
- **Speculation / Forward-Looking:** IETF QMux wire-level adoption across proxies and whether `hyperium/h3` will ship a `nghttp3 v1.20.0`-equivalent glitch rate limiter by default remain open questions for 2027.

## 9. Primary Sources

- [`ngtcp2/ngtcp2` GitHub Releases (`v1.18.0`–`v1.26.0`, Nov 2, 2026)](https://github.com/ngtcp2/ngtcp2/releases)
- [`ngtcp2/nghttp3` GitHub Releases (`v1.12.0`–`v1.20.0`, Dec 20, 2026)](https://github.com/ngtcp2/nghttp3/releases)
- [FoxIO — _Header Accordions: QPACK Amplification Attacks Against HTTP/3 Servers_ (Oct 20, 2026)](https://foxio.io/blog/header-accordions-qpack-amplification-attacks-against-http-3-servers)
- [Safeguard — _QPACK Amplification: HTTP/3 Server Memory Attacks and Patches_ (Oct 22, 2026)](https://safeguard.sh/resources/blog/qpack-amplification-http3-servers)
- [Safeguard — _curl Release History: HTTP/3 (`ngtcp2`) & `curl 8.21.0` MASQUE `CONNECT-UDP`_ (Oct 25, 2026)](https://safeguard.sh/resources/blog/curl-release-history-from-httpget-to-curl-8-protocols-tls-backends-and-the-security-process)
