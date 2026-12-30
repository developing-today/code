---
slug: json-ld-vs-canonical-cbor-federated-signatures
title: "JSON-LD (FEP-8b32) vs. Canonical DAG-CBOR/DRISL (ATProto/DASL) for Federated Signatures"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - activitypub-fep-8b32-fep-ef61-integrity-proofs-jsonld-2026.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# JSON-LD (`FEP-8b32`) vs. Canonical `DAG-CBOR`/`DRISL` (`ATProto`/`DASL`) for Federated Signatures

## 1. Architecture & Evolution

Cryptographically signing portable federated records (so any relay or peer can verify authorship by key rather than trusting an origin DNS domain) requires a **deterministic byte representation** of structured data. Two competing paradigms dominate decentralized social and identity protocols in 2026:

1. **JSON-LD + RDF Dataset Canonicalization (`FEP-8b32`, W3C Data Integrity `eddsa-rdfc-2022`)**: ActivityPub's `FEP-8b32` adopts W3C `data-integrity/v2` (`@protected` context) and **RDFC-1.0** (formerly **URDNA2015**). To sign or verify a document, the implementation must: (a) resolve external `@context` URLs and expand JSON-LD into an RDF dataset of quads; (b) run graph-isomorphism blank-node canonicalization (`RDFC-1.0`) to emit sorted N-Quads for both the document and the proof-options object; (c) SHA-256 hash both strings (`proofOptionsHash || transformedDocumentHash`, 64 bytes); and (d) verify an Ed25519 signature ([Security Analysis of VC Verification Pipelines, arXiv:2611.04461](https://arxiv.org/html/2611.04461), [W3C RDF Dataset Canonicalization](https://www.w3.org/TR/2022/WD-rdf-canon-20221124/)).
2. **Canonical Binary CBOR (`DAG-CBOR` / `DASL` `DRISL` / `dCBOR42`, AT Protocol)**: ATProto and **DASL** (_Data-Addressed Structures & Links_) explicitly reject byte-deterministic JSON for hashing/signing. Instead, records serialize via **DRISL** (updated Oct 22, 2026)—a strict `cborc-42` profile of RFC 8949 CBOR where every semantic value has **exactly one valid byte sequence**: map keys are sorted by encoded key bytes, integers use shortest-form encoding, IEEE 754 `NaN`/`±Infinity`/`-0.0` are forbidden (avoiding floats altogether is recommended), and content-addressed links use **CBOR Tag 42** wrapping `0x00` + binary CIDv1 (`0x71` DRISL or `0x55` raw, SHA-256) ([DASL DRISL Spec, Oct 22, 2026](https://dasl.ing/drisl.html), [ATProto Data Model](https://atproto.com/specs/data-model), [`atproto-dasl` Concepts](https://atproto-crates.com/concepts.html)).

## 2. Head-to-Head Comparison

| Dimension                       | JSON-LD + `RDFC-1.0` (`FEP-8b32`)                                                                                                  | Canonical `DAG-CBOR` / `DRISL` (`ATProto` / `DASL`)                                                        |
| :------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| **Canonicalization Algorithm**  | JSON-LD `@context` expansion → RDF quads → blank-node graph canonicalization (`RDFC-1.0` / URDNA2015)                              | Single-pass deterministic CBOR (`cborc-42`): sorted encoded keys, shortest ints, no `NaN`/inf, Tag 42 CIDs |
| **Network I/O During Verify**   | Risk of external `@context` fetches unless every context is strictly allowlisted/bundled locally                                   | **Zero network I/O** (`atproto-dasl` / `drisl` is 100% pure offline byte verification)                     |
| **Parser-Differential Surface** | **High**: Plain JSON parsers ignore `@protected` `@context` terms, enabling signature-smuggling differentials (`FEP-8b32` reviews) | **Minimal**: Decoders can enforce `canonical=true` (rejecting any non-canonical CBOR byte stream outright) |
| **DoS Attack Surface**          | **Poison-graph DoS** in RDFC-1.0 blank-node permutation recursion (requires strict call-limit caps, `arXiv:2611.04461`)            | **Linear `O(n)`** bounded parsing with simple size/depth limits                                            |
| **Schema Evolution**            | Open-world RDF vocabulary URIs (`@context`), complex to lock down                                                                  | Explicit Lexicon/NSID schemas (`$type`), schema-agnostic canonical round-trip                              |
| **Wasm & Mobile Footprint**     | Heavy (JSON-LD processor + RDFC-1.0 canonicalizer + bundled contexts)                                                              | Tiny (`serde` + pure-Rust `drisl` / `ciborium` compiles cleanly to compact `wasm32` & Android `.so`)       |
| **Signature Malleability**      | Depends on cryptosuite (`eddsa-rdfc-2022` Ed25519)                                                                                 | ATProto explicitly enforces `SignaturePolicy::LowSOnly` for ECDSA (`atproto-identity`)                     |

## 3. Canonicalization Attack Surface & Failure Modes

1. **JSON-LD Poison-Graph Denial of Service**: Because `RDFC-1.0` (URDNA2015) resolves blank-node symmetries via recursive permutation hashing (`Hash N-Degree Quads`), adversarial graphs with symmetric blank nodes can trigger exponential CPU exhaustion unless verifiers enforce strict RDFC-1.0 call limits ([arXiv:2611.04461](https://arxiv.org/html/2611.04461), [W3C URDNA2015 Spec](https://www.w3.org/community/reports/credentials/CG-FINAL-rdf-dataset-canonicalization-20221009/)).
2. **Remote Context SSRF / Availability & `@protected` Bypass**: Fetching remote `@context` documents during verification exposes verifiers to SSRF, cache-poisoning, and availability failures; meanwhile, mixing JSON-LD verifiers with plain-JSON consumers creates classic parser differentials where a signed payload validates under `@protected` JSON-LD rules but is interpreted differently by a plain-JSON app ([Companion `FEP-8b32` Deep Dive](./activitypub-fep-8b32-fep-ef61-integrity-proofs-jsonld-2026.md)).
3. **ATProto JSON-to-CBOR Translation Pitfall**: Handing raw ATProto JSON (`{"$link": "..."}` or `{"$bytes": "..."}`) directly to a generic CBOR encoder produces ordinary 1-key maps instead of CBOR Tag 42 CIDs or byte strings, silently computing the **wrong CID**—implementations must translate via a DRISL-aware layer (e.g., `atproto_dasl::atproto_json`) and forbid trailing concatenated bytes after a DRISL object ([`atproto-crates` Concepts](https://atproto-crates.com/concepts.html), [DASL DRISL Spec](https://dasl.ing/drisl.html)).
4. **Non-Repudiation Privacy Risk**: Regardless of wire format (`FEP-8b32` or `DRISL`), attaching persistent cryptographic signatures to private/DM payloads makes leaked messages permanently undeniable; use ephemeral/deniable MACs for private messaging and reserve public-key signatures for public/archival records.

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm (`Launchpad` / Browser) & Android (`id`)**: A pure-Rust `DRISL`/`DAG-CBOR` verifier (`atproto-dasl` or minimal custom `cborc-42` codec) adds only tens of kilobytes to a `wasm32` bundle and runs in microseconds with zero network fetches, zero external context caches, and trivial Kani/Miri verification—whereas shipping a full JSON-LD + RDFC-1.0 stack in browser Wasm bloats bundle size and widens the untrusted-input attack surface.

## 5. Decision Record for `id` Portable Records

- **Canonical Format**: Standardize `id` portable signed records on **deterministic binary CBOR (`DRISL` / `cborc-42` profile)** with **Ed25519** signatures and **BLAKE3/SHA-256** content-addressed links—enforcing strict canonical-decode rejection (`canonical=true`, no trailing bytes, no floats, sorted encoded keys) and **same-owner over same-origin** verification.
- **ActivityPub Interop Boundary**: Treat JSON-LD / `FEP-8b32` strictly as an **edge gateway adapter** (using bundled static `@context` maps, zero remote fetches, and strict RDFC-1.0 call limits) only if/when bridging outward to Fediverse instances—never as `id`'s internal canonical signing format.

## 6. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `RDFC-1.0` (URDNA2015) blank-node canonicalization steps, `eddsa-rdfc-2022` dual-hash concatenation (`proofOptionsHash || transformedDocumentHash`), and Poison Graph DoS / call-limit mitigations (`arxiv.org/html/2611.04461`, `w3.org/TR/2022/WD-rdf-canon-20221124/`); `DRISL` (`cborc-42`) rules (Oct 22, 2026: sorted encoded keys, shortest ints, forbidden `NaN`/inf/`-0.0`, Tag 42 + `0x00` binary CIDs, no concatenated trailing bytes) and ATProto's explicit rule that JSON is never byte-deterministic (`dasl.ing/drisl.html`, `atproto.com/specs/data-model`, `atproto-crates.com/concepts.html`).
- **Speculation / Design Recommendation**: Standardizing `id` internal records on `DRISL`/`cborc-42` with JSON-LD isolated to an optional Fediverse bridge is an architectural recommendation for `developing-today/code`.

## 7. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id`**: Use `DRISL`-profile canonical CBOR for all signed identity documents, device certificates, and portable records; keep private DMs on deniable session MACs rather than persistent non-repudiable proofs.
- **`Launchpad` & `Roc`**: Verify signed manifests and arcade catalog metadata in browser Wasm (`< 250 KB` budget) using a tiny `no_std` canonical CBOR verifier—never pulling JSON-LD/RDFC into the web host.
- **`Super` & `Fleet`**: Content-address immutable records and blobs with deterministic CIDs so `Fleet` caches and `Super` indexes deduplicate identically across Rust, TypeScript, and mobile clients.

## 8. Primary Citations

- [DASL — `DRISL` Specification (Deterministic Representation for Interoperable Structures & Links, Oct 22, 2026)](https://dasl.ing/drisl.html)
- [AT Protocol — Data Model Specification (`DRISL-CBOR` & Blessed CIDs)](https://atproto.com/specs/data-model)
- [`atproto-crates` — `atproto-dasl` & Deterministic `DRISL` Concepts](https://atproto-crates.com/concepts.html)
- [arXiv:2611.04461 — Security Analysis of Verifiable Credential Pipelines: JSON-LD/RDFC Canonicalization Attack Surface](https://arxiv.org/html/2611.04461)
- [W3C — RDF Dataset Canonicalization (`URDNA2015` / `RDFC-1.0`)](https://www.w3.org/TR/2022/WD-rdf-canon-20221124/)
- [SocialHub — `FEP-8b32` Object Integrity Proofs & JSON-LD Discussions (2025–2026)](https://socialhub.activitypub.rocks/t/fep-8b32-object-integrity-proofs/2725?page=6)
