# RFC 9578: Privacy Pass Issuance Protocols (VOPRF and Blind RSA)

- **Batch**: `21513-b243` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B322`-`B324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Role in the Privacy Pass Suite

Published in June 2024 alongside RFC 9576 (Architecture) and RFC 9577 (HTTP Authentication Scheme), **RFC 9578** specifies the cryptographic issuance protocols that turn a `TokenChallenge` into an unlinkable Privacy Pass token in a single HTTP round trip (`POST` with `Content-Type: application/private-token-request`, reply `application/private-token-response`).

The design enforces four unlinkability properties across the four architectural roles (Client, Attester, Issuer, Origin) so that Origins verify that a trusted Issuer signed a token without learning which client attestation produced it.

## 2. Assigned Token Types

| Token Type | Verification Model   | Cryptographic Primitive                                    | Typical Deployment Fit                                                                                                   |
| ---------- | -------------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `0x0001`   | Privately verifiable | `VOPRF(P-384, SHA-384)` (`OPRF` ciphersuite `P384-SHA384`) | Joint Origin/Issuer or environments where the verifying party holds the Issuer private key (`skI`).                      |
| `0x0002`   | Publicly verifiable  | Blind RSA (2048-bit, RFC 9474)                             | Distributed Origins verifying tokens solely with the Issuer public key (`pkI`), without per-request calls to the Issuer. |

The IANA Privacy Pass Token Types registry assigns `0x0001` and `0x0002` plus 17 reserved grease values.

## 3. Issuance Flow and Wire Structure

1. **Client blinding**: The Client generates a fresh 32-byte `nonce`, computes `challenge_digest = SHA256(challenge)`, constructs `token_input = concat(token_type, nonce, challenge_digest, token_key_id)` (where `token_key_id` is SHA-256 of the serialized Issuer public key), and blinds `token_input` using the selected VOPRF or Blind RSA ciphersuite.
2. **TokenRequest**:
   ```c
   struct {
       uint16_t token_type;             /* 0x0001 or 0x0002 */
       uint8_t  truncated_token_key_id; /* least significant byte of token_key_id */
       uint8_t  blinded_msg[Ne];        /* serialized blinded element */
   } TokenRequest;
   ```
   Truncating `token_key_id` to its final 8 bits prevents an Issuer from using unique per-client key identifiers as a tracking vector.
3. **Issuer validation and signing**: The Issuer verifies that `token_type` is supported, `truncated_token_key_id` matches an active key, and `blinded_msg` has the expected length, then evaluates/signs the blinded message and returns `TokenResponse`.
4. **Client finalization and redemption**: The Client unblinds the response (verifying the DLEQ proof for `0x0001` or the RSA signature for `0x0002`) to yield the redeemable token (for example, 354 raw bytes / 472 base64url characters for Type `0x0002`).

## 4. Security and Operational Considerations

- **Key rotation**: Issuers rotate signing keys on a bounded schedule and publish active public keys via an Issuer Directory; too many concurrent keys partition the anonymity set.
- **Inherited primitive requirements**: RFC 9578 Section 7 inherits all security requirements of the underlying OPRF (RFC 9497) and Blind RSA (RFC 9474) specifications, including strict length checks and aborting on blinding/finalization failure.

## 5. Sources

- RFC 9578: Privacy Pass Issuance Protocols: https://www.rfc-editor.org/info/rfc9578/
- Privacy Pass Explained (RFCs 9576-9578): https://safeguard.sh/resources/blog/privacy-pass-explained-anonymous-tokens-rfc-9576-to-9578-and-where-they-replace-captchas
  | Token Type | Verification Model | Cryptographic Primitive | Typical Deployment Fit |
  | --- | --- | --- | --- |
  | `0x0001` | Privately verifiable | `VOPRF(P-384, SHA-384)` (`OPRF` ciphersuite `P384-SHA384`) | Joint Origin/Issuer or environments where the verifying party holds the Issuer private key (`skI`). |
  | `0x0002` | Publicly verifiable | Blind RSA (2048-bit, RFC 9474) | Distributed Origins verifying tokens solely with the Issuer public key (`pkI`), without per-request calls to the Issuer. |
