# Research Supplement: IETF RFC 9582 - A Profile for Route Origin Authorizations (ROAs)

- **Batch / Track**: `21513-b653` / Track A (`A865-A867`)
- **Primary Source**: IETF RFC 9582, _A Profile for Route Origin Authorizations (ROAs)_ (Proposed Standard, J. Snijders, B. Maddison, M. Lepinski, D. Kong, S. Kent, May 2024; obsoletes RFC 6482)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9582/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

A Route Origin Authorization (ROA) is a digitally signed Resource Public Key Infrastructure (RPKI) object that cryptographically verifies an IP address block holder has authorized a specific Autonomous System (AS) to originate BGP routes for one or more IP prefixes. RFC 9582 obsoletes RFC 6482 to tighten ASN.1 encoding rules, specify canonical total ordering of prefix blocks, eliminate ambiguity in duplicate entries, and clarify Relying Party (RP) validation steps on top of the generic RPKI signed object template (RFC 6488).

## 2. Normative Specification Summary

### 2.1 Content Type and DER Encoding

- The ROA content-type OID is `id-ct-routeOriginAuthz` (`1.2.840.113549.1.9.16.1.24`).
- This OID MUST appear in both the `eContentType` field of `encapContentInfo` and the `content-type` signed attribute of `signerInfo` (per RFC 6488).
- The ROA `eContent` payload (`RouteOriginAttestation`) MUST be ASN.1 encoded using **Distinguished Encoding Rules (DER)** (ITU-T X.690).
- The `asID` element specifies the single Autonomous System number authorized to originate routes to the listed IP prefixes.

### 2.2 Address Family, `maxLength`, and Canonical Ordering

- There MUST be at most **one `ROAIPAddressFamily` entry per unique Address Family Identifier (AFI)** in a ROA; therefore, `ROAIPAddressFamily` MUST NOT appear more than twice (at most once for IPv4 and once for IPv6).
- Each prefix entry (`ROAIPAddress`) may include an optional `maxLength` integer. When present, `maxLength` MUST satisfy:
  - `prefix_length <= maxLength <= 32` for IPv4, and
  - `prefix_length <= maxLength <= 128` for IPv6.
- RFC 9582 defines a strict total order over `ipAddrBlocks` via a 4-tuple lexicographical comparator `(afi, addr, plen, mlen)`:
  1. Lower `afi` precedes higher `afi`.
  2. Lower `addr` precedes higher `addr`.
  3. Lower `plen` (prefix length) precedes higher `plen`.
  4. Lower `mlen` (effective maxLength) precedes higher `mlen`.
- Entries for which all four values compare equal are duplicates and are disallowed. RFC 9582 includes reference sorting implementations in ANSI C99 (`roasort-c`) and Rust 2021 Edition (`roasort-rs`).

### 2.3 Relying Party Validation

- Before using a ROA for BGP Route Origin Validation (ROV), a Relying Party MUST perform all RFC 6488 signed-object checks plus ROA-specific validation:
  - Verify the CMS signature using the embedded End-Entity (EE) X.509 certificate issued under the RPKI hierarchy.
  - Verify that every IP prefix listed in the ROA is strictly contained within the IP address delegation extension (RFC 3779) of that EE certificate.

## 3. Architectural Relevance to `developing-today/code`

1. **Deterministic Canonical Serialization**: Enforcing unique AFIs, strict DER encoding, and total `(afi, addr, plen, mlen)` ordering eliminates parser-differential vulnerabilities across RPKI Relying Party implementations.
2. **Safe Rust Validation Blueprint**: The presence of an official Rust 2021 reference comparator (`roasort-rs`) aligns directly with memory-safe, zero-ambiguity validation pipelines for routing security tooling.
3. **Strict Privilege Containment**: Requiring every ROA prefix to sit within the EE certificate's RFC 3779 delegation extension prevents delegated CAs or misissued EE certs from authorizing out-of-scope prefixes.

## 4. Verification Checklist for Downstream Implementers

- Reject any ROA whose `eContentType` or `signerInfo` `content-type` OID differs from `1.2.840.113549.1.9.16.1.24`.
- Reject ROAs containing more than one `ROAIPAddressFamily` per AFI or more than two entries total.
- Enforce `plen <= maxLength <= 32` (IPv4) and `plen <= maxLength <= 128` (IPv6).
- Enforce strict ascending `(afi, addr, plen, mlen)` ordering with zero duplicates, and verify RFC 3779 prefix containment against the signing EE certificate.
