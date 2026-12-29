# RFC 9897: Multipath DCCP (MP-DCCP)

- **RFC:** 9897 (Proposed Standard, IETF TSVWG / WIT Area)
- **Published:** January 2026
- **Authors:** M. Amend (Ed.), A. Brunstrom, A. Kassler, V. Rakocevic, S. Johnson
- **Extends:** RFC 4340 (DCCP)
- **DOI:** `10.17487/RFC9897`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9897/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Service Model

RFC 9897 defines **Multipath DCCP (MP-DCCP)**, an extension to the Datagram Congestion Control Protocol (RFC 4340) that aggregates multiple 4-tuple DCCP subflows into a single logical connection. It preserves DCCP's unreliable, congestion-controlled datagram delivery semantics while enabling simultaneous or failover use of heterogeneous paths (such as 3GPP 5G ATSSS, hybrid fixed/wireless access, and mobile multihoming).

## 2. Capability Negotiation and Wire Encodings

### 2.1 DCCP Feature 10 (`Multipath Capable`)

| Parameter           | Value                  |
| :------------------ | :--------------------- |
| Feature Number      | `10`                   |
| Name                | `Multipath Capable`    |
| Reconciliation Rule | `SP` (Server-Priority) |
| Initial Value       | `0`                    |
| Required            | `N`                    |

- Value format: 1 byte comprising a 4-bit `Version` field (`0` = `0000` in RFC 9897) followed by 4 unassigned bits set to zero.
- Negotiated via `Change R` / `Confirm L` exclusively during the initial handshake. Renegotiation after connection setup is disallowed; negotiation failure falls back to standard single-path DCCP or closes the connection.

### 2.2 DCCP Option Type 46 (`Multipath`)

Option Type **`46`** (`Multipath`, `DCCP-Data?: Y`) is a variable-length option carrying a 1-byte `MP_OPT` suboption discriminator:

| `MP_OPT` | Name            | Length  | Summary and Wire Semantics                                                                                                                                                                                       |
| :------: | :-------------- | :-----: | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
|   `0`    | `MP_CONFIRM`    |   var   | Echoes `MP_SEQ` and confirmed option(s) in most-recent-first incoming order. Required to confirm `MP_ADDADDR` (`7`), `MP_REMOVEADDR` (`8`), and `MP_PRIO` (`9`), each sent with `MP_SEQ`.                        |
|   `1`    | `MP_JOIN`       |  12 B   | Joins a new subflow: 1-byte `Addr ID` (initial subflow implicitly `0`), 32-bit peer Connection Identifier (`CI`), and 32-bit random `Nonce`. Paired with `MP_HMAC` in `DCCP-Response` and subsequent `DCCP-Ack`. |
|   `2`    | `MP_FAST_CLOSE` |   var   | Abrupt connection teardown sent on all subflows inside `DCCP-Reset` with **Reset Code `13`** (`Abrupt MP termination`) carrying peer's `Key Data`.                                                               |
|   `3`    | `MP_KEY`        | 17-82 B | Exchanges 32-bit local `CI` and `Key Type` (`0 = Plain Text`, 8-byte key, MUST support; `255 = Experimental`, 64-byte key).                                                                                      |
|   `4`    | `MP_SEQ`        |   9 B   | 48-bit connection-level datagram sequence number (random initial IDSN per RFC 4086); MUST appear on all `DCCP-Data` and `DCCP-DataACK` packets.                                                                  |
|   `5`    | `MP_HMAC`       |  23 B   | Leftmost 20 bytes (160 bits) of big-endian `HMAC-SHA256(Key=d-key, Msg=...)` (RFC 2104 / RFC 6234); directly follows its protected option.                                                                       |
|   `6`    | `MP_RTT`        |  12 B   | Conveys 1-byte `RTT Type` (`0=Raw`, `1=Min`, `2=Max`, `3=Smooth`), 32-bit `RTT` (ms), and 32-bit `Age` (ms) to assist optional receiver reordering (`path_delta / 2`).                                           |
|   `7`    | `MP_ADDADDR`    | 12-26 B | Advertises an address: `Addr ID`, 32-bit `Nonce`, IPv4 (4 B) or IPv6 (16 B) address, and optional 2-byte port. Receivers MUST ignore broadcast/multicast addresses.                                              |
|   `8`    | `MP_REMOVEADDR` |   8 B   | Withdraws an invalid address (`Addr ID` + 32-bit `Nonce`). Valid subflows are closed via standard `DCCP-Close` rather than `MP_REMOVEADDR`.                                                                      |
|   `9`    | `MP_PRIO`       |   4 B   | Sets 4-bit subflow priority (`0` = Do not use, `1` = Standby, `2` = Secondary, `3-15` = Primary; default `3`).                                                                                                   |
|   `10`   | `MP_CLOSE`      |   var   | Graceful multipath connection closure carrying peer `Key Data` on all subflows (`DCCP-CloseReq` / `DCCP-Close` -> `DCCP-Reset` Code 1).                                                                          |
|   `11`   | `MP_EXP`        |   var   | Private experimental suboption (up to 252 bytes of payload data).                                                                                                                                                |

## 3. Cryptographic Authentication and Key Derivation

- During initial handshake, hosts exchange keys via `MP_KEY` (`KeyA` from initiator, `KeyB` from responder) and derive directional keys by concatenation:
  - `d-keyA = KeyA + KeyB`
  - `d-keyB = KeyB + KeyA`
- `MP_HMAC` protects control options by computing `HMAC-SHA256` and truncating to the leftmost 20 bytes:
  - `MP_JOIN`: `Msg = RA + RB` (or `RB + RA` per direction)
  - `MP_ADDADDR`: `Msg = AddrID + Nonce + NBO(IP) + NBO(Port or 0x0000)`
  - `MP_REMOVEADDR`: `Msg = AddrID + Nonce`
- **Failure Handling:** On HMAC verification failure, a host MUST silently ignore `MP_ADDADDR` and `MP_REMOVEADDR`, and MUST close the subflow for `MP_JOIN`.

## 4. Connection Lifecycle and Scheduling Notes

- **Initial Subflow:** Implicitly assigned `Addr ID = 0`; negotiates Feature `10` and exchanges `MP_KEY`.
- **Subflow Addition:** Secondary subflows carry `MP_JOIN` with peer `CI` and random `Nonce`, authenticated by `MP_HMAC` in `DCCP-Response` and `DCCP-Ack`.
- **Reliable Control Confirmation:** `MP_ADDADDR`, `MP_REMOVEADDR`, and `MP_PRIO` are paired with `MP_SEQ` and retransmitted until echoed in `MP_CONFIRM`.
- **Optional Reordering:** Receivers MAY use `MP_SEQ` and `MP_RTT` (`path_delta / 2`) to mitigate cross-path jitter while preserving DCCP's unreliable datagram model.

## 5. IANA Considerations (Section 7)

RFC 9897 registers:

- DCCP Feature Number `10` (`Multipath Capable`)
- DCCP Option Type `46` (`Multipath`)
- DCCP Reset Code `13` (`Abrupt MP termination`)
- Three new registries under DCCP Parameters (Registration Policy: **RFC Required**):
  1. `MP-DCCP Versions`
  2. `Multipath Options`
  3. `Multipath Key Type`
