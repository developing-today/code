# DNSSEC Root Zone Trust Anchor Publication Supplement (RFC 9718)

- **Batch**: 21513-b680 (Track G: G898-G900)
- **Program Refs**: Refs #21513, Refs #18437, Refs #20785
- **Primary Standard**: RFC 9718, *DNSSEC Trust Anchor Publication for the Root Zone* (January 2025, Informational, DNSOP WG / OPS Area)
- **Authors**: J. Abley, J. Schlyter, G. Bailey, P. Hoffman
- **Obsoletes**: RFC 7958
- **Source URL**: https://www.rfc-editor.org/info/rfc9718/
- **DOI**: https://doi.org/10.17487/RFC9718

## 1. Scope and XML Format (G898)

RFC 9718 specifies how IANA (operated by ICANN/PTI) formats and distributes DNSSEC trust anchors for the DNS root zone, complementing (not replacing) RFC 5011 in-band automated trust anchor rollover. IANA publishes the root trust anchor bundle as an XML 1.1 document at `https://data.iana.org/root-anchors/root-anchors.xml` (HTTP fallback permitted only when HTTPS is unavailable).

Key XML schema elements (RELAX NG Compact Syntax, Section 2.1):

- **`TrustAnchor`**: Root container with opaque `id`, advisory `source` URL, `Zone` (`.` for root), and one or more `KeyDigest` entries. XML comments are explicitly permitted for human commentary only.
- **`KeyDigest`**: Contains `id`, mandatory `validFrom`, optional `validUntil`, `KeyTag` (0-65535), `Algorithm` (0-255), `DigestType` (0-255), hexadecimal `Digest` (DS presentation format), and a new optional `publickeyinfo` pattern (`PublicKey` base64 + `Flags` 0-65535).

## 2. Distribution Trust Model Changes from RFC 7958 (G899)

RFC 9718 removes two legacy distribution mechanisms from RFC 7958:

1. **Removed**: Self-signed OpenPGP detached signatures and self-issued X.509 certificate signing requests (along with `id-mod-dns-resource-record` value 70 in the SMI Security for PKIX Module Identifier registry), which conflated out-of-band authentication key trust with root DNSKEY trust.
2. **Retained / Clarified**:
   - **HTTPS (TLS)** to `data.iana.org` using a WebTrust-accredited Web PKI CA (`SHOULD` be preferred over HTTP).
   - **Detached CMS Signature** (`https://data.iana.org/root-anchors/root-anchors.p7s`, RFC 5652) chaining to an ICANN-controlled CA for operators holding the ICANN CA public key out-of-band. Note: the ICANN CA is an optional origin/integrity verifier, not a DNSSEC trust anchor.

## 3. Relying-Party Validation and Operational Pitfalls (G900)

Section 4.1 defines critical safety checks for DNSSEC validators consuming `root-anchors.xml`:

- **Validity Windows (`validFrom` / `validUntil`)**: Relying parties `SHOULD NOT` use a `KeyDigest` outside `[validFrom, validUntil]`. When IANA retires a key, it `MUST` add a `validUntil` timestamp (which may be in the past or future).
- **Digest vs. `publickeyinfo` Consistency**: If both `Digest` and `publickeyinfo` appear in a `KeyDigest`, relying parties `MUST NOT` use that entry if `Digest` does not match the DS hash computed from the marshaled DNSKEY per RFC 4034 Section 5.1.4.
- **Revocation / Flag Changes**: A single trust anchor's `Digest` and `KeyTag` can change between file revisions (for example, when a key is revoked or its flags change); matching logic must account for this.
- **Divergent Anchor Sets**: Validators that require the optional `publickeyinfo` block will load fewer anchors than those relying on `Digest` alone (for example, future keys like KSK-2024 `KeyTag 38696` may omit `publickeyinfo`).
