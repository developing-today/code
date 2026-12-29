# Network Time Security (`RFC 8915`), `Statime 2.0` (formerly `ntpd-rs`), `NTPv5` (`draft-10`), `CSPTP` & Meta `nts.meta.com` (`2025`–`2026`): Authenticated Time vs. Roughtime (`RFC 10049`) for `id`, `Fleet` & Cloudflare

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`research-library-lane2-b163-v1`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-06-29`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Roughtime (`RFC 10049`) & `roughenough 2.2.0` Authenticated Time & Malfeasance Proofs](./roughtime-rfc-10049-and-roughenough-220-2025-2026-authenticated-time-merkle-batching-malfeasance-proofs-ecdsa-p384-pq-mtu-limits-and-vs-nts-rfc3161-for-id-and-fleet-2026.md)
  - [ACME ARI (`RFC 9773`) & Let's Encrypt 6-Day IP / 45-Day Certs](./acme-ari-rfc9773-dns-persist-01-and-lets-encrypt-2025-2026-6-day-ip-certs-45-day-lifetimes-tls-client-eku-removal-and-rust-acme-clients-for-fleet-launchpad-and-id-2026.md)
  - [Rustls `0.23`–`0.24` & ECH (`RFC 9849`) Post-Quantum TLS](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)
  - [Hickory DNS `0.26` DoQ/DoH3 & DNSSEC Hardening](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
  - [Biscuit Auth Datalog Offline Capabilities](./biscuit-auth-datalog-offline-capabilities-rust-wasm-2026.md)
  - [UCAN `1.0` Delegation & Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
  - [OAuth DPoP (`RFC 9449`) & Sender-Constrained Tokens](./oauth-dpop-rfc9449-fapi-20-and-atproto-sender-constrained-tokens-2025-2026-nonce-rotation-browser-storage-paradox-and-edge-mobile-binding-for-id-launchpad-and-fleet-2026.md)

## 1. Executive Summary

Unauthenticated classic NTP (`RFC 5905`) exchanges 48-byte cleartext UDP packets with zero cryptographic identity—yet every modern security primitive (TLS `notBefore`/`notAfter`, 6-day/45-day Let's Encrypt certificates, DNSSEC signatures, Biscuit/UCAN/DPoP short-lived token TTLs, and distributed database HLCs) treats the local clock as load-bearing ([NTS: Authenticated Time at Meta](https://engineering.fb.com/2026/10/06/production-engineering/nts-authenticated-time-at-meta/)). **Network Time Security (NTS, `RFC 8915`)** adds TLS 1.3 key exchange (`NTS-KE`, TCP/4460) and stateless AEAD-authenticated UDP time packets (`AES-SIV`) without degrading synchronization accuracy ([NTP Tester NTS Overview](https://www.ntp-tester.eu/nts.html)).

Late 2025 and 2026 marked an inflection point for authenticated time infrastructure:

- **`ntpd-rs` → `Statime 2.0` (Nov–Dec 2026)**: The Trifecta Tech Foundation (originally funded by ISRG Prossimo, with ongoing backing from NLnet, Sovereign Tech Agency, Meinberg, and Canonical) announced on November 17, 2026 that its memory-safe Rust NTP daemon **`ntpd-rs`** (`v1.9.0`, June 12, 2026) is renaming to **`Statime`** as of `v2.0` (targeting Dec 2026 / Q1 2027), uniting **NTPv4/NTPv5**, **NTS**, **Client-Server PTP (`CSPTP`) with NTS**, and **PTP** in a single Rust binary ([A New Name for `ntpd-rs`: Statime](https://trifectatech.org/blog/new-name-for-ntpd-rs-statime/), [Statime Project Page](https://trifectatech.org/projects/ntpd-rs/), [Statime Workplan](https://trifectatech.org/initiatives/workplans/statime/)). `ntpd-rs` is deployed in production at Let's Encrypt and selected by Ubuntu/Canonical for default adoption.
- **Meta Launches `nts.meta.com` (Oct 6, 2026)**: Meta opened a free global NTS service (`nts.meta.com`) alongside open-source Go/C++ protocol implementations (`github.com/facebook/time`) using stateless daily-derived AES-SIV cookie keys with zero per-client state and zero distributed key-ring replication ([Meta Engineering](https://engineering.fb.com/2026/10/06/production-engineering/nts-authenticated-time-at-meta/)).
- **`Sectime.org` NTS Pooling (Nov 5, 2026)**: Because TLS certificates bind to hostnames, classic `pool.ntp.org` DNS round-robin breaks NTS. Trifecta Tech Foundation's ICANN-funded project launched **`sectime.org`** in November 2026 with experimental SRV-style and KELB NTS pooling (stable KELB service targeted Q1 2027) ([Sectime.org Project](https://trifectatech.org/projects/sectime/)).
- **`NTPv5` (`draft-ietf-ntp-ntpv5-10`, Oct 29, 2026)**: Co-authored by Miroslav Lichvar (`chrony`) and Tal Mizrahi, `NTPv5` specifies a clean on-wire-only client-server protocol—dropping symmetric/broadcast/control/private amplification modes, expanding eras to ~35,000 years, adding 56-bit reference-ID loop-prevention lists, and preventing client clock-state leakage ([`draft-ietf-ntp-ntpv5-10`](https://datatracker.ietf.org/doc/draft-ietf-ntp-ntpv5/)).

## 2. Protocol Architecture: `RFC 8915` (NTS), `NTPv5` & `CSPTP`

### 2.1 Two-Phase NTS (`RFC 8915`)

1. **Phase 1 — NTS Key Establishment (`NTS-KE`, TCP port 4460)**: The client opens a TLS 1.3 connection to the NTS-KE server, validates the server's X.509 certificate, negotiates the AEAD algorithm (typically `AES-SIV-CMAC-256`), and receives opaque **cookies** plus the target NTPv4/v5 UDP endpoint. TLS handshakes occur only at startup and during periodic cookie renewal (~hourly), keeping measurement latency off the TLS path ([NTP Tester](https://www.ntp-tester.eu/nts.html)).
2. **Phase 2 — Stateless Authenticated NTP (UDP port 123)**: Each NTP request carries one single-use cookie (~100 bytes of overhead) and an AEAD authenticator. The server decrypts the cookie using its server-side master key to recover the per-session C2S/S2C keys, authenticates the reply, and issues a fresh replacement cookie—preserving zero per-client memory state at anycast scale ([Meta Engineering](https://engineering.fb.com/2026/10/06/production-engineering/nts-authenticated-time-at-meta/)).

### 2.2 `NTPv5` (`draft-ietf-ntp-ntpv5-10`, Oct 2026)

`NTPv5` separates wire syntax from local clock-discipline algorithms ([`draft-ietf-ntp-ntpv5-10`](https://datatracker.ietf.org/doc/html/draft-ietf-ntp-ntpv5)):

- **Attack-Surface Reduction**: Drops symmetric active/passive, broadcast, control, and private modes (eliminating replay and monlist-style DoS amplification vectors).
- **Privacy & Precision**: Client requests carry zero local timestamps or precision estimates (preventing host clock fingerprinting); `time32` fixed-point fields provide ~3.7 ns resolution; a **Correction Extension Field** lets switches/routers report variable transit delays.
- **Scale & Loop Safety**: Exchanges explicit era numbers (extending unambiguous time from 136 years to ~35,000 years), supports non-UTC timescales, removes leap-second announcements, and uses 56-bit reference ID lists with logarithmic source-share encoding (`-16 * log2(s)`) to detect multi-hop sync loops.

### 2.3 `Statime 2.0` Rename & Unified Rust Stack (`2026`–`2027`)

Moving from `ntpd-rs 1.9.0` (which shipped experimental `NTPv5` draft-9, experimental `CSPTP`, SRV-style NTS pools, multi-homed server support, an AppArmor profile, and fixes for NTS cookie-request CPU spikes and control-socket input capping) to `Statime 2.0` introduces breaking packaging renames ([`ntpd-rs` Releases](https://github.com/pendulum-project/ntpd-rs/releases), [Statime Rename Post](https://trifectatech.org/blog/new-name-for-ntpd-rs-statime/)):

| Component         | Legacy `ntpd-rs` (`<= 1.9.x`)                   | Unified `Statime` (`>= 2.0`)                                           |
| :---------------- | :---------------------------------------------- | :--------------------------------------------------------------------- |
| **Binaries**      | `ntp-ctl`, `ntp-daemon`, `ntp-metrics-exporter` | `statime`, `statime-daemon`, `statime-metrics`                         |
| **systemd Units** | `ntpd-rs.service`, `ntpd-rs-metrics.service`    | `statime.service`, `statime-metrics.service`                           |
| **Rust Crates**   | `ntpd`, `ntp-proto`, `statime` (PTP-only)       | `statime`, `statime-ntp`, `statime-ptp`                                |
| **GitHub Repo**   | `pendulum-project/ntpd-rs`                      | `trifectatechfoundation/statime` (`pendulum-project/statime` archived) |

## 3. Comparative Matrix: NTS (`RFC 8915`) vs. Roughtime (`RFC 10049`) vs. Classic NTP (`RFC 5905`)

| Dimension                   | NTS (`RFC 8915` / `Statime 2.0` / `chrony`)                                                                                | Roughtime (`RFC 10049` / `roughenough`)                                | Classic NTP (`RFC 5905`)                                 |
| :-------------------------- | :------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------- | :------------------------------------------------------- |
| **Cryptographic Auth**      | TLS 1.3 (`NTS-KE`) + stateless `AES-SIV` per UDP packet                                                                    | Ed25519 / ECDSA P-384 Merkle-batched signatures                        | None (cleartext UDP; optional symmetric MAC rarely used) |
| **Typical Accuracy**        | Sub-millisecond (~100 µs at Meta/LAN; ~1–5 ms WAN)                                                                         | Coarse (~1 s radius; designed for bootstrap, not slewing)              | Sub-millisecond (unauthenticated)                        |
| **Dead-RTC Cold Bootstrap** | **Circular dependency**: TLS 1.3 cert check needs an approximate clock                                                     | **Solves bootstrap**: pinned server public keys require no prior clock | Works without clock, but trivially spoofable             |
| **Malfeasance Proofs**      | None (authentic server can still sign wrong time)                                                                          | **Built-in**: chained nonces prove a lying server cryptographically    | None                                                     |
| **Public Ecosystem (2026)** | ~65 public servers (~2% of pool); `time.cloudflare.com`, `nts.meta.com`, `sectime.org`, `nts.netnod.se`, `ptbtime1.ptb.de` | Small ecosystem (Cloudflare, Google, community relays)                 | ~3,735+ EU pool servers                                  |

## 4. Failure Modes & Design Trade-Offs (Verified Operational Limits)

1. **On-Path Delay Attacks Remain Unsolvable by Crypto**: As Meta's October 2026 engineering post and `RFC 8915` emphasize, an on-path attacker who delays genuine NTS packets shifts the client's calculated clock by up to **half the injected delay** ([Meta Engineering](https://engineering.fb.com/2026/10/06/production-engineering/nts-authenticated-time-at-meta/)). Mitigate exclusively through **multi-AS quorum** (e.g., querying `time.cloudflare.com`, `nts.meta.com`, `nts.netnod.se`, and `ptbtime1.ptb.de` concurrently) plus strict step-size sanity bounds.
2. **Circular TLS Bootstrapping on Dead RTCs**: Embedded devices, fresh VMs, or homelab nodes booting with a dead CMOS battery cannot validate `NTS-KE`'s TLS 1.3 certificate dates. Pair **Roughtime (`RFC 10049`)** for initial coarse boot-time verification with **NTS (`RFC 8915`)** for continuous sub-millisecond discipline.
3. **Authenticated-but-Wrong Servers**: NTS authenticates the _transport identity_, not the accuracy of the upstream GNSS/atomic clock. Always run at least 3–4 independent NTS sources with distinct Stratum-1 lineages.
4. **Distribution Default Gaps**: `systemd-timesyncd` does **not** support NTS; Linux hosts running `systemd-timesyncd` silently remain on unauthenticated UDP NTP until switched to `Statime` (`ntpd-rs`) or `chrony` ([LinuxCommunity NTS Guide](https://linuxcommunity.io/t/from-ntp-to-nts/5870)).
5. **Cookie-Exhaustion & DoS Hardening**: `ntpd-rs` previously patched a network-triggerable CPU spike when clients requested excessive NTS cookies and capped `ntp-ctl` socket input sizes ([`ntpd-rs` Releases](https://github.com/pendulum-project/ntpd-rs/releases)); self-hosted NTS servers must stay current on `1.9.x` or migrate to `Statime 2.0`.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux / Talos / NixOS (`Fleet` & Homelab)**: `Statime` (`ntpd-rs 1.9.x` / `2.0`) compiles cleanly as a pure-Rust static binary (`x86_64`, `aarch64`, `armv7`), ships an AppArmor profile, and exposes Prometheus metrics (`statime-metrics`), making it ideal for declarative NixOS modules and bare-metal clusters.
- **Browser & Wasm**: Browsers cannot open raw UDP/123 or TCP/4460 sockets; web/Wasm clients (`id` web, Cloudflare Workers) rely on host OS/edge time (Cloudflare's edge runs authenticated anycast time) or HTTP-encapsulated Roughtime/signed server-date headers when verifying offline token expiry.
- **Android (`id`)**: Android manages system time via OS NITZ/SNTP (`NetworkTimeUpdateService`), which apps cannot override; however, `id`'s Rust core can embed a lightweight **Roughtime (`RFC 10049`)** client (or `statime-ntp` query-only probe over UDP/TLS where permitted) to detect severely skewed device clocks before rejecting short-lived Biscuit/UCAN tokens or generating CRDT HLC timestamps.

## 6. Concrete Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, `Launchpad`, `Cloudflare/Nix`)

1. **`Fleet` & Homelab Quorum (Zero-Trust Clock Baseline)**: Configure every NixOS/Linux host (and evaluate `Statime 2.0` vs. `chrony`) with a **4-source multi-AS NTS quorum**: `time.cloudflare.com`, `nts.meta.com`, `nts.netnod.se`, and `ptbtime1.ptb.de` (plus `sectime.org` once KELB stabilizes in Q1 2027). This directly protects 6-day/45-day ACME renewals, SPIFFE SVIDs, and CockroachDB/etcd/Raft leases from MITM clock-skew attacks.
2. **Threadripper Homelab LAN Precision (`CSPTP` + NTS)**: As `Statime 2.0` matures Meinberg-funded `CSPTP` with NTS in late 2026 / Q1 2027, a single local Stratum-1/NTS-synced host can distribute authenticated sub-100 µs time across Talos/Proxmox/XCP-ng cluster nodes without unauthenticated multicast PTP.
3. **`id` & `Launchpad` (Roughtime + NTS Two-Tier Time Hygiene)**: Short-lived offline capabilities (Biscuit, UCAN, OAuth DPoP) and CRDT HLCs fail silently or lock out users when a client's RTC drifts. Use **NTS** on all `Fleet`/`Launchpad` issuers and verifiers, and add a **Roughtime (`RFC 10049`)** clock-skew sanity check on `id` mobile/desktop clients when token validation fails with an expiry error.
4. **NixOS Migration Watch**: Track the `ntpd-rs` → `Statime 2.0` binary/unit/crate rename (`statime-daemon`, `statime.service`) in Nixpkgs during Q1 2027 so host configs do not break on upgrade.

## 7. Primary Sources & References

- [Trifecta Tech Foundation — _A New Name for `ntpd-rs`: Statime_ (Nov 17, 2026)](https://trifectatech.org/blog/new-name-for-ntpd-rs-statime/)
- [Trifecta Tech Foundation — `Statime` (formerly `ntpd-rs`) Project Overview](https://trifectatech.org/projects/ntpd-rs/)
- [Trifecta Tech Foundation — `Statime` Workplan (`CSPTP`, Clock Library, Canonical Adoption)](https://trifectatech.org/initiatives/workplans/statime/)
- [Trifecta Tech Foundation — `ntpd-rs` / `Statime` GitHub Releases (`v1.9.0`, June 12, 2026)](https://github.com/pendulum-project/ntpd-rs/releases)
- [Trifecta Tech Foundation — _`ntpd-rs` Now Supports Version 5 of NTP_ (July 11, 2025)](https://trifectatech.org/blog/ntpd-rs-now-supports-version-5-of-the-network-time-protocol/)
- [Trifecta Tech Foundation — `Sectime.org` NTS Pooling Project (Nov 5, 2026)](https://trifectatech.org/projects/sectime/)
- [Meta Engineering — _NTS: Authenticated Time at Meta_ (`nts.meta.com`, Oct 6, 2026)](https://engineering.fb.com/2026/10/06/production-engineering/nts-authenticated-time-at-meta/)
- [IETF `draft-ietf-ntp-ntpv5-10` — _Network Time Protocol Version 5_ (Oct 29, 2026)](https://datatracker.ietf.org/doc/draft-ietf-ntp-ntpv5/)
- [IETF `draft-ietf-ntp-ntpv5-10` HTML Specification](https://datatracker.ietf.org/doc/html/draft-ietf-ntp-ntpv5)
- [NTP Tester — _NTS (Network Time Security) 2026 Landscape & Configuration_](https://www.ntp-tester.eu/nts.html)
- [LinuxCommunity — _From NTP to NTS (`time.cloudflare.com` & `chrony` vs. `systemd-timesyncd`)_](https://linuxcommunity.io/t/from-ntp-to-nts/5870)
