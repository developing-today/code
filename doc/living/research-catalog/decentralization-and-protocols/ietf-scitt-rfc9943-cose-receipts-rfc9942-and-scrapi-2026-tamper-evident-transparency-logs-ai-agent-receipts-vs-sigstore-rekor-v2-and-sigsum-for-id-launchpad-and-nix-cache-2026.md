# IETF SCITT (`RFC 9943`), COSE Receipts (`RFC 9942`), and SCRAPI (2026): Tamper-Evident Transparency Logs and AI Agent Provenance vs. Sigstore Rekor v2, Sigsum v2, and C2PA for `id`, `launchpad`, and Cloudflare Nix Cache

- **Status**: Living Research Reference (Verified December 2026)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Primary Issue Reference**: Refs #20785
- **Scope**: IETF Supply Chain Integrity, Transparency, and Trust (`RFC 9943`), COSE Receipts (`RFC 9942`), SCITT Reference APIs (SCRAPI, Proposed Standard RFC Dec 2026), offline Merkle inclusion/consistency verification, late-2026 AI agent provenance profiles, and architectural trade-offs versus Sigstore Rekor v2, Sigsum v2, Trillian Tessera (`tlog-tiles`), and C2PA for `developing-today/code`.
- **Related Catalog Notes**:
  - [C2PA 2.3–2.5, `c2pa-rs 0.92`, and `RFC 9942` COSE Receipts for `id` and `launchpad`](./c2pa-23-to-25-and-c2pa-rs-092-2025-2026-jumbf-cose-content-credentials-cawg-did-web-ssrf-wasm-hardening-and-rfc9942-for-id-and-launchpad-2026.md)
  - [Sigstore Rekor v2, Cosign v3, TUF, and `sigstore-rs` with Tessera `tlog-tiles`](./sigstore-rekor-v2-cosign-v3-tuf-and-sigstore-rs-2025-2026-tessera-tlog-tiles-rfc3161-tsa-bundles-wasm-drop-and-olpc-canonical-json-for-id-launchpad-and-nix-cache-2026.md)
  - [Sigsum v2, C2SP `tlog-witness` v1.1, ML-DSA-44, and `tlog-tiles`](./sigsum-v2-c2sp-tlog-witness-v11-mldsa44-and-tlog-tiles-vs-reed-2026.md)
  - [Trillian Tessera, C2SP `tlog-tiles`, and Static Object Storage](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)
  - [C2SP `tlog-witness` and Sigsum v2 for Cloudflare Nix Binary Cache (Starter)](./c2sp-tlog-witness-and-sigsum-v2-for-cloudflare-nix-binary-cache-starter.md)
  - [Roughtime (`RFC 10049`) and `roughenough 2.2.0` Authenticated Time vs. NTS and `RFC 3161`](./roughtime-rfc-10049-and-roughenough-220-2025-2026-authenticated-time-merkle-batching-malfeasance-proofs-ecdsa-p384-pq-mtu-limits-and-vs-nts-rfc3161-for-id-and-fleet-2026.md)

## 1. Executive Summary

2026 marked the formal standardization of the IETF **SCITT (Supply Chain Integrity, Transparency, and Trust)** stack across three Proposed Standard RFCs:

