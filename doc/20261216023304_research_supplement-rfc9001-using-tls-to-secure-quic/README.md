# Research Supplement: RFC 9001 -- Using TLS to Secure QUIC

- **Batch**: `21513-b234` | **Track**: `B` (`B310`-`B312`)
- **Primary Source**: [RFC 9001: Using TLS to Secure QUIC](https://www.rfc-editor.org/info/rfc9001/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. B310 -- Embedding TLS 1.3 Without the TLS Record Layer

RFC 9001 defines how QUIC (RFC 9000) integrates TLS 1.3 (or newer; older TLS versions MUST terminate the connection) for peer authentication, cryptographic parameter negotiation, and key derivation while replacing the TLS record layer entirely with QUIC packet protection.

- **`CRYPTO` Frames Instead of TLS Records**: QUIC carries raw, unprotected TLS handshake messages inside `CRYPTO` frames (ordered byte streams per encryption level) and carries application data inside QUIC `STREAM` frames rather than TLS Application Data records. `ChangeCipherSpec` records are forbidden.
- **Fatal-Only TLS Alerts**: QUIC translates every TLS alert into a QUIC `CONNECTION_CLOSE` error code (`0x0100 + alert_code`). Warning-level TLS alerts MUST NOT be generated.
- **TLS-to-QUIC Interface**: As TLS consumes incoming `CRYPTO` bytes and advances encryption levels, it installs three items into QUIC for each new level: (1) traffic key material, (2) the negotiated AEAD algorithm, and (3) the HKDF Key Derivation Function (KDF).

## 2. B311 -- Encryption Levels, Packet Protection, and Header Protection

QUIC separates packet protection across four distinct encryption levels, each with its own packet number space or key schedule:

1. **Initial**: Protected using `AEAD_AES_128_GCM` with keys derived via `HKDF-Expand-Label` from the client's first Initial packet Destination Connection ID (obfuscation against casual middlebox tampering, not confidentiality). Datagrams carrying Initial packets are padded (via `PADDING` frames or packet coalescing) to meet QUIC's anti-amplification minimum size.
2. **0-RTT** (optional via TLS 1.3 `NewSessionTicket` resumption): Early application data sent before handshake completion, subject to replay considerations.
3. **Handshake**: Authenticated and encrypted handshake frames (`CRYPTO`, `ACK`).
4. **1-RTT**: Full forward-secure application data and post-handshake `CRYPTO` frames (such as `NewSessionTicket`).

- **Two-Stage Protection (Payload First, Header Second)**: QUIC first AEAD-encrypts the packet payload using the unprotected packet header as Associated Data (`A`). Next, it applies **Header Protection** (using a separate key derived with label `"quic hp"` and a ciphertext sample from the encrypted payload) to mask packet-number length bits and the packet number itself -- preventing passive observers from correlating packet numbers across migrations. Receivers MUST remove header protection before AEAD decryption.

## 3. B312 -- Key Lifecycle, Discarding, and Spec-Gen Invariants

- **Strict Level-Transition Consumption**: When TLS supplies keys for a higher encryption level while unconsumed `CRYPTO` data remains from a previous encryption level, the endpoint MUST abort with `PROTOCOL_VIOLATION`.
- **Discarding Obsolete Keys**: Once QUIC transitions to a higher encryption level and confirms peer progress, packet-protection keys from previous levels (`Initial`, `Handshake`) are discarded to limit key exposure and reduce state.
- **Spec-Gen Invariants**: Any QUIC/TLS integration or state-machine verifier MUST enforce: (1) TLS 1.3 minimum version with zero `ChangeCipherSpec` or warning-level alerts, (2) header protection applied strictly after AEAD payload encryption and removed strictly before AEAD decryption, (3) domain-separated HKDF labels (`"quic key"`, `"quic iv"`, `"quic hp"`), and (4) `PROTOCOL_VIOLATION` on leftover unconsumed `CRYPTO` bytes across encryption-level transitions.
