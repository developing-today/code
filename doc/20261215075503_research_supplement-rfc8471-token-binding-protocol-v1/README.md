# RFC 8471: The Token Binding Protocol Version 1.0

- **Track / Cells**: Track B (`B259`, `B260`, `B261`)
- **Batch**: `21513-b196` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Preventing Bearer Token Export and Replay

RFC 8471 defines Token Binding Protocol Version 1.0, allowing clients and servers to cryptographically bind long-lived bearer security tokens (such as OAuth tokens or HTTP session tokens) to a client-held asymmetric key pair scoped to the TLS layer, converting bearer tokens into proof-of-possession tokens.

## 2. Wire Structures and TLS Exporter Binding

A client proves possession by sending a `TokenBindingMessage` containing one or more `TokenBinding` structures:

- **`tokenbinding_type`** (Section 3.1):
  - **`provided_token_binding`**: Establishes a Token Binding directly between the client and the server it is connecting to.
  - **`referred_token_binding`**: Used in federated flows (User Agent -> Identity Provider -> Relying Party) so the client proves possession of the Token Binding key it uses with the Relying Party, enabling the Identity Provider to bind an issued token to that Relying Party's `TokenBindingID`.
  - Unknown Token Binding types MUST be ignored.
- **`tokenbindingid`** (Section 3.2): Encodes the negotiated key-parameters identifier and the public key (`rsa2048_pkcs1.5`, `rsa2048_pss` big-endian modulus/exponent without leading zeros, or `ecdsap256` 32-byte big-endian `X || Y` P-256 point coordinates preserving leading zeros). Implementations SHOULD expose `TokenBindingID` to applications as an opaque byte sequence.
- **`signature` over TLS Exported Keying Material (EKM)** (Section 3.3):
  - EKM is derived via TLS Keying Material Exporters (RFC 5705) using ASCII label `"EXPORTER-Token-Binding"` (no terminating NUL), empty application context, and length **32 bytes**.
  - Signing the EKM ties proof-of-possession to the specific underlying TLS connection.

## 3. Security and Privacy Considerations

- **Downgrade & triple-handshake defenses**: Token Binding requires protection against downgrade attacks and the TLS 1.2 triple-handshake vulnerability (extended master key / TLS 1.3).
- **Privacy scoping** (Section 8): Client applications that limit token lifetimes or scope SHOULD apply the same lifetime and scope limits to Token Binding keys to prevent cross-context tracking.

## 4. Primary Sources

- RFC 8471 -- The Token Binding Protocol Version 1.0: https://www.rfc-editor.org/info/rfc8471/
