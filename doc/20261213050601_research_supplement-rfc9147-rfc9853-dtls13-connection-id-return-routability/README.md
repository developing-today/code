# Research Supplement: DTLS 1.3 Connection IDs (`RFC 9147`) & Return Routability Check (`RFC 9853`)

- **Batch**: `21513-b95` (`code-producer-seat`)
- **Track / Cells**: Track B (`B124`-`B126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes DTLS 1.3 record-layer framing and Connection ID (CID) mobility handling from [RFC 9147: The Datagram Transport Layer Security (DTLS) Protocol Version 1.3](https://www.rfc-editor.org/info/rfc9147/) (April 2022) and [RFC 9853: Return Routability Check for DTLS 1.2 and 1.3](https://www.rfc-editor.org/info/rfc9853/) (March 2026). It documents DTLS 1.3 unified header demultiplexing, 128-bit `RecordNumber` unpacking, multi-record datagram CID validation, and why Return Routability Checks (RRC) are needed alongside CIDs.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Unified Record Header Demultiplexing & `RecordNumber`

Unlike DTLS 1.2 (which always placed the legacy `ContentType` in byte 0), DTLS 1.3 uses a compact unified ciphertext record header:

- **First-Byte Demultiplexing**: The first **3 bits** of the first byte distinguish a DTLS 1.3 encrypted record from plaintext DTLS 1.3 records and legacy DTLS 1.2 record types. Accordingly, IANA reserves content-type values `32` (`0b0010 0000`) through `63` (`0b0011 1111`) from future allocation to avoid demultiplexing collisions.
- **`RecordNumber` Expansion**: On the wire, epoch and sequence numbers are compressed; when expanded internally (and inside DTLS 1.3 `ACK` messages), they form a 128-bit `RecordNumber { uint64 epoch; uint64 sequence_number; }`.

### 2.2 Connection IDs (`CID`) & Multi-Record Datagram Integrity

A **Connection ID (CID)** is an identifier carried in the DTLS record-layer header (specified in RFC 9146 for DTLS 1.2 and RFC 9147 for DTLS 1.3) that allows a receiver to map an incoming datagram to its security context even after a NAT rebinding or IP/port change without re-handshaking:

- **Consistent Association Rule**: When multiple DTLS records are coalesced into a single UDP datagram, if a second or subsequent record carries a CID that does **not** correspond to the same security association as earlier records in that datagram, the receiver **MUST** discard the remainder of the datagram.

### 2.3 Return Routability Check (`RFC 9853`)

RFC 9853 (updating RFC 9146 and RFC 9147) defines a **Return Routability Check (RRC)** subprotocol for DTLS 1.2 and 1.3 implementations offering CID support. Because CIDs allow a peer's apparent IP/port to migrate without a fresh handshake, verifying return routability before redirecting large traffic volumes to a newly observed peer address defends against off-path spoofing and UDP reflection/amplification abuse.

## 3. Protocol & Security Guardrails

| Hazard                                                 | Root Cause                                                        | Guardrail                                                                                                       |
| ------------------------------------------------------ | ----------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Cross-association smuggling in coalesced UDP datagrams | Receiver processes trailing records after a CID mismatch          | Strictly discard the rest of any datagram whose subsequent record CID mismatches the first record's association |
| Demux ambiguity with custom DTLS record types          | Registering or emitting custom record types in `32..=63`          | Reserve `0b0010 0000`..`0b0011 1111` exclusively for DTLS 1.3 unified encrypted headers                         |
| UDP amplification via forged CID address migration     | Server switches peer address on CID match without path validation | Implement RFC 9853 Return Routability Check (RRC) alongside DTLS 1.2/1.3 CID support                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9147: The Datagram Transport Layer Security (DTLS) Protocol Version 1.3](https://www.rfc-editor.org/info/rfc9147/)
- [RFC 9853: Return Routability Check for DTLS 1.2 and 1.3](https://www.rfc-editor.org/info/rfc9853/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cross-association smuggling in coalesced UDP datagrams | Receiver processes trailing records after a CID mismatch | Strictly discard the rest of any datagram whose subsequent record CID mismatches the first record's association |
  | Demux ambiguity with custom DTLS record types | Registering or emitting custom record types in `32..=63` | Reserve `0b0010 0000`..`0b0011 1111` exclusively for DTLS 1.3 unified encrypted headers |
  | UDP amplification via forged CID address migration | Server switches peer address on CID match without path validation | Implement RFC 9853 Return Routability Check (RRC) alongside DTLS 1.2/1.3 CID support |
