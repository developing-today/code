# RFC 9977: Publishing End-Site Prefix Lengths

- **Document:** [RFC 9977](https://www.rfc-editor.org/info/rfc9977/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** OPSAWG / Operations and Management (OPS)
- **Published:** May 2026
- **DOI:** `10.17487/RFC9977`
- **Authors:** O. Gasser (IPinfo), R. Bush (IIJ Research & Arrcus), M. Candela (NTT), R. Housley (Vigil Security)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9977 specifies how operators publish end-site prefix length metadata via
`prefixlen` CSV files referenced from Routing Policy Specification Language
(RPSL) `inetnum:` and `inet6num:` objects (RFC 2725, RFC 4012), along with an
optional Resource Public Key Infrastructure (RPKI) CMS detached signature
mechanism. Accurate end-site prefix granularity mitigates overblocking,
unfair rate-limiting/CAPTCHAs, blocklist bloat, and geolocation aggregation
errors -- especially in IPv6 where customer allocations vary widely (`/48`,
`/56`, `/64`, `/120`) and temporary addresses (RFC 8981) are common.

## 2. `prefixlen` CSV File Format (Section 3)

- **Encoding & Line Breaks:** UTF-8 CSV (RFC 4180, RFC 3629) excluding
  problematic Unicode code points (RFC 9839). Lines MUST be terminated by
  `<CRLF>`. Blank lines and `#`-prefixed comments to end of line MUST be
  ignored.
- **Columns (Strictly Three Fields / Two Commas):**
  1. `prefix` (MUST NOT be empty on non-comment lines): IPv4 or IPv6 CIDR prefix.
  2. `end_site_prefixlen` (optional integer): delegated end-site prefix length
     within that prefix.
  3. `cgn_end_sites` (optional integer): number of end-sites sharing a single
     `end_site_prefixlen` unit behind Carrier-Grade NAT (CGN, RFC 6598) or
     proxies. Setting `1` or leaving it empty signals absence of CGN/proxies.
- **Opt-Out / Non-Disclosure (Section 3.4):** Leaving both field 2 and field 3
  empty (e.g., `192.0.2.0/28,,`) signals non-disclosure; consumers MUST discard
  covering-prefix values for that sub-prefix.
- **Longest Prefix Matching & Error Handling (Sections 3.3, 3.5):**
  - Consumers MUST apply longest prefix matching across nested prefixes.
  - Duplicate identical prefixes MUST be treated as an error and SHOULD be
    logged; publishers MUST ensure at most one entry per prefix.
  - On any erroneous entry, consumers MUST skip the entry, log the error, and
    continue processing remaining entries.

## 3. RPSL `inetnum:` / `inet6num:` Referencing & Fetching (Sections 4-5, 7-8)

- **Attribute Syntax:**
  - Native RPSL form (implemented by RIPE NCC as of November 2025):
    `prefixlen: https://example.com/prefixlen`
  - Fallback `remarks:` form (case-sensitive token `Prefixlen`):
    `remarks: Prefixlen https://example.com/prefixlen`
  - ARIN mapping (Section 8): treat `NetRange` / `ip network` as `inetnum` and
    `Comment` as `remarks`.
- **Selection Precedence:**
  1. Consumers MUST support both `prefixlen:` and `remarks:` until global RIR
     migration completes. If both exist on one object, `prefixlen:` MUST take
     precedence.
  2. Always use the **most specific** `inetnum:` object carrying a `prefixlen`
     reference.
  3. For identical address ranges, a signed `prefixlen` file MUST be preferred
     over an unsigned file; ties break by most recent `last-modified:`.
- **Scope & Transport Constraints:**
  - `prefixlen` files and bulk WHOIS services MUST be fetched over HTTPS
    (RFC 9110); FTP (RFC 959) MUST NOT be used.
  - Consumers MUST ignore any CSV entries outside the referring `inetnum:`
    address range.
  - Only unsigned `prefixlen` files MAY be referenced by multiple `inetnum:`
    objects or span multiple registries.
  - Clients MUST NOT perform frequent real-time lookups; they MUST honor HTTP
    `Expires` / `Cache-Control` headers (RFC 9111) and otherwise SHOULD NOT
    fetch more frequently than weekly (avoiding synchronized midnight/month-start
    bursts).

## 4. Optional RPKI Authentication (Section 6) & IANA (Section 10)

Following RFC 6488 and RFC 9632, a single detached DER-encoded CMS `SignedData`
(RFC 5652) signature may be appended as `#`-commented Base64 lines (<=72 chars)
bracketed by `# RPKI Signature: <range>` and `# End Signature: <range>`:

- **Canonicalization:** UTF-8 with `<CRLF>` line endings, no trailing blank
  lines, and no OS end-of-file markers covered by the signature. Non-canonical
  authenticators are invalid and treated as unauthenticated.
- **Certificate Rules:** One-time-use RPKI End-Entity (EE) certificate
  (RFC 6487) included in `SignedData.certificates`, part of the current RPKI
  manifest (RFC 9286), with `SubjectKeyIdentifier` matching `SignerIdentifier`.
  MUST cover all prefixes in the file, MUST NOT include the AS Identifier
  Delegation extension (RFC 3779), and MUST NOT use `"inherit"` in the IP
  Address Delegation extension.
- **Algorithm & OID Checks:** Same digest algorithm in
  `DigestAlgorithmIdentifiers` and `SignerInfo` (RFC 8933). Both
  `encapContentInfo.eContentType` and `SignerInfo` `ContentType` signed
  attribute MUST carry `id-ct-prefixlenCSVwithCRLF`.
- **IANA Registrations (Section 10):**
  - ASN.1 Module `id-mod-prefixlen-2025`: `1.2.840.113549.1.9.16.0.87`
  - CMS Content Type `id-ct-prefixlenCSVwithCRLF`: `1.2.840.113549.1.9.16.1.57`

## 5. Security Considerations (Section 9)

- Consumers SHOULD fetch and verify data directly rather than trusting
  third-party aggregates.
- Weakly authenticated WHOIS registries allow more-specific unsigned
  `inetnum:` spoofing to override a less-specific signed `prefixlen` file.
- Disclosed end-site boundaries can aid targeted DDoS or IPv6 scanning;
  malicious publishers may also advertise bogus `/128` allocations, fake CGN
  counts, or billion-row files to exhaust consumer storage.
