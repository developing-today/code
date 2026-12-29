# IETF Happy Eyeballs v3 (`draft-ietf-happy-happyeyeballs-v3-06`) & `RFC 9460` `SVCB`/`HTTPS`: QUIC/HTTP/3/ECH Connection Racing, `getaddrinfo()` Limits, and `hickory-dns` for `id`, `fleet`, and Cloudflare

- **Status:** Active research synthesis (`research-library-lane2-b148-v1`)
- **Lane:** Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Last Researched:** 2026-12-28
- **Next Refresh:** 2027-03-28
- **Tracking:** `Refs #20785`
- **Relevance:** High — `id` (Android/desktop/WebAssembly clients racing HTTP/3, ECH, and dual-stack IPv6/IPv4 to Cloudflare & Iroh relays), `fleet` (edge proxies & Rust HTTP/3 clients), and `launchpad`.

## 1. Executive Summary

Legacy dual-stack connection racing (`RFC 6555` Happy Eyeballs v1, 2012; `RFC 8305` Happy Eyeballs v2, 2017) only addressed **IPv6 vs. IPv4 TCP** fallback. It predated practical **QUIC / HTTP/3** deployment, **TLS Encrypted Client Hello (`ECH`, `RFC 9849`)**, and **DNS Service Binding (`SVCB`/`HTTPS`, `RFC 9460`)**—leaving modern clients to either miss HTTP/3 on cold visits (waiting for an `Alt-Svc` header) or leak SNI by racing handshakes before `ech` parameters arrive.

