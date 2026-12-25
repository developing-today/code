# Research Supplement: RFC 4253 SSH Transport Layer Protocol

- **Batch**: `21513-b347` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B460`-`B462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: T. Ylonen and C. Lonvick, _The Secure Shell (SSH) Transport Layer Protocol_, RFC 4253, January 2006 -- https://www.rfc-editor.org/rfc/rfc4253

## 1. Version Exchange and Binary Packet Protocol (B460)

RFC 4253 establishes the cryptographic transport layer beneath SSH user authentication (RFC 4252) and connection multiplexing (RFC 4254).

- **Protocol Version Exchange (Section 4.2)**: Before any binary packet is sent, both client and server transmit an ASCII identification string `SSH-protoversion-softwareversion [SP comments] CR LF` (at most 255 characters including `CR LF`). The server may send arbitrary UTF-8 lines not beginning with `SSH-` prior to its identification string; both identification strings (minus trailing `CR LF`) become `V_C` and `V_S` in the key-exchange hash.
- **Binary Packet Protocol (Section 6)**: Every SSH packet after version exchange has the exact layout:
  - `uint32 packet_length`: Length of packet in bytes, **excluding** the MAC and the `packet_length` field itself.
  - `byte padding_length`: Length of random padding (`4 <= padding_length <= 255`).
  - `byte[n1] payload`: Compressed (or uncompressed) payload bytes.
  - `byte[n2] random padding`: Chosen so `4 + 1 + n1 + n2` is a multiple of `max(8, cipher_block_size)`, with total packet length (excluding MAC) at least 16 bytes.
  - `byte[m] mac`: Message Authentication Code computed over `uint32 sequence_number || unencrypted_packet`, where `sequence_number` is an implicit 32-bit unsigned counter per direction starting at `0` for the first packet and wrapping modulo `2^32` (never reset on rekeying).
- **Minimum Size Floor (Section 6.1)**: Implementations must support uncompressed payloads of at least 32,768 bytes and total packet sizes of at least 35,000 bytes.

## 2. Algorithm Negotiation, Key Exchange, and Session ID Binding (B461)

### `SSH_MSG_KEXINIT` (Message 20)

Both peers exchange 10 name-lists (`kex_algorithms`, `server_host_key_algorithms`, `encryption_algorithms_c2s/s2c`, `mac_algorithms_c2s/s2c`, `compression_algorithms_c2s/s2c`, `languages_c2s/s2c`) plus a 16-byte cookie and `first_kex_packet_follows` boolean.

- **Algorithm Selection Rule (Section 7.1)**: For each category, select the **first algorithm on the client's list that is also present on the server's list** (for `kex_algorithms`, the chosen KEX must additionally satisfy encryption/signature requirements of the negotiated host-key algorithm).
- **Guessed KEX Packet**: If `first_kex_packet_follows` is `TRUE` and the sender's first-choice KEX or host-key algorithm does not match the peer's first choice, the receiver **must silently discard** the immediately following KEX packet.

### Exchange Hash `H`, `session_id`, and Key Derivation (Section 7.2)

For Diffie-Hellman key exchange, peers compute shared secret `K` and exchange hash `H = HASH(V_C || V_S || I_C || I_S || K_S || e || f || K)` (with `mpint` / `string` encodings).

- **Permanent `session_id`**: The exchange hash `H` from the **very first** key exchange becomes `session_id` and remains fixed across all subsequent rekeyings.
- **Six Derived Keys (`A`..`F`)**: Initial IVs (`A`, `B`), encryption keys (`C`, `D`), and integrity keys (`E`, `F`) for client-to-server and server-to-client are derived as `HASH(K || H || <letter> || session_id)` and extended iteratively via `K2 = HASH(K || H || K1)` when a cipher/MAC requires more bytes than one digest output.
- **Activation**: Keys take effect immediately upon sending/receiving `SSH_MSG_NEWKEYS` (Message 21).

## 3. Rekeying, Disconnect Semantics, and Spec-Gen Invariants (B462)

- **Key Re-Exchange (Section 9)**: Either party may trigger rekeying at any time (recommended every 1 GB transferred or 1 hour elapsed) by sending `SSH_MSG_KEXINIT`. Between sending `SSH_MSG_KEXINIT` and `SSH_MSG_NEWKEYS`, a party must not send non-transport messages (except `SSH_MSG_DISCONNECT`, `SSH_MSG_IGNORE`, `SSH_MSG_UNIMPLEMENTED`, `SSH_MSG_DEBUG`).
- **Implicit Sequence Counter Continuity**: `sequence_number` does **not** reset to `0` after `SSH_MSG_NEWKEYS`; resetting it causes immediate MAC verification failure.
- **Parser & State-Machine Test Targets**:
  1. Reject identification strings exceeding 255 bytes or missing `CR LF` termination.
  2. Reject packets with `padding_length < 4` or `(packet_length + 4) % max(8, block_size) != 0`.
  3. Verify `first_kex_packet_follows = TRUE` with mismatched first preference discards exactly one subsequent KEX packet.
  4. Verify `session_id` remains anchored to initial `H` and `sequence_number` increments monotonically across `SSH_MSG_NEWKEYS` rekeying.
- **Primary Source**: T. Ylonen and C. Lonvick, *The Secure Shell (SSH) Transport Layer Protocol*, RFC 4253, January 2006 -- https://www.rfc-editor.org/rfc/rfc4253
