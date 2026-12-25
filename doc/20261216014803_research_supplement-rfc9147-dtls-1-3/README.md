# Research Supplement: RFC 9147 Datagram Transport Layer Security (DTLS) Protocol Version 1.3

- **Batch**: `21513-b232` | **Track**: `B` (`B307`-`B309`)
- **Primary Source**: [RFC 9147: The Datagram Transport Layer Security (DTLS) Protocol Version 1.3](https://www.rfc-editor.org/info/rfc9147/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. B307 -- Datagram Threat Model and Delta from TLS 1.3

RFC 9147 defines DTLS 1.3 (obsoleting DTLS 1.2 / RFC 6347) as a delta from TLS 1.3 that preserves underlying datagram transport semantics (unreliable, unordered delivery) for application data while delivering TLS 1.3 cryptographic guarantees except order protection / non-replayability.

- **Explicit Record Epoch and Sequence Numbers**: Unlike TLS 1.3's implicit record sequence counter, DTLS carries an explicit epoch and sequence number in the record header so lost or reordered datagrams do not desynchronize AEAD decryption.
- **Compact `DTLSCiphertext` Header**: DTLS 1.3 replaces the verbose DTLS 1.2 record header with a variable-length unified header that omits redundant version and content-type fields, encrypts the sequence number, encodes only the low-order epoch bits (from an 8-octet connection epoch incremented on `KeyUpdate`), and allows omitting the length field on the final record in a datagram.
- **Connection ID (CID) Support**: Incorporates RFC 9146 CID framing directly into `DTLSCiphertext` so associations survive NAT rebinding and client IP/port migration without re-handshaking.
- **Datagram Framing Rules**: Multiple DTLS records MAY be coalesced consecutively into one datagram, but a single record MUST NOT span multiple datagrams.

## 2. B308 -- Reliable Handshake Delivery, Fragmentation, and Anti-Replay

Because the TLS 1.3 handshake is lock-step and messages (e.g., certificate chains) can exceed UDP path MTU (`~1500` bytes), DTLS 1.3 extends the handshake layer with four mechanisms:

- **Message Sequence Numbers & Fragmentation**: Every handshake message header carries a `message_seq`, `fragment_offset`, and `fragment_length`, allowing peers to split large handshake messages across UDP-sized records and reassemble out-of-order fragments before cryptographic processing.
- **Retransmission Timers & `ACK` Content Type**: Peers run retransmission timers for handshake flights and exchange explicit `ACK` records (content type `26`) listing received `(epoch, sequence_number)` pairs -- critical for post-handshake messages like `NewSessionTicket` and `KeyUpdate` that lack implicit flight responses.
- **Stateless Return-Routability (`HelloRetryRequest`)**: To mitigate UDP amplification and spoofing DoS attacks, servers can reply to `ClientHello` with a stateless `HelloRetryRequest` carrying a return-routability verification token; servers do NOT retransmit `HelloRetryRequest` to avoid holding pre-verified state.
- **Sliding-Window Anti-Replay**: Optional IPsec-style bitmap sliding window discards records older than the window or previously seen, updating the window ONLY after AEAD authentication succeeds.

## 3. B309 -- Epoch Lifecycle and Spec-Gen Protocol Invariants

- **Sequence Number Ceiling**: Plaintext and ciphertext records MUST NOT exceed `2^48 - 1` sequence numbers within a single epoch (upper 16 bits of the 64-bit counter are always `0`); peers initiate `KeyUpdate` (advancing the epoch) before approaching AEAD usage or sequence limits.
- **Silent Discard of Invalid Records**: Unlike stream TLS (which terminates connections with fatal alerts on record decryption errors), DTLS silently discards unauthenticated or malformed datagrams to prevent off-path forged packets from tearing down live sessions.
- **Spec-Gen Invariants**: Any DTLS 1.3 state-machine or parser specification MUST enforce: (1) zero record spanning across datagram boundaries, (2) anti-replay bitmap mutation strictly post-AEAD verification, (3) stateless `HelloRetryRequest` handling with no server retransmission timer, and (4) reliable `ACK`-tracked completion for `KeyUpdate` and `NewSessionTicket` flights.
