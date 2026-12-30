# RFC 9718: DNSSEC Trust Anchor Publication for the Root Zone

## Metadata

- **RFC:** 9718
- **Title:** DNSSEC Trust Anchor Publication for the Root Zone
- **Published:** January 2025
- **Authors:** J. Abley (Cloudflare), J. Schlyter (Kirei AB), G. Bailey (Independent), P. Hoffman (ICANN)
- **Status:** Informational
- **Obsoletes:** RFC 7958
- **Stream / Working Group:** IETF / Domain Name System Operations (DNSOP) / Operations and Management Area (OPS)
- **DOI:** `https://doi.org/10.17487/RFC9718`
- **Canonical Source:** `https://www.rfc-editor.org/info/rfc9718/`
- **Story / Programme Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Relationship to RFC 5011 and RFC 7958

RFC 9718 documents the XML format and HTTP/HTTPS distribution mechanisms used by IANA (operated by ICANN through Public Technical Identifiers, PTI) to publish DNSSEC trust anchors for the DNS root zone (`.`).

- It complements -- rather than replaces -- automated in-band trust anchor rollover (RFC 5011) by providing a standardized way to bootstrap an initial trust anchor.
- It obsoletes RFC 7958, notably:
  - Adding the optional `publickeyinfo` (`PublicKey` + `Flags`) pattern to `KeyDigest`.
  - Removing self-signed OpenPGP messages and self-issued X.509 certificate/CSR distribution formats (and no longer using `id-mod-dns-resource-record` value 70).
  - Incorporating Erratum ID 5932 and clarifying detached CMS signature verification and `validFrom`/`validUntil` semantics.

## 2. XML Format and RELAX NG Compact Schema (Section 2)

IANA publishes root trust anchors as an XML document containing mandatory `DNSKEY` hashes (consistent with DS RR presentation format) and optional `DNSKEY` public keys and flags. XML comments may appear as human-readable commentary only, not grammar extensions.

### 2.1 RELAX NG Compact Schema (Section 2.1)

```rnc
datatypes xsd = "http://www.w3.org/2001/XMLSchema-datatypes"

start = element TrustAnchor {
    attribute id { xsd:string },
    attribute source { xsd:string },
    element Zone { xsd:string },
    keydigest+
}

keydigest = element KeyDigest {
    attribute id { xsd:string },
    attribute validFrom { xsd:dateTime },
    attribute validUntil { xsd:dateTime }?,
    element KeyTag {
        xsd:nonNegativeInteger { maxInclusive = "65535" }
    },
    element Algorithm {
        xsd:nonNegativeInteger { maxInclusive = "255" }
    },
    element DigestType {
        xsd:nonNegativeInteger { maxInclusive = "255" }
    },
    element Digest { xsd:hexBinary },
    publickeyinfo?
}

publickeyinfo =
    element PublicKey { xsd:base64Binary },
    element Flags {
        xsd:nonNegativeInteger { maxInclusive = "65535" }
    }
```

### 2.2 Element and Attribute Semantics (Section 2.2)

- `TrustAnchor/@id`: Opaque string identifying the trust anchor set (distinct from `KeyDigest/@id`).
- `TrustAnchor/@source`: Advisory URL indicating where the container can be obtained.
- `Zone`: Presentation-format DNS zone name with trailing dot (`.` for the root zone).
- `KeyDigest` (one or more): Represents a past, current, or potential future root `DNSKEY`:
  - `@id`: Opaque string identifying this hash.
  - `@validFrom` (required, `xsd:dateTime`) and `@validUntil` (optional, `xsd:dateTime`): Validity window during which the `KeyDigest` may be used as a trust anchor.
  - `KeyTag` (`0..65535`), `Algorithm` (`0..255`), `DigestType` (`0..255`), `Digest` (`hexBinary`): DS fields per RFC 4034 and RFC 9157.
  - `publickeyinfo` (optional, new in RFC 9718): Contains two mandatory child elements when present -- `PublicKey` (`base64Binary`) and `Flags` (`0..65535`, e.g., `257` for KSK). Useful for verifying keys prior to root-zone publication or cross-checking `Digest`.

