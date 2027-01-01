# IETF `draft-ietf-deleg-13` (Oct 2026): Extensible DNS Delegation (`DELEG` & `DELEGPARAM` RR 54), `DNSKEY-ADT` Downgrade Resistance, Authenticated DoQ/DoH3 Discovery, and Implications for `hickory-dns`, Cloudflare, `id`, and `fleet`

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Series**: `research-library-lane2-b180-v1` (Refs #20785)
- **Date**: 2026-12-29
- **Status**: Living standards & architecture synthesis (grounded in `draft-ietf-deleg-13`, Oct 28, 2026, expires May 1, 2027, and IANA temporary registration of `DELEGPARAM` RR type 54 on Oct 16, 2026)

## Executive Summary

For four decades, DNS delegation has relied exclusively on **`NS` records** (`STD 13`), which can carry only a nameserver hostname—with **no DNSSEC signature at the parent delegation point**, **two competing sources of truth** (parent glue/NS vs. child apex NS), and **no authenticated way to advertise encrypted authoritative transports** such as DNS-over-TLS (`DoT`, RFC 7858), DNS-over-HTTPS (`DoH`, RFC 8484), or DNS-over-QUIC (`DoQ`, RFC 9250).

**`draft-ietf-deleg-13`** (_Extensible Delegation for DNS_, Petr Špaček et al., **2026-10-28**, 39 pages, Standards Track, In WG Last Call) solves this by building two complementary record types atop **`I-D.ietf-dnsop-delext`**:

1. **`DELEG` (NS-Omitting Delegation Type, RR type `TBD1` in `0xF000–0xF07F`)**: Authoritative **only in the delegating (parent) zone**, **DNSSEC-signed like `DS`**, forbidden at a zone's apex, and coexisting cleanly with legacy `NS` records during incremental rollout.
2. **`DELEGPARAM` (IANA Temporary RR Type `54`, registered `2026-10-16`, expires `2027-10-16`)**: An ordinary, non-delegating RR type referenced via `include-delegparam` so multi-operator DNS providers can evolve authoritative transport endpoints (DoQ, DoH3, IPv4/IPv6) at their own TTL without touching parent-zone registrar records.
3. **Wire Format & Downgrade Defense**: Both records reuse **`RFC 9460` SvcParams** syntax (`DelegInfos`: `server-ipv4`, `server-ipv6`, `server-name`, `include-delegparam`), signal resolver support via the **EDNS0 `DE` bit**, and enforce cryptographic downgrade resistance in DNSSEC-signed zones via the **`DNSKEY-ADT` flag**.

For **`developing-today/code`** (`id` peer/relay discovery via `hickory-dns`, `fleet` multi-provider zones on Cloudflare + self-hosted authoritative DNS, and local-first naming like Onomancy/Pkarr), `DELEG` is the missing cryptographic link that closes the last unencrypted hop in recursive-to-authoritative DNS resolution.

---

## 1. `NS` vs. `DELEG` vs. `DELEGPARAM`: Architectural Comparison

| Property                    | Legacy `NS` (`RFC 1034/1035`)                   | `DELEG` (`draft-ietf-deleg-13`)                                                                                                   | `DELEGPARAM` (RR Type `54`)                                    |
| :-------------------------- | :---------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------- |
| **Authoritative Location**  | Child zone apex (duplicated unsigned in parent) | **Parent (delegating) zone only** (single source of truth)                                                                        | Ordinary RR in any non-delegation owner name                   |
| **Creates a Delegation?**   | Yes                                             | **Yes** (coexists with `NS`; `NS` not required by protocol)                                                                       | **No** (cannot exist at a delegation point)                    |
| **DNSSEC Signing**          | Unsigned in parent; signed only at child apex   | **Signed in parent** (same signing rules as `DS`)                                                                                 | Ordinary DNSSEC signing                                        |
| **Allowed at Zone Apex?**   | Yes (required)                                  | **MUST NOT** appear at apex (causes DNSSEC validation failure; servers MAY refuse to load)                                        | Yes (ordinary RR placement)                                    |
| **Additional Section Glue** | Triggers Additional Section processing          | **Does NOT** trigger Additional Section processing                                                                                | **Does NOT** trigger Additional Section processing             |
| **Extensible Parameters**   | None (hostname only)                            | **`DelegInfos`** (`RFC 9460` SvcParams syntax: `server-ipv4`, `server-ipv6`, `server-name`, `include-delegparam`, transport keys) | Same `DelegInfos` syntax; dereferenced by `include-delegparam` |

---

## 2. Core Protocol Mechanics (`draft-ietf-deleg-13`)

### 2.1 `DelegInfos` Presentation & Resolver SLIST Algorithm (Sections 3.1 & 5.1)

Both `DELEG` and `DELEGPARAM` RDATA consist of a single `DelegInfos` list whose presentation and wire syntax match **`SvcParams` in Section 2.1 of `RFC 9460`**, allowing resolvers (`hickory-dns`, Unbound, BIND) to reuse existing `SVCB`/`HTTPS` parser infrastructure:

- Each `DelegInfo` element carries a registered `DelegInfoKey` and an optional `DelegInfoValue` (explicit `0`-length value for boolean/flag keys).
- **SLIST Population Priority**:
  1. If `server-ipv4` and/or `server-ipv6` keys are present inside the record, copy those address values directly into the resolver's server list (`SLIST`) and stop processing that record.
  2. Otherwise, if `server-name` is present, resolve each hostname into IPv4/IPv6 addresses.
  3. Otherwise, if `include-delegparam` is present, resolve each target name with `QTYPE=DELEGPARAM` to obtain the operator's transport and address parameters.

### 2.2 EDNS0 `DE` Bit & Backwards Compatibility

- Built directly on `I-D.ietf-dnsop-delext`, `DELEG` satisfies all seven hard requirements of `draft-ietf-deleg-requirements-04` (H1–H7: no flag day, backwards compatible with legacy `NS`, DNSSEC-securable, multi-operator support).
- A **DELEG-aware resolver** sets the **EDNS0 `DE` bit = `1`** on queries to authoritative servers; **DELEG-unaware authoritative servers** simply ignore the bit and serve legacy `NS` referrals as before.
- **Forwarder Chain Constraint (Section 6.1)**: A DELEG-aware validating stub resolver **MUST** only use security-aware, DELEG-aware recursive resolvers, and a DELEG-aware validating resolver using forwarders **MUST** only use DELEG-aware, security-aware forwarders—preventing silent stripping of the `DE` bit across split-horizon hops.

### 2.3 `DNSKEY-ADT` Flag & Referral Downgrade Protection (Section 5.3 & 6.5)

Without a parent-side commitment, an on-path attacker could strip `DELEG` records and downgrade a DELEG-aware resolver back to an unencrypted legacy `NS` referral. `draft-ietf-deleg-13` mandates a strict four-step authoritative deployment order before publishing the first `DELEG` record in a zone:

1. Ensure zone checkers are DELEG-aware.
2. Ensure all authoritative servers serving and transferring the zone are DELEG-aware.
3. For DNSSEC-signed zones, ensure the DNSSEC signer is DELEG-aware (signing `DELEG` identically to `DS`).
4. For DNSSEC-signed zones, ensure at least one `DNSKEY` has the **`DNSKEY-ADT` flag set to `1`**.
   - _Operational Gotcha_: Operators **cannot** flip `DNSKEY-ADT` on an existing live `DNSKEY` in place without invalidating existing signatures/keytags; it must be introduced by generating a new key through a standard DNSSEC key rollover.

---

## 3. Ecosystem & Provisioning Trajectory (Late 2026)

- **IANA Early Allocation**: `DELEGPARAM` received temporary IANA RR type **`54`** on **2026-10-16** (valid through `2027-10-16`), while `DELEG` itself targets the `0xF000–0xF07F` NS-Omitting Delegation Type space defined in `I-D.ietf-dnsop-delext`.
- **Registrar / EPP & RPP Tooling**: Provisioning drafts are already tracking `DELEG` in parallel, including **`draft-brown-epp-deleg-02`** (EPP XML mapping for `<deleg:deleg>` with `server-ipv4`, `server-ipv6`, `server-name`) and **`draft-simmen-rpp-dns-data-01`** (RESTful Provisioning Protocol data model).
- **Authenticated Encrypted Authoritative Transport (Soft Requirement S1)**: Previously, opportunistic recursive-to-authoritative encryption (`RFC 9539`) could be trivially downgraded by an active MITM because `NS` referrals were unsigned and carried no transport metadata. `DELEG` + `DNSKEY-ADT` + `DELEGPARAM` finally makes **strict, authenticated DoQ/DoT/DoH3** between recursive resolvers and authoritative nameservers deployable without manual pinning.

---

## 4. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `hickory-dns`, Cloudflare)

1. **Reuse `RFC 9460` SvcParams Parsing in `hickory-dns` / `id` Discovery**: Because `hickory-dns` 0.26 already implements `SVCB`/`HTTPS` (`RFC 9460`), `DoQ`, `DoH3`, and `RFC 9539` opportunistic probing, tracking upstream `hickory-dns` support for `DELEG` (`0xF000–0xF07F`), `DELEGPARAM` (`54`), and the EDNS0 `DE` bit gives `id` and `fleet` authenticated encrypted authoritative lookups with minimal new wire-parsing surface.
2. **Plan `DNSKEY-ADT` Rollover Discipline for `fleet` Domains**: When Cloudflare or self-hosted `fleet` authoritative zones adopt `DELEG`, schedule `DNSKEY-ADT` enablement as a planned DNSSEC key rollover (never an in-place flag flip) and audit every internal forwarder (CoreDNS/Unbound on Talos) to confirm it does not strip the EDNS0 `DE` bit.
3. **Decouple Multi-Provider Relay/Endpoint Changes via `include-delegparam`**: For multi-homed `fleet` services spanning Cloudflare and homelab/GCP authoritative endpoints, pointing parent `DELEG` records at `include-delegparam` targets (`DELEGPARAM` RR 54) lets `fleet` rotate DoQ/DoH3 endpoints or IPv6 prefixes inside the operator's own zone without waiting on EPP registrar updates.
4. **Cross-Platform / Android / Wasm Implications**: Stub resolvers on Android (where `DnsResolver` / Private DNS handles stub-to-recursive) and browser/Wasm clients do not query authoritative servers directly; `DELEG` benefits them indirectly through DELEG-aware recursive resolvers (e.g., Cloudflare 1.1.1.1, self-hosted `hickory-dns`/Unbound), while native Rust `id` nodes running embedded recursive/validating resolvers gain direct end-to-end authenticated DoQ delegation.

---

## 5. Related Research in This Catalog

- [`hickory-dns` 0.26.0–0.26.4 (Dec 2026): DoQ, DoH3, RFC 9539, Android DNS & DNSSEC Hardening](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
- [IETF Happy Eyeballs v3 (`draft-06`) & `RFC 9460` `SVCB`/`HTTPS` for `id`, `fleet` & Cloudflare](./ietf-happy-eyeballs-v3-draft-06-and-rfc-9460-svcb-https-2025-2026-quic-http3-ech-racing-getaddrinfo-limits-and-hickory-dns-for-id-fleet-and-cloudflare-2026.md)
- [IETF DNS-SD SRP (`RFC 9665`/`9664`), mDNS Advertising Proxy & Android 17 `NsdManager`](./ietf-dnssd-srp-rfc9665-rfc9664-mdns-advertising-proxy-iroh-swarm-discovery-rust-mdns-sd-and-android-17-access-local-network-nsdmanager-for-id-and-fleet-2026.md)
- [Ink & Switch Onomancy: Local-First Name System, Petnames, DNSSEC & `hickory`](./ink-and-switch-onomancy-local-first-name-system-petnames-dnssec-hickory-keyhive-ark-and-sans-io-rust-for-id-2026.md)
- [Iroh Pkarr Mainline DHT Node & Content Discovery: Privacy & Post-Quantum Limits](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
- [n0 QUIC NAT Traversal (`draft-01`), QUIC Address Discovery (`draft-01`) & Multipath `qlog`](./ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md)
- [`rustls` 0.23–0.24 & ECH (`RFC 9849`): Post-Quantum `X25519MLKEM768` & `ML-DSA`](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)
- [ACME ARI (`RFC 9773`), `dns-persist-01` & Let's Encrypt 45-Day Lifetimes](./acme-ari-rfc9773-dns-persist-01-and-lets-encrypt-2025-2026-6-day-ip-certs-45-day-lifetimes-tls-client-eku-removal-and-rust-acme-clients-for-fleet-launchpad-and-id-2026.md)

## 6. Primary Sources

- [IETF Datatracker: `draft-ietf-deleg-13` (Extensible Delegation for DNS, Oct 28, 2026)](https://datatracker.ietf.org/doc/draft-ietf-deleg/)
- [IETF Datatracker: `draft-ietf-deleg-requirements-04` (DELEG Requirements)](https://datatracker.ietf.org/doc/html/draft-ietf-deleg-requirements-04)
- [IANA DNS Parameters Registry (RR Types, incl. `DELEGPARAM` 54)](http://www.iana.org/assignments/dns-parameters/dns-parameters-4.csv)
- [IETF Datatracker: `draft-brown-epp-deleg-02` (EPP Mapping for DELEG Records)](https://datatracker.ietf.org/doc/draft-brown-epp-deleg/02/)
- [IETF Archive: `draft-simmen-rpp-dns-data-01` (RPP DNS Data Representation)](https://www.ietf.org/archive/id/draft-simmen-rpp-dns-data-01.html)
- [dnsjava Record Types Reference (`DELEGPARAM` 54 Temporary Registration, Dec 2026)](https://github.com/dnsjava/dnsjava/blob/master/RECORD_TYPES.md)
