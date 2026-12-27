# ACME ARI (RFC 9773), DNS-PERSIST-01 (Ballot SC-088v3) & Let's Encrypt (2025–2026): 6-Day & IP Address Certs, 64-Day to 45-Day Lifetimes, TLS Client Auth EKU Removal, Merkle Tree PQ Roadmap & Rust ACME Clients for `fleet`, `launchpad`, and `id`

- **Category:** Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Status:** Living Research Entry (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `fleet` (automated TLS for self-hosted services & edge clusters), `launchpad` (multi-tenant domain onboarding), `id` (self-hosted Iroh relay & direct-IP TLS endpoints)

## 1. Executive Summary

Between June 2025 and December 2026, Web PKI and ACME (RFC 8555) shifted from static 90-day, human-monitored renewals to **CA-signaled, short-lived, zero-DNS-API-key automation**:

1. **ACME Renewal Information (ARI) standardized as RFC 9773 (Sep 2025) & proven in production (Mar–May 2026):** Let's Encrypt retired expiration reminder emails on **June 4, 2025**, rehearsed a mass-revocation ARI drill on **March 17, 2026**, and used ARI in production during its **May 13, 2026** cross-signed certificate revocation incident to signal affected `tlsserver` and `shortlived` certificates to renew immediately without human intervention ([Let's Encrypt Blog](https://letsencrypt.org/blog/), [CertGuard ARI Analysis](https://www.certguard.app/blog/next-mass-revocation-ari-renewal-window), [Encryption Consulting](https://www.encryptionconsulting.com/certificate-renewal-automation/)).
2. **6-Day (160-hour) & IP Address Certificates GA (Jan 15, 2026) + 64-Day (Feb 2027) -> 45-Day (2028) Default Lifetimes:** Short-lived (`shortlived` profile) and **IP Address certificates** reached General Availability on **January 15, 2026** (with Certbot support on **March 11, 2026**). Default Let's Encrypt certificate lifetimes drop from 90 days to **64 days in February 2027** (last 90-day cert expiring May 11, 2027) and **45 days in 2028**—breaking renewal scripts that hardcode `60`/`80`/`83`-day thresholds ([6-Day & IP GA](https://letsencrypt.org/2026/01/15/6day-and-ip-general-availability), [64-Day Certs](https://letsencrypt.org/2026/10/07/64-day-certs), [SecureW2 Analysis](https://securew2.com/signal/lets-encrypt-64-day-certs-how-to-prepare)).
3. **DNS-PERSIST-01 (CA/B Forum Ballot SC-088v3, Oct 2025; Let's Encrypt 2026 rollout):** A persistent TXT record at `_validation-persist.<domain>` binds domain authorization directly to an ACME `accounturi` (with optional `policy=wildcard` and `persistUntil=<unix_ts>`), removing live DNS API write credentials from issuance pipelines for multi-tenant, batch, and IoT deployments ([DNS-PERSIST-01](https://letsencrypt.org/2026/02/18/dns-persist-01)).
4. **TLS Client Authentication EKU Removal (2026) & Merkle Tree Certificates (Jun 2026):** Let's Encrypt removed the `TLS Client Authentication` Extended Key Usage (EKU) from its certificates in 2026—breaking legacy mTLS setups that reused Let's Encrypt server certs as client certs—and announced **Merkle Tree Certificates (MTCs)** as its post-quantum Web PKI authentication path alongside recommending immediate `X25519MLKEM768` hybrid key exchange ([Let's Encrypt PQ Roadmap](https://letsencrypt.org/2026/06/03/pq-certs)).
5. **Rust ACME ecosystem (`instant-acme 0.8.6`, `rustls-acme 0.15.4`):** Native Rust services (`id` relays, `fleet` proxies) can now adopt **ARI (RFC 9773)** and **ACME Profiles** directly in Tokio + `rustls` without shelling out to external daemons ([instant-acme Docs](https://docs.rs/crate/instant-acme/latest), [Tech Solvency WebPKI](https://www.techsolvency.com/pqc/webpki/)).

## 2. Protocol & Standards Deep Dive (2025–2026)

### 2.1 ACME Renewal Information — RFC 9773

Published as **RFC 9773** (announced September 2025), ARI adds a lightweight polling channel so CAs can reschedule renewals dynamically—both to smooth CA load and to trigger emergency replacement before a mass revocation takes effect ([My-SSL ARI Guide](https://my-ssl.com/learn/acme-renewal-information-ari)):

- **Wire flow:** The client reads `renewalInfo` from the ACME directory and sends an unauthenticated `GET` for its certificate identifier (encoded from Authority Key Identifier + ASN.1 serial number—a notorious source of implementation bugs when leading sign bytes are stripped improperly).
- **Emergency "renew now" trick:** RFC 9773 has no boolean `renewNow` flag; instead, the CA shifts the suggested renewal window into the past so every compliant client immediately triggers renewal.
- **Operational proof point:** After retiring expiration emails (June 4, 2025) and running a Mozilla-mandated mass-revocation ARI drill (March 17, 2026), Let's Encrypt used ARI during its **May 13, 2026** revocation incident to automatically rotate affected `tlsserver` and `shortlived` certificates for ARI-enabled clients ([CertGuard](https://www.certguard.app/blog/next-mass-revocation-ari-renewal-window), [Encryption Consulting](https://www.encryptionconsulting.com/certificate-renewal-automation/)).

### 2.2 DNS-PERSIST-01 (CA/B Forum Ballot SC-088v3)

Passed unanimously by the CA/Browser Forum in **October 2025** (Ballot SC-088v3, section `3.2.2.4.22`) and adopted by the IETF ACME WG the same month, **DNS-PERSIST-01** eliminates per-renewal DNS mutations ([DNS-PERSIST-01](https://letsencrypt.org/2026/02/18/dns-persist-01)):

```dns
_validation-persist.example.com. IN TXT (
  "letsencrypt.org;"
  " accounturi=https://acme-v02.api.letsencrypt.org/acme/acct/1234567890;"
  " policy=wildcard;"
  " persistUntil=1767225600"
)
```

- **Multi-CA support:** Publish multiple TXT records at `_validation-persist.<domain>`, each prefixed with its CA's `issuer-domain-name`; each CA evaluates only its matching records.
- **Security trade-off:** DNS write credentials leave the critical issuance path, which dramatically reduces DNS-zone blast radius in multi-tenant platforms (`launchpad`). However, because the TXT record persists, **the ACME account private key becomes a crown-jewel credential**—compromise of the account key grants issuance authority until the DNS record is removed or `persistUntil` expires.

### 2.3 Short-Lived (6-Day) Certs, IP Address Certs & 64-Day -> 45-Day Transition

- **ACME Profiles + 6-day / IP certs (GA Jan 15, 2026):** Selecting Let's Encrypt's `shortlived` profile issues **160-hour (6-day)** certificates and supports **IP address certificates** (both IPv4/IPv6, first issued June 26, 2025; GA January 15, 2026; Certbot support March 11, 2026). Short-lived certs remain opt-in and reduce revocation exposure because expiry outruns most CRL/OCSP propagation lags ([6-Day & IP GA](https://letsencrypt.org/2026/01/15/6day-and-ip-general-availability)).
- **Default lifetime compression:** Standard profiles step down from **90 days -> 64 days (Feb 2027)** -> **45 days (2028)** (aligning with the industry 47-day trajectory by 2029). Renewals remain exempt from standard rate limits, and clients must compute renewal at **~2/3 of certificate lifetime** (or defer to ARI) rather than hardcoding `30 days before expiry` or `60/80/83 days` ([64-Day Certs](https://letsencrypt.org/2026/10/07/64-day-certs), [Rate Limits](https://letsencrypt.org/2026/02/24/rate-limits-45-day-certs)).
- **TLS Client Auth EKU removal (2026):** Let's Encrypt stopped including the `TLS Client Authentication` EKU in 2026 ([Let's Encrypt Blog](https://letsencrypt.org/blog/)). Any internal service-to-service mTLS in `fleet` must use a private CA (e.g., step-ca / SPIFFE / internal PKI), never public Web PKI certs.
- **Post-Quantum Web PKI (June 3, 2026):** Let's Encrypt outlined **Merkle Tree Certificates (MTCs)** to bring post-quantum authentication to TLS without bloating handshake sizes with raw ML-DSA certificate chains, while urging operators to enable hybrid PQ key exchange (**`X25519MLKEM768`**) immediately ([PQ Certs](https://letsencrypt.org/2026/06/03/pq-certs)).

## 3. ACME Client & Rust Ecosystem Matrix (Late 2026)

| Client / Stack                       | Language                | RFC 9773 (ARI)                | ACME Profiles (`shortlived`) | Key Operational Notes                                                                                                                                                                                                                  |
| :----------------------------------- | :---------------------- | :---------------------------- | :--------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`instant-acme` (`0.8.5`–`0.8.6`)** | Rust (Tokio + `rustls`) | **Yes**                       | **Yes**                      | Embedded Rust ACME client; `0.8.6` (Dec 3, 2026) defaults to P-384 cert keys; ideal for `id` & `fleet` Rust daemons ([Docs.rs](https://docs.rs/crate/instant-acme/latest), [Tech Solvency](https://www.techsolvency.com/pqc/webpki/)). |
| **`rustls-acme` (`0.15.4`)**         | Rust (`rustls`)         | Partial / version-dependent   | Check version                | Convenient drop-in `TLS-ALPN-01` acceptor, but audit ARI & `shortlived` profile parity against `instant-acme` before deploying for 6-day certs ([cachedaddy notes](https://docs.cachedaddy.dev/concepts/crates-considered/)).          |
| **Certbot (`4.1.0+` / 2026)**        | Python                  | **Yes (default)** since 4.1.0 | **Yes** (Mar 2026)           | Honors early ARI pull-forward automatically; supports 6-day & IP address certs ([My-SSL](https://my-ssl.com/learn/acme-renewal-information-ari)).                                                                                      |
| **Kubernetes `cert-manager`**        | Go                      | **Opt-in** (verify config)    | Supported                    | Requires explicit opt-in for ARI in older/default configs; audit cluster issuers before Feb 2027 64-day shift ([My-SSL](https://my-ssl.com/learn/acme-renewal-information-ari)).                                                       |

## 4. Failure Modes & Operational Traps

1. **Hardcoded renewal day thresholds:** Cron jobs or custom wrappers renewing at "day 60" or "30 days remaining" fail catastrophically on 6-day certs and waste budget or miss windows under 64-day (Feb 2027) and 45-day (2028) lifetimes. Always use **ARI (RFC 9773)** with a fractional fallback (`2/3` of `notAfter - notBefore`).
2. **Silent miss of CA mass revocations:** Because Let's Encrypt ended expiration emails (June 2025) and signals emergency rotations via ARI windows, any ACME client without ARI enabled will keep serving soon-to-be-revoked certificates until browsers reject them.
3. **ACME account key compromise under `DNS-PERSIST-01`:** Removing DNS API keys shifts all issuance trust onto the ACME account key. Store the account key in HSM/KMS or tightly scoped cluster secrets and set bounded `persistUntil` timestamps when onboarding third-party or ephemeral domains.
4. **mTLS breakage from Client Auth EKU removal:** Never reuse Let's Encrypt certificates for peer-to-peer or control-plane client authentication in `fleet` or `id`.

## 5. Concrete Relevance to `fleet`, `launchpad`, and `id`

- **`launchpad` (Multi-Tenant Custom Domains):** Adopt **`DNS-PERSIST-01`** as the preferred customer-domain onboarding option (a single static `_validation-persist` TXT record replaces fragile CNAME/DNS-API delegation), backed by a hardened ACME account key and optional `persistUntil` windowing.
- **`id` (Self-Hosted Iroh Relays & Direct-IP Nodes):** Let's Encrypt **IP address certificates (GA Jan 2026)** paired with `instant-acme 0.8.6` + `rustls 0.24` (`X25519MLKEM768`) allow direct-IP relay or bootstrap endpoints to serve browser-trusted TLS without requiring a DNS hostname, while ARI handles emergency rotation automatically.
- **`fleet` (Kubernetes / Homelab TLS Hygiene):**
  - Audit all `cert-manager` issuers and any custom renewal timers before **February 2027** to verify **ARI (RFC 9773)** is enabled and zero hardcoded `60`/`80`/`83`-day thresholds remain.
  - Ensure all `rustls` / edge proxies enable **`X25519MLKEM768`** hybrid PQ key exchange and track Let's Encrypt's **Merkle Tree Certificates (MTC)** specs for future PQ authentication.

## 6. Related Catalog Entries

- [rustls 0.23 to 0.24 & ECH (RFC 9849) (2025–2026): PQ X25519MLKEM768, ML-DSA, Split-Mode & CRL CVEs](./rustls-023-to-024-and-ech-rfc9849-2025-2026-pq-x25519mlkem768-mldsa-split-mode-external-buffering-and-crl-cves-for-iroh-id-and-fleet-2026.md)
- [Hickory DNS 0.26.0–0.26.4 (Dec 2026): DoQ, DoH3, RFC 9539, Android DNS & DNSSEC CVE Hardening](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
- [Iroh 1.5 to 1.7: Post-Quantum X25519MLKEM768, Relay v3 & noq Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Sigstore Rekor v2, Cosign v3, TUF & sigstore-rs (2025–2026): Tessera tlog-tiles & RFC 3161 TSA](./sigstore-rekor-v2-cosign-v3-tuf-and-sigstore-rs-2025-2026-tessera-tlog-tiles-rfc3161-tsa-bundles-wasm-drop-and-olpc-canonical-json-for-id-launchpad-and-nix-cache-2026.md)
- [Sigsum v2, C2SP tlog-witness v1.1, ML-DSA-44 & tlog-tiles vs. Reed](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
- [Roughtime (RFC 10049) & Roughenough 2.2.0 (2025–2026): Authenticated Time & Merkle Batching](./roughtime-rfc-10049-and-roughenough-220-2025-2026-authenticated-time-merkle-batching-malfeasance-proofs-ecdsa-p384-pq-mtu-limits-and-vs-nts-rfc3161-for-id-and-fleet-2026.md)
- [RFC 9421 HTTP Message Signatures, FEP-8b32 & Fedify 2.3.17 (2026)](./rfc-9421-http-message-signatures-fep-8b32-object-integrity-proofs-and-fedify-2317-cloudflare-workers-web-bot-auth-and-mldsa-for-id-and-launchpad-2026.md)

## 7. Primary Sources

- [Let's Encrypt: DNS-PERSIST-01: A New Model for DNS-based Challenge Validation (Feb 18, 2026)](https://letsencrypt.org/2026/02/18/dns-persist-01)
- [Let's Encrypt: 6-day and IP Address Certificates are Generally Available (Jan 15, 2026)](https://letsencrypt.org/2026/01/15/6day-and-ip-general-availability)
- [Let's Encrypt: 64-Day Certificate Lifetimes Coming Feb 2027 (Oct 7, 2026)](https://letsencrypt.org/2026/10/07/64-day-certs)
- [Let's Encrypt: Shorter Certificate Lifetimes and Rate Limits (Feb 24, 2026)](https://letsencrypt.org/2026/02/24/rate-limits-45-day-certs)
- [Let's Encrypt: A Post-Quantum Future for Let's Encrypt — Merkle Tree Certificates (Jun 3, 2026)](https://letsencrypt.org/2026/06/03/pq-certs)
- [Let's Encrypt Blog Archive (ARI RFC 9773, EKU Removal, Expiration Email Sunset)](https://letsencrypt.org/blog/)
- [My-SSL: What Is ARI? ACME Renewal Information (RFC 9773) Explained (Sep 15, 2026)](https://my-ssl.com/learn/acme-renewal-information-ari)
- [CertGuard: Let's Encrypt March 2026 Mass Revocation ARI Drill (Sep 3, 2026)](https://www.certguard.app/blog/next-mass-revocation-ari-renewal-window)
- [Encryption Consulting: May 2026 Let's Encrypt ARI Incident & Automation (Dec 4, 2026)](https://www.encryptionconsulting.com/certificate-renewal-automation/)
- [instant-acme (Docs.rs) — Tokio + rustls RFC 8555, ARI & Profiles](https://docs.rs/crate/instant-acme/latest)
- [Tech Solvency: WebPKI / ACME / Let's Encrypt Tracker (Dec 25, 2026)](https://www.techsolvency.com/pqc/webpki/)
