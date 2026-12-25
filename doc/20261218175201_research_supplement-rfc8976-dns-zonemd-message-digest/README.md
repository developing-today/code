# Research Supplement: RFC 8976 -- Message Digest for DNS Zones (`ZONEMD`)

- **Batch**: `21513-b357` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E472`-`E474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: D. Wessels, P. Barber, M. Weinberg, and W. Kumari, _Message Digest for DNS Zones_, RFC 8976 -- https://www.rfc-editor.org/rfc/rfc8976

## 1. `ZONEMD` RRTYPE 63 Wire Format and Purpose (E472)

RFC 8976 defines the `ZONEMD` DNS Resource Record (Type `63`) at the **zone apex** to provide a cryptographic digest over the complete contents of a DNS zone as a standalone unit (protecting zone transfers, local root copies per RFC 8806, and offline zone files against accidental truncation or tampering, independent of transport-layer TSIG/TLS):

- **RDATA Fields**:
  1. **`Serial`** (32-bit unsigned integer): MUST match the zone apex `SOA` record's `SERIAL` field; a mismatch invalidates the `ZONEMD` record.
  2. **`Scheme`** (8-bit unsigned integer): Defines the zone collation and hashing procedure (`1` = `SIMPLE`, the single standardized scheme in RFC 8976).
  3. **`Hash Algorithm`** (8-bit unsigned integer): `1` = SHA-384 (48 octets), `2` = SHA-512 (64 octets); values `240`-`254` reserved for private use.
  4. **`Digest`** (variable-length binary octets, minimum 12 octets): Computed digest matching the specified `Hash Algorithm` length.

## 2. `SIMPLE` Scheme Canonicalization and Exclusion Rules (E473)

To guarantee deterministic digest computation across heterogeneous DNS implementations, the `SIMPLE` (`Scheme = 1`) algorithm hashes all zone records in **canonical DNS wire format** (RFC 4034 Section 6.2/6.3 -- lowercase domain names, canonical RR ordering by owner name, type, and RDATA, and original TTLs), with strict inclusion/exclusion rules:

- **Included**: Every authoritative RR in the zone, including apex `SOA`, `NS`, `DNSKEY`, `NSEC`/`NSEC3`, glue records, and `RRSIG` records (except `RRSIG` covering `ZONEMD` itself).
- **Excluded (Zero Self-Reference Cycle)**:
  1. The apex `ZONEMD` RRset itself (all `ZONEMD` records at the zone apex).
  2. Any `RRSIG` RR at the zone apex whose `Type Covered` field is `ZONEMD` (`63`).
  3. Duplicate RRs (same owner, class, type, and canonical RDATA) are deduplicated before hashing; records outside the zone cut (out-of-zone data) are excluded.
- **DNSSEC Chaining**: `ZONEMD` alone only provides integrity against accidental corruption; when the zone is DNSSEC-signed, validating the `RRSIG` over the apex `ZONEMD` RRset cryptographically authenticates the entire zone's completeness (including unsigned delegations and glue that DNSSEC does not individually sign).

## 3. Verification Procedure and Spec-Gen Invariants (E474)

- **Multi-Record Verification Rule**: A zone MAY publish multiple `ZONEMD` records (e.g., during hash-algorithm rollover or dual SHA-384/SHA-512 publication), provided no two `ZONEMD` records share the same `(Scheme, Hash Algorithm)` pair. Verification succeeds if at least one supported `ZONEMD` record matches the computed digest and its `Serial` equals `SOA.SERIAL`.
- **DNS Zone Verification Test Targets**:
  1. Verify `ZONEMD` verification fails immediately when `ZONEMD.Serial != SOA.SERIAL`.
  2. Verify `SIMPLE` digest computation excludes apex `ZONEMD` records and `RRSIG(ZONEMD)` while including `SOA`, glue, and other `RRSIG`s, producing identical digests regardless of input zone-file record ordering.
  3. Verify a zone containing two `ZONEMD` records with identical `(Scheme, Hash Algorithm)` is rejected as malformed per RFC 8976 Section 2.2.
  4. Verify deleting or altering a single delegation `NS` or glue `A`/`AAAA` record causes `ZONEMD` digest verification to fail.
- **Primary Source**: D. Wessels, P. Barber, M. Weinberg, and W. Kumari, _Message Digest for DNS Zones_, RFC 8976 -- https://www.rfc-editor.org/rfc/rfc8976
