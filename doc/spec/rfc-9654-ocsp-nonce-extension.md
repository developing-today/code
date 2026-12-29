# RFC 9654: Online Certificate Status Protocol (OCSP) Nonce Extension

## Document Metadata

| Field                | Value                                                     |
| -------------------- | --------------------------------------------------------- |
| RFC Number           | RFC 9654                                                  |
| Title                | Online Certificate Status Protocol (OCSP) Nonce Extension |
| Category             | Standards Track (Proposed Standard)                       |
| Published            | August 2024                                               |
| Obsoletes            | RFC 8954                                                  |
| Updates              | RFC 6960                                                  |
| Author               | H. Sharma, Ed. (Netskope)                                 |
| Working Group / Area | LAMPS / Security (SEC)                                    |
| Stream               | IETF                                                      |
| DOI                  | 10.17487/RFC9654                                          |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9654/                  |

## 1. Overview and Scope

RFC 9654 specifies the Online Certificate Status Protocol (OCSP) Nonce extension (`id-pkix-ocsp-nonce`), obsoleting RFC 8954 and updating RFC 6960 (including addressing RFC 6960 Erratum 5891). The Nonce extension cryptographically binds an OCSP request to its corresponding OCSP response so relying parties can detect replay attacks.

The primary change from RFC 8954 is raising the maximum allowed Nonce length from 32 octets to **128 octets** to accommodate larger cryptographic nonces and post-quantum or enterprise randomness profiles, while preserving interoperability with existing 16-to-32-octet deployments.

## 2. Extension OID and ASN.1 Syntax

The Nonce extension is carried inside `requestExtensions` of an `OCSPRequest` and echoed verbatim inside `responseExtensions` of a `ResponseData` structure:

| Parameter        | Normative Value                                                                      |
| ---------------- | ------------------------------------------------------------------------------------ |
| Extension OID    | `id-pkix-ocsp-nonce` (`1.3.6.1.5.5.7.48.1.2`)                                        |
| ASN.1 Definition | `Nonce ::= OCTET STRING (SIZE(1..128))`                                              |
| Encapsulation    | Encoded as an ASN.1 `OCTET STRING` inside the extension's `extnValue` `OCTET STRING` |
| Syntax Bounds    | Minimum `1` octet (backward compatibility with RFC 6960), maximum `128` octets       |

## 3. Normative Nonce Length and Processing Rules (Section 2.1)

RFC 9654 defines distinct requirements for requesters and responders:

1. **Requester minimum length**: Requesters implementing RFC 9654 MUST generate nonces of at least **32 octets** in length (up to 128 octets) using a cryptographically secure pseudorandom number generator (CSPRNG) per RFC 4086.
2. **Responder mandatory acceptance window**: Responders that support the Nonce extension MUST accept requests containing nonces between **16 and 32 octets** inclusive and echo the nonce in the signed response.
3. **Responder optional handling outside 16..32 octets**: For requests containing nonces of **1..15 octets** or **33..128 octets**, a responder MAY either process and echo the nonce or omit the Nonce extension from the response.
4. **Mandatory rejection of out-of-bounds lengths**: Responders MUST reject any OCSP request whose Nonce length is **0 octets** or **greater than 128 octets** by returning `OCSPResponseStatus = malformedRequest (1)`.
5. **Legacy RFC 8954 interoperability**: Responders strictly implementing RFC 8954 only accept nonces up to 32 octets and will reject or ignore nonces exceeding 32 octets; requesters needing broad interoperability with legacy responders should use 32-octet nonces.

| Nonce Length (Octets) | Requester Rule (RFC 9654)                                             | Responder Rule (RFC 9654)                          |
| --------------------- | --------------------------------------------------------------------- | -------------------------------------------------- |
| `0`                   | Invalid (MUST NOT send)                                               | MUST reject with `malformedRequest (1)`            |
| `1..15`               | MUST NOT generate (RFC 6960 legacy syntax only)                       | MAY echo or omit Nonce in response                 |
| `16..31`              | MUST NOT generate (32-octet requester floor)                          | MUST accept and echo (when Nonce is supported)     |
| `32`                  | Recommended interoperability length (minimum for RFC 9654 requesters) | MUST accept and echo (when Nonce is supported)     |
| `33..128`             | Permitted                                                             | MAY accept and echo, or MAY omit Nonce in response |
| `> 128`               | Invalid (MUST NOT send)                                               | MUST reject with `malformedRequest (1)`            |

## 4. Security Considerations (Section 3.1)

- **Nonceless response downgrade / replay**: Because OCSP responders are permitted to omit the Nonce extension (for example, high-volume CDN-backed responders serving pre-signed RFC 5019 responses), an on-path attacker can strip the Nonce from a request or replay an earlier valid nonceless response for the same certificate.
- **Freshness mitigation**: Responders that omit nonces SHOULD issue responses with short validity intervals between `thisUpdate` and `nextUpdate` to bound the replay window, and relying parties should enforce strict freshness policies when a requested Nonce is not echoed.
- **Entropy quality**: Requesters MUST use a CSPRNG (RFC 4086) so attackers cannot predict future nonces and pre-compute signed responses.

## 5. ASN.1 Modules and IANA Considerations

RFC 9654 replaces Section 5 of RFC 8954 and provides both 1998-syntax (normative) and 2008-syntax ASN.1 modules, registered in the IANA `SMI Security for PKIX Module Identifier` registry (`1.3.6.1.5.5.7.0`):

| Decimal | Description                            | Syntax / Status        | Reference |
| ------- | -------------------------------------- | ---------------------- | --------- |
| `111`   | `id-mod-ocsp-2024-88` (`OCSP-2024-88`) | 1998 ASN.1 (normative) | RFC 9654  |
| `112`   | `id-mod-ocsp-2024-08` (`OCSP-2024-08`) | 2008 ASN.1             | RFC 9654  |

## 6. Implementation Checklist

- Enforce `SIZE(1..128)` when decoding the inner `OCTET STRING` of `id-pkix-ocsp-nonce` (`1.3.6.1.5.5.7.48.1.2`), returning `malformedRequest (1)` for `0` or `> 128` octets.
- Generate at least 32 octets of CSPRNG output (RFC 4086) in OCSP clients; default to 32 octets when interoperating with RFC 8954 responders.
- In OCSP responders supporting Nonce, accept all `16..32`-octet nonces unconditionally and document local policy for `1..15` and `33..128` octets.
- Verify echoed Nonce byte-for-byte in OCSP clients, and check `thisUpdate`/`nextUpdate` freshness whenever a responder omits the Nonce.