1. **Architecture (`RFC 9943`, June 2026)**: Standardizes single-issuer **Signed Statements** (enveloped `COSE_Sign1`, `RFC 9052`), **Transparency Services (TS)** that validate registration policies and append statements to an append-only Verifiable Data Structure (VDS), and **Transparent Statements** that carry offline-verifiable **Receipts** in the COSE unprotected header (label `394`) ([`RFC 9943`](https://www.rfc-editor.org/info/rfc9943/); [Conserver.io SCITT Deep Dive, Oct 6, 2026](https://www.conserver.io/deep-dives/scitt-supply-chain-integrity-transparency-and-trust)).
2. **COSE Receipts (`RFC 9942`, June 2026)**: Standardizes compact CBOR/COSE encodings for Merkle inclusion and consistency proofs (VDS/VDP extension points, with `RFC 9162` SHA-256 Merkle trees as the concrete baseline), unifying receipt verification across SCITT, C2PA, and custom transparency logs ([`draft-ietf-cose-merkle-tree-proofs`](https://datatracker.ietf.org/doc/html/draft-ietf-cose-merkle-tree-proofs-17)).
3. **SCRAPI (Proposed Standard RFC, December 2026)**: Standardizes the HTTP GET/POST REST API (`draft-ietf-scitt-scrapi-11` -> RFC) for discovering TS keys (`/.well-known/scitt-keys` and `/{kid_value}`), submitting Signed Statements, polling with `Retry-After` for asynchronous receipt issuance, and preventing post-registration deletion ([IETF SCITT WG](https://datatracker.ietf.org/wg/scitt/); [`draft-ietf-scitt-scrapi-11`](https://datatracker.ietf.org/doc/draft-ietf-scitt-scrapi/)).

Crucially, `RFC 9943` **does not require a blockchain or distributed consensus network**: a single operator (such as `developing-today` running a static-tile log on Cloudflare R2 + Workers) can operate a Transparency Service because the append-only Merkle structure plus independent **Auditors** make equivocation or deletion cryptographically detectable. In late 2026, SCITT has also become the primary IETF convergence point for **AI agent action provenance** (`draft-lemonnier-scitt-decision-provenance-04`, `draft-thaha-scitt-agent-execution-evidence-04`, `draft-das-scitt-decision-rcpt-00`, `draft-jones-scitt-dual-receipt-02`) and **privacy-preserving lifecycle logging** (e.g., vCon hashing via `scittles` / DataTrails so logs commit to hashes without exposing private payloads).

## 2. Protocol Mechanics: Envelopes, Receipts & Verification Order

### 2.1 Core Data Model (`RFC 9943` + `RFC 9942`)

- **Signed Statement**: A `COSE_Sign1` (CBOR tag `18`, `RFC 9052`) signed by an **Issuer** over a payload (either an inline SBOM/attestation or a 32-byte SHA-256 digest of a private artifact/capsule, leaving the unprotected header empty at signing time).
- **Registration & Receipt Embedding**: The Issuer (or Client) submits the Signed Statement to a Transparency Service via SCRAPI (`POST`). After enforcing its Registration Policy, the TS appends the entry to its VDS and returns a **`RFC 9942` COSE Receipt**. The receipt is then attached inside the Signed Statement's **COSE unprotected header under label `394`**, turning it into a **Transparent Statement** — which remains a valid Signed Statement and can even be **counter-registered in multiple independent Transparency Services** without breaking the original Issuer signature ([`RFC 9943`](https://www.rfc-editor.org/info/rfc9943/); [`draft-templeman-scitt-measurement-capsule-01`](https://datatracker.ietf.org/doc/draft-templeman-scitt-measurement-capsule/)).
- **Strict Offline Verification Order (`RFC 9942`)**:
  - **Inclusion Proof**: First apply the Merkle inclusion proof to the candidate entry bytes to compute the candidate Merkle root; second attach that root as the COSE `Sign1` payload and verify the TS signature against the TS public key. Relying Parties need **only the Receipt and TS public key — zero live access to the TS database**.
  - **Consistency Proof**: First verify the TS signature on the newer `COSE_Sign1` tree head; second verify the consistency proof linking the earlier root to the newer root.

### 2.2 SCRAPI Operational Contract (Dec 2026)

- **Key Discovery**: `GET /.well-known/scitt-keys` (and `/{kid_value}` sub-resource) registered under `RFC 8615`.
- **Asynchronous Registration**: Clients `POST` a Signed Statement and poll the returned status resource honoring `Retry-After` headers until the TS batches the Merkle tree head and returns the `RFC 9942` receipt.
- **Abuse Controls**: SCRAPI mandates that if a TS does not require client authentication, it **MUST** implement rate limiting or DoS mitigations (a natural fit for **Privacy Pass `RFC 9576`** or Cloudflare Workers rate limits).

## 3. SCITT vs. Sigstore Rekor v2, Sigsum v2, and C2PA (Late 2026)

| System                                            | Wire / Proof Format                                                      | Trust & Witnessing Model                                                                                            | Primary Strength                                                                                                                 | Key Trade-Off / Gap                                                                                                                        |
| :------------------------------------------------ | :----------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- |
| **IETF SCITT (`RFC 9943` + `RFC 9942` + SCRAPI)** | Binary **CBOR / `COSE_Sign1`** + unprotected header label `394` receipts | Single-operator TS + external **Auditors**; VDS-extensible (`RFC 9162` baseline); supports multi-TS re-registration | Compact binary receipts ideal for Wasm, Android, embedded/IoT, C2PA, and AI agent decision audit trails; clean hash-only privacy | Younger OSS server/Rust ecosystem than Sigstore/Sigsum; split-view protection still depends on active external Auditors or C2SP witnesses. |
| **Sigstore Rekor v2 + Tessera**                   | JSON / Protobuf bundles + `tlog-tiles` + `RFC 3161` TSA                  | Public Good Rekor + Fulcio OIDC short-lived certs + TUF roots                                                       | De facto standard for container/GitHub Actions/OSS CI signing (`cosign v3`, `sigstore-rs`)                                       | Heavier JSON/OIDC/TUF stack; `sigstore-rs` dropped Wasm support; less suited to binary/offline/embedded COSE ecosystems.                   |
| **Sigsum v2 + C2SP `tlog-witness` v1.1**          | Minimalist ASCII checkpoints + `tlog-tiles` + cosigned witness quorum    | Explicit **quorum witnessing** (`M`-of-`N` witnesses) with ML-DSA-44 PQ support                                     | Strongest lightweight split-view resistance for static object-storage logs (e.g., Cloudflare R2 Nix binary cache)                | Narrower statement/metadata envelope than SCITT COSE; no native C2PA/vCon/agent-receipt profile ecosystem.                                 |
| **C2PA 2.3–2.5 (`c2pa-rs 0.92`)**                 | JUMBF boxes carrying `COSE_Sign1` manifests + `RFC 9942` receipts        | Trust lists + CAWG identity + optional SCITT/`RFC 9942` transparency                                                | End-to-end media provenance & asset bindings                                                                                     | Domain-specific to media/content credentials rather than general supply-chain or agent logs.                                               |

## 4. Late-2026 AI Agent & Authorization Receipt Profiles

Between July and December 2026, a wave of IETF SCITT individual drafts targeted **verifiable audit trails for autonomous AI agents and authorization decisions** ([IETF SCITT WG](https://datatracker.ietf.org/wg/scitt/)):

- **What a Transparency Log Can and Cannot Prove (`draft-das-scitt-decision-rcpt-00`, Dec 2, 2026)**: Emphasizes a critical security boundary — a SCITT receipt proves **what an Issuer committed to and when (non-repudiation and tamper-evidence)**, _not_ that the Issuer's claim is truthful or that unlogged actions never occurred.
- **Dual-Receipt & Decision Provenance (`draft-jones-scitt-dual-receipt-02`, Nov 20, 2026; `draft-lemonnier-scitt-decision-provenance-04`, Dec 14, 2026; `draft-thaha-scitt-agent-execution-evidence-04`, Dec 14, 2026)**: Bind a software release or AI agent execution trace to an independent policy evaluation statement (e.g., SpiceDB/Cedar/OpenFGA decision) via dual receipts.
- **Crypto-Shredding & Hash-Only Privacy (`draft-kamimura-scitt-vcp-07`, Nov 24, 2026; Conserver.io vCon)**: Because registered SCITT entries **cannot be deleted** from an append-only log, privacy-sensitive systems MUST register **salted/keyed hashes or encrypted capsules** rather than plaintext PII so erasure obligations can be met via crypto-shredding while keeping Merkle proofs intact.

## 5. Failure Modes & Cross-Platform (`wasm32`, Android, Rust) Implications

1. **Split-View Equivocation Without External Auditing**: A single-operator TS can serve two different Merkle trees to two Relying Parties unless independent Auditors gossip/checkpoint tree heads (combine a SCITT SCRAPI front end with a **C2SP `tlog-witness` / Tessera `tlog-tiles`** backend on Cloudflare R2 to get both compact `RFC 9942` COSE receipts and witnessed split-view resistance).
2. **PII Permanence Trap**: Never place raw user identifiers, prompts, or emails in a SCITT Signed Statement payload. Always hash canonicalized payloads (e.g., SHA-256 of JCS / CBOR deterministic encoding) or commit to encrypted blobs.
3. **Rust / Wasm / Android Ergonomics**: Because SCITT relies on standard **CBOR + `COSE_Sign1` (`coset` / `ciborium`) + SHA-256 Merkle proofs**, a pure-Rust `RFC 9942` receipt verifier compiles cleanly to `wasm32-unknown-unknown` (`id-web`) and `aarch64-linux-android` (`launchpad`) with tiny binary footprint and zero OpenSSL/JSON-canonicalization headaches (contrasting with `sigstore-rs`'s Wasm drop and OLPC canonical JSON pitfalls).

## 6. Concrete Relevance to `developing-today/code`

- **Cloudflare R2 Nix Binary Cache & Release Provenance**: Keep **Sigsum v2 / C2SP `tlog-tiles`** as the simplest witnessed log for Nix NAR hashes today, and evaluate exposing a **SCRAPI + `RFC 9942` receipt adapter** over the same R2 static-tile backend so `id`, `launchpad`, and C2PA artifacts share one binary COSE receipt verifier.
- **Autonomous Agent & Patch-Series Auditability (`fleet` / `id`)**: For high-stakes autonomous workflows (deploy approvals, patch-series manifests, credential grants), registering a SHA-256 hash of `MANIFEST.json` or an authorization decision as a SCITT Signed Statement gives offline-verifiable, tamper-evident history without storing private repo contents in the log.

## 7. Open Questions & Follow-Up Verification

1. **Track Final RFC Number for SCRAPI**: Confirm the assigned RFC number once the December 2026 SCRAPI Proposed Standard finishes RFC Editor publication and check interoperability test vectors (`draft-gruszka-scitt-statement-identification-07`, Dec 21, 2026).
2. **Audit Pure-Rust `RFC 9942` Receipt Crates**: Verify whether `c2pa-rs` or standalone Rust crates (`coset` + Merkle proof helpers) expose a clean reusable `no_std`/Wasm `RFC 9942` verifier we can share across `id` and `launchpad`.
3. **Queue Next Lane 2 Follow-Up**: Refresh our OHTTP note with **`draft-ietf-ohai-chunked-ohttp-08`** (RFC Editor Queue 296), Rust `bhttp 0.8.0` (Rust 2024), Cloudflare OHTTP Gateway closed beta, `pvcli`, and Post-Quantum Privacy Pass (Nov 5, 2026).

## 8. References

1. [RFC Editor — `RFC 9943`: An Architecture for Trustworthy and Transparent Digital Supply Chains (Jun 2026)](https://www.rfc-editor.org/info/rfc9943/) — Core SCITT architecture, Signed Statements, Transparency Services, Auditors, and Transparent Statements.
2. [IETF Datatracker — SCITT Working Group (`scitt`)](https://datatracker.ietf.org/wg/scitt/) — Lists `RFC 9943` (Jun 2026), SCRAPI Proposed Standard RFC (Dec 2026), and late-2026 AI agent/provenance/decision-receipt profiles.
3. [IETF Datatracker — `draft-ietf-scitt-scrapi-11`: SCITT Reference APIs](https://datatracker.ietf.org/doc/draft-ietf-scitt-scrapi/) — HTTP GET/POST registration, `/.well-known/scitt-keys`, `Retry-After` polling, rate-limiting, and non-deletion threat model.
4. [IETF Datatracker — `draft-ietf-cose-merkle-tree-proofs-17` (Published as `RFC 9942`)](https://datatracker.ietf.org/doc/html/draft-ietf-cose-merkle-tree-proofs-17) — CBOR/COSE Receipts, VDS/VDP extension points, and strict inclusion/consistency proof verification order.
5. [Conserver.io — SCITT: Supply Chain Integrity, Transparency and Trust (Oct 6, 2026)](https://www.conserver.io/deep-dives/scitt-supply-chain-integrity-transparency-and-trust) — Summary of `RFC 9943`, `RFC 9942`, SCRAPI, single-operator transparency model, and vCon hash-only logging (`scittles` / DataTrails).
6. [IETF Datatracker — `draft-templeman-scitt-measurement-capsule-01` (Oct 27, 2026)](https://datatracker.ietf.org/doc/draft-templeman-scitt-measurement-capsule/) — Concrete `COSE_Sign1` tag 18 batch-root registration and unprotected header label `394` receipt placement per `RFC 9943`.
7. [IETF Datatracker — `draft-kamimura-scitt-vcp-07`: VeritasChain SCITT Profile (Nov 24, 2026)](https://www.ietf.org/archive/id/draft-kamimura-scitt-vcp-07.html) — Crypto-shredding pattern and completeness-aware external anchoring for SCITT audit trails.
