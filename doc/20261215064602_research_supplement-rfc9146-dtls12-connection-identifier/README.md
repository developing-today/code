# RFC 9146: Connection Identifier (CID) for DTLS 1.2

- **Track / Cells**: Track B (`B256`, `B257`, `B258`)
- **Batch**: `21513-b194` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Solving NAT Rebinding and Port Reuse in DTLS 1.2

In base DTLS 1.2 (RFC 6347), peers identify an active security association strictly by its transport 5-tuple (IP address and UDP port). When an IoT or mobile endpoint wakes from an extended sleep after a NAT binding expires, its source IP or port changes, causing the server to drop datagrams and forcing a costly full DTLS handshake. RFC 9146 updates RFC 6347 by adding an explicit **Connection Identifier (CID)** to the DTLS 1.2 record layer.

## 2. Negotiation and `tls12_cid(25)` Record Format

- **`connection_id(54)` extension**: Negotiated in `ClientHello` and `ServerHello` with `struct { opaque cid<0..2^8-1>; } ConnectionId;`. The CID value advertised by a peer is the identifier it wants the remote peer to place in records sent _to_ it. A zero-length CID signals willingness to _send_ a peer's CID without requesting one in the reverse direction.
- **Outer content type `tls12_cid(25)`**: Once record protection is active (starting with the encrypted `Finished` message and subsequent application data), records carrying a non-empty CID set `outer_type = tls12_cid(25)` and embed the `cid` field in the cleartext record header.
- **TLS 1.3-style inner plaintext (`DTLSInnerPlaintext`)**: To hide record metadata and payload lengths, RFC 9146 moves the real content type (`real_type`) inside the encrypted payload followed by arbitrary zero-byte padding.
- **Modified MAC / AEAD additional data**: Records with `tls12_cid(25)` MUST use RFC 9146's updated MAC and AEAD associated-data construction (incorporating the CID and `tls12_cid` type), while non-CID records retain standard RFC 6347 calculations.

## 3. Privacy and Deployment Considerations

- **Linkability trade-off**: Because a static CID replaces the transport 5-tuple across IP/port migrations, passive observers can link traffic across network changes unless implementations rotate or re-negotiate CIDs as appropriate (Section 8).
- **Load-balancer routing**: Servers can encode backend routing hints inside the opaque CID bytes so stateless UDP load balancers forward migrated flows to the correct terminating node without shared session state.

## 4. Primary Sources

- RFC 9146: Connection Identifier for DTLS 1.2: https://www.rfc-editor.org/info/rfc9146/
- IETF Datatracker (`draft-ietf-tls-dtls-connection-id`): https://datatracker.ietf.org/doc/draft-ietf-tls-dtls-connection-id/13/
- **`connection_id(54)` extension**: Negotiated in `ClientHello` and `ServerHello` with `struct { opaque cid<0..2^8-1>; } ConnectionId;`. The CID value advertised by a peer is the identifier it wants the remote peer to place in records sent *to* it. A zero-length CID signals willingness to *send* a peer's CID without requesting one in the reverse direction.
