---
slug: activitypub-fep-8b32-fep-ef61-integrity-proofs-jsonld-2026
title: "ActivityPub FEP-8b32 (Object Integrity Proofs) & FEP-ef61 (Portable Objects): Cryptographic Portability & JSON-LD Pitfalls (2025–2026)"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - json-ld-vs-canonical-cbor-federated-signatures.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# ActivityPub `FEP-8b32` (Object Integrity Proofs) & `FEP-ef61` (Portable Objects): Cryptographic Portability & JSON-LD Pitfalls (2025–2026)

## Summary

To solve ActivityPub's single-domain lock-in (where losing a server domain breaks every object URI), **`FEP-8b32` (Object Integrity Proofs)** and **`FEP-ef61` (Portable Objects, `ap://` URIs)** replace domain-bound same-origin checks with W3C `data-integrity/v2` cryptographic **same-owner** verification. However, 2025–2026 spec work exposed a sharp architectural warning: mixing **JSON-LD** and plain **JSON** parsers across federated servers creates exploitable signature/context ambiguities.

## Architecture & Evolution

- **`FEP-8b32` (`#700`, Oct 2025 -> Jun 2026)**:
  - Migrated proof examples and test vectors to W3C **`https://w3id.org/security/data-integrity/v2`** (`@protected` context).
  - Replaced the legacy **same-origin check** recommendation with a **same-owner check**, allowing objects to remain verifiable regardless of which server serves or relays them.
- **`FEP-ef61` (Portable Objects)**:
  - Identifies actors and posts by key-derived `ap://` URIs rather than DNS hostnames and requires `FEP-8b32` proofs so portable content can migrate cleanly across servers without trusting the old instance.

## Design Trade-Offs & Failure Modes

- **JSON-LD vs. Plain JSON Coexistence Hazard**: In `data-integrity/v2`, `@protected` prevents redefining terms in compliant **JSON-LD** processors—but plain **JSON** parsers silently ignore `@context` protection and can interpret the exact same signed payload differently from the originating server, creating signature-smuggling risks (documented in Dec 2025–Jun 2026 SocialHub FEP reviews).
- **Non-Repudiation Privacy Risk**: Added a dedicated "Privacy considerations" section to `FEP-8b32`: signing private or direct messages with persistent object integrity proofs makes leaks cryptographically undeniable forever.
- **Comparison vs. ATProto/DASL**: Unlike JSON-LD context expansion + RDF canonicalization, **[deterministic CBOR (`DAG-CBOR` / `dCBOR42`)](json-ld-vs-canonical-cbor-federated-signatures.md)** avoids external context loaders and parser-differential traps.

## Cross-Platform, Wasm & Android Implications

- Full JSON-LD expansion + URDNA2015/RDFC-1.0 canonicalization adds non-trivial code weight and remote-context security hazards in browser Wasm and mobile clients compared to canonical binary/CBOR signing.

## Concrete Relevance to `developing-today/code`

- **Signed Objects & Protocol Design (`id`, `launchpad`)**: Adopt `FEP-8b32`'s **same-owner over same-origin** principle and avoid signing ephemeral/private messages with long-lived non-repudiable proofs—but choose deterministic binary/CBOR canonicalization over JSON-LD to eliminate parser-differential vulnerabilities.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `FEP-8b32` update `#700` (`2025-10-13`, `data-integrity/v2` `@protected` context, same-owner replacing same-origin, new Privacy considerations section), `FEP-ef61` `ap://` portable objects requiring `FEP-8b32`, and Dec 2025–Jun 2026 SocialHub JSON-LD vs. plain-JSON security discussions are verified from `socialhub.activitypub.rocks`.

## Primary Citations

- [SocialHub — `FEP-8b32: Object Integrity Proofs` Updates (`#700`, Oct 2025–Jun 2026)](https://socialhub.activitypub.rocks/t/fep-8b32-object-integrity-proofs/2725?page=6)
- [SocialHub — `FEP-ef61: Portable Objects`](https://socialhub.activitypub.rocks/t/fep-ef61-portable-objects/3738?page=4)
- [SocialHub — Active Fediverse Enhancement Proposals (FEP) Index](https://socialhub.activitypub.rocks/c/standards/fep/54)
