# RFC 10030: Network Time Protocol (NTP) over the Precision Time Protocol (PTP)

## Metadata

- **RFC:** [RFC 10030](https://www.rfc-editor.org/info/rfc10030/)
- **Title:** Network Time Protocol (NTP) over the Precision Time Protocol (PTP)
- **Status:** Proposed Standard (IETF Standards Track, NTP WG / INT Area)
- **Published:** August 2026
- **DOI:** `10.17487/RFC10030`
- **Author:** M. Lichvar (Red Hat)
- **Normative References:** IEEE 1588-2019 (PTPv2.1), RFC 5905 (NTPv4), RFC 7822 (NTP Extension Fields), RFC 8126 (IANA Guidelines)
- **Related Specifications:** IEEE 1588-2008 (PTPv2), RFC 5906 (Autokey), RFC 8915 (NTS), RFC 9109 (NTP Client Port Randomization)

## 1. Scope and Motivation

RFC 10030 specifies a transport mapping that encapsulates Network Time Protocol (NTP) messages inside unicast Precision Time Protocol (PTP) event messages and defines a companion NTP Extension Field (`0x010A`, Network Correction). The goals are:

1. **NIC Hardware Timestamping:** Allow NTP peers to use standard PTP hardware timestamping on Ethernet NICs that only timestamp PTP event packets (UDP port `319`).
2. **Transparent Clock (TC) Support:** Enable one-step End-to-End (E2E) PTP transparent clocks along the network path to accumulate residence-time corrections in the PTP `correctionField`, reducing queueing-induced delay asymmetry.
3. **NTP Mode Coverage:** Supports NTP client (mode 3), server (mode 4), and symmetric active/passive (modes 1 and 2). NTP broadcast mode (mode 5) is **not** supported.
4. **Security Compatibility:** Fully interoperable with Network Time Security (NTS, RFC 8915) and other NTP authentication mechanisms.

## 2. PTP Transport and NTP TLV Format (Section 2)

### 2.1 Unicast PTP Event Encapsulation

- Messages are carried as unicast PTP event messages using PTPv2 (IEEE 1588-2008) or PTPv2.1 (IEEE 1588-2019) over UDP/IPv4 or UDP/IPv6.
- Both source and destination UDP ports MUST be `319` (PTP event port). This disables RFC 9109 client source-port randomization for PTP-encapsulated exchanges.
- **Domain and SDO:** Default `domainNumber` is `123` (configurable); `sdoId` is `0`. Peers MUST validate that incoming messages match the expected `domainNumber` and `sdoId` and discard mismatches.

### 2.2 Organization-Specific NTP TLV

The NTP message is carried in a PTP organization-specific TLV appended to the PTP event header:

| Field                 | Size           | Value / Rule                                                                                                |
| :-------------------- | :------------- | :---------------------------------------------------------------------------------------------------------- |
| `tlvType`             | 2 octets       | `0x8000` (`ORGANIZATION_EXTENSION_DO_NOT_PROPAGATE`, PTPv2.1) or `0x0003` (`ORGANIZATION_EXTENSION`, PTPv2) |
| `lengthField`         | 2 octets       | `8 + len(NTP message)` in octets                                                                            |
| `organizationId`      | 3 octets       | `00-00-5E` (IANA OUI)                                                                                       |
| `organizationSubType` | 3 octets       | `0x000001` (`0x1`, Network Time Protocol Message)                                                           |
| `dataField`           | `2 + N` octets | Two zero octets (`0x0000`, for 32-bit alignment) followed immediately by the NTP message                    |

### 2.3 Anti-Amplification, Padding, and Authentication

- **Anti-Amplification:** A server MUST NOT transmit a PTP response whose length exceeds the length of the corresponding PTP request.
- **Padding:** Clients SHOULD pad requests with a PTP `PAD` TLV (`0x8008`) whenever a longer response is anticipated (for example, Autokey per RFC 5906), and servers SHOULD pad responses to match the request length.
- **Authentication Scope:** NTP authenticators (MACs, NTS AEAD) cover **only** the encapsulated NTP payload beginning after the TLV header and its two alignment zero octets; the outer PTP header and `correctionField` remain mutable for transparent clocks.

### 2.4 Timestamp Reference Points

- **Transmit Timestamp:** Referenced to the PTP timestamp point (first symbol following the Ethernet Start-of-Frame Delimiter, SFD).
- **Receive Timestamp:** Transposed from the PTP receive point to the end of packet reception (last symbol of the Ethernet Frame Check Sequence, FCS) to align with transmission duration accounting.

## 3. Network Correction Extension Field (Section 3)

### 3.1 Wire Format

- **NTP Extension Field Type:** `0x010A` (`Network Correction`).
- **Value Encoding:** 64-bit NTP timestamp format (~1/4 ns resolution).
- **NTPv4 Padding:** Padded to a total extension field length of 28 octets in NTPv4 (4-octet EF header + 8-octet correction value + 16 octets of zero padding per RFC 7822).

### 3.2 Computation and Exchange Semantics

- For each received packet, the **NTP network correction** is computed as:

```text
nc = sum(PTP_TC_corrections) + receive_duration
receive_duration = (packet_length_including_FCS_bits) / link_speed_bps
```

- **Request:** The client initializes the `Network Correction` field to `0`.
- **Response:** The server ignores the client-supplied value in the request and populates the response's `Network Correction` field with the measured network correction of the client's request (`nc_rq`). The client locally measures the response's network correction (`nc_rs`).

### 3.3 Corrected Peer Delay and Offset

Given raw NTP peer delay `delta`, raw offset `theta`, request/response network corrections `nc_rq` and `nc_rs`, request/response transmission durations `dur_rq` and `dur_rs`, and maximum transparent clock frequency error `freq_tc` (e.g., `100 ppm`):

```text
delta_c = delta - (nc_rs + nc_rq - dur_rs - dur_rq) * (1 - freq_tc)
theta_c = theta + (nc_rs - nc_rq) / 2
```

### 3.4 Validation and Root Delay Invariant

- **Sample Rejection:** If any of `delta_c`, `nc_rs`, or `nc_rq` is negative, the client MUST reject the sample.
- **Root Delay (`DELTA`):** The NTP Root Delay (`DELTA`) MUST NOT be modified by the network correction adjustment.

## 4. IANA Considerations (Section 4)

1. **New Registry:** `IANA PTP TLV Subtypes` under `IANA OUI Ethernet Numbers`:
   - `0x000000 - 0x00FFFF`: IETF Review (`0x0` Reserved, `0x1` Network Time Protocol Message).
   - `0x010000 - 0x7FFFFF`: Specification Required.
   - `0x800000 - 0xFFFFFE`: Experimental / Private Use.
   - `0xFFFFFF`: Reserved.
2. **NTP Extension Field Types Registry:** Registered `0x010A` = `Network Correction`.

## 5. Implementation Checklist

- [ ] Bind/filter UDP port `319` for both source and destination on PTP-enabled NTP peers; enforce `domainNumber` (default `123`) and `sdoId = 0`.
- [ ] Encode/decode organization-specific TLV (`0x8000` for PTPv2.1 or `0x0003` for PTPv2) with OUI `00-00-5E`, subtype `0x1`, and 2 zero alignment bytes before the NTP message.
- [ ] Enforce server anti-amplification (`len(response) <= len(request)`) and support client/server PTP `PAD` TLV (`0x8008`).
- [ ] Transpose receive hardware timestamps to end-of-FCS and compute `nc = sum(TC) + receive_duration`.
- [ ] Implement NTP Extension Field `0x010A` (28 octets in NTPv4), apply `delta_c` and `theta_c` formulas, reject negative `delta_c`/`nc_rs`/`nc_rq`, and leave Root Delay (`DELTA`) untouched.
