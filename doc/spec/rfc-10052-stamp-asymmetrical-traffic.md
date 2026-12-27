# RFC 10052: Performance Measurement with Asymmetrical Traffic Using STAMP

- **RFC Number:** 10052
- **Title:** Performance Measurement with Asymmetrical Traffic Using the Simple Two-Way Active Measurement Protocol (STAMP)
- **Status:** Proposed Standard (IETF Standards Track)
- **Published:** September 2026
- **Authors:** G. Mirsky, E. Ruffini, H. Nydell, R. Foote, W. Hawkins
- **Working Group / Area:** IP Performance Measurement (IPPM) / Operations and Management Area (OPS)
- **DOI:** `https://doi.org/10.17487/RFC10052`
- **Canonical URL:** `https://www.rfc-editor.org/info/rfc10052/`
- **Extends:** RFC 8762 (STAMP), RFC 8972 (STAMP Optional Extensions)

## 1. Overview and Scope

Standard STAMP exchanges (RFC 8762) are symmetrical: a Session-Reflector replies with one packet of the same length for each STAMP-Test packet received from a Session-Sender. RFC 10052 defines an optional STAMP extension -- the **Reflected Test Packet Control TLV** (Type 12) and the **Conformant Reflected Packet (`C`)** TLV flag (bit position 3) -- that allows a Session-Sender to instruct a Session-Reflector to transmit asymmetrical responses whose **length**, **packet count**, or **inter-packet transmission interval** differ from the inbound test packet.

Two primary use cases motivate this extension:

1. **Access rate measurement** (RFC 7497), where asymmetric forward/reverse packet sizes and paced bursts model application traffic without saturating the uplink.
2. **Active performance measurement in multicast networks** (RFC 7799), where a Session-Sender at the multicast root probes leaves while using optional **Layer 2** and **Layer 3 Address Group Sub-TLVs** to restrict which reflectors respond and avoid reply implosion.

## 2. Wire Format: Reflected Test Packet Control TLV

The Reflected Test Packet Control TLV follows the STAMP TLV framing of RFC 8972:

| Field                                    | Size     | Semantics                                                                                   |
| ---------------------------------------- | -------- | ------------------------------------------------------------------------------------------- |
| `STAMP TLV Flags`                        | 1 octet  | Flags from the IANA STAMP TLV Flags registry (RFC 8972), extended with bit 3 (`C`).         |
| `Type`                                   | 1 octet  | `12` (IANA assigned: Reflected Test Packet Control).                                        |
| `Length`                                 | 2 octets | Variable; MUST NOT be smaller than `12` octets.                                             |
| `Length of the Reflected Packet`         | 2 octets | Unsigned integer: requested length of each reflected test packet in octets.                 |
| `Number of the Reflected Packets`        | 2 octets | Unsigned integer: count of reflected test packets to transmit per received test packet.     |
| `Interval Between the Reflected Packets` | 4 octets | Unsigned integer: pacing interval in **nanoseconds** between consecutive reflected packets. |
| `Sub-TLVs`                               | Variable | Optional sub-TLVs (such as Layer 2 or Layer 3 Address Group Sub-TLVs).                      |

### 2.1 Conformant Reflected Packet (`C`) Flag

- Allocated at **bit position 3** (`C`, "Conformant") in the IANA `STAMP TLV Flags` registry.
- A Session-Sender MUST set `C = 0` on transmission; a Session-Reflector MUST ignore its inbound value.
- A Session-Reflector sets `C = 1` and emits a **single** reflected packet whenever either:
  1. The calculated reflected packet length exceeds the egress interface MTU (the reflector sends one packet sized to the egress MTU); or
  2. The requested reflection sequence exceeds the reflector's configured data rate (bytes/sec) or total payload volume (bytes) limits (the reflector sends one packet of the calculated length).
- Otherwise, the Session-Reflector MUST set `C = 0` in every reflected packet.
- **Disambiguation at the Session-Sender:** When `C = 1`, if the received packet length is strictly less than `Length of the Reflected Packet`, the limit hit was egress MTU; if equal, the limit hit was reflector rate or volume policy.

### 2.2 Length, Count, and Pacing Rules

1. **Reflected Packet Length:** MUST be the maximum of:
   - The base Session-Reflector packet length in the received mode (unauthenticated or authenticated per RFC 8762 Section 4.3) plus all received STAMP extension TLVs **excluding any Extra Padding TLVs** (so reflectors can emit shorter packets than padded inbound probes); and
   - `Length of the Reflected Packet` aligned to a **4-octet boundary**.
   - When the resulting length exceeds the standard RFC 8972 length, the reflector MUST pad using the **Extra Padding TLV** (RFC 8972 Section 4.1).
2. **Zero Count (`Number of the Reflected Packets = 0`):** The Session-Reflector MUST NOT send any reflected packets and SHOULD discard the received test packet unless overridden by local policy. (Where "no reply" is the sole goal, the RFC 9503 Return Path TLV with Control Code `No Reply Requested` is preferred.)
3. **Multi-Packet Pacing (`Number > 1`):** Consecutive reflected packets MUST be paced by `Interval Between the Reflected Packets` nanoseconds, subject to mandatory reflector rate and volume caps.

## 3. Address Group Sub-TLVs for Multicast Reflection Control

To prevent reply implosion in multicast trees, a Session-Sender (or an in-path multicast element within the trust boundary) may attach address-matching sub-TLVs to select a subset of reflectors.

