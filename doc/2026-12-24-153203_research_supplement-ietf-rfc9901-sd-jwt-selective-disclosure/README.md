# IETF RFC 9901: Selective Disclosure for JSON Web Tokens (SD-JWT)

- Track / Matrix Cells: Track C (C859-C861)
- Batch: 21513-b649 (code-producer-seat)
- References: Refs #21513, Refs #18437, Refs #20785
- Primary Source: https://www.rfc-editor.org/info/rfc9901/ (D. Fett, K. Yasuda, B. Campbell, November 2025)
- HTML Specification: https://www.rfc-editor.org/rfc/rfc9901.html

## Scope and Selective Disclosure Model

RFC 9901 specifies Selective Disclosure for JSON Web Tokens (SD-JWT), enabling an issuer to sign a single JWT containing cryptographic commitments to individual claims while allowing the holder to reveal only a chosen subset of claims to a verifier during presentation.

## Salted Claim Digests and Disclosures

- `_sd` claim array: instead of embedding plaintext claim values directly in the signed JWT payload, the issuer replaces selectively disclosable claims with cryptographic digests listed in the `_sd` array.
- Disclosure tuples: each selectively disclosable claim is represented outside the signed payload as a Disclosure encoding `(salt, claim name, claim value)`. The random per-claim salt prevents verifiers or observers from brute-forcing undisclosed claim values from their digests in `_sd`.
- Verification flow: a verifier validates the issuer's signature over the JWT, hashes each presented Disclosure using the declared hash algorithm, and checks that every resulting digest matches an entry in `_sd` before reconstructing the disclosed claim set.

## Optional Key Binding (KB-JWT)

- RFC 9901 defines optional Key Binding via a Key Binding JWT (KB-JWT) appended to the presentation.
- The KB-JWT includes a digest tying it directly to the exact SD-JWT and presented Disclosures, allowing the holder to prove possession of the bound holder key and mitigate replay or presentation substitution across verifiers.

## Relevance to Privacy-Preserving Identity Systems

- SD-JWT provides data minimization for JSON-based credentials using standard JWT/JWS tooling without requiring specialized zero-knowledge proof circuits, while optional KB-JWT binds presentations to holder keys and verifier challenges.