### 2.3 Canonical Example Mapping (Section 2.3)

From the Section 2.3 XML example containing KSK-2010 (`KeyTag` `19036`, expired `validUntil="2019-01-11T00:00:00+00:00"`), KSK-2017 (`KeyTag` `20326`, `validFrom="2017-02-02T00:00:00+00:00"`, with `PublicKey` and `Flags=257`), and KSK-2024 (`KeyTag` `38696`, `validFrom="2024-07-18T00:00:00+00:00"`, no `publickeyinfo`):

- **Derived DS RRset (2 active records; `19036` excluded by `validUntil`):**
  - `. IN DS 20326 8 2 E06D44B80B8F1D39A95C0B0D7C65D08458E880409BBC683457104237C7F8EC8D`
  - `. IN DS 38696 8 2 683D2D0ACB8C9B712A1948B27F741219298D0A450D612C483AF444A4C0FB2B16`
- **Derived DNSKEY RRset (1 active record; `19036` expired, `38696` omits `publickeyinfo`):**
  - `. IN DNSKEY 257 3 8 AwEAAaz/tAm8yTn4Mfeh5eyI96WSVexTBAvkMgJzkKTOiW1vkIbzxeF3...`

## 3. Retrieval and Authenticity Verification (Section 3)

- **Trust Anchor XML URL:** `https://data.iana.org/root-anchors/root-anchors.xml` (or `http:` if HTTPS cannot be used).
- **Detached CMS Signature URL:** `https://data.iana.org/root-anchors/root-anchors.p7s` (RFC 5652 detached CMS signature chaining to the ICANN-controlled CA).
- **Authentication Options:**
  1. **Web PKI over TLS (HTTPS):** If the client trusts the WebTrust-accredited CA serving `data.iana.org`, HTTPS SHOULD be used over HTTP for data-origin assurance.
  2. **ICANN CA + Detached CMS Signature:** Operators possessing a trusted out-of-band copy of the ICANN CA public key can verify `root-anchors.p7s` over `root-anchors.xml`. Note that the ICANN CA is NOT itself a DNSSEC trust anchor.

## 4. Relying Party Security Considerations (Section 4.1)

1. **`validUntil` Handling (Section 4.1.1):**
   - Relying parties SHOULD NOT use a `KeyDigest` outside `[validFrom, validUntil]`.
   - A relying party holding a `KeyDigest` without `validUntil` may transition to an updated `KeyDigest` that adds a future `validUntil` provided `KeyTag`, `Algorithm`, `DigestType`, and `Digest` match.
2. **Digest vs. `publickeyinfo` Consistency (Section 4.1.2):**
   - If a `KeyDigest` contains both `Digest` and `publickeyinfo`, relying parties MUST NOT use that `KeyDigest` as a trust anchor if `Digest` is not a valid DS digest of the marshaled `DNSKEY` (computed per RFC 4034 Section 5.1.4).
   - A trust anchor's `Digest` and `KeyTag` can change between file versions (e.g., on key revocation or flag change); matching logic must account for this.
3. **Heterogeneous Outputs (Section 4.1.3):**
   - Systems requiring `publickeyinfo` will import fewer trust anchors than systems accepting `Digest`-only entries.

## 5. IANA Publication Obligations (Section 5)

- Each time IANA produces a new root trust anchor, it MUST publish it in the RFC 9718 format (and MAY delay publication for operational reasons such as multi-facility distribution).
- When a previously published trust anchor is no longer suitable for use, IANA MUST update the file by adding a `validUntil` timestamp (which MAY be in the past or future).
- DNSSEC Practice Statements (DPSs) are maintained at `https://www.iana.org/dnssec/procedures` and ceremony records at `https://www.iana.org/dnssec/ceremonies`.

## 6. References

- **Normative:** RFC 1034, RFC 1035, RFC 2119, RFC 4033, RFC 4034, RFC 5011, RFC 5652, RFC 7958, RFC 8174, RFC 9157, RFC 9364, W3C XML 1.1 (2nd Ed.).
- **Informative:** Root Zone KSK Operator DPS, RELAX NG Compact Syntax (OASIS, Nov 2002).
