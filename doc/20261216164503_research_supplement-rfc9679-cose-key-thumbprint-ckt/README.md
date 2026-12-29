# Research Supplement: RFC 9679 -- CBOR Object Signing and Encryption (COSE) Key Thumbprint

- **Track / Cells**: Track C (`C343`-`C345`)
- **Batch**: `21513-b259`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

RFC 9679 (IETF Proposed Standard, published December 2024; authors K. Isobe, H. Tschofenig, and O. Steele) defines a canonical digest format for `COSE_Key` objects -- the CBOR/COSE analogue to JSON Web Key (JWK) Thumbprints (RFC 7638) and JWK Thumbprint URIs (RFC 9278). By hashing a minimal, deterministically encoded CBOR map of required key parameters, RFC 9679 enables compact, interoperable key identifiers, CBOR Web Token (CWT) proof-of-possession confirmation (`ckt`), and OAuth thumbprint URIs (`urn:ietf:params:oauth:ckt`).

## 2. Canonical Computation Algorithm (Section 3)

Computing a COSE Key Thumbprint requires three strict steps:

1. **Extract Required Parameters Only**: Construct a `COSE_Key` CBOR map (RFC 9052 Section 7) containing strictly the required parameters for the key's `kty` (label `1`). Optional parameters (such as `kid`, `alg`, `key_ops`, `Base IV`) MUST be excluded so that metadata additions or omissions never alter the thumbprint.
2. **Apply Deterministic CBOR Encoding**: Encode the minimal map using Core Deterministic Encoding Requirements (RFC 8949 Section 4.2.1), including canonical map key ordering and minimal integer/length encodings. The `kty` value MUST be the integer identifier from the IANA COSE Key Types registry (not a `tstr`).
3. **Hash the Encoded Bytes**: Compute `H(encoded_bytes)` with a cryptographic hash function `H`. Implementations MUST support `SHA-256` (RFC 6234); other hash algorithms MAY be supported.

## 3. Required Parameters by Key Type (Section 4)

| Key Type (`kty` label `1`)  | Integer Value | Required CBOR Map Labels (Types)                                        |
| --------------------------- | ------------- | ----------------------------------------------------------------------- |
| OKP (e.g., Ed25519, X25519) | `1`           | `1` (`kty`: int), `-1` (`crv`: int), `-2` (`x`: bstr)                   |
| EC2 (e.g., NIST P-256)      | `2`           | `1` (`kty`: int), `-1` (`crv`: int), `-2` (`x`: bstr), `-3` (`y`: bstr) |
| RSA Public Key              | `3`           | `1` (`kty`: int), `-1` (`n`: bstr), `-2` (`e`: bstr)                    |
| Symmetric Key               | `4`           | `1` (`kty`: int), `-1` (`k`: bstr)                                      |
| HSS-LMS Public Key          | `5`           | `1` (`kty`: int), `-1` (`pub`: bstr)                                    |

## 4. CWT Confirmation Method (`ckt`) and OAuth URN

- **CWT Proof-of-Possession (`ckt`)**: Extends RFC 8747 (`cnf` claim in CWTs per RFC 8392) with the `ckt` confirmation method carrying the raw binary string (`bstr`) of the COSE Key Thumbprint.
- **Thumbprint URI (`urn:ietf:params:oauth:ckt`)**: Registers `urn:ietf:params:oauth:ckt` in the IANA OAuth URI registry (RFC 6755) for representing COSE Key Thumbprints as URIs (base64url-encoded without padding, e.g., `urn:ietf:params:oauth:ckt:<b64url>`).
- **Symmetric Key Caution**: RFC 9679 advises that thumbprints of symmetric keys (`kty = 4`) should be restricted to special-purpose applications; general deployments should use an independent key identifier scheme so the hash does not act as a static oracle over low-entropy symmetric material.

## 5. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216164503_research_supplement-rfc9679-cose-key-thumbprint-ckt/README.md').read_text(); assert t.isascii()"`

## 6. Primary Sources

- RFC 9679: CBOR Object Signing and Encryption (COSE) Key Thumbprint (`https://www.rfc-editor.org/rfc/rfc9679`)
- RFC Editor Info Page: `https://www.rfc-editor.org/info/rfc9679`
- IETF Datatracker (`draft-ietf-cose-key-thumbprint-06`): `https://datatracker.ietf.org/doc/draft-ietf-cose-key-thumbprint/06/`
