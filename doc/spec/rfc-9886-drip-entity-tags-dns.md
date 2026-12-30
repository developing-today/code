# RFC 9886: DRIP Entity Tags (DETs) in the Domain Name System

- **Identifier:** RFC 9886
- **Status:** Proposed Standard
- **Published:** December 2025
- **Working Group / Area:** DRIP WG / Internet Area (INT)
- **Authors:** A. Wiethuechter (Ed.), J. Reid
- **DOI:** `10.17487/RFC9886`
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9886/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

RFC 9886 defines the Domain Name System (DNS) Public Information Registry functionality of a Drone Remote Identification Protocol (DRIP) Identity Management Entity (DIME). It maps 128-bit DRIP Entity Tags (DETs, RFC 9374) under the IPv6 prefix `2001:30::/28` into the nibble-reversed DNS tree `3.0.0.1.0.0.2.ip6.arpa.` and specifies two CBOR-encoded DNS Resource Record types (`HHIT` and `BRID`) to publish Unmanned Aircraft System (UAS) cryptographic keys, registration certificates, Broadcast RID endorsements, and URIs pointing to Private Information Registries.

## 2. DET Hierarchy and DNS Nibble Delegation

A 128-bit DET consists of: `IPv6 Prefix (28 bits)` + `Hierarchy ID (28 bits: 14-bit RAA + 14-bit HDA)` + `HHIT Suite ID (8 bits)` + `ORCHID Hash (64 bits)`.

- **Bit Borrowing for Nibble Boundaries:** Because IPv6 reverse DNS (`ip6.arpa.`, RFC 3596) delegates on 4-bit nibble boundaries, each 14-bit Registered Assigning Authority (RAA) borrows the top 2 bits of its 14-bit HHIT Domain Authority (HDA) space.
  - RAA prefix: `2001:3x:xxx0::/44` (4 delegations per RAA, reserving HDA values `0`, `4096`, `8192`, and `12288` for RAA operational use).
  - HDA prefix: `2001:3x:xxxy:yy00::/56`.
  - ISO 3166-1 countries each receive 4 RAAs, allowing an optional shorter `/40` delegation (`2001:3x:xx00::/40`) to a Civil Aviation Authority (CAA).
- **DNS Lookups:** Reverse DET names MUST resolve to `HHIT` RRType (rather than `PTR`), and for UAS RID MUST also provide `BRID` RRType for Broadcast Endorsements (RFC 9575).

## 3. New DNS Resource Records (CBOR-Encoded)

Both RRTypes encode RDATA as CBOR (RFC 8949) bytes and use whitespace-splittable base64 (RFC 4648) in zone-file text representation (optionally rendered in CBOR Extended Diagnostic Notation for display).

### 3.1 `HHIT` Resource Record (RRType 67)

Does not replace the legacy `HIP` RRType (RFC 8005); adds mandatory registration certificate binding. Normative CDDL:

```cddl
hhit-rr = [
    hhit-entity-type: uint,
    hid-abbreviation: tstr .size(15),
    canonical-registration-cert: bstr
]
```

- `hhit-entity-type`: Numeric role identifier from the IANA HHIT Entity Types registry.
- `hid-abbreviation`: 15-character display abbreviation (defaulting to 4-hex-char RAA + separator + 4-hex-char HDA when no local policy applies).
- `canonical-registration-cert`: X.509 DER certificate (RFC 5280) endorsing DET registration (may be self-signed only for an apex root of trust) and carrying Subject Alternative Name URIs to private registries.

### 3.2 `BRID` Resource Record (RRType 68)

Holds static UAS Broadcast RID data (aligned with ASTM F3411-22A) and RFC 9575 Broadcast Endorsements (`auth` key `2`, `auth-types`: `none: 0`, `specific_method: 5`, `a_data: bstr .size(1..362)`). Required CBOR map keys are `uas_type` (`0`, `0..15`) and `uas_ids` (`1`, non-empty array of `[id_type, 20-byte uas_id]`), with optional `auth` (`2`), `self_id` (`3`), `area` (`4`), `classification` (`5`), and `operator_id` (`6`).

## 4. Security Considerations

- **Mandatory DNSSEC for Self-Signed Apexes:** DNSSEC MUST be used for apex entities using self-signed Canonical Registration Certificates and is RECOMMENDED for all other DIMEs (with a published DNSSEC Practice Statement per RFC 6841).
- **Certificate Tree Walking Without DNSSEC:** When DNSSEC is unavailable, clients MUST walk the certificate chain via `HHIT` lookups up the hierarchy to verify valid registration and prevent spoofing, UAV cloning, or DET hijacking.
- **Just-in-Time Publishing:** To minimize public-key exposure, DIMEs SHOULD avoid publishing DET `HHIT` records until required for an active flight/session.
- **Endorsement Cross-Validation:** `BRID` `auth` Broadcast Endorsements shadow the `HHIT` X.509 certificate and MUST be validated per RFC 9575 Section 6.4.2 when present.

## 5. IANA Registrations

- **Reverse Domain:** `3.0.0.1.0.0.2.ip6.arpa.` managed by IANA (liaising with ICAO to verify CAA requests).
- **DNS RRTypes:** `HHIT` (`67`) and `BRID` (`68`).
- **DRIP RAA Allocations Registry (14-bit):** `0-3` Reserved; `4-3999` ISO 3166-1 Countries (IESG Approval); `4000-8191` Reserved; `8192-15359` Unassigned (First Come First Served); `15360-16383` Private Use (no global root delegation).
- **HHIT Entity Types Registry (First Come First Served):** Initial values `0` Not Defined, `1` DIME, `5` Apex, `9` RAA, `13` HDA, `16` UA, `17` GCS, `18` UAS, `19` RID Module, `20` Pilot, `21` Operator, `22` DSS, `23` USS, `24` Network RID SP, `25` Network RID DP, `26` SDSP, `27` Crowd Sourced RID Finder.
