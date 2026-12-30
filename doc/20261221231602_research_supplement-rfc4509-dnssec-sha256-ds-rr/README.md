# Research Supplement: IETF RFC 4509 -- Use of SHA-256 in DNSSEC Delegation Signer (DS) Resource Records

- **Primary source**: W. Hardaker, "Use of SHA-256 in DNSSEC Delegation Signer (DS) Resource Records (RRs)", IETF RFC 4509 (Proposed Standard), May 2006.
- **Canonical URL**: `https://www.rfc-editor.org/rfc/rfc4509`
- **Track / Batch**: Track E (`E679-E681`) / `21513-b512`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose: Strengthening the DNSSEC Parent-to-Child Chain of Trust

RFC 4034 originally defined only **Digest Type 1 (SHA-1)** for DNSSEC Delegation Signer (`DS`) resource records, which anchor a child zone's `DNSKEY` RRset in its parent zone. As collision attacks against SHA-1 advanced, RFC 4509 standardized **Digest Type 2 (SHA-256)** in the IANA _Delegation Signer (DS) Resource Record (RR) Type Digest Algorithms_ registry, providing a 32-byte (256-bit) cryptographic binding between parent and child zones.

## 2. Digest Calculation and Wire Format

A `DS` record consists of four fields: `Key Tag` (2 bytes), `Algorithm` (1 byte), `Digest Type` (1 byte = `2` for SHA-256), and `Digest` (32 bytes, 64 hex characters in presentation format).

The SHA-256 digest is computed over the exact wire-format concatenation of the canonicalized (lowercase) owner name and the `DNSKEY` RDATA:

```
digest = SHA-256( canonical_wire_owner_name || DNSKEY_RDATA )
DNSKEY_RDATA = Flags (2B) || Protocol (1B) || Algorithm (1B) || Public Key (variable)
```

Because `canonical_wire_owner_name` is included in the hash input, a `DS` digest cannot be transplanted from one domain name to another even if both zones share identical public key material.

## 3. Validator Behavior and Multiple Digest Types

RFC 4509 Section 3 establishes strict precedence rules when a parent zone publishes multiple `DS` records for the same child `DNSKEY` (for example, both Digest Type 1 and Digest Type 2 during a transition period):

- **Ignore weaker supported digests**: A validating resolver that supports SHA-256 MUST ignore any SHA-1 (`Digest Type 1`) `DS` records for the same `DNSKEY` if a SHA-256 (`Digest Type 2`) `DS` record is also present in the RRset. This prevents downgrade attacks where an attacker crafts a SHA-1 collision for a key that is already protected by SHA-256.
- **Mandatory-to-implement status**: Subsequent DNSSEC algorithm guidance (RFC 8624) upgraded SHA-256 (`Digest Type 2`) to **MUST implement** for both signing and validation, while deprecating SHA-1 (`Digest Type 1`) to **MUST NOT sign** and **MAY validate** (and later recommended for removal).

## 4. Operational Guidance

- **Publish SHA-256 (or SHA-384) exclusively for new delegations**: Modern registrars and registries accept `Digest Type 2` universally; publishing an accompanying SHA-1 `DS` record adds response bloat without security benefit.
- **Verify canonical owner-name casing**: When generating `DS` records offline in tooling, always lowercase ASCII labels in the wire-format owner name prior to hashing per RFC 4034 Section 6.2.
