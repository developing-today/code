# RFC 9510: Alternative Delta Time Encoding for CCNx Using Compact Floating-Point Arithmetic

- **RFC**: [RFC 9510](https://www.rfc-editor.org/info/rfc9510/)
- **Title**: Alternative Delta Time Encoding for Content-Centric Networking (CCNx) Using Compact Floating-Point Arithmetic
- **Published**: February 2024
- **Status**: Experimental (Updates RFC 8609)
- **Stream / Research Group**: IRTF / Information-Centric Networking Research Group (ICNRG)
- **Authors**: C. Gundogan, T. Schmidt, D. Oran, M. Wahlisch
- **DOI**: `10.17487/RFC9510`

## 1. Scope and Motivation

In bandwidth-constrained IoT and IEEE 802.15.4 LoWPAN deployments (RFC 7927, RFC 9139), CCNx's standard 64-bit time TLVs add substantial header overhead. RFC 9510 updates RFC 8609 ("CCNx Messages in TLV Format") to define an alternative 1-byte logarithmic floating-point encoding ("time code", inspired by RFC 5497 and IEEE 754-2019) for hop-by-hop delta time fields while preserving high resolution at small intervals and spanning from milliseconds to multi-year durations.

## 2. Applicability to CCNx Time TLVs

| CCNx TLV                               | Standard RFC 8609 Format                                                             | RFC 9510 Update                                                                                                       |
| -------------------------------------- | ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| `T_INTLIFE` (Interest Lifetime)        | Hop-by-hop variable-length integer (up to 64-bit; 1-byte previously linear 0-255 ms) | `Length = 1` now ALWAYS encodes the 1-byte compact logarithmic time code; other lengths follow RFC 8609 Section 3.4.1 |
| `T_CACHETIME` (Recommended Cache Time) | Hop-by-hop fixed 8-byte absolute POSIX epoch timestamp (ms)                          | `Length = 1` now ALWAYS encodes a 1-byte compact **relative** time code; other lengths follow RFC 8609 Section 3.4.2  |
| `T_SIGTIME` / `T_EXPIRY`               | Content message 64-bit absolute timestamps inside security envelope                  | **Unchanged** (cannot be safely compressed without altering security envelope semantics)                              |

Because `T_INTLIFE` and `T_CACHETIME` are hop-by-hop headers outside the signed content envelope, forwarders supporting RFC 9510 can freely translate between 1-byte compact time codes and standard RFC 8609 encodings. For `T_CACHETIME`, a forwarder converts the incoming relative time code to an absolute local expiration timestamp upon reception and computes a fresh relative time code upon retransmission.

## 3. Compact 8-Bit Time Code Format and Formulas

Each 1-byte unsigned time code packs a 5-bit exponent `b` (bits 0-4) and a 3-bit mantissa `a` (bits 5-7), with base unit in seconds and constant factor `C = 1/32`:

```text
<--- one byte wide --->
+----+----+----+----+----+----+----+----+
|    exponent (b)   |   mantissa (a)    |
+----+----+----+----+----+----+----+----+
  0    1    2    3    4    5    6    7
```

- **Subnormal (`b == 0`)**: `t = (0 + a / 8) * 2 * C` (8 values spanning `[0 s, 0.0546875 s]` with step `0.0078125 s` for gradual underflow).
- **Normalized (`b > 0`)**: `t = (1 + a / 8) * 2^b * C` (cleanly encodes powers of two in seconds: `1, 2, 4, 8, 16, 32, 64, ...`, up to `125,829,120 s`, roughly 4 years).

### 3.1 Encoding Algorithm (Round-Down)

Values without an exact representation map to the closest valid time code smaller than the input `v`:

```text
encode(v):
  if v == 0:
    return (0, 0)
  if v < 2 * C:                            # subnormal
    a = floor(v * 4 / C)
    return (a, 0)
  if v > (1 + 7/8) * 2^31 * C:             # clamp to max
    return (7, 31)
  b = floor(log2(v / C))
  a = floor((v / (2^b * C) - 1) * 8)
  return (a, b)
```

### 3.2 Fast Millisecond Shift Approximation (Appendix B)

To avoid floating-point multiplication/division on constrained MCUs, scaling seconds to milliseconds via `2^10` instead of `10^3` introduces a bounded `2.4%` error:

- `b == 0`: `ms ~= a << 3`
- `b > 0`: `ms ~= ((1 << 5) + (a << 2)) << b`

## 4. Reference Test Vectors (Appendix A)

| Time Code | Time Value (seconds) |
| --------- | -------------------- |
| `0x00`    | `0.0000000`          |
| `0x01`    | `0.0078125`          |
| `0x04`    | `0.0312500`          |
| `0x08`    | `0.0625000`          |
| `0x15`    | `0.2031250`          |
| `0x28`    | `1.0000000`          |
| `0x30`    | `2.0000000`          |
| `0xF8`    | `67108864.0000000`   |
| `0xFF`    | `125829120.0000000`  |

## 5. IANA and Security Considerations

- **IANA Considerations**: RFC 9510 requires no IANA actions (it reuses existing `T_INTLIFE` and `T_CACHETIME` TLV types with `Length = 1`).
- **Mixed-Deployment Security and Interoperability Risks**:
  - **Interest Lifetime**: A legacy forwarder misinterprets a 1-byte compact time code as linear `0-255 ms`, causing premature PIT timeouts; conversely, an updated forwarder misinterprets a legacy 1-byte linear millisecond lifetime as a logarithmic time code of up to ~4 years, risking PIT state exhaustion.
  - **Recommended Cache Time**: A legacy forwarder treats `T_CACHETIME` with `Length = 1` as a syntax error and SHOULD discard the packet (RFC 8569 Section 10.3.9), or misinterprets it as an expired timestamp far in the past, degrading cache efficiency.

## 6. References

- [RFC 9510](https://www.rfc-editor.org/info/rfc9510/): Alternative Delta Time Encoding for CCNx Using Compact Floating-Point Arithmetic
- RFC 5497: Representing Multi-Value Time in Mobile Ad Hoc Networks (MANETs)
- RFC 7927: Information-Centric Networking (ICN) Research Challenges
- RFC 8569: Content-Centric Networking (CCNx) Semantics
- RFC 8609: Content-Centric Networking (CCNx) Messages in TLV Format
- RFC 9139: ICN Adaptation to Low-Power Wireless Personal Area Networks (LoWPANs)
