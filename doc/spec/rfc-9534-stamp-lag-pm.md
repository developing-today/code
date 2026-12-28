# RFC 9534: STAMP Extensions for Performance Measurement on a Link Aggregation Group

- **Status:** Proposed Standard (January 2024)
- **Working Group / Area:** IPPM / Operations and Management (OPS)
- **Authors:** Z. Li, T. Zhou, J. Guo, G. Mirsky, R. Gandhi
- **DOI:** `10.17487/RFC9534`
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9534/
- **Extends:** RFC 8762 (STAMP), RFC 8972 (STAMP Optional Extensions)
- **Related Standards:** IEEE 802.1AX (Link Aggregation Group), RFC 9533 (OWAMP/TWAMP LAG Extensions)

## 1. Overview & Motivation

Simple Two-Way Active Measurement Protocol (STAMP, RFC 8762) and its optional TLV extensions (RFC 8972) enable active delay and packet-loss measurement without a dedicated control protocol. When run over a logical IEEE 802.1AX Link Aggregation Group (LAG), standard STAMP packets are hashed across physical member links, obscuring per-member-link degradation.

RFC 9534 extends STAMP with a **Micro-session ID TLV** so that per-member-link STAMP **micro sessions** can measure delay, jitter, and packet loss independently on every physical member link of a directly connected LAG.

## 2. Micro-Session Model

- All STAMP micro sessions of a given LAG share the **same Session-Sender and Session-Reflector IP addresses**.
- All micro sessions of a given LAG are **RECOMMENDED** to share the **same UDP Sender and Receiver port pair**.
- A STAMP micro session MAY also include the **Follow-Up Telemetry TLV** (RFC 8972) to report precise hardware transmit timestamps and minimize egress queuing delay measurement error.
- Micro-session ID handling is **stateless** at the Session-Reflector and works with both stateless and stateful STAMP Session-Reflector modes without introducing new per-packet state.

## 3. Micro-session ID TLV Format

- **IANA Registry:** `STAMP TLV Types`
- **TLV Type:** `11` (`Micro-session ID`)
- **Length:** `4` octets (value field length)

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|STAMP TLV Flags|   Type = 11   |          Length = 4           |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|    Sender Micro-session ID    |  Reflector Micro-session ID   |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

| Field                        | Size     | Description                                                                                              |
| ---------------------------- | -------- | -------------------------------------------------------------------------------------------------------- |
| `STAMP TLV Flags`            | 1 octet  | Standard STAMP TLV flags per RFC 8972 (U, M, I bits).                                                    |
| `Type`                       | 1 octet  | `11` (IANA-allocated `Micro-session ID` TLV).                                                            |
| `Length`                     | 2 octets | Fixed value `4` (octets).                                                                                |
| `Sender Micro-session ID`    | 2 octets | Locally unique identifier for the micro session at the Session-Sender.                                   |
| `Reflector Micro-session ID` | 2 octets | Locally unique identifier for the micro session at the Session-Reflector (`0` if unknown to the Sender). |

## 4. Operational Procedures

### 4.1 Session-Sender Transmission

1. For each member link of the LAG, the Session-Sender constructs a STAMP test packet carrying the `Micro-session ID` TLV (`Type = 11`, `Length = 4`).
2. It sets `Sender Micro-session ID` to the member link's local sender ID and sets `Reflector Micro-session ID` to the peer's reflector ID if known, or `0` otherwise.
3. The packet is transmitted directly out the target physical member link.

### 4.2 Session-Reflector Processing

1. The Session-Reflector receives the STAMP test packet on a specific physical LAG member link and resolves the corresponding local `Reflector Micro-session ID`.
2. If the incoming `Reflector Micro-session ID` is non-zero, the Session-Reflector validates it against the receiving member link's local reflector ID; mismatches MUST be discarded (or flagged per RFC 8972 TLV error rules).
3. In the reflected STAMP packet, the Session-Reflector copies `Sender Micro-session ID` verbatim, populates `Reflector Micro-session ID` with its own local reflector ID for that member link, and transmits the reflected packet back on that member link.

### 4.3 Session-Sender Reception & Validation

1. On receiving the reflected packet on a physical LAG member link, the Session-Sender validates both `Sender Micro-session ID` and `Reflector Micro-session ID` against the expected identifiers for that receiving member link.
2. Any packet failing either identifier check MUST be discarded so cross-link leakage or misrouted reflections do not corrupt per-link metrics.

## 5. Security Considerations

RFC 9534 assumes a directly connected one-hop LAG between mutually identified peers and inherits all security considerations, integrity protections (HMAC TLV), and rate-limiting recommendations from STAMP (RFC 8762) and STAMP Optional Extensions (RFC 8972).

## 6. IANA Considerations

| Registry          | Value | Description        | Reference |
| ----------------- | ----- | ------------------ | --------- |
| `STAMP TLV Types` | `11`  | `Micro-session ID` | RFC 9534  |
