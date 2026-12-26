# Research Supplement: RFC 9001 Using TLS 1.3 to Secure QUIC

- **Batch**: `21513-b90` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B118`-`B120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement distills [RFC 9001: Using TLS to Secure QUIC](https://www.rfc-editor.org/info/rfc9001/) (Thomson & Turner, May 2021). It documents how QUIC replaces the TLS 1.3 record layer with `CRYPTO` frames and per-packet AEAD protection across four encryption levels, how ciphertext-sampled **Header Protection** conceals packet numbers and the Key Phase bit, and how TLS alerts map to QUIC `CONNECTION_CLOSE` errors.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `CRYPTO` Frames Replacing the TLS Record Layer (RFC 9001 Section 4)

- Unlike TLS over TCP, QUIC **does not** use TLS record protection or TLS Application Data records.
- QUIC carries raw TLS 1.3 handshake messages inside **`CRYPTO` frames** (ordered byte streams per encryption level) and carries application payloads inside QUIC `STREAM` frames, both protected by QUIC's own packet-protection AEAD.
- **TLS-to-QUIC Interface**: As the handshake progresses, TLS supplies QUIC with three items per new encryption level: (1) traffic keying material, (2) the negotiated **AEAD** algorithm, and (3) the negotiated **KDF**.
- **Strict Encryption-Level Consumption Rule**: When TLS provides keys for a higher encryption level, if there is any unconsumed `CRYPTO` data remaining from a previous encryption level, QUIC MUST treat it as a connection error of type **`PROTOCOL_VIOLATION`**.
- **TLS Alert Mapping**: TLS alerts are never sent as TLS alert records; they are converted into QUIC `CONNECTION_CLOSE` frames carrying error codes in the `0x0100`-`0x01ff` range (`0x0100 + alert_description`, Section 4.8).

### 2.2 Encryption Levels & Initial Packet Protection (RFC 9001 Section 5)

QUIC operates across distinct packet-protection levels:

1. **Initial**: Protected with **`AEAD_AES_128_GCM`** using keys derived via HKDF from the client's first **Destination Connection ID** and a version-specific fixed salt (Section 5.2). This provides tamper resistance against accidental middlebox corruption, _not_ confidentiality against passive observers.
2. **0-RTT (Early Data)**: Uses TLS 1.3 session-resumption keys (from post-handshake `NewSessionTicket` messages sent in 1-RTT `CRYPTO` frames); replayable and non-forward-secret until 1-RTT.
3. **Handshake**: Protected with TLS 1.3 handshake traffic keys; authenticates and encrypts server certificates and handshake completion.
4. **1-RTT (Application Data)**: Protected with TLS 1.3 application traffic keys; supports in-band **Key Phase** rotation without extra round trips.

- _Unprotected Packets_: **Version Negotiation** packets carry no cryptographic protection, and **Retry** packets use a fixed integrity tag rather than packet/header protection.
- _Highest-Level Rule_: New data MUST always be sent at the highest currently available encryption level; lower levels are retained only for `ACK` frames and `CRYPTO` retransmissions until discarded.

### 2.3 Header Protection (RFC 9001 Section 5.4)

- Applied **after** packet payload AEAD encryption so on-path observers cannot track packet numbers or key-phase transitions.
- QUIC samples 16 bytes of the packet's **ciphertext** (starting 4 bytes after the start of the Packet Number field) and passes that sample through a header-protection cipher (AES-ECB or ChaCha20, matching the negotiated AEAD) using a dedicated header-protection key (`hp`).
- The resulting **5-byte mask** XOR-protects the low bits of the first header byte (including packet-number length and, for Short Headers, the **Key Phase** bit) and the 1-to-4-byte **Packet Number** field itself.

## 3. Implementation & Security Guardrails

| Requirement                                                                                                          | Normative Basis                  | Failure Prevented                                      |
| -------------------------------------------------------------------------------------------------------------------- | -------------------------------- | ------------------------------------------------------ |
| Reject leftover `CRYPTO` bytes when advancing encryption levels with `PROTOCOL_VIOLATION`                            | RFC 9001 Section 4.1.3           | Cross-encryption-level handshake injection / smuggling |
| Enforce 1200-byte minimum datagram size on client Initial packets via `PADDING` / coalescing                         | RFC 9000 Section 14.1 / RFC 9001 | Amplification attacks and middlebox MTU blackholing    |
| Validate `Largest Acknowledged >= lowest 1-RTT packet number` (or `HANDSHAKE_DONE`) before discarding Handshake keys | RFC 9001 Section 4.1.2 / 4.9     | Premature key discard breaking handshake confirmation  |
| Apply AEAD decryption only _after_ removing header protection and reconstructing the full packet number              | RFC 9001 Section 5.4             | Nonce reconstruction errors and silent packet drops    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9001: Using TLS to Secure QUIC](https://www.rfc-editor.org/info/rfc9001/)
- [Using TLS to Secure QUIC (IETF Datatracker)](https://datatracker.ietf.org/doc/html/draft-ietf-quic-tls-17)

1. **Initial**: Protected with **`AEAD_AES_128_GCM`** using keys derived via HKDF from the client's first **Destination Connection ID** and a version-specific fixed salt (Section 5.2). This provides tamper resistance against accidental middlebox corruption, _not_ confidentiality against passive observers.

- _Unprotected Packets_: **Version Negotiation** packets carry no cryptographic protection, and **Retry** packets use a fixed integrity tag rather than packet/header protection.
- _Highest-Level Rule_: New data MUST always be sent at the highest currently available encryption level; lower levels are retained only for `ACK` frames and `CRYPTO` retransmissions until discarded.
  | Requirement | Normative Basis | Failure Prevented |
  | --- | --- | --- |
  | Reject leftover `CRYPTO` bytes when advancing encryption levels with `PROTOCOL_VIOLATION` | RFC 9001 Section 4.1.3 | Cross-encryption-level handshake injection / smuggling |
  | Enforce 1200-byte minimum datagram size on client Initial packets via `PADDING` / coalescing | RFC 9000 Section 14.1 / RFC 9001 | Amplification attacks and middlebox MTU blackholing |
  | Validate `Largest Acknowledged >= lowest 1-RTT packet number` (or `HANDSHAKE_DONE`) before discarding Handshake keys | RFC 9001 Section 4.1.2 / 4.9 | Premature key discard breaking handshake confirmation |
  | Apply AEAD decryption only _after_ removing header protection and reconstructing the full packet number | RFC 9001 Section 5.4 | Nonce reconstruction errors and silent packet drops |
