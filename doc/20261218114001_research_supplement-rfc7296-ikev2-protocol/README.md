# Research Supplement: RFC 7296 Internet Key Exchange Protocol Version 2 (IKEv2)

- **Batch**: `21513-b345` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B457`-`B459`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: C. Kaufman, P. Hoffman, Y. Nir, P. Eronen, T. Kivinen, _Internet Key Exchange Protocol Version 2 (IKEv2)_, RFC 7296, October 2014 -- https://www.rfc-editor.org/rfc/rfc7296
- **Scope Note**: Focuses on the core RFC 7296 exchange state machine, framing, NAT traversal, and rekeying semantics; distinct from RFC 9370 multiple key exchanges (`21513-b241`).

## 1. Exchange Architecture and Framing (B457)

RFC 7296 defines IKEv2 as a strict request-response protocol over UDP port 500 (or UDP port 4500 when NAT traversal is active). Every message carries a 28-octet IKE header containing:

- **Initiator SPI (8 octets)** and **Responder SPI (8 octets)**: Together uniquely identify the IKE Security Association (IKE SA). During the initial `IKE_SA_INIT` request, the Responder SPI is zero.
- **Next Payload (1 octet)**: Chains variable-length payloads; `0` terminates the chain.
- **Major / Minor Version (1 octet)**: Encoded as `0x20` for IKEv2 (`MjVer = 2`, `MnVer = 0`).
- **Exchange Type (1 octet)**: Four core exchange types govern all lifecycle operations:
  1. `IKE_SA_INIT` (34): Negotiates cryptographic algorithms, exchanges nonces (`Ni`, `Nr`) and Diffie-Hellman public values (`KEi`, `KEr`), and establishes the shared keying material (`SKEYSEED`).
  2. `IKE_AUTH` (35): Authenticates peer identities (`IDi`, `IDr`, `AUTH`, optional `CERT`/`CERTREQ`), establishes the first Child SA (`SAi2`, `TSi`, `TSr`), and is fully encrypted and integrity-protected under keys derived from `SKEYSEED`.
  3. `CREATE_CHILD_SA` (36): Creates additional Child SAs or rekeys either an existing Child SA or the IKE SA itself.
  4. `INFORMATIONAL` (37): Carries encrypted control notifications (`N`), SA deletion payloads (`D`), configuration payloads, or empty liveness checks (dead peer detection).
- **Flags (1 octet)**: `I` (Initiator, bit 3), `V` (Version, bit 4), and `R` (Response, bit 5).
- **Message ID (4 octets)**: Monotonically increasing per direction starting at `0` for `IKE_SA_INIT`. Rekeying the IKE SA resets Message IDs to `0` on the new IKE SA. Windowing (`SET_WINDOW_SIZE`) allows multiple concurrent in-flight requests while enforcing strict per-ID retransmission and replay tracking.

Every payload begins with a 4-octet generic header (`Next Payload`, 1-bit `Critical` flag, 7 reserved bits, and 16-bit `Payload Length` including the header). If an unrecognized payload has `Critical = 1`, the receiver must reject the message with `UNSUPPORTED_CRITICAL_PAYLOAD`; if `Critical = 0`, the receiver skips it using `Payload Length`.

## 2. Key Derivation, Cryptographic Negotiation, and NAT-T (B458)

### Cryptographic Suite Negotiation (`SA` Payload)

The `SA` payload contains one or more `Proposal` substructures, each holding `Transform` substructures across five transform types: Encryption Algorithm (`ENCR`), Pseudorandom Function (`PRF`), Integrity Algorithm (`INTEG`), Diffie-Hellman Group (`D-H`), and Extended Sequence Numbers (`ESN`). For AEAD ciphers (such as AES-GCM), `INTEG` must be omitted or set to `NONE`.

### Key Hierarchy (`SKEYSEED` and `prf+`)

Upon completing `IKE_SA_INIT`, both peers compute:

- `SKEYSEED = prf(Ni | Nr, g^ir)`
- `{SK_d | SK_ai | SK_ar | SK_ei | SK_er | SK_pi | SK_pr} = prf+(SKEYSEED, Ni | Nr | SPIi | SPIr)`

where `SK_d` derives subsequent Child SA keys (`KEYMAT = prf+(SK_d, [g^ir (new) |] Ni | Nr)`), `SK_ei`/`SK_er` and `SK_ai`/`SK_ar` protect encrypted `SK` payloads in each direction, and `SK_pi`/`SK_pr` bind peer authentication payloads to the handshake transcript.

### NAT Traversal (Section 2.23)

Peers exchange `NAT_DETECTION_SOURCE_IP` and `NAT_DETECTION_DESTINATION_IP` notifications in `IKE_SA_INIT`, each computed as `SHA-1(SPIi | SPIr | IP | Port)`. A mismatch indicates an intervening NAT:

- The initiator floats to UDP port 4500 for `IKE_AUTH` and prepends a 4-octet non-ESP marker (`0x00000000`) to all IKE messages on port 4500 to multiplex with UDP-encapsulated ESP packets.
- Peers behind NAT periodically transmit 1-octet NAT-keepalive packets (`0xFF`) to preserve translation state.

## 3. DoS Mitigation, Rekeying Collisions, and Spec-Gen Invariants (B459)

- **Stateless `COOKIE` Challenge (Section 2.6)**: Under half-open SA flooding, a responder replies to `IKE_SA_INIT` with a `COOKIE` notification without allocating state. The initiator must retry `IKE_SA_INIT` carrying the opaque cookie as the first payload; the responder validates `COOKIE = <VersionIDofSecret> | prf(Secret, Ni | IPi | SPIi)` before performing Diffie-Hellman exponentiation.
- **Simultaneous Rekeying Collision Resolution (Section 2.25)**: When both peers concurrently initiate `CREATE_CHILD_SA` to rekey the same IKE SA or Child SA, RFC 7296 resolves the tie deterministically by comparing the lowest nonce (`min(Ni, Nr)`) of each competing exchange; the exchange containing the numerically smaller minimum nonce is closed via `DELETE` while the winner survives.
- **Parser & State-Machine Test Targets**:
  1. Reject malformed generic payload headers where `Payload Length < 4` or `Payload Length` exceeds remaining packet bytes.
  2. Enforce `Critical = 1` rejection with `UNSUPPORTED_CRITICAL_PAYLOAD` vs. `Critical = 0` skip semantics.
  3. Verify `Message ID` replay rejection and window bounds across retransmissions and IKE SA rekey resets.
  4. Verify `NON_FIRST_FRAGMENTS_ALSO` / non-ESP marker (`0x00000000`) framing separation on UDP port 4500.
- **Primary Source**: C. Kaufman, P. Hoffman, Y. Nir, P. Eronen, T. Kivinen, *Internet Key Exchange Protocol Version 2 (IKEv2)*, RFC 7296, October 2014 -- https://www.rfc-editor.org/rfc/rfc7296
