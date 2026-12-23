# Research Supplement: RFC 9364 (BCP 237) -- DNS Security Extensions (DNSSEC) (E541-E543)

- **Batch**: `21513-b408` (`code-producer-seat`)
- **Track**: Track E (`E541-E543`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `01b25a55a101c2e13d7e8c705c32c2d6b81518a8`
- **Primary Source**:
  - IETF RFC 9364 / BCP 237 (Best Current Practice, February 2023, P. Hoffman): https://www.rfc-editor.org/info/rfc9364/

## 1. Specification Summary

**RFC 9364 (BCP 237)** (_DNS Security Extensions (DNSSEC)_, Best Current Practice, February 2023) serves three purposes without modifying the underlying wire specifications:

1. Summarizes the canonical specification set that defines modern DNSSEC (the third iteration, following undeployed RFC 2065 and RFC 2535).
2. Establishes as an **Internet Best Current Practice** that DNSSEC should be used for **origin authentication of DNS data**.
3. Provides a **single authoritative citation target** (`RFC 9364` / `BCP 237`) for downstream specifications that reference DNSSEC.

## 2. Core Specification Triad and Notable Extensions

1. **Core DNSSEC Triad (updated by RFC 6840)**:
   - **RFC 4033**: DNSSEC overview and resolution impact.
   - **RFC 4034**: DNSSEC resource records (`DNSKEY`, `RRSIG`, `NSEC`, `DS`).
   - **RFC 4035**: DNS protocol modifications for signing, serving, resolving, and validating DNSSEC-signed data.
2. **Operational & Automation Extensions Indexed by RFC 9364**:
   - **RFC 5011**: Automated updates of DNSSEC trust anchors (used in the 2018 root trust-anchor rollover).
   - **RFC 6781**: Operational practices for DNSSEC zone management and key rollovers.
   - **RFC 7344 & RFC 8078**: Automated parent `DS` maintenance and initial parent-child trust bootstrapping via `CDS`/`CDNSKEY`.
   - **RFC 8198 & RFC 9077**: Aggressive use of DNSSEC-validated `NSEC`/`NSEC3` caches and signed-record TTL alignment.
   - **Algorithm Registry Rules**: Updated across RFC 6014, RFC 6725, and RFC 9157 (explicitly separating implementation-support requirements from operator signing/validation policy).
3. **Scope Boundary**: RFC 9364 intentionally does not catalog higher-layer protocols that depend on DNSSEC-signed zones (such as DANE, RFC 6698).

## 3. Relevance to `developing-today/code`

- **Standards Citation & Validation Architecture**: Specifications, threat models, and DNS-validation design docs in `developing-today/code` can cite `RFC 9364 (BCP 237)` as the single canonical umbrella reference for DNSSEC origin authentication rather than enumerating fragmented RFC lists.
