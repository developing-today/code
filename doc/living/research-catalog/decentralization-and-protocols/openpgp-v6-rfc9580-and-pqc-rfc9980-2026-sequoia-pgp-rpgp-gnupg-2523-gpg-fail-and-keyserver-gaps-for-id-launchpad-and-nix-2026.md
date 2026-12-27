# OpenPGP v6 (RFC 9580) & Post-Quantum OpenPGP (RFC 9980, June 2026): Sequoia-PGP, rPGP, GnuPG 2.5.23, `gpg.fail`, and Interop Gaps for `id`, `Launchpad`, and Nix

- **Category**: Decentralization & Protocols — Post-Quantum Cryptography, Artifact Signing, E2EE Formats, Rust Crypto Libraries, and Supply-Chain Security
- **Status**: Living Research Reference (Verified December 2026)
- **Program Alignment**: Research Library (`#20785`), `id`, `Launchpad`, `Fleet`, Cloudflare Nix Binary Cache
- **Primary Standards**: IETF **RFC 9580** (OpenPGP v6, July 2024) and IETF **[RFC 9980](https://www.rfc-editor.org/rfc/rfc9980.html)** (_Post-Quantum Cryptography in OpenPGP_, Proposed Standard, June 2026)
- **Primary Implementations**: [`rPGP`](https://github.com/rpgp/rpgp) (pure Rust, MIT/Apache-2.0), Sequoia-PGP (Rust, LGPL-2.0-or-later / GPL CLI), Proton GopenPGP (`v3.4.1`, Go), GnuPG `2.5.23` (C, GPL-3.0)
- **Last Verified**: 2026-12-27

## 1. Executive Summary & Architectural Verdict for `developing-today/code`

In June 2026, the IETF published **[RFC 9980](https://www.rfc-editor.org/rfc/rfc9980.html)** (_Post-Quantum Cryptography in OpenPGP_, Proposed Standard, authored by S. Kousidis [BSI], J. Roth & F. Strenzke [MTG AG], and A. Wussler [Proton AG]), extending **RFC 9580** (OpenPGP v6, July 2024) with hybrid **ML-KEM + ECC** encryption, hybrid **ML-DSA + ECC** signatures, and standalone **SLH-DSA** signatures. At the same time, calendar year 2026 exposed the deepest fracture in OpenPGP's 28-year history:

1. **Standards-track PQC shipped, but public key distribution lags**: RFC 9980 standardizes `ML-KEM-768+X25519`, `ML-KEM-1024+X448`, `ML-DSA-65+Ed25519`, `ML-DSA-87+Ed448`, and standalone `SLH-DSA`, with independent implementations in **rPGP** (`pqc` feature), **Sequoia-PGP** (`sq 1.4.0-pqc.1`), and **Proton GopenPGP** (`v3.4.1`). However, `keys.openpgp.org` still rejected OpenPGP v6 (`RFC 9580`) keys in mid-2026, leaving v6/PQC keys dependent on out-of-band or Autocrypt/vCard exchange ([Post-Quantum PGP field test](https://www.hermandaniel.com/blog/20260530-post-quantum-pgp/)).
2. **`gpg.fail` (39C3) validated the "never shell out to `gpg`" rule**: Fourteen flaws disclosed at 39C3 (11 affecting GnuPG, 2 affecting Minisign `trusted-comment`, and a Cleartext Signature Framework [CSF] substitution attack affecting both GnuPG and Sequoia) showed how decades of backwards-compatible packet parsing, ambiguous CLI defaults, and CSF create high-severity verification bypasses ([LWN `gpg.fail` analysis](https://lwn.net/Articles/1054220/), [GnuPG Jan 22, 2026 response](https://gnupg.com/20260122-39C3_reply_gpg_fail.html)).
3. **GnuPG / LibrePGP ecosystem split hit Linux distros in 2026**: GnuPG 2.4 (the last IETF OpenPGP-aligned branch) reached EOL in June 2026 while GnuPG 2.5 defaulted to incompatible `LibrePGP` keys—forcing Fedora to debate `FreePG` patches vs. migrating away ([LWN Fedora and GPG 2.5](https://lwn.net/Articles/1055053/)). In September 2026, GnuPG `2.5.23` added partial RFC 9980/9580 interop via `"9980 mode"`, but still lacked RFC 9580/9980 key generation ([OpenPGP overview](https://en.wikipedia.org/wiki/OpenPGP)).
4. **Clear boundary for `id`, `Launchpad`, `Fleet`, and Nix**: Do **not** adopt OpenPGP for new native identity, E2EE sync, or Nix binary-cache attestation—purpose-built primitives (`X-Wing`/`HPKE`, `SCITT`/`COSE`, `Sigstore Rekor v2`, `Sigsum v2`, `Keyhive`) avoid OpenPGP's packet-parser surface and keyserver fragmentation. Where external OpenPGP interop is mandatory (Git commit verification, Debian/RPM package verification, Delta Chat/Autocrypt), embed **pure-Rust `rPGP` (MIT/Apache-2.0)** with `wasm` and `pqc` enabled, `malformed-artifact-compat` **disabled**, and **Cleartext Signature Framework (CSF) rejected**.

## 2. Protocol Architecture: RFC 9580 (v6) & RFC 9980 (Post-Quantum, June 2026)

### 2.1 RFC 9580 (OpenPGP v6 Crypto Refresh, July 2024)

RFC 9580 modernized the legacy RFC 4880 format by:

- **Eliminating 32-bit short key IDs** in new packet structures in favor of full 32-byte (SHA-256) v6 fingerprints, closing collision-based key-spoofing attacks.
- **Fixing signature version confusion** and introducing **SEIPDv2** authenticated encryption (AEAD) plus **Argon2** S2K for secret-key protection.
- **Separating v6 keys cleanly from legacy v4 cruft**, which improved cryptographic clarity at the cost of breaking backwards-compatible Web of Trust signatures when migrating from v4 to v6.

### 2.2 RFC 9980 (Post-Quantum Cryptography in OpenPGP, June 2026)

Primary source: [RFC 9980 HTML](https://www.rfc-editor.org/rfc/rfc9980.html) and [RFC Editor Info](https://www.rfc-editor.org/info/rfc9980/).

RFC 9980 extends RFC 9580 with three post-quantum algorithm families designed to remain secure if either classical ECC or the post-quantum lattice primitive is broken (for hybrid constructions) or via hash-based assumptions alone (for `SLH-DSA`):

| Mechanism                                 | Algorithms Standardized in RFC 9980                              | Purpose & Interop Notes                                                                                                                                                                                                                                                                                                                                           |
| :---------------------------------------- | :--------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Composite Public-Key Encryption (KEM)** | `ML-KEM-768 + X25519` (mandatory baseline), `ML-KEM-1024 + X448` | Combines classical ECDH shared secret (`X25519-KEM` / `X448-KEM`) with NIST FIPS 203 `ML-KEM` encapsulation. At the 10th OpenPGP Email Summit (Apr 2026), implementers confirmed v4 encryption subkeys are permitted **only** for `ML-KEM-768 + X25519` to ease transition ([10th Summit Minutes](https://www.openpgp.org/community/email-summit/2026/minutes/)). |
| **Composite Public-Key Signatures**       | `ML-DSA-65 + Ed25519`, `ML-DSA-87 + Ed448`                       | Combines classical EdDSA with NIST FIPS 204 `ML-DSA`. Targets RFC 9580 v6 keys; contrasts sharply with LibrePGP's encryption-only ML-KEM stance.                                                                                                                                                                                                                  |
| **Standalone Hash-Based Signatures**      | `SLH-DSA` (formerly SPHINCS+)                                    | Conservative stateless hash-based signature fallback for long-lived code/package signing roots without relying on lattice assumptions, trading larger signature sizes for minimal hardness assumptions.                                                                                                                                                           |

_Comparison with other Lane 2 PQC specs_: Unlike IETF **X-Wing** (`./ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md`), which provides a compact standalone hybrid KEM combiner for HPKE/TLS/NATS, RFC 9980 embeds hybrid KEM and hybrid signature combiners inside OpenPGP's multi-packet certificate/subkey wire format.

## 3. Implementation Landscape in Late 2026

| Implementation                           | Language & License                         | RFC 9580 (v6) & RFC 9980 (PQC) Status                                                                                                                                                  | Wasm / Android & Build Notes                                                                                                                                                                 |
| :--------------------------------------- | :----------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **[rPGP](https://github.com/rpgp/rpgp)** | Pure Rust (**MIT / Apache-2.0**)           | Comprehensive RFC 9580 (`0.14+`); RFC 9980 behind Cargo `pqc` feature (renamed from `draft-pqc`).                                                                                      | First-class **`wasm`** Cargo feature; zero OpenSSL/C dependency; powers **Delta Chat**, `debian-packaging`, `rpm`, `oct-git`, `signstar`, and `rsop` (Stateless OpenPGP CLI).                |
| **Sequoia-PGP**                          | Rust (**LGPL-2.0-or-later** lib / GPL CLI) | Comprehensive RFC 9580 (`2.0.0+`); RFC 9980 in `sq 1.4.0-pqc.1` (backed by Sequoia & Red Hat).                                                                                         | OpenSSL-backed PQC builds require **OpenSSL 3.5+** (ships on Ubuntu 26.04, absent on Debian 12 / Ubuntu 24.04); LGPL/GPL license requires compliance review for static mobile/Wasm bundling. |
| **Proton GopenPGP**                      | Go (MIT)                                   | RFC 9580 (`3.0.0+`) & RFC 9980 (`v3.4.1-proton`); Proton co-authored RFC 9980.                                                                                                         | Go runtime footprint makes it heavy for Wasm/embedded Rust hosts compared to `rPGP`.                                                                                                         |
| **GnuPG (`2.5.x`)**                      | C (**GPL-3.0**)                            | Defaulted to incompatible **LibrePGP**; `2.4` EOL June 2026. **`2.5.23`** (Sep 2026) added partial RFC 9980/9580 `"9980 mode"`, **without** key generation.                            | Large legacy C parser surface; poor fit for sandboxed mobile/Wasm or high-assurance automated verification.                                                                                  |
| **RNP (Thunderbird)**                    | C++ (BSD-2-Clause)                         | Partial RFC 9580 (`0.18`); Apr 2026 Summit noted classic RNP failed to load entire keyrings containing new-format PQC keys, forcing Thunderbird to consider shipping two RNP versions. | Highlights keyring-level forward-compatibility fragility in legacy C++ parsers.                                                                                                              |

## 4. Security Failure Modes: `gpg.fail` (39C3) & Operational Pitfalls

### 4.1 What `gpg.fail` Exposed (Dec 2025 – Jan 2026)

At 39C3 (Dec 2025), researchers Lexi Groves (`49016`) and Liam Wachter published 14 findings across OpenPGP and Minisign (`gpg.fail`), triggering intense debate on `oss-security` and LWN ([LWN `gpg.fail`](https://lwn.net/Articles/1054220/), [GnuPG response](https://gnupg.com/20260122-39C3_reply_gpg_fail.html)):

- **Detached-signature multiple-plaintext confusion (`dev.gnupg.org/T7903`, fixed Oct 22, 2025)**: Appending arbitrary plaintext to a detached signature caused `gpg --decrypt` to display unverified attacker text alongside a valid signature check.
- **SHA-1 digest downgrade (`dev.gnupg.org/T7904`, fixed Oct 22, 2025)**: A GnuPG bug allowed downgrading the digest algorithm to SHA-1 (GnuPG confirmed the bug while noting exploitation would require a SHA-1 second-preimage attack).
- **`--not-dash-escaped` forgery, path-overwrite prompts, and memory corruption**: Researchers demonstrated signature forgery under `--not-dash-escaped`, crafted prompts tricking users into overwriting arbitrary files, and a C memory-corruption flaw potentially reaching RCE.
- **Cleartext Signature Framework (CSF) substitution (GnuPG & Sequoia)**: Even memory-safe Sequoia was affected by OpenPGP's legacy CSF design flaw allowing signed-content substitution while retaining apparent cryptographic verification. Both GnuPG and modern OpenPGP guidelines recommend avoiding CSF altogether (or strictly reading only `--output`).
- **Minisign `trusted-comment` injection (2 flaws)**: Demonstrates that even minimalist non-PGP tools fail when metadata fields are parsed ambiguously or displayed without strict framing.

_Distinction_: GnuPG maintainers disputed the real-world exploitability of several findings (attributing them to social engineering or non-recommended flags), while downstream security reviewers (including Demi Marie Obenour on LWN) noted additional unfixed parser EOF/packet-bounds weaknesses and compressed-signature DoS vectors in GnuPG.

### 4.2 Deployment & Ecosystem Failure Modes in 2026

1. **Keyserver v6 black hole**: Uploading an RFC 9580 v6 / RFC 9980 PQC key to `keys.openpgp.org` failed with `Error: OpenPGP v6 (RFC 9580) is not yet supported` as of mid-2026, forcing out-of-band key distribution.
2. **Silent keyring poisoning**: Legacy parsers (such as classic RNP in Thunderbird) could fail to load an entire keyring when encountering a single v6/PQC packet.
3. **Lenient-parser traps**: `rPGP` explicitly isolates historical OpenPGP quirks behind an opt-in `malformed-artifact-compat` feature (disabled by default)—a direct warning against lenient verification in security-critical pipelines.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm & Browser**: Pure-Rust **`rPGP`** compiles to `wasm32` via `--features wasm,pqc` with zero C/OpenSSL toolchain requirements, whereas OpenSSL-backed Sequoia PQC builds hit an OpenSSL `3.5+` cliff on older Linux LTS images and cannot target `wasm32-unknown-unknown` without switching crypto backends.
- **Android (`Launchpad`)**: Embedding `rPGP` directly inside Rust/UniFFI libraries avoids shipping GPL-3.0 `gpg` subprocesses, eliminates shell-argument/TTY-pinentry hazards, and works identically offline on Android 16KB-page ARM64 devices (as proven in production by **Delta Chat**, see `./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md`).

## 6. Concrete Relevance to `id`, `Launchpad`, `Fleet` & Cloudflare Nix Cache

1. **Keep native `id`/`Fleet`/Nix trust on non-PGP modern stacks**:
   - Use **X-Wing / HPKE** (`RFC 9180` + `ML-KEM-768+X25519`) for hybrid PQC transport/envelope encryption rather than OpenPGP packets.
   - Use **Sigsum v2 / SCITT (`RFC 9943`) / Sigstore Rekor v2** (with `ML-DSA` or `Ed25519` transparency logs) for Cloudflare Nix binary cache and `Launchpad` artifact provenance instead of OpenPGP Web-of-Trust or keyservers.
2. **Standardize on `rPGP` (MIT/Apache-2.0) for any required OpenPGP interop**:
   - If `id` or `Fleet` needs to verify external OpenPGP-signed Git commits, `.deb`/`.rpm` upstream packages, or Delta Chat/Autocrypt keys, depend on `rPGP` (`pgp` crate) with `default-features = false`, `pqc` enabled when verifying RFC 9980 artifacts, and `malformed-artifact-compat` **strictly disabled**.
3. **Hard verification invariants derived from `gpg.fail`**:
   - Never accept OpenPGP **Cleartext Signature Framework (CSF)** inputs in automated pipelines; require binary detached signatures verified against exact expected byte slices and pinned full fingerprints.
   - Reject compressed-packet bombs (enforce strict decompression size caps) and never rely on untrusted comment/filename metadata for output paths.

## 7. Cross-Links & Related Research

- [IETF X-Wing (draft-11) & HPKE (RFC 9180) Hybrid ML-KEM-768 + X25519](./ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md)
- [IETF SCITT (RFC 9943), COSE Receipts (RFC 9942) & SCRAPI vs. Rekor v2 & Sigsum](./ietf-scitt-rfc9943-cose-receipts-rfc9942-and-scrapi-2026-tamper-evident-transparency-logs-ai-agent-receipts-vs-sigstore-rekor-v2-and-sigsum-for-id-launchpad-and-nix-cache-2026.md)
- [Sigstore Rekor v2, Cosign v3, TUF & `sigstore-rs`](./sigstore-rekor-v2-cosign-v3-tuf-and-sigstore-rs-2025-2026-tessera-tlog-tiles-rfc3161-tsa-bundles-wasm-drop-and-olpc-canonical-json-for-id-launchpad-and-nix-cache-2026.md)
- [Sigsum v2, C2SP tlog-witness v1.1 & ML-DSA-44](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
- [Delta Chat v2, Chatmail Relays & WebXDC over Iroh](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)
- [NATS Server 2.15.4 Post-Quantum ML-DSA-44 & X-Wing](./nats-server-2154-post-quantum-mldsa44-xwing-auth-callout-jetstream-durability-and-jan-2027-release-policy-2026.md)
- [Signal SPQR Triple Ratchet (ML-KEM) vs. Keyhive BeeKEM](./signal-spqr-triple-ratchet-ml-kem-braid-hax-fstar-ccs26-and-machine-code-verification-vs-keyhive-beekem-for-id-2026.md)

## 8. Primary Sources

- [RFC 9980 — Post-Quantum Cryptography in OpenPGP (IETF Proposed Standard, June 2026)](https://www.rfc-editor.org/rfc/rfc9980.html) & [RFC Editor Info Page](https://www.rfc-editor.org/info/rfc9980/).
- [rPGP — Pure-Rust Permissively Licensed OpenPGP (`github.com/rpgp/rpgp`)](https://github.com/rpgp/rpgp) — `wasm`, `pqc` (RFC 9980), and `malformed-artifact-compat` features.
- [Minutes of the 10th OpenPGP Email Summit (April 4, 2026)](https://www.openpgp.org/community/email-summit/2026/minutes/) — v4 `X25519+ML-KEM-768` subkey rule, RNP keyring failure, and HQC status.
- [LWN.net — Responses to `gpg.fail` (Jan 21, 2026)](https://lwn.net/Articles/1054220/) — 39C3 disclosures across GnuPG, Minisign, and OpenPGP CSF.
- [GnuPG — Putting Recent GnuPG Security Reports into Context (Jan 22, 2026)](https://gnupg.com/20260122-39C3_reply_gpg_fail.html) — `T7903`, `T7904`, and maintainer response.
- [LWN.net — Fedora and GPG 2.5 (Jan 26, 2026)](https://lwn.net/Articles/1055053/) — LibrePGP split, GnuPG 2.4 EOL (June 2026), and FreePG downstream maintenance.
- [Herman Daniel — Two Independent Post-Quantum PGP Implementations (May 30, 2026)](https://www.hermandaniel.com/blog/20260530-post-quantum-pgp/) — Sequoia `sq 1.4.0-pqc.1`, Proton GopenPGP `v3.4.1`, `keys.openpgp.org` v6 rejection, and OpenSSL 3.5+ build cliff.
- [OpenPGP Overview (RFC 9580, RFC 9980, GnuPG 2.5.23 `9980 mode`)](https://en.wikipedia.org/wiki/OpenPGP).
