# RFC 9679: CBOR Object Signing and Encryption (COSE) Key Thumbprint

## Metadata

- **RFC**: [RFC 9679](https://www.rfc-editor.org/info/rfc9679/)
- **Title**: CBOR Object Signing and Encryption (COSE) Key Thumbprint
- **Status**: Proposed Standard (Internet Standards Track)
- **Published**: December 2024
- **Authors**: K. Isobe, H. Tschofenig, O. Steele
- **Working Group**: CBOR Object Signing and Encryption (COSE), Security Area (SEC)
- **DOI**: `https://doi.org/10.17487/RFC9679`
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Scope

RFC 9679 defines a deterministic method for computing a cryptographic hash value -- a **COSE Key Thumbprint** -- over a CBOR Object Signing and Encryption (`COSE_Key`, RFC 9052 Section 7) structure. Analogous to JSON Web Key (JWK) Thumbprints (RFC 7638) and X.509 Subject Public Key Info (SPKI) digests (RFC 5280), COSE Key Thumbprints provide a canonical, attribute-independent identifier for asymmetric and symmetric keys. Primary use cases include populating COSE `kid` (key ID) parameters, binding endpoint public keys into key derivation functions, identifying proof-of-possession keys in CBOR Web Tokens (CWTs, RFC 8392, RFC 8747) via the new `ckt` confirmation method, and representing key identifiers as URNs via COSE Key Thumbprint URIs.

## 2. Thumbprint Computation Algorithm (Section 3)

To compute the COSE Key Thumbprint of a `COSE_Key`, implementations MUST execute three steps:

1. **Extract Required Parameters**: Construct a `COSE_Key` map (RFC 9052 Section 7) containing **only** the required parameters for the key's `kty` as specified in Section 3 below. All optional parameters (such as `kid`, `alg`, `key_ops`, `base IV`, or private key material `d`) MUST be excluded so that metadata variations do not alter the thumbprint.
2. **Deterministic CBOR Encoding**: Encode the minimal `COSE_Key` map using CBOR Core Deterministic Encoding Requirements (RFC 8949 Section 4.2.1). Keys are sorted in bytewise lexicographic order of their deterministic CBOR encodings (for integer labels: `1` encodes as `0x01`, `-1` as `0x20`, `-2` as `0x21`, `-3` as `0x22`, yielding canonical key order `1, -1, -2, -3`).
3. **Hash**: Apply a cryptographic hash function `H` to the resulting byte sequence. **SHA-256** (RFC 6234) MUST be supported; other hash algorithms MAY be supported. Parties reproducing and comparing thumbprints MUST agree on `H`.

## 3. Required COSE Key Parameters by Key Type (Section 4)

The `kty` parameter (label `1`) MUST be present for every key type and MUST use its integer value from the IANA "COSE Key Types" registry (`tstr` values are NOT used).

| Key Type                                    | `kty` (label `1`) | Required Parameters (Label, CBOR Type)                      | Canonical Map Key Order |
| :------------------------------------------ | :---------------- | :---------------------------------------------------------- | :---------------------- |
| Octet Key Pair (`OKP`, Section 4.1)         | `1` (`int`)       | `crv` (`-1`, `int`), `x` (`-2`, `bstr`)                     | `1, -1, -2`             |
| Elliptic Curve (`EC2`, Section 4.2)         | `2` (`int`)       | `crv` (`-1`, `int`), `x` (`-2`, `bstr`), `y` (`-3`, `bstr`) | `1, -1, -2, -3`         |
| RSA Public Key (`RSA`, Section 4.3)         | `3` (`int`)       | `n` (`-1`, `bstr`), `e` (`-2`, `bstr`)                      | `1, -1, -2`             |
| Symmetric Key (`Symmetric`, Section 4.4)    | `4` (`int`)       | `k` (`-1`, `bstr`)                                          | `1, -1`                 |
| HSS-LMS Public Key (`HSS-LMS`, Section 4.5) | `5` (`int`)       | `pub` (`-1`, `bstr`)                                        | `1, -1`                 |

- **EC2 Point Compression Rule (Section 4.2)**: Although RFC 9052 allows compressed elliptic curve points (`y` as `bool`), implementations adhering to RFC 9679 MUST use the **uncompressed** point representation (`y` as `bstr`). Compressed EC2 keys MUST be decompressed prior to thumbprint computation.
- **Other Key Types (Section 4.6)**: Future key types rely on their defining specifications to identify required parameters beyond `kty`.
- **Cross-Format Independence (Sections 5.4, 5.5)**: Even for identical underlying key material, a COSE Key Thumbprint (`ckt`) differs from a JWK Thumbprint (`jkt`, RFC 7517) and an ASN.1 SPKI digest because it hashes the deterministic CBOR encoding. RFC 9679 does NOT register `ckt` for JWTs or `jkt` for CWTs.

## 4. Reference Test Vector (Section 6)

For an `EC2` P-256 public key with optional `kid` stripped:

- **Minimal `COSE_Key` (CBOR Diagnostic Notation)**:
  - `1: 2` (`kty = EC2`)
  - `-1: 1` (`crv = P-256`)
  - `-2: h'65eda5a12577c2bae829437fe338701a10aaa375e1bb5b5de108de439c08551d'`
  - `-3: h'1e52ed75701163f7f9e40ddf9f341b3dc9ba860af7e0ca7ca7e9eecd0084d19c'`
- **Deterministic CBOR Hex** (77 bytes):
  `A40102200121582065EDA5A12577C2BAE829437FE338701A10AAA375E1BB5B5DE108DE439C08551D2258201E52ED75701163F7F9E40DDF9F341B3DC9BA860AF7E0CA7CA7E9EECD0084D19C`
- **SHA-256 Thumbprint (hex)**:
  `496bd8afadf307e5b08c64b0421bf9dc01528a344a43bda88fadd1669da253ec`
- **Base64url Without Padding**:
  `SWvYr63zB-WwjGSwQhv53AFSijRKQ72oj63RZp2iU-w`
- **COSE Key Thumbprint URI**:
  `urn:ietf:params:oauth:ckt:sha-256:SWvYr63zB-WwjGSwQhv53AFSijRKQ72oj63RZp2iU-w`

## 5. CWT Confirmation Method (`ckt`, Section 5.6)

RFC 9679 extends the CWT confirmation claim (`cnf`, claim key `8`, RFC 8747) with the `ckt` member (confirmation key `5`), whose value is the binary string (`bstr`) of the COSE Key SHA-256 Thumbprint. The issuer conveys only the thumbprint rather than the full `COSE_Key`, assuming the recipient can resolve the key from the thumbprint to verify proof of possession.

```cbor-diag
{
  /iss/ 1: "coaps://as.example.com",
  /aud/ 3: "coaps://resource.example.org",
  /exp/ 4: 1361398824,
  /cnf/ 8: {
    /ckt/ 5: h'496bd8afadf307e5b08c64b0421bf9dc01528a344a43bda88fadd1669da253ec'
  }
}
```

## 6. COSE Key Thumbprint URIs (Section 5.7)

Aligned with JWK Thumbprint URIs (RFC 9278), RFC 9679 defines a URN format usable in both OAuth and non-OAuth applications:

```text
urn:ietf:params:oauth:ckt:<hash-name-string>:<base64url-thumbprint>
```

- **Prefix**: `urn:ietf:params:oauth:ckt`
- **Hash Algorithm Identifier**: MUST be a value from the "Hash Name String" column of the IANA "Named Information Hash Algorithm Registry" (e.g., `sha-256`). Applications MUST detect and handle URIs carrying unregistered hash algorithm identifiers as invalid.
- **Encoding**: The raw thumbprint bytes MUST be base64url encoded (RFC 4648 Section 5, RFC 7515 Section 3.2) with all trailing `=` padding, whitespace, and line breaks omitted.

## 7. Security Considerations (Section 7)

- **Uniqueness Dependency**: Uniqueness holds only when a single unambiguous `COSE_Key` representation is enforced; optional attributes are excluded and cannot be bound by this thumbprint.
- **Not Suitable for Key Denylisting**: Thumbprint comparison is NOT a reliable mechanism for excluding compromised or disallowed keys because an attacker can submit algebraic transformations (e.g., an RSA modulus `3*N` instead of `N`) that produce a different thumbprint while still partially functioning.
- **Symmetric Key Entropy**: Computing thumbprints of symmetric keys risks offline precomputation/dictionary attacks. Developers MUST ensure symmetric keys carry sufficient entropy (e.g., randomly generated >= 128 bits), MUST NOT compute thumbprints of passwords or low-entropy secrets, and MUST NOT use symmetric-key thumbprints if key entropy cannot be guaranteed across the application.

## 8. IANA Registrations (Section 8)

| Registry                            | Name / URN                          | Key / Value                                                         | Reference |
| :---------------------------------- | :---------------------------------- | :------------------------------------------------------------------ | :-------- |
| CWT Confirmation Methods (RFC 8747) | `ckt` (COSE Key SHA-256 Thumbprint) | Confirmation Key `5`, Value Type `binary string`, JWT Name `(none)` | RFC 9679  |
| OAuth URI (RFC 6755)                | `urn:ietf:params:oauth:ckt`         | Common Name: `COSE Key Thumbprint URI`                              | RFC 9679  |

## 9. Conformance Checklist

- [ ] Strips all optional `COSE_Key` parameters and enforces integer `kty` values before encoding.
- [ ] Decompresses `EC2` points to uncompressed `bstr` `y`-coordinates prior to deterministic CBOR encoding (RFC 8949 Section 4.2.1).
- [ ] Supports SHA-256 and reproduces the Section 6 P-256 test vector (`496bd8af...da253ec`).
- [ ] Validates `urn:ietf:params:oauth:ckt:<alg>:<b64url>` hash names against the IANA Named Information Hash Algorithm Registry and strips `=` padding.
- [ ] Prohibits symmetric-key thumbprints for low-entropy secrets or passwords.
