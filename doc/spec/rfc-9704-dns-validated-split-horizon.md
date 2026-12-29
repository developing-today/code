# RFC 9704: Establishing Local DNS Authority in Validated Split-Horizon Environments

## Metadata

- **RFC**: [RFC 9704](https://www.rfc-editor.org/info/rfc9704/)
- **Title**: Establishing Local DNS Authority in Validated Split-Horizon Environments
- **Status**: Proposed Standard (Internet Standards Track)
- **Published**: January 2025
- **Authors**: T. Reddy.K, D. Wing, K. Smith, B. Schwartz
- **Working Group**: Adaptive DNS Discovery (ADD), Internet Area (INT)
- **DOI**: `https://doi.org/10.17487/RFC9704`
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Scope

RFC 9704 defines a cryptographic verification protocol allowing a global DNS domain owner to authorize a local network-provided encrypted DNS resolver (DoT, DoH, or DoQ) to serve authoritative split-horizon answers for specific subdomains. Hybrid DNS clients that normally send queries to an external encrypted resolver can validate local domain hints against the public parent zone before routing queries for those subdomains to the local resolver.

- **In Scope**: Split-horizon DNS views authorized by the public parent domain owner over authenticated encrypted resolvers (discovered via DNR RFC 9463, DDR RFC 9462, or IKEv2 ENCDNS_IP* RFC 9464).
- **Out of Scope**: Unauthorized third-party DNS filtering; all IANA Special-Use Domain Names (RFC 6761, e.g., `home.arpa.`, `resolver.arpa.`, `ipv4only.arpa.`, `local.`), which MUST NOT be validated via this protocol.
- **Core Properties (Section 4)**: No loss of security, least privilege (local resolvers hold no public-zone signing secrets), local zone confidentiality (salted hash hides private subdomain names from global DNS), flexible subtree authorization, and DNSSEC compatibility.

## 2. Authorization Claims and Verification Tokens (Section 5)

A participating network conveys one or more **authorization claims** alongside an encrypted resolver's Authentication Domain Name (ADN; if discovered by IP via DDR, the resolver certificate MUST match the ADN via `subjectAltName` per RFC 9525). Each claim contains:

1. `resolver` (ADN): Authentication Domain Name of the local encrypted resolver.
2. `parent`: DNS name of the authorizing parent zone.
3. `subdomains`: Set of claimed subdomains of `parent` (or `["*"]` to claim the entire parent zone).
4. `algorithm`: ZONEMD Hash Algorithm (RFC 8976 Section 5.3; implementations MUST support mandatory-to-implement algorithms from RFC 8976 Section 2.2.3, e.g., SHA-384).
5. `salt`: High-entropy random salt up to 255 octets (MUST be regenerated on every claim update).

### 2.1 Verification Token Computation

1. Convert all claimed subdomains into canonical DNS wire form and sort them in canonical order (RFC 4034 Section 6).
2. Replace each subdomain's parent-zone suffix with a single zero octet (`0x00`), forming pseudo-FQDNs, and concatenate them as `$X`.
3. Let `len($SALT)` be the salt length encoded as a single octet.
4. Compute `$TOKEN = hash(len($SALT) || $SALT || $X)` using the specified ZONEMD hash algorithm.

### 2.2 Public Verification Record

The parent zone publishes a `TXT` record at `<ADN>._splitdns-challenge.<parent>.` containing key/value pairs, including:

```text
token=<base64url($TOKEN) without padding>
```

Clients MUST ignore unrecognized keys in the `TXT` Verification Record.

## 3. Conveying Authorization Claims (Section 5.2)

- **DHCP (Section 5.2.1)**: Encoded in the DHCP Authentication option (RFC 3118 / RFC 8415 Section 21.11) with Protocol value `4` ("Split-horizon DNS"), Algorithm set to the ZONEMD Hash Algorithm numeric value, Replay Detection Method `0x00`, and Authentication Information concatenating: canonical ADN + canonical parent + 1-octet salt length + salt + `$X`. DHCPv4 options exceeding 255 octets MUST use RFC 3396 option splitting.
- **Provisioning Domains / PvDs (Section 5.2.2)**: Encoded in the PvD Additional Information JSON object (RFC 8801) under the `"splitDnsClaims"` array, where each object has mandatory keys `"resolver"` (String), `"parent"` (String), `"subdomains"` (Array of Strings with parent suffix removed, canonical order, or `["*"]`), `"algorithm"` (ZONEMD Mnemonic String, e.g., `"SHA384"`), and `"salt"` (base64url String).

## 4. Client Validation and DNSSEC Delegation (Sections 6, 7, 11)

A zone becomes a **Validated Split-Horizon zone** only after the client retrieves and verifies the `TXT` Verification Record via a tamperproof path:

1. **Preconfigured External Resolver (Section 6.1)**: Query the `TXT` record over the client's existing external encrypted resolver without relaxing existing validation rules (e.g., AD bit or local RRSIG checks). Timeout or failure MUST fail validation.
2. **Local DNSSEC Validation (Section 6.2)**: Query the `TXT` record over any resolver (including the local network resolver) and perform full local DNSSEC validation (RFC 4035 Section 4.3). `Secure` succeeds; `Bogus` or `Indeterminate` fails; `Insecure` SHOULD retry via an external resolver or fail if none is configured.
3. **DNSSEC Across Split Boundaries (Section 7)**: To validate local records without sharing parent-zone private keys, the parent zone MAY include one or more `ds=<base64url(DS RDATA)>` keys in the Verification Record authorizing DNSKEYs at owner name `resolver.arpa.` on the local encrypted resolver. Local claimed subdomains duplicate that KSK at their apex and sign local RRSIGs; in public DNS, those subdomains MUST appear unsigned (e.g., via NSEC/NSEC3) for compatibility with non-split-aware validating stubs.
4. **Refresh & Updates (Section 11)**: Clients MUST re-fetch and re-verify before Verification Record TTL or RRSIG expiry. Operators MUST publish the new Verification Record before updating DHCP (Reconfigure) or PvD (incrementing RA sequence number) claims, and retain the old record until existing leases/PvD info expire.

## 5. Security and IANA Considerations (Sections 12, 13)

- **Security**: Resolver ADNs appear in public Verification Record owner names; operators SHOULD avoid sensitive labels in resolver ADNs. Salts MUST use high-quality randomness (RFC 4086) and MUST be rotated on claim updates. Placing internal names under a child zone (e.g., `internal.example.com`, Section 9) reduces Verification Record churn.
- **IANA Registrations (Section 13)**:
  - DHCP Authentication Option Protocol Name Space Values: `4` = `Split-horizon DNS`.
  - Additional Information PvD Keys: `splitDnsClaims` (Array of Objects).
  - New Registry: `PvD Split DNS Claims` (Expert Review, 3-week review period) with initial mandatory keys `resolver`, `parent`, `subdomains`, `algorithm`, `salt`.
  - Underscored and Globally Scoped DNS Node Names: `TXT` `_splitdns-challenge`.

## 6. Conformance Checklist

- [ ] Rejects validation for any IANA Special-Use Domain Name (RFC 6761).
- [ ] Supports mandatory-to-implement ZONEMD hash algorithms (RFC 8976 Section 2.2.3) and canonical subdomain sorting (RFC 4034 Section 6).
- [ ] Verifies `<ADN>._splitdns-challenge.<parent>.` `TXT` token via tamperproof external encrypted resolver or local DNSSEC validation.
- [ ] Enforces TLS certificate identity matching (RFC 9525) against the claimed resolver ADN before sending split-horizon queries.
- [ ] Re-verifies claims prior to `TXT` TTL or RRSIG expiration and supports optional `ds=` local DNSSEC delegation via `resolver.arpa.`.
