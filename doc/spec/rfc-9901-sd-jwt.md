# RFC 9901: Selective Disclosure for JSON Web Tokens (SD-JWT)

- **Source:** [RFC 9901](https://www.rfc-editor.org/info/rfc9901) ([HTML](https://www.rfc-editor.org/rfc/rfc9901.html), DOI: `10.17487/RFC9901`)
- **Status:** Proposed Standard (November 2025, OAUTH Working Group, SEC Area)
- **Authors:** D. Fett, K. Yasuda, B. Campbell
- **Scope:** Compact and JSON serializations for Selective Disclosure JSON Web Tokens (SD-JWT) and optional Holder Key Binding (`SD-JWT+KB`) using salted cryptographic hashes.

## 1. Wire Formats and Serialization

RFC 9901 defines two primary compact wire forms separated by ASCII tilde (`~`):

1. **SD-JWT (no Key Binding):**
   `<Issuer-signed JWT>~<Disclosure 1>~<Disclosure 2>~...~<Disclosure N>~`
   The trailing `~` is **mandatory** when no Key Binding JWT (`KB-JWT`) is appended.
2. **SD-JWT+KB (with Key Binding):**
   `<Issuer-signed JWT>~<Disclosure 1>~...~<Disclosure N>~<KB-JWT>`

All binary components use base64url encoding without `=` padding (RFC 7515).

### Optional JWS JSON Serialization (Section 8)

SD-JWTs MAY also be represented in JWS Flattened or General JSON Serialization by placing `disclosures` (array of encoded Disclosure strings) and optional `kb_jwt` (string) in the JWS unprotected header (in General JSON Serialization, strictly in the first signature's unprotected header). Even when serialized as JSON, `sd_hash` in `KB-JWT` MUST be computed over the temporary Compact Serialization form `<Issuer-signed JWT>~<D.1>~...~<D.N>~`.

## 2. Issuer-Signed JWT (Section 4.1)

- **Signature:** MUST be cryptographically signed by the Issuer; JOSE `alg` MUST NOT be `"none"`.
- **Explicit Typing:** An explicit JOSE `typ` header (e.g., `example+sd-jwt`) is RECOMMENDED to prevent cross-JWT confusion.
- **Hash Algorithm (`_sd_alg`):** Top-level payload claim naming the IANA Hash Name String algorithm used for Disclosure digests. Defaults to `"sha-256"` if omitted. Implementations MUST support `"sha-256"`. `_sd_alg` MUST NOT appear inside nested objects.
- **Reserved Keys & Uniqueness:** `_sd` and `...` are reserved strictly for Disclosure digests. Duplicate digest values anywhere in the payload are forbidden.
- **Always-Visible Claims:** Validity and trust claims (`iss`, `aud`, `exp`, `nbf`, `cnf`) SHOULD NOT be made selectively disclosable.

## 3. Disclosures, Salting, and Digests (Section 4.2)

Each Disclosure is a base64url-encoded UTF-8 JSON array. Canonicalization is intentionally avoided ("source string hardening", Appendix B): the digest is computed directly over the US-ASCII bytes of the base64url-encoded Disclosure string, and the raw hash bytes are base64url-encoded without padding.

| Disclosure Kind | JSON Array Form                   | Placement in Payload                                                                     | Undisclosed Behavior                   |
| :-------------- | :-------------------------------- | :--------------------------------------------------------------------------------------- | :------------------------------------- |
| Object property | `[salt, claim_name, claim_value]` | Digest placed in parent object's `_sd` array (shuffled or sorted to hide original order) | Claim omitted from processed payload   |
| Array element   | `[salt, claim_value]`             | Replaced in-place by single-key object `{"...": "<digest>"}`                             | Placeholder element removed from array |

- **Salt:** Unique per claim, cryptographically random, RECOMMENDED minimum **128 bits** of entropy.
- **Claim Name Restrictions:** `claim_name` MUST NOT be `"_sd"` or `"..."`, and MUST NOT collide with an existing plaintext key in the same JSON object.
- **Decoy Digests (Section 4.2.5):** Issuers MAY insert digests of random values with no corresponding Disclosure to obscure claim count and structure.
- **Recursive Disclosures (Section 4.2.6):** A Disclosure's `claim_value` MAY itself contain `_sd` arrays or `{"...": "<digest>"}` placeholders. Any dependent Disclosure is valid only if its ancestor chain connects back to the Issuer-signed JWT.

## 4. Key Binding JWT (`KB-JWT`, Section 4.3)

When Holder Key Binding is used, the Issuer embeds the Holder's public key in the Issuer-signed JWT via the `cnf` claim (RFC 7800, e.g., `jwk`). The Holder signs a `KB-JWT` with the corresponding private key:

- **JOSE Header:** `typ` MUST be `"kb+jwt"`; `alg` is REQUIRED and MUST NOT be `"none"`.
- **Payload Claims:**
  - `iat`: Issued-at timestamp.
  - `aud`: Verifier identifier (single string).
  - `nonce`: Verifier-supplied freshness nonce (string).
  - `sd_hash`: Base64url-encoded digest (using `_sd_alg`) over the US-ASCII bytes of `<Issuer-signed JWT>~<D.1>~...~<D.N>~`.

## 5. Verification Algorithm (Section 7)

Verifiers MUST reject an SD-JWT or SD-JWT+KB if any of the following fail:

1. Issuer-signed JWT signature is invalid, untrusted, or uses `alg: "none"`.
2. `_sd_alg` is unsupported, appears nested, or any digest appears more than once in the payload.
3. Any supplied Disclosure is unreferenced by the payload, has invalid JSON or wrong array arity (must be 3 for object property, 2 for array element), uses `_sd`/`...` as `claim_name`, or collides with an existing key.
4. Required validity claims (`iss`, `exp`, `nbf`, etc.) fail policy checks.
5. Verifier policy requires Key Binding and `KB-JWT` is missing, has wrong `typ` (`!= "kb+jwt"`), `alg: "none"`, invalid signature against `cnf`, mismatched `aud`/`nonce`, stale `iat`, or mismatched `sd_hash`. Policy MUST NOT dynamically relax Key Binding based on whether the Holder omitted `KB-JWT`.

After expanding all presented Disclosures, strip `_sd`, `_sd_alg`, and all remaining undisclosed `{"...": "<digest>"}` array elements to produce the **Processed SD-JWT Payload**.

## 6. Privacy, Security, and IANA Registrations (Sections 9-11)

- **Linkability:** Salted-hash SD-JWTs do not prevent Issuer/Verifier or colluding Verifier/Verifier linkability via the static Issuer signature or timestamps. Mitigations include batch issuance with fresh keys/salts and rounded or randomized `iat`/`exp`/`nbf`.
- **Transport & Storage:** Protect SD-JWTs in transit with TLS or JWE (RFC 7516) and minimize persistent storage of unused Disclosures.
- **IANA Registrations:**
  - JWT Claims: `_sd`, `...`, `_sd_alg`, `sd_hash`.
  - Media Types: `application/sd-jwt`, `application/sd-jwt+json`, `application/kb+jwt`.
  - Structured Syntax Suffix: `+sd-jwt`.
