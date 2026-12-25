# RFC 9360: COSE Header Parameters for Carrying and Referencing X.509 Certificates (`x5bag`, `x5chain`, `x5t`, `x5u`)

- **Track / Matrix Cells**: Track C (`C349`-`C351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b264` (`code-producer-seat`)
- **Primary Sources**:
  - J. Schaad, "CBOR Object Signing and Encryption (COSE): Header Parameters for Carrying and Referencing X.509 Certificates", RFC 9360 (Standards Track; draft-ietf-cose-x509-09): https://datatracker.ietf.org/doc/html/draft-ietf-cose-x509-09
  - IANA COSE Header Parameters Registry: https://www.iana.org/assignments/cose

## 1. Bridging COSE Messages and Existing X.509 PKI

While COSE (`RFC 9052`) natively identifies keys using `kid` or raw `COSE_Key` objects, enterprise, IoT, and supply-chain deployments frequently rely on existing X.509 Public Key Infrastructure (enrollment protocols, trust anchors, certificate chains, and revocation checking). `RFC 9360` registers compact integer-labeled COSE header parameters -- analogous to JOSE's `x5c`/`x5t`/`x5u` -- while using raw DER-encoded CBOR byte strings (`bstr`) rather than base64 strings to minimize wire overhead.

## 2. CDDL Wire Representation

`RFC 9360` defines two core CDDL (`RFC 8610`) types where every `bstr` holds the raw DER bytes of a single X.509 certificate:

```cddl
COSE_X509 = bstr / [ 2*certs: bstr ]
COSE_CertHash = [ hashAlg: (int / tstr), hashValue: bstr ]
```

Notice the single-certificate optimization in `COSE_X509`: a single certificate MUST be encoded directly as a bare `bstr`, whereas two or more certificates are encoded as a CBOR array (`[ 2*certs: bstr ]`). Encoding a 1-element array `[ bstr ]` violates the CDDL grammar.

## 3. Registered COSE Header Parameters

| Parameter Name   | IANA Label | Value Type      | Semantics                                                                                                                                     |
| ---------------- | ---------- | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `x5bag`          | `32`       | `COSE_X509`     | Unordered bag of DER-encoded X.509 certificates; may include auxiliary intermediates or self-signed roots                                     |
| `x5chain`        | `33`       | `COSE_X509`     | Ordered chain of DER-encoded X.509 certificates starting with the end-entity signing/encryption certificate, followed by each issuer in order |
| `x5t`            | `34`       | `COSE_CertHash` | Hash thumbprint `[hashAlg, hashValue]` identifying an X.509 certificate already known to the recipient                                        |
| `x5u`            | `35`       | `uri` (`tstr`)  | URI pointing to an external resource containing an ordered X.509 certificate chain                                                            |
| `x5chain-sender` | `-29`      | `COSE_X509`     | Algorithm header parameter for static-key ECDH (`ECDH-SS`) carrying the sender's key-exchange certificate chain                               |
| `x5t-sender`     | `-28`      | `COSE_CertHash` | Algorithm header parameter carrying the hash thumbprint of the sender's static key-exchange certificate                                       |
| `x5u-sender`     | `-27`      | `uri` (`tstr`)  | Algorithm header parameter carrying a URI to the sender's static key-exchange certificate chain                                               |

## 4. Protected vs. Unprotected Placement and Security Rules

1. **Trust Anchor Isolation**: Including a certificate inside `x5bag` or `x5chain` NEVER confers trust by itself. Recipients MUST validate the chain against locally configured trust anchors, enforce EKU/key-usage constraints, and perform revocation checks per application policy.
2. **Integrity Protection of `x5chain` and `x5t`**:
   - When `x5chain` or `x5t` is placed in the **protected header**, it is cryptographically bound to the signature or MAC, preventing an attacker from substituting an equivalent-key certificate with different subject attributes (Unknown Key-Share / certificate substitution attacks).
   - `x5bag` is typically carried in the unprotected header as a hint/cache of auxiliary certificates.
   - As `RFC 9360` notes, `x5t` selects an already-trusted local certificate; its hash algorithm identifies the certificate rather than establishing trust on its own, though collision-resistant hashes (e.g., SHA-256, COSE alg `-16`) should still be used when `x5t` is integrity-protected.
3. **SSRF and Availability Risks with `x5u`**: Dereferencing arbitrary `x5u` URIs from untrusted COSE messages exposes verifiers to Server-Side Request Forgery (SSRF), latency amplification, and tracking beacons. Verifiers should require HTTPS, restrict allowed origins/allowlists, cap response sizes, and cache retrieved chains.
   | Parameter Name | IANA Label | Value Type | Semantics |
   | --- | --- | --- | --- |
   | `x5bag` | `32` | `COSE_X509` | Unordered bag of DER-encoded X.509 certificates; may include auxiliary intermediates or self-signed roots |
   | `x5chain` | `33` | `COSE_X509` | Ordered chain of DER-encoded X.509 certificates starting with the end-entity signing/encryption certificate, followed by each issuer in order |
   | `x5t` | `34` | `COSE_CertHash` | Hash thumbprint `[hashAlg, hashValue]` identifying an X.509 certificate already known to the recipient |
   | `x5u` | `35` | `uri` (`tstr`) | URI pointing to an external resource containing an ordered X.509 certificate chain |
   | `x5chain-sender` | `-29` | `COSE_X509` | Algorithm header parameter for static-key ECDH (`ECDH-SS`) carrying the sender's key-exchange certificate chain |
   | `x5t-sender` | `-28` | `COSE_CertHash` | Algorithm header parameter carrying the hash thumbprint of the sender's static key-exchange certificate |
   | `x5u-sender` | `-27` | `uri` (`tstr`) | Algorithm header parameter carrying a URI to the sender's static key-exchange certificate chain |