### 3.1 Layer 2 Address Group Sub-TLV (Type 10)

| Field                        | Size         | Semantics                                                                                                                                     |
| ---------------------------- | ------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `Sub-TLV Flags`              | 1 octet      | STAMP TLV Flags (RFC 8972).                                                                                                                   |
| `Sub-TLV Type`               | 1 octet      | `10` (IANA assigned: Layer 2 Address Group).                                                                                                  |
| `Sub-TLV Length`             | 2 octets     | Valid values ONLY: `4` (16-bit IEEE 802.15.4 PAN short addr), `12` (EUI-48), or `16` (EUI-64). Any other length MUST be treated as malformed. |
| `Layer 2 Address Group Mask` | `Length / 2` | Bitmask applied via bitwise AND to each reflector MAC address of matching length.                                                             |
| `Layer 2 Address Group`      | `Length / 2` | Target masked address value.                                                                                                                  |

- **Processing:** If `(reflector_mac & mask) == group` for any matching-length MAC address on the reflector, the reflector stops processing the sub-TLV and continues processing the STAMP test packet; otherwise it MUST stop processing the packet.
- **Example Filters:** Random 1-in-16 sampling via EUI-48 mask `0x00000000000F` and group `0x1`; vendor OUI filtering via mask `0xFFFFFF000000`.

### 3.2 Layer 3 Address Group Sub-TLV (Type 11)

| Field            | Size           | Semantics                                                                                    |
| ---------------- | -------------- | -------------------------------------------------------------------------------------------- |
| `Sub-TLV Flags`  | 1 octet        | STAMP TLV Flags (RFC 8972).                                                                  |
| `Sub-TLV Type`   | 1 octet        | `11` (IANA assigned: Layer 3 Address Group).                                                 |
| `Sub-TLV Length` | 2 octets       | Valid values ONLY: `8` (IPv4) or `20` (IPv6). Any other length MUST be treated as malformed. |
| `Prefix Length`  | 1 octet        | Unsigned bit length `n` of the IP prefix mask.                                               |
| `Reserved`       | 3 octets       | MUST be zeroed on transmission and ignored on receipt.                                       |
| `IP Prefix`      | 4 or 16 octets | IPv4 (4 octets) or IPv6 (16 octets) prefix value.                                            |

- **Processing:** Construct an `n`-bit prefix mask (top `n` bits set to 1, remainder 0) for the address family implied by `Sub-TLV Length`. If `(reflector_ip & mask) == ip_prefix` for any reflector IP of that family, continue processing; otherwise stop processing the packet.

## 4. Operational Interactions and TLV Composition

- **In-Service vs. Out-of-Service Rate Testing:** Out-of-Service tests may use high lengths/counts and small intervals to probe bottleneck capacity; In-Service tests SHOULD ramp up gradually from low rate/volume and respect Service Provider SLA/data-volume limits (RFC 7497, RFC 9946).
- **Multicast Addressing:** Reflectors demultiplex sessions normally (IP/UDP tuple or Source IP + SSID), reply to the received source IP as destination, and use one of their own IP addresses as source.
- **Return Path TLV Conflict (RFC 9503):** A Session-Sender MUST NOT combine a Return Path Control Code sub-TLV set to `No Reply Requested` with a non-zero Reflected Test Packet Control TLV. A reflector supporting both MUST set the `U` flag to `1` in **both** TLVs in the reflected packet and SHOULD log an operator notification.
- **Collector Offload & CoS:** Combining with RFC 9503 Return Address Sub-TLV steers reflected packets to an LMAP collector (RFC 7594); combining with Class of Service TLV (RFC 8972) validates forward/reverse DSCP and ECN consistency.

## 5. Security and Congestion Control Requirements

1. **Disabled by Default & Identity Protection:** Support for the Reflected Test Packet Control TLV MUST be administratively controllable and **disabled by default** on Session-Reflectors. Implementations MUST verify sender identity (e.g., trusted node allowlist) and SHOULD use STAMP authenticated mode (RFC 8762) or the HMAC TLV (RFC 8972).
2. **Amplification / DoS Mitigation:** Reflectors MUST enforce both data-rate and total-volume caps per incoming test packet.
3. **Conservative Multicast Probing & Replay Protection:** The first multicast probe carrying the TLV MUST use conservative parameters (e.g., `Number = 1`) to measure reply fan-out. Reflectors SHOULD enforce monotonic `Sequence Number` progression (e.g., via Serial Number Arithmetic, RFC 1982); on non-monotonic sequence numbers, the reflector MUST reply with a **single** reflected packet with `U = 1`.
4. **Pacing & Congestion Response:** Senders SHOULD NOT transmit the next TLV-bearing probe before the previous reflected sequence completes. Implementations SHOULD respect ECN-CE signals and follow UDP congestion control guidelines (RFC 8085 Section 3.1.5; RFC 9097 Section 8.1).

## 6. IANA Allocations Summary

| Registry            | Value / Bit | Symbol / Description                  | Reference |
| ------------------- | ----------- | ------------------------------------- | --------- |
| STAMP TLV Types     | `12`        | Reflected Test Packet Control         | RFC 10052 |
| STAMP TLV Flags     | Bit `3`     | `C` -- Conformant                     | RFC 10052 |
| STAMP Sub-TLV Types | `10`        | Layer 2 Address Group (under Type 12) | RFC 10052 |
| STAMP Sub-TLV Types | `11`        | Layer 3 Address Group (under Type 12) | RFC 10052 |
