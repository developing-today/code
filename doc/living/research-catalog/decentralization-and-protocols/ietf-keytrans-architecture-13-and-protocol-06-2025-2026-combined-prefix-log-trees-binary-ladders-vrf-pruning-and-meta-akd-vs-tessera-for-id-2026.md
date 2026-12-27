# IETF Key Transparency (`architecture-13` & `protocol-06`, 2025–2026): Combined Prefix+Log Trees, Binary Ladders, VRF Pruning & Meta AKD vs. Tessera for `id`

- **Slug**: `ietf-keytrans-architecture-13-and-protocol-06-2025-2026-combined-prefix-log-trees-binary-ladders-vrf-pruning-and-meta-akd-vs-tessera-for-id-2026`
- **Lane**: `decentralization-and-protocols` (`lane2-b121`, single-file additive patch)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Related**:
  - [Trillian Tessera, C2SP `tlog-tiles` & Transparent Keyservers (2026)](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)
  - [MLS RFC 9420 Post-Quantum & MIMI Interoperable Messaging (2026)](./mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026.md)
  - [Oblivious HTTP (RFC 9458) & Binary HTTP (RFC 9292) Privacy Relays (2026)](./oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026.md)
  - [SD-JWT (RFC 9901), SD-CWT & `did:webvh` 1.0–2.0-alpha vs. `did:plc` & UCAN (2026)](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)
  - [IETF Merkle Tree Certificates (`plants-09`), Cloudflare CA, Chrome & Let's Encrypt (2026)](./ietf-merkle-tree-certificates-plants-09-cloudflare-ca-chrome-and-lets-encrypt-2026.md)
  - [IETF SCITT (RFC 9943), COSE Receipts (RFC 9942) & SCRAPI vs. Rekor v2 & Sigsum (2026)](./ietf-scitt-rfc9943-cose-receipts-rfc9942-and-scrapi-2026-tamper-evident-transparency-logs-ai-agent-receipts-vs-sigstore-rekor-v2-and-sigsum-for-id-launchpad-and-nix-cache-2026.md)

## Executive Summary

End-to-end encrypted protocols (MLS [RFC 9420], Double Ratchet, Noise) protect message payloads only if participants fetch authentic public keys; a compromised directory server can still perform active key-substitution attacks. By December 2026, the IETF Key Transparency (`keytrans`) working group reached two major milestones: **`draft-ietf-keytrans-architecture-13`** (December 3, 2026) entered the **RFC Editor Queue** (`Awaiting Editor Assignment`, Informational) after completing SECDIR, GENART, and ARTART IETF Last Call reviews, while **`draft-ietf-keytrans-protocol-06`** (November 2, 2026, 80 pages, Standards Track) matured the wire format and cryptographic algorithms for a versioned, privacy-preserving key-value transparency log ([IETF `keytrans` WG](https://datatracker.ietf.org/wg/keytrans/), [Key Transparency Architecture](https://ietf-wg-keytrans.github.io/draft-arch/draft-ietf-keytrans-architecture.html), [Key Transparency Protocol `-06`](https://datatracker.ietf.org/doc/draft-ietf-keytrans-protocol/)). Alongside IETF standardization, Meta rolled out Key Transparency to **Messenger** on November 20, 2025—extending WhatsApp's 2023 Rust **Auditable Key Directory (`akd`)** deployment to billions of multi-device key entries with ~2-minute epochs and Cloudflare's live public auditor ([Key Transparency Comes to Messenger](https://engineering.fb.com/2025/11/20/security/key-transparency-comes-to-messenger/)).

For `developing-today/code`—especially **`id`** (accountable handle/key bindings and anonymous MLS/Iroh group credentials), **`launchpad`** (mobile/Android key verification without manual safety-number comparison), and **`fleet`**—IETF `keytrans` closes the exact gap left by plain append-only `tlog-tiles` (Trillian Tessera): it delivers **$O(\log N)$ latest-version search and monitoring proofs** without downloading the entire log, supports **GDPR-compatible pruning and cryptographic erasure**, and adds **non-interactive Credentials** (`Standard` and `Provisional`) for anonymous messaging.

## Architecture & Protocol Evolution (`CONIKS` -> `SEEMless` -> `Merkle^2` / `OPTIKS` -> `keytrans-06`)

### 1. Combined Tree (`Prefix Tree` + `Left-Balanced Log Tree`)

Plain append-only logs (Certificate Transparency RFC 6962, C2SP `tlog-tiles`) prove append-only consistency efficiently, but cannot prove that a returned key is the *latest* version for a user without full-log scanning. Conversely, a standalone Merkle prefix tree supports $O(\log N)$ search proofs, but cannot cheaply prove that nothing was silently deleted between epochs. Drawing on `Merkle^2` and `OPTIKS`, `draft-ietf-keytrans-protocol-06` combines both ([Key Transparency Protocol `-06`](https://datatracker.ietf.org/doc/draft-ietf-keytrans-protocol/)):

- **History-independent Prefix Tree**: Maps `VRF(label || version)` (`RFC 9381`) to an HMAC-based commitment `HMAC(Kc, opening || label || version || UpdateValue)`. Removing expired leaves collapses parent nodes back to canonical form, enabling storage pruning. Leaf hashes use domain separator `0x02`, prefix parents use `0x03`.
- **Left-Balanced Log Tree**: Each log entry stores `(uint64 timestamp_ms, HashValue prefix_tree_root)` (domain separators `0x00` for leaves, `0x01` for parents). Arbitrary numbers of prefix-tree updates can be **batched** into a single log entry for high write throughput.
- **Implicit Binary Search Tree & Frontier**: Log entries are navigated via an implicit BST (`i_root = 2^floor(log2(n)) - 1`) to enforce **monotonically increasing timestamps** in $O(\log N)$ steps and maintain a compact client-side **frontier** plus heads of **full (balanced) subtrees**.

### 2. Binary Ladders, Distinguished Log Entries & Pruning

- **Binary Ladders**: To prove that version `v` is the *greatest* version of a label at a log entry, the server returns a non-interactive sequence of prefix-tree inclusion/non-inclusion proofs probing powers of two minus one (`0, 1, 3, 7, ...`) until the first non-inclusion, followed by binary search down to `v` (max version `2^32 - 1`). Redundant lookups across log entries in the same response are omitted via left-inclusion / right-non-inclusion deduplication.
- **Reasonable Monitoring Window (`RMW`) & Distinguished Log Entries**: A deterministic recursive rule marks roughly one log entry per `RMW` as **distinguished**. Distinguished status is *stable* (once distinguished, always distinguished) and acts as a common synchronization point so contacts only monitor recently inserted keys until their direct path intersects the next distinguished entry.
- **Maximum Lifetime & Pruning**: Operators may set `optional<uint64> maximum_lifetime` (`> RMW`). Once a log entry ages past `maximum_lifetime`, searches skip it (recursing right) without binary ladders—allowing the server to prune historical prefix-tree versions and retain only $O(\log N)$ expired log entries while keeping the *most recent* version of every active label unexpired.
- **Deduplicated `CombinedTreeProof`**: Packs `timestamps`, `prefix_proofs`, `prefix_roots`, and a batched `InclusionProof` in algorithm-traversal order so prover and verifier run identical queue-driven logic with minimal wire overhead.

### 3. Three Deployment Modes & Fork Detection

| Deployment Mode (`DeploymentMode`) | Trust Assumption | Client Monitoring Burden | Best Fit |
| --- | --- | --- | --- |
| **`contactMonitoring` (`1`)** | No third party; relies on owner + contact monitoring + OOB/anonymous fork checks | High for recently inserted keys (tracks `MonitorMapEntry` until next distinguished entry); requires OOB/OHTTP fork checks | Decentralized or single-operator deployments avoiding third-party trust |
| **`thirdPartyManagement` (`2`)** | Service operator and Third-Party Manager do not collude | Lowest (manager runs log; operator signs `UpdateTBS` with `leaf_public_key`, handles `skipped_versions` on desync) | Web/ephemeral clients prone to local state loss |
| **`thirdPartyAuditing` (`3`)** | Service operator and Third-Party Auditor do not collude | Low (server bundles `AuditorTreeHead` within `max_auditor_lag`; auditor verifies `AuditorUpdate` diffs asynchronously) | High-scale messaging (WhatsApp/Messenger + Cloudflare model) |

- **Partition-Resistant Fork Detection**: Even with linearizable consistency proofs, a malicious log can show permanent forked views to isolated user groups unless clients cross-check `DistinguishedHead` root lists via a **third-party auditor/manager**, an **anonymous channel** (e.g., Oblivious HTTP [RFC 9458]), or **peer-to-peer gossip** (e.g., QR/Iroh peer exchange). Any detected fork yields non-repudiable cryptographic evidence.
- **Non-Interactive Credentials (`Standard` & `Provisional`)**: For anonymous group messaging (MLS with encrypted handshakes or Sealed Sender), senders fetch their own `SearchResponse` and embed a `Credential` inside encrypted messages. Recipients verify `Standard` credentials offline against recently cached distinguished log entries; `Provisional` credentials (for brand-new keys) pass initial verification and finalize via a sender-supplied `CredentialUpdate` once the next distinguished entry lands.

### 4. Registered Cipher Suites (`draft-ietf-keytrans-protocol-06`, Section 17.1)

| Value | Cipher Suite | Hash | Signature | VRF (`RFC 9381`) | `VRF.Np` | `Nc` |
| --- | --- | --- | --- | --- | --- | --- |
| `0x0001` | `KT_128_SHA256_P256` (`Recommended: Y`) | SHA-256 | ECDSA P-256 | `ECVRF-P256-SHA256-TAI` | 81 B | 16 B |
| `0x0002` | `KT_128_SHA256_Ed25519` (`Recommended: Y`) | SHA-256 | Ed25519 (RFC 8032) | `ECVRF-EDWARDS25519-SHA512-TAI` (32 B trunc) | 80 B | 16 B |

Both suites fix `Hash.Nh = 32`, `VRF.Nh = 32`, and `Kc = 0xd821f8790d97709796b4d7903357c3f5`. Notably, **no post-quantum cipher suite** (e.g., ML-DSA + PQ VRF) is standardized yet in `-06`; future suites require IANA Specification Required registration via `kt-reg-review@ietf.org`.

## Production Deployments & Comparative Landscape (`2025`–`2026`)

- **Meta Messenger & WhatsApp (`akd` Rust crate)**: Meta deployed Key Transparency to WhatsApp in 2023 and expanded it to **Messenger** on November 20, 2025 using its open-source Rust **Auditable Key Directory (`akd`)** library (based on SEEMless / Parakeet) with **Cloudflare** operating an independent third-party auditor and public Key Transparency Dashboard ([Deploying KT at WhatsApp](https://engineering.fb.com/2023/04/13/security/whatsapp-key-transparency/), [Key Transparency Comes to Messenger](https://engineering.fb.com/2025/11/20/security/key-transparency-comes-to-messenger/)). Because Messenger indexes per-device keys for multi-device accounts, Meta publishes epochs roughly **every 2 minutes** with **hundreds of thousands of new keys per epoch** across **billions of entries**, optimizing `akd` lookup/verification proofs so proof size no longer grows linearly with per-key version history.
- **Federated Key Transparency (`FKT`) for IETF MIMI / MLS**: Academic Rust evaluations (building on `akd`'s Ordered Zero-Knowledge Set `oZKS` + a `k=3`-of-`n=5` cross-provider witness quorum) bind full `SHA256(TLS Serialize(MLS KeyPackage))` hashes into `/fetchKeyMaterial` responses, reporting **8.2 KiB compressed** (`32.8 KiB` uncompressed, 4.0× reduction) end-to-end responses at 100,000-user scale ([Federated Key Transparency](https://vtechworks.lib.vt.edu/server/api/core/bitstreams/75ae8daa-9030-4507-9f7c-620606130667/content)).
- **Related WG Activity**: `draft-santhoshmohan-keytrans-private-labels-00` (November 30, 2026) explores privacy-preserving client-verifiable labels so even third-party managers learn less about plaintext handles ([IETF `keytrans` WG](https://datatracker.ietf.org/wg/keytrans/)).
- **KT (`keytrans-06`) vs. Trillian Tessera (`tlog-tiles`)**: Tessera excels at **public, static CDN-served artifact logs** (Nix `.narinfo`, CT certificates, release manifests) where full-log auditing is expected and zero-compute freezing is prized. IETF `keytrans` excels at **private, high-churn user-key directories** where access control, $O(\log N)$ latest-version proofs, and GDPR erasure (`delete opening + prune expired VRF outputs`) are mandatory.

## Failure Modes, Privacy & Cross-Platform Implications

1. **Client State Loss**: Completely stateless clients gain nothing beyond a server/auditor signature. If a mobile app reinstalls or a web client clears IndexedDB during the `RMW` or `max_auditor_lag`, it loses fork/omission detection for recent keys; `architecture-13` recommends `thirdPartyManagement` (or waiting past `RMW`) for ephemeral web clients.
2. **Primary vs. Secondary Identity Binding Trap**: Putting an opaque internal UUID in KT while resolving `username -> UUID` outside KT completely defeats KT—a compromised server can swap the username-to-UUID mapping. Primary immutable identities must map to public keys, while mutable secondary identities (handles/usernames) must themselves be KT labels mapping to the primary identity.
3. **Access-Control Leakage & Revoked Contacts**: KT guarantees that once access to a label is revoked, a former contact cannot learn whether new versions were inserted—even while still allowed to run `ContactMonitor` (which servers MUST keep permitting, e.g., authenticated by presenting the prior commitment `opening`).
4. **GDPR Right to Erasure**: Deleting the HMAC `opening` and raw `UpdateValue` immediately makes historical commitments computationally unrecoverable; VRF outputs are removed from the active prefix tree immediately and purged completely once older log entries pass `maximum_lifetime`.
5. **Wasm & Android (`id` / `launchpad`)**: `KT_128_SHA256_Ed25519` relies solely on SHA-256, HMAC-SHA256, Ed25519, and `ECVRF-EDWARDS25519-SHA512-TAI`—all compact, pure-Rust `no_std`/Wasm-friendly primitives with ~80-byte VRF proofs and no X.509/ASN.1 parser surface, fitting cleanly into `id` web (Wasm) and Android (`launchpad` JNI/UniFFI).

## Verified Facts vs. Vendor Claims vs. Speculation

- **Verified primary facts**: `draft-ietf-keytrans-architecture-13` (Dec 3, 2026) is in the IESG RFC Editor Queue (`Awaiting Editor Assignment`); `draft-ietf-keytrans-protocol-06` (Nov 2, 2026) defines the combined prefix+log tree, binary ladders, `RMW`, `maximum_lifetime` pruning, `Standard`/`Provisional` credentials, 3 deployment modes, `CombinedTreeProof`, and two IANA cipher suites (`0x0001` P-256, `0x0002` Ed25519) (`datatracker.ietf.org`); `draft-santhoshmohan-keytrans-private-labels-00` published Nov 30, 2026.
- **Operator-reported / benchmarked metrics**: Meta Messenger KT (Nov 20, 2025) publishes ~2-minute epochs with hundreds of thousands of keys/epoch across billions of entries audited by Cloudflare (`engineering.fb.com`); FKT academic Rust prototype reports 8.2 KiB compressed `/fetchKeyMaterial` responses at 100k users (`vtechworks.lib.vt.edu`).
- **Forward-looking / architectural inference**: Timeline for `draft-ietf-keytrans-protocol` WGLC/RFC publication, post-quantum VRF/signature cipher suite registration, and deploying an `id` KT service on Cloudflare Workers/Durable Objects + R2.

## Concrete Relevance to `developing-today/code` (`id`, `launchpad`, `fleet`, `cloudflare`)

1. **`id` Handle & Device-Key Directory (`KT_128_SHA256_Ed25519`)**: Use `keytrans-06`'s primary/secondary identity model—bind mutable `@handle -> id_root_pubkey` and immutable `id_root_pubkey -> device_key_bundle / MLS KeyPackages` as separate KT labels—eliminating unauthenticated handle-to-UUID resolution while keeping user directories private under access control.
2. **Anonymous MLS / Iroh Group Credentials**: Reuse `keytrans-06` `Standard` and `Provisional` `Credential` structs inside encrypted MLS handshake messages or Iroh peer handshakes so peers verify sender identity offline against cached distinguished heads without leaking social-graph lookups to a directory server.
3. **OHTTP + P2P Gossip Fork Detection**: Pair `id`'s `ContactMonitor` mode with **Oblivious HTTP (RFC 9458)** (already evaluated for Cloudflare Workers) and Iroh peer-to-peer `DistinguishedHead` root-list gossip (`compare_roots`) so `id` can detect directory equivocation even without a centralized third-party auditor.
4. **Clear Boundary with Trillian Tessera**: Keep **Trillian Tessera / C2SP `tlog-tiles`** on Cloudflare R2 for public artifact logs (Nix `.narinfo` cache, `fleet` OTA manifests, `roc-arcade` cartridge digests) and reserve **IETF `keytrans` (`Ed25519`)** for private, high-churn user/device identity directories requiring $O(\log N)$ latest-version proofs and GDPR erasure.
