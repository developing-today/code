# IETF RFC 7160: Support for Multiple Clock Rates in an RTP Session

- **Batch / Cell**: `21513-b631` / Track C (`C835-C837`)
- **Primary Source**: [RFC 7160 -- Support for Multiple Clock Rates in an RTP Session](https://www.rfc-editor.org/info/rfc7160/)
- **Metadata**: Standards Track (Proposed Standard), published April 2014; Authors: M. Petit-Huguenin, G. Zorn (Ed.); AVTEXT Working Group
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. The Multi-Clock-Rate Ambiguity in Legacy RFC 3550

An RTP session frequently negotiates multiple payload types with different RTP clock rates (for example, 8 kHz narrowband audio, 16 kHz wideband audio, 48 kHz Opus, and 8 kHz DTMF telephone-event packets). Legacy RFC 3550 left it underspecified how an endpoint should compute RTP timestamps and RTCP interarrival jitter when switching between payload types with different clock rates on the same Synchronization Source (SSRC).

Appendix C of RFC 7160 documents how legacy stacks diverged incompatibly (some keeping one SSRC with monotonic timestamps, some using non-monotonic wall-clock `gettimeofday(2)` formulas vulnerable to NTP jumps, and others rotating SSRCs on every format switch).

## 2. Normative Behavioral Recommendations (Section 4)

| Role                                             | Normative Rule in RFC 7160                                                                                                                                                                                        |
| ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **RTP Sender (with RTCP enabled)** (Section 4.1) | **MUST** use a **different SSRC for each different clock rate** in the RTP session so each SSRC maintains a single unambiguous RTP clock rate for RTCP SR NTP-to-RTP mapping and jitter calculation.              |
| **RTP Sender (without RTCP)** (Section 4.2)      | When RTCP is disabled, senders switching clock rates on a single SSRC follow the monotonic timestamp calculation rules so receivers can still reconstruct playout timing.                                         |
| **RTP Receiver** (Section 4.3)                   | Must remain tolerant of legacy senders that switch clock rates within one SSRC (resetting or adapting jitter estimators upon payload clock-rate transitions) while cleanly handling multi-SSRC compliant senders. |

## 3. Implementation Audit Checklist

- Allocate one SSRC per distinct RTP clock rate whenever RTCP is active (e.g., separate SSRCs when switching between 8 kHz G.711 and 48 kHz Opus, or negotiate matching clock rates for companion DTMF `telephone-event` payload types).
- Never derive RTP timestamps from non-monotonic wall clocks (`gettimeofday`) that jump backward on NTP adjustments; use a monotonic clock source.
- Guard receiver RTCP jitter calculations against spurious spikes when interoperating with legacy single-SSRC multi-rate senders.

## 4. References

- [RFC 7160 -- Support for Multiple Clock Rates in an RTP Session](https://www.rfc-editor.org/info/rfc7160/)