Across 2025–2026, the IETF **HAPPY Working Group** has advanced **Happy Eyeballs Version 3** (`draft-ietf-happy-happyeyeballs-v3-00` in Apr 2025 through **`-06` on Nov 26, 2026**, updated Dec 4, 2026; authors Tommy Pauly, David Schinazi, Kenichi Ishibashi, and Nidhi Jaju) to standardize concurrent multi-protocol, multi-address connection establishment ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-happy-happyeyeballs-v3/); [Draft History](https://datatracker.ietf.org/doc/draft-ietf-happy-happyeyeballs-v3/history/)).

Key 2025–2026 developments verified from primary sources:

- **`HTTPS` (Type 65) DNS volume hit 7% of `1.1.1.1` traffic:** Cloudflare Radar measured `HTTPS` as the **third most requested DNS record type** (7.0%) in the week ending Sep 6, 2026, trailing only `A` (65.5%) and `AAAA` (20.4%) ([DNS Check, Sep 2026](https://www.dnscheck.co/blog/dns-monitoring/2026/09/06/https-and-svcb-record-monitoring.html)).
- **Tighter Resolution Delay (`25 ms`) & strict ECH pending rules in `-06`:** While `-03` (Mar 2026) recommended a `50 ms` Resolution Delay waiting for `AAAA`/`SVCB` after `A` arrives, **`-06` (Nov 2026) tightens the recommended Resolution Delay to `25 ms`** and defines a 3-part rule specifying exactly when clients **MUST pend** handshakes waiting for security-critical `SVCB` parameters like `ech` ([IETF Datatracker `-06`](https://datatracker.ietf.org/doc/draft-ietf-happy-happyeyeballs-v3/); [Draft `-03`](https://www.ietf.org/archive/id/draft-ietf-happy-happyeyeballs-v3-03.html)).
- **POSIX `getaddrinfo()` blocks full HEv2/HEv3 adoption in portable libraries:** Because `getaddrinfo()` neither streams asynchronous per-RR results nor returns `SVCB`/`HTTPS` records, `curl` still uses an RFC 6555-derived parallel racer (`QUIC-IPv6` → `QUIC-IPv4` → `TCP-IPv6` → `TCP-IPv4`, adding a new parallel attempt every `200 ms` since `curl 8.16.0`, Aug 2025) ([Daniel Stenberg](https://daniel.haxx.se/blog/2025/08/04/even-happier-eyeballs/); [curl/curl#19904](https://github.com/curl/curl/issues/19904)). In Rust, full HEv3 requires an async DNS stack such as [`hickory-dns`](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md) over DoH/DoQ/DoT rather than `std::net::ToSocketAddrs`.

---

## 2. Protocol Architecture: `RFC 9460` + Happy Eyeballs v3 (`-06`)

### 2.1 `SVCB` and `HTTPS` (`RFC 9460`) Record Semantics

Standardized in Nov 2023, `RFC 9460` introduces two DNS resource records—generic `SVCB` (using underscored scheme prefixes like `_dns.resolver.example.com`) and web-specialized `HTTPS` (Type 65, queried directly at the origin name)—with two operating modes ([DNS Override](https://www.dnsoverride.com/https-svcb-records-rfc-9460/); [Simon Painter Guide, Mar 2026](https://www.simonpainter.com/svcb-https-records)):

- **`AliasMode` (`priority = 0`):** Points a zone apex or hostname to another target name without breaking `NS`/`SOA` rules that forbid apex `CNAME`s; requires following an additional `SVCB`/`HTTPS` query.
- **`ServiceMode` (`priority = 1..65535`, lower preferred):** Publishes connection metadata directly in DNS:
  - `alpn="h3,h2"` — advertises HTTP/3 over QUIC on cold first-visit connections without waiting for an `Alt-Svc` header.
  - `ech=<config>` — distributes TLS Encrypted Client Hello public keys (`RFC 9849`) so clients encrypt the SNI before the first TLS packet.
  - `ipv4hint` / `ipv6hint` — optional bootstrap IP hints while `A`/`AAAA` resolve.
  - `dohpath` — URI template for DNS-over-HTTPS resolvers.
  - Implicit HTTPS upgrade: presence of a usable `HTTPS` record instructs clients to treat cleartext `http://` as an opportunistic 307 upgrade to `https://` (bounded by DNS trust).

### 2.2 The 4-Phase Happy Eyeballs v3 Algorithm (`draft-ietf-happy-happyeyeballs-v3-06`)

1. **Asynchronous Multi-RR DNS Resolution (Section 4):** Clients fire queries immediately in priority order: **(1) `SVCB`/`HTTPS`, (2) `AAAA`, (3) `A`**. If `A` arrives first, the client waits up to the **Resolution Delay (recommended `25 ms` in `-06`, down from `50 ms` in `-03`)** for `AAAA` and `SVCB`/`HTTPS` before starting connections. Dynamic updates during setup (e.g., DNS Push Notifications `RFC 8765` or TTL expirations) can add or invalidate endpoints mid-race (Section 7).
2. **Mandatory Pending Rule for Security Parameters (Section 4 / Page 22):** Clients **MUST pend** starting handshakes for `SVCB`/`HTTPS` if and only if **all three** conditions hold:
   - DNS responses are cryptographically protected (**DNSSEC or encrypted DNS**—over unencrypted/unsigned DNS, `SVCB` is opportunistic and waiting is optional);
   - The client implements the security-related `SvcParamKey` (e.g., `ech`);
   - The client relies on `SVCB` to enable that security property (pure latency optimizations like `tls-supported-groups` key-share prediction do _not_ require blocking).
3. **Three-Level Endpoint Grouping & Sorting (Section 5):**
   - **Level 1:** Application protocol and security requirements (default policy favors **QUIC / HTTP/3** over TCP because QUIC establishes a secure connection in one flight, plus ECH-capable endpoints). Clients supporting both `Alt-Svc` and `HTTPS` records SHOULD keep attempts consistent per `RFC 9460` Section 9.3.
   - **Level 2:** `SVCB` `SvcPriority` ordering.
   - **Level 3:** Address-family interleaving (IPv6 preferred with IPv4 fallback, plus **NAT64** synthesis heuristics on IPv6-only networks where routable IPv6 + DNS exist without routable IPv4; Section 8).
4. **Concurrent Racing & Clean Cancellation (Section 6):** Launches staggered connection attempts across sorted endpoints, promotes the first completed handshake, and cleanly cancels/closes all losing contestants.

---

## 3. Evolution & Implementation Matrix (2025–2026)

| Standard / Implementation                            | DNS Resolution Model                                    | Protocol & Security Racing                                                             | Default Stagger / Delay                      | Primary Limitation / Caveat                                                |
| ---------------------------------------------------- | ------------------------------------------------------- | -------------------------------------------------------------------------------------- | -------------------------------------------- | -------------------------------------------------------------------------- |
| **Happy Eyeballs v1 (`RFC 6555`, 2012)**             | Blocking `A`/`AAAA`                                     | IPv6 vs. IPv4 TCP only                                                                 | ~150–300 ms                                  | No async DNS, no QUIC, no `SVCB`/ECH                                       |
| **Happy Eyeballs v2 (`RFC 8305`, 2017)**             | Async `AAAA`/`A`                                        | IPv6 vs. IPv4 TCP only                                                                 | `50 ms` resolution / `250 ms` connect        | Ignored by `getaddrinfo()`-bound libraries; no QUIC or `SVCB`              |
| **Happy Eyeballs v3 (`draft-06`, Nov 2026)**         | Async `SVCB`/`HTTPS` → `AAAA` → `A`                     | QUIC (`h3`) vs. TCP (`h2`), ECH pending rule, NAT64, DNS push updates                  | **`25 ms`** recommended Resolution Delay     | Active Internet-Draft (expires May 31, 2027); requires non-POSIX async DNS |
| **`curl 8.16.0+` (Aug 2025)**                        | Portable resolver (`getaddrinfo` / c-ares)              | `QUIC-IPv6` → `QUIC-IPv4` → `TCP-IPv6` → `TCP-IPv4`                                    | **`200 ms`** parallel escalation per address | Explicitly does not implement full RFC 8305 or HEv3 (`curl#19904`)         |
| **Browsers (Chrome / Firefox / Safari)**             | Built-in DoH/DoQ + Type 65 (`HTTPS`)                    | Full `HTTPS` RR + `h3` + ECH (Chrome/Firefox; Safari `HTTPS` RR since iOS 14/macOS 11) | Engine-tuned (10–250 ms)                     | Corporate middleboxes / captive portals dropping UDP 443 or Type 65        |
| **Rust (`hickory-dns` + `rustls` + `noq`/`quiche`)** | Native async `SVCB`/`HTTPS` + `AAAA` + `A` over DoH/DoQ | Composable: `hickory-dns 0.26.x` → `rustls` ECH → QUIC/TCP racer                       | App-configurable (`25 ms` resolution)        | No single turnkey HEv3 crate yet in `hyper-util`/`reqwest`                 |

---

## 4. Failure Modes & Production Gotchas

1. **Silent `HTTPS`/`SVCB` record drift:** As documented in DNS monitoring analyses (Sep 2026), broken `HTTPS` records rarely cause visible hard errors—pages still load, masking regressions ([DNS Check](https://www.dnscheck.co/blog/dns-monitoring/2026/09/06/https-and-svcb-record-monitoring.html)):
   - Dropping `h3` from `alpn` silently downgrades cold connections to HTTP/2.
   - Stale `ipv4hint`/`ipv6hint` addresses cause multi-hundred-millisecond timeout stalls before falling back to `A`/`AAAA`.
   - Truncated or rotated `ech` configs trigger TLS handshake retries or hard ECH failures.
2. **ECH config loss & socket leaks across concurrent racers:** Real-world HEv3-style async racers have hit subtle state bugs—for example, `urllib3.future` `2.19.910` (Apr 2026) had to fix `ech_config_list` failing to propagate to concurrent Happy Eyeballs contestants (`jawah/niquests#381`), and `2.24` fixed unclosed sockets leaking from losing async contestants ([urllib3.future CHANGES.rst](https://github.com/jawah/urllib3.future/blob/main/CHANGES.rst)).
3. **Unencrypted DNS undermines ECH:** Fetching `HTTPS` `ech` keys over plaintext UDP port 53 leaks the target hostname in DNS anyway and allows on-path stripping; HEv3 `-06` therefore makes waiting for `SVCB` mandatory _only_ when DNS is cryptographically protected (DoH/DoQ/DoT or DNSSEC).
4. **POSIX `getaddrinfo()` trap in Android/Linux/Nix tools:** Any Rust binary relying on `std::net::ToSocketAddrs` cannot query `HTTPS`/`SVCB` records or apply the `25 ms` Resolution Delay, forcing cold HTTP/3 misses and blocking ECH.

---

## 5. Concrete Relevance & Actionable Plan for `developing-today/code`

1. **`id` (Android/Desktop Rust client + Iroh relays + Cloudflare endpoints):**
   - Replace `std::net::ToSocketAddrs` on outbound HTTPS/relay bootstrap paths with [`hickory-dns 0.26.x`](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md) (over DoH3/DoQ) issuing parallel `HTTPS` + `AAAA` + `A` queries with a **`25 ms` Resolution Delay** matching `draft-ietf-happy-happyeyeballs-v3-06`.
   - Enforce the HEv3 `-06` ECH pending invariant when connecting over encrypted DNS to Cloudflare-fronted `id`/`launchpad` origins, and ensure `ech_config_list` is cloned into **every** concurrent contestant (avoiding the `niquests#381` failure mode) with strict `Drop`/abort cleanup on losing tasks.
   - Pair HEv3 initial connection racing with [RFC 10069 Multipath QUIC](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md) for post-handshake Wi-Fi/cellular handoffs.
2. **`fleet` & Cloudflare zones (`launchpad`, `super`):**
   - Add synthetic CI/monitoring assertions on Cloudflare `HTTPS` (Type 65) DNS records for production domains verifying `alpn="h3,h2"`, valid `ech` configs, and absence of stale `ipv4hint`/`ipv6hint` values.
   - When deploying custom Iroh/NATS/QUIC services on non-default ports, publish underscored `SVCB` records (`_<port>._<scheme>.<name>`) so clients discover `alpn` and port bindings in one DNS round trip.

---

## 6. Related Catalog Entries

- [Hickory DNS 0.26.0–0.26.4 (DoQ, DoH3, RFC 9539, Android DNS & DNSSEC)](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
- [Rustls 0.23–0.24 & ECH (`RFC 9849`) PQ `X25519MLKEM768`](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)
- [RFC 10069 Multiple Paths for QUIC & Mobile Handoff](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
- [Cloudflare `quiche` 0.26–0.30.2 & Zero-Copy Datagrams](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
- [`noq` QUIC & Iroh Blobs 1.0 Modular P2P Transport](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
- [Hyperium `h3` (2025–2026) vs. `quiche`, `neqo` & `wtransport`](./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md)
- [Iroh 1.5–1.7 PQ `X25519MLKEM768` & Relay v3](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [IETF Resumable Uploads for HTTP (`draft-httpbis-resumable-upload`, `104`, `tus` v2)](./ietf-resumable-uploads-for-http-2025-2026-draft-httpbis-resumable-upload-tus-v2-104-upload-resumption-and-r2-mobile-uploads-for-id-and-launchpad-2026.md)

## 7. Primary Sources

1. [Happy Eyeballs Version 3: Better Connectivity Using Concurrency (`draft-ietf-happy-happyeyeballs-v3-06`) — IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-happy-happyeyeballs-v3/) (Nov 26 / Dec 4, 2026)
2. [Revision History for `draft-ietf-happy-happyeyeballs-v3` — IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-happy-happyeyeballs-v3/history/)
3. [`draft-ietf-happy-happyeyeballs-v3-03` (Mar 2, 2026) — IETF Archive](https://www.ietf.org/archive/id/draft-ietf-happy-happyeyeballs-v3-03.html)
4. [`draft-ietf-happy-happyeyeballs-v3-04` (Jul 2, 2026) — IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-ietf-happy-happyeyeballs-v3-04)
5. [Monitor HTTPS and SVCB Records with DNS Check (Cloudflare Radar Sep 2026 7% Type 65 Share)](https://www.dnscheck.co/blog/dns-monitoring/2026/09/06/https-and-svcb-record-monitoring.html) (Sep 6, 2026)
6. [DNS Service Binding (SVCB) and HTTPS Records: A Practical Guide — Simon Painter](https://www.simonpainter.com/svcb-https-records) (Mar 9, 2026)
7. [HTTPS and SVCB DNS Records (`RFC 9460`) on iPhone and Mac — DNS Override](https://www.dnsoverride.com/https-svcb-records-rfc-9460/)
8. [Even Happier Eyeballs (`curl 8.16.0` 200 ms Parallel Racing) — Daniel Stenberg](https://daniel.haxx.se/blog/2025/08/04/even-happier-eyeballs/) (Aug 4, 2025)
9. [Document Support for `RFC 8305` / Happy Eyeballs v3 — `curl/curl#19904`](https://github.com/curl/curl/issues/19904) (Dec 9, 2025)
10. [Analysing the State of Happy Eyeballs Implementations — APNIC Blog](https://blog.apnic.net/2025/10/07/analysing-the-state-of-happy-eyeballs-implementations/) (Oct 7, 2025)
11. [`urllib3.future` `CHANGES.rst` (`2.19.910` ECH Propagation Fix `niquests#381` & `2.24` Contestant Socket Leak Fix)](https://github.com/jawah/urllib3.future/blob/main/CHANGES.rst)
