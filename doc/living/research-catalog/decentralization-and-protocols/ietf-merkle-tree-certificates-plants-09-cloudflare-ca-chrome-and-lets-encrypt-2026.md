# IETF Merkle Tree Certificates (`draft-ietf-plants-merkle-tree-certs-09`), Cloudflare Public CA, Chrome Quantum-Resistant Root Store & Let's Encrypt Roadmap (Late 2026)

- **Slug**: `ietf-merkle-tree-certificates-plants-09-cloudflare-ca-chrome-and-lets-encrypt-2026`
- **Lane**: `decentralization-and-protocols` (`lane2-b064`, single-file additive patch)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [C2SP `tlog-witness` & Sigsum v2 for Cloudflare Nix Binary Cache (Starter)](./c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter.md)
  - [HTTP/3 MASQUE, Cloudflare Privacy Proxy, Mesh & Envoy Hardening (Late 2026 Refresh)](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)
  - [Cloudflare Quiche `0.26`–`0.30.2`: Boring 5 PQ, Zero-Copy Datagrams & FFI Hardening (2026)](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [Cloudflare Pingora `0.8.0`–`0.9.0`: Async HTTP Proxy, Boring 5 & Graceful Upgrades (2026)](./cloudflare-pingora-080-to-090-rust-async-http-proxy-smuggling-h2-cves-boring5-and-graceful-upgrades-2026.md)

## Executive Summary

**Merkle Tree Certificates (MTCs)**—standardized in **`draft-ietf-plants-merkle-tree-certs-09`** (IETF `plants` Working Group, **In WG Last Call**, Dec 2 / Dec 11, 2026; authored by David Benjamin at Google, Devon O'Brien at Apple, Bas E. Westerbaan and Luke Valenta at Cloudflare, and Filippo Valsorda at Geomys)—redesign X.509 WebPKI issuance to survive **post-quantum (PQ) signature sizes** and **shorter certificate lifetimes** ([IETF Datatracker `draft-ietf-plants-merkle-tree-certs-09`](https://datatracker.ietf.org/doc/draft-ietf-plants-merkle-tree-certs/)).

Rather than signing each X.509 certificate individually and appending multiple Signed Certificate Timestamps (SCTs), an MTC Certification Authority (CA) certifies entries by appending `TBSCertificateLogEntry` records (with hashed public keys and zero signatures) to a CA-operated Merkle **issuance log**, collecting cosignatures from external witnesses/mirrors over log subtrees, and serving either a **standalone MTC** or an ultra-compact **landmark-relative MTC** (~**736 bytes**, **zero wire signatures**) to up-to-date relying parties.

Across 2026, ecosystem adoption crystallized rapidly: **Chrome** announced a dedicated **Quantum-resistant Root Store** for MTCs rather than adding traditional PQ X.509 chains ([PostQuantum Chrome Quantum Root Program](https://postquantum.com/security-pqc/chrome-quantum-root-program-merkle-tree-certificates/)); **Cloudflare** completed a multi-billion-cert Chrome Beta 146 pilot (**9% faster median connections**), launched its own **Public CA** (Sep 29, 2026), and accelerated full PQ deployment to **2027** under _Project Quantum Leap_ (Dec 3, 2026, targeting **Q1 2027** production MTCs) ([Cloudflare Public CA Press Release](https://www.cloudflare.com/press/press-releases/2026/cloudflare-announces-public-certificate-authority-for-the-post-quantum-web/), [Cloudflare Project Quantum Leap](https://blog.cloudflare.com/project-quantum-leap)); and **Let's Encrypt** committed to MTCs with staging in late 2026 and production in 2027 ([Ole Hartwig — Let's Encrypt & MTCs](https://ole-hartwig.eu/en/blog/merkle-tree-certificates-lets-encrypt-post-quantum-web-pki)).

## Why Classical X.509 + CT Breaks Under Post-Quantum Signatures

| Scheme                                             | Public Key      | Signature           | Typical TLS Auth Overhead (Leaf + 2 SCTs, Direct Intermediate) |
| -------------------------------------------------- | --------------- | ------------------- | -------------------------------------------------------------- |
| **`Ed25519` (`RFC 8032`) / `ECDSA-P256`**          | `32 B` / `64 B` | `64 B`              | ~`192 B` (3 signatures)                                        |
| **`ML-DSA-44` (`FIPS 204`)**                       | `1,312 B`       | `2,420 B`           | **`7,260 B`** (3 signatures; full chains exceed `10 KB`)       |
| **`ML-DSA-65` (`FIPS 204`)**                       | `1,952 B`       | `3,309 B`           | **`9,927 B`** (3 signatures)                                   |
| **MTC Landmark-Relative (Hourly, ~5.4M certs/hr)** | Leaf key only   | **`0 B`** (omitted) | **`736 B`** (23 SHA-256 hashes; `1,024 B` covers `2^32` certs) |
| **MTC Standalone (2s Checkpoint, ~3,000 certs)**   | Leaf key only   | Cosigner quorum     | **`384 B`** inclusion proof (12 SHA-256 hashes) + cosignatures |

- **Wire & handshake cliff**: Naive PQ X.509 chains with CT SCTs and intermediates push TLS handshakes past **10 KB**, causing middlebox/MTU fragmentation failures (reportedly ~5% of real-world connections) and bloating public CT log storage ~40× as CA/Browser Forum Ballot **`SC-081v3`** reduces maximum certificate lifetimes to **100 days** (Mar 2027) and **47 days** (Mar 2029) ([IETF Datatracker `draft-ietf-plants-merkle-tree-certs-09`](https://datatracker.ietf.org/doc/draft-ietf-plants-merkle-tree-certs/), [InfoQ Cloudflare MTC Coverage](https://www.infoq.com/news/2026/11/cloudflare-merkle-certificates/)).
- **Encryption vs. authentication gap**: By Dec 2026, **73%** of browser connections to Cloudflare already used PQ key exchange, yet authentication remained classical RSA/ECDSA ([Cloudflare Project Quantum Leap](https://blog.cloudflare.com/project-quantum-leap)).

## Protocol Architecture (`draft-ietf-plants-merkle-tree-certs-09`)

### 1. Issuance Logs, Subtrees & C2SP Alignment

- **Inverting CT**: Each CA operates consecutive append-only **issuance logs** (`log_number` in `1..65535`, up to `2^48 - 1` entries per log). Each `TBSCertificateLogEntry` (`<= 65,535 B`) omits signatures and replaces `subjectPublicKeyInfo` with `subjectPublicKeyAlgorithm` + `subjectPublicKeyInfoHash` (SHA-256 of DER SPKI), keeping log storage independent of PQ key/signature size and enabling single-pass verification.
- **Two-subtree interval coverage (Section 4.5)**: Any contiguous log range `[start, end)` is covered by at most two aligned Merkle subtrees (`[left_start, mid)` and `[mid, end)`), each provably consistent with the full log via subtree consistency proofs (`Appendix C` ships accumulated SHA-256 test vectors up to size 130 plus `2^48-1`/`2^64-1` boundary vectors).
- **Direct C2SP v1.1 interoperability (Section 5.3.1)**: Cosigners sign a domain-separated `CosignedSubtree` (`label = "subtree/v1
�"`) explicitly engineered to align with the **`ML-DSA-44`** signature construction in **`c2sp.org/tlog-cosignature@v1.1.0`**, alongside **`c2sp.org/mtc-tlog@v0.1.0`**, **`c2sp.org/tlog-tiles@v1.0.0`**, **`c2sp.org/tlog-witness@v1.1.0`**, and **`c2sp.org/tlog-mirror@v0.1.0`** (Oct 2026). That directly unifies WebPKI MTCs with our Sigsum v2 / `tlog-witness` v1.1 transparency-log stack.

### 2. X.509 Wire Format, Landmarks & Relying-Party State

- **X.509 embedding (Sections 5.5 & 6.2)**:
  - `serialNumber = (log_number << 48) | index` (binds log number and entry index into a 64-bit serial).
  - `signatureAlgorithm = id-alg-mtcProof` (`1.3.6.1.5.5.7.6.67`, omitted parameters); `signatureValue` carries raw `MTCProof` (`extensions`, `uint48 start`, `uint48 end`, `inclusion_proof`, sorted unique `Cosignature` list with GREASE `RFC 8701` support).
  - CA trust anchors use critical extension `id-pe-mtcCertificationAuthority-SHA256` (`1.3.6.1.5.5.7.1.38`, `MTCCertificationAuthority { sigAlg, minSerial, maxSerial }`) and SHOULD be unsigned certificates per **`RFC 9925`** (Feb 2026).
- **Standalone vs. Landmark-Relative Certificates (Sections 6.3–6.4)**:
  - **Standalone**: Issued immediately after a checkpoint job (e.g., every 2s); carries subtree inclusion proof + CA and external cosigner signatures for unupdated or freshly installed clients.
  - **Landmark-relative**: CA allocates periodic **landmarks** (e.g., hourly); browsers predistribute active landmark subtree hashes out of band (e.g., Chromium Component Updater / Firefox Remote Settings) after verifying cosigner consistency. With a 7-day max cert lifetime and 1-hour landmark cadence, relying-party state is bounded to **169 active landmarks (338 subtrees) = `10,816 B`** per CA with SHA-256.
- **Bulk index-based revocation (Section 7.5)**: Updating `minSerial` / `maxSerial` revokes long-expired entries in bulk (allowing logs and mirrors to prune old tiles without breaking older clients), caps monitorable log numbers, and enables surgical distrust of undisclosed or diverging log ranges.

### 3. TLS 1.3 Negotiation & ACME Extensions

- **TLS Trust Anchor IDs (`draft-ietf-tls-trust-anchor-ids-08`, Dec 2, 2026; TLS 1.3 `RFC 9846`)**: Clients advertise compact **single-log landmark groups** (`{caID}.2.{N}.{L}`) or multi-CA **timestamped landmark groups** (`base.V.T`) in `trust_anchors` (never `certificate_authorities`). Servers prefer the landmark-relative cert when matched, falling back to standalone—and MAY periodically send standalone certs (or clients may advertise bare `caID`) to prevent ossification.
- **ACME (`RFC 8555`, Section 9)**: Introduces IANA link relation **`acme-optional-alternate`**. An ACME order transitions to `valid` as soon as the standalone cert is ready; the optional alternate URL serves **`HTTP 202 Accepted`** with `Retry-After` until the next landmark is allocated, then serves the landmark-relative cert. Clients send `Accept: application/pem-certificate-chain-with-properties` to receive `trust_anchor_id` and `trust_anchor_groups` metadata. Routine renewal is recommended at **75%** of lifetime while retaining both old and new certs until expiry so landmark propagation completes seamlessly.

## Ecosystem Deployment Timeline (2026–2027)

- **Google Chrome**: Announced in Feb 2026 that PQ X.509 chains will _not_ enter the standard Chrome Root Store; instead, Chrome is building a **Quantum-resistant Root Store** of MTC authorities and independent mirroring operators. Ran a 6-month **Chrome Beta 146** pilot with Cloudflare (Feb–Aug 2026) serving billions of MTCs and measuring **9% faster median connections** ([PostQuantum](https://postquantum.com/security-pqc/chrome-quantum-root-program-merkle-tree-certificates/), [Quentir Analysis](https://www.quentir.ai/blog/2026/cloudflare-public-ca-merkle-tree-certificates-chrome-quantum-resistant-root-store-29-september-2026)).
- **Cloudflare Public CA & _Project Quantum Leap_**: Announced its own public CA on Sep 29, 2026 (acquiring GlobalSign Root CA key material for legacy compatibility, applying to Chrome/Apple/Microsoft/Mozilla root programs, and requiring ACME Renewal Information). On Dec 3, 2026—citing AI-accelerated cryptanalysis research and the Dec 2, 2026 joint NSA/CISA/ONCD statement—Cloudflare pulled full PQ completion forward by two years to **2027**: internal CA PQ-ready by end of **2026**, free production PQ MTCs in **Q1 2027**, PQ JWTs/TLS/SSH in **Q2 2027**, and all Cloudflare products/vendors PQ by end of **2027** ([Cloudflare Press Release](https://www.cloudflare.com/press/press-releases/2026/cloudflare-announces-public-certificate-authority-for-the-post-quantum-web/), [Cloudflare Project Quantum Leap](https://blog.cloudflare.com/project-quantum-leap), [Red Sift Analysis](https://redsift.com/blog/cloudflare-certificate-authority)).
- **Let's Encrypt**: Issuing ~54% of public TLS certs (~682M active as of Sep 2026), committed on Jun 3, 2026 to MTCs as its PQ certificate architecture, targeting **staging in late 2026** and **production in 2027** ([Ole Hartwig](https://ole-hartwig.eu/en/blog/merkle-tree-certificates-lets-encrypt-post-quantum-web-pki)).

## Failure Modes, Security & Operational Trade-Offs

1. **Log split-view & withholding**: A misbehaving CA can attempt to fork its log or withhold leaf entries. Consistency-only witnesses (`tlog-witness`) detect forks cheaply but do not guarantee data availability; relying parties needing durable transparency must require **mirror cosigners** (`tlog-mirror`) or enforce rapid index-range revocation (`Section 7.5`).
2. **State-loss recovery vs. monitor bounds**: Because a CA recovers from a corrupted/forked log by incrementing `log_number` (`Section 12.2.1`), relying parties must cap `maxSerial` so a rogue CA cannot hide unmonitored entries in a far-future log number (`Section 12.2.2`).
3. **Fingerprinting via landmark staleness (Section 11)**: Unconditionally sending `trust_anchors` landmark timestamps in `ClientHello` passively exposes how recently a client fetched landmark updates; gating on recovery flows or coarse timestamp ticks mitigates tracking.
4. **No unhashed public keys in logs (Section 12.3)**: Hashing SPKIs saves massive PQ storage, but breaks passive CT scans for weak/shared public keys; researchers must fetch keys directly from TLS endpoints.
5. **Malleability & subordinate CAs (Sections 12.6, 12.9)**: `MTCProof` (signatureValue) is malleable (multiple proofs can validate one `TBSCertificate`), so applications must key identifiers on `TBSCertificate`, not the outer `Certificate`. Relying parties must also forbid or name-constrain subordinate non-MTC CAs (`pathLenConstraint=0` alone is insufficient because self-issued certs bypass it).
6. **Evidence vs. speculation**: Spec wire structures, OIDs, size math, C2SP `v1.1` alignment, and Cloudflare's 2026–2027 milestones are verified directly from `draft-ietf-plants-merkle-tree-certs-09` and Cloudflare's official announcements. Production browser rollout dates for Apple/Mozilla/Microsoft root programs and exact Let's Encrypt staging launch dates remain unannounced.

## Cross-Platform, Wasm & Android Implications

- **Android (`id` / `Fleet` clients)**: Mobile clients on intermittent cellular links must keep standalone MTC verification hot (offline/stale landmark fallback) and size their background landmark sync channel (`~10.8 KB` per CA for 7-day/hourly windows) to avoid `ClientHello` fingerprinting or stale-landmark handshake retries.
- **Rust / Wasm / Edge (`Cloudflare` + `Pingora` + `quiche` + `BoringSSL`)**: Because `draft-ietf-plants-merkle-tree-certs-09` uses single-pass SHA-256 leaf hashing and `tlog-cosignature@v1.1.0` (`ML-DSA-44`), Rust/Wasm verifiers can share the exact same Merkle subtree and C2SP checkpoint primitives across both our **Cloudflare Nix binary cache** (`Sigsum v2` / `tlog-witness`) and future **MTC / PQ TLS** tooling.

## Concrete Relevance to Our Projects

- **`Cloudflare` / `Launchpad` / `Fleet` Edge**: Domains proxied behind Cloudflare will receive free PQ MTCs starting **Q1 2027**; origin links should prefer **Cloudflare Tunnel** (PQ key exchange today, PQ auth next) or PQ private-CA origin certs, and ACME clients on self-hosted `Fleet`/`Super` nodes should be audited for **`acme-optional-alternate`** (`HTTP 202` + `Retry-After`) and `application/pem-certificate-chain-with-properties` support before 47-day lifetimes (`SC-081v3`) and MTCs land.
- **Cloudflare Nix Binary Cache & `id` Transparency Stack**: Because `draft-ietf-plants-merkle-tree-certs-09` converges on `c2sp.org/tlog-tiles@v1.0.0`, `tlog-witness@v1.1.0`, and `tlog-cosignature@v1.1.0` (`ML-DSA-44`), standardizing our Nix binary cache and `id` software-attestation logs on C2SP tiled logs + `tlog-witness` v1.1 directly aligns our internal transparency infrastructure with the incoming PQ WebPKI.

## Newly Queued Follow-Ups (`lane2-b065+`)

- `ietf-tls-trust-anchor-ids-08-and-acme-ari-47-day-cert-automation-2026` (`r2` candidate — `draft-ietf-tls-trust-anchor-ids-08`, ACME Renewal Information `RFC 9773`, and `SC-081v3` 47-day automation for `Fleet`/`Super`).
- `c2sp-tlog-tiles-10-and-tlog-mirror-01-static-r2-transparency-log-serving-2026` (`r2` candidate — serving C2SP `tlog-tiles@v1.0.0` and `tlog-mirror@v0.1.0` over Cloudflare R2 / Workers).
- `mls-rfc-9420-pq-ciphersuites-and-mimi-interop-late-2026` (`r2` candidate — MLS PQ hybrid KEMs and MIMI protocol interoperability).

## Citations

- [IETF Datatracker — `draft-ietf-plants-merkle-tree-certs-09` (Merkle Tree Certificates, Dec 2 / Dec 11, 2026)](https://datatracker.ietf.org/doc/draft-ietf-plants-merkle-tree-certs/)
- [Cloudflare Blog — Project Quantum Leap: Cloudflare will be fully post-quantum in 2027 (Dec 3, 2026)](https://blog.cloudflare.com/project-quantum-leap)
- [Cloudflare Press Release — Cloudflare Announces Public Certificate Authority for the Post-Quantum Web (Sep 29, 2026)](https://www.cloudflare.com/press/press-releases/2026/cloudflare-announces-public-certificate-authority-for-the-post-quantum-web/)
- [PostQuantum — Chrome Quantum-Resistant Root Program & Merkle Tree Certificates (Dec 12, 2026)](https://postquantum.com/security-pqc/chrome-quantum-root-program-merkle-tree-certificates/)
- [Quentir — Cloudflare Public CA, Merkle Tree Certificates & Chrome Quantum-Resistant Root Store (Sep 29, 2026)](https://www.quentir.ai/blog/2026/cloudflare-public-ca-merkle-tree-certificates-chrome-quantum-resistant-root-store-29-september-2026)
- [InfoQ — Cloudflare Launches Post-Quantum Certificate Authority with Merkle Tree Certificates (Nov 2026)](https://www.infoq.com/news/2026/11/cloudflare-merkle-certificates/)
- [Red Sift — Cloudflare Certificate Authority Analysis](https://redsift.com/blog/cloudflare-certificate-authority)
- [Ole Hartwig — Merkle Tree Certificates & Let's Encrypt's Post-Quantum Web PKI Path (2026)](https://ole-hartwig.eu/en/blog/merkle-tree-certificates-lets-encrypt-post-quantum-web-pki)
