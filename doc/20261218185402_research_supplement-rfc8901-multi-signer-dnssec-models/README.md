# Research Supplement: RFC 8901 -- Multi-Signer DNSSEC Models

- **Batch**: `21513-b359` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E475`-`E477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Huque, P. Aras, J. Dickinson, J. Vcelak, and D. Blacka, _Multi-Signer DNSSEC Models_, RFC 8901 -- https://www.rfc-editor.org/rfc/rfc8901

## 1. The Multi-Provider DNSSEC Validation Problem (E475)

When a zone is served simultaneously by two or more independent authoritative DNS providers that each perform their own online DNSSEC signing (distinct `ZSK`s and/or `KSK`s), naive independent signing breaks DNSSEC validation: a validating resolver that caches the `DNSKEY` RRset from Provider A and then queries a data RRset + `RRSIG` from Provider B will fail validation (`SERVFAIL`) because Provider B's `ZSK` is absent from Provider A's cached `DNSKEY` RRset.

RFC 8901 specifies **two operational models** that ensure any resolver caching `DNSKEY` from one provider can validate responses signed by any other provider without sharing private keys:

- **Model 1 (Common KSK, Unique ZSK per Provider)**:
  - A shared `KSK` (managed externally by the zone owner or a central controller) signs the combined `DNSKEY` RRset containing the shared `KSK` plus **every provider's public `ZSK`**.
  - Each provider signs zone data with its own private `ZSK` and publishes the unified `DNSKEY` + `RRSIG(DNSKEY)`.
- **Model 2 (Unique KSK and Unique ZSK per Provider)**:
  - Each provider maintains its own independent `KSK` and `ZSK`, and the parent zone publishes **`DS` records for ALL providers' `KSK`s**.
  - Every provider imports all peer providers' public `ZSK`s (and optionally `KSK`s) into its apex `DNSKEY` RRset and signs that combined `DNSKEY` RRset with its own `KSK` (so either provider's `DNSKEY` response validates against the parent `DS` RRset AND verifies every peer's `ZSK` signatures).

## 2. Apex Record Synchronization and Algorithm/NSEC Constraints (E476)

- **Apex `NS` and `DNSKEY` Consistency**: Both models require every provider to serve the complete multi-provider `NS` RRset and the combined `DNSKEY` RRset (including all active peer `ZSK` public keys).
- **Cryptographic Algorithm Compatibility (RFC 4035 / 6840)**: All providers MUST use the **same DNSSEC signing algorithm(s)** (or every provider must sign the zone with every algorithm present in the parent `DS` RRset), because RFC 6840 Section 5.11 requires that if a `DS` record exists for algorithm X, every RRset in the zone must have a valid `RRSIG` using algorithm X.
- **NSEC vs. NSEC3 Coexistence**: Providers do NOT need identical `NSEC`/`NSEC3` denial-of-existence parameters (one may use `NSEC` white lies while another uses `NSEC3` opt-out), provided neither mixes `NSEC` and `NSEC3` in a single negative response and every denial-of-existence record is signed with a `ZSK` present in the combined `DNSKEY` RRset.

## 3. Rollover Coordination and Spec-Gen Invariants (E477)

- **ZSK Rollover Pre-Publication**: Before Provider B starts signing RRsets with a new `ZSK_B2`, `ZSK_B2` MUST be imported into Provider A's `DNSKEY` RRset and waited out for at least one `DNSKEY` TTL; conversely, `ZSK_B1` MUST NOT be removed from Provider A's `DNSKEY` RRset until Provider B stops signing with `ZSK_B1` and cached `RRSIG`s expire.
- **Multi-Signer DNSSEC Test Targets**:
  1. Verify a resolver caching `DNSKEY` from Provider A successfully validates an `A`/`AAAA` + `RRSIG` response served by Provider B under Model 2.
  2. Verify omitting Provider B's `ZSK` from Provider A's `DNSKEY` RRset causes cross-provider validation to fail (`BOGUS` / `SERVFAIL`).
  3. Verify parent `DS` RRset containing an algorithm not signed by Provider B fails RFC 6840 algorithm-completeness validation.
  4. Verify adding a new provider follows safe key-import order (`ZSK` pre-publication -> `DS` publication -> `NS` delegation).
- **Primary Source**: S. Huque, P. Aras, J. Dickinson, J. Vcelak, and D. Blacka, _Multi-Signer DNSSEC Models_, RFC 8901 -- https://www.rfc-editor.org/rfc/rfc8901
