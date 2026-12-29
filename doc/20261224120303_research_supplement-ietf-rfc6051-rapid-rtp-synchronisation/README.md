# IETF RFC 6051: Rapid Synchronisation of RTP Flows

- **Batch / Cell**: `21513-b631` / Track B (`B835-B837`)
- **Primary Source**: [RFC 6051 -- Rapid Synchronisation of RTP Flows](https://www.rfc-editor.org/info/rfc6051/)
- **Metadata**: Standards Track, published November 2010; Authors: C. Perkins, T. Schierl
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. The Initial Synchronisation Delay Problem

In standard RTP (RFC 3550), receivers cannot synchronize related media flows (such as audio and video for lip-sync, or base and enhancement layers in scalable video) until they receive an RTCP Sender Report (SR) containing the NTP-to-RTP timestamp mapping and SDES `CNAME` for **every** flow. In low-bandwidth or large multicast sessions, waiting for periodic RTCP SRs can delay initial synchronized playout or late-joiner channel switching by several seconds (over 10 seconds at 8 kbps with 10+ receivers).

## 2. Three Acceleration Mechanisms Defined by RFC 6051

| Mechanism                                 | Section     | How It Reduces Sync Delay                                                                                                                                       |
| ----------------------------------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Reduced Initial RTCP Interval (SSM)**   | Section 3.1 | Allows Source-Specific Multicast (SSM) senders to transmit initial RTCP SRs promptly when starting a session rather than waiting a full randomized interval.    |
| **Rapid Resynchronisation Request (RSR)** | Section 3.2 | Defines an RTP/AVPF (RFC 4585) transport-layer feedback message enabling a late-joining receiver to explicitly request an immediate RTCP SR from the sender.    |
| **In-Band NTP Header Extensions**         | Section 3.3 | Defines RFC 5285 RTP header extensions carrying the 64-bit (or 56-bit) NTP timestamp directly in RTP packets so receivers synchronize without waiting for RTCP. |

## 3. Layered Codec Decoding Order Recovery (Section 4)

For layered, multi-view, or multi-description codecs (signaled via RFC 5583 dependency signaling) where enhancement flows carry higher frame rates or partial access units, RFC 6051 shows how in-band NTP header extensions guarantee exact timestamp-based decoding order recovery across layers even in the presence of sender/receiver clock skew and packet loss.

## 4. Security and Verification Checklist

- Apply RFC 3550, RFC 4585, and RFC 5285 (or RFC 8285 / RFC 6904) security controls when enabling RSR feedback and in-band NTP header extensions.
- Rate-limit receiver-triggered RSR feedback under AVPF rules to prevent feedback implosion in multiparty sessions.

## 5. References

- [RFC 6051 -- Rapid Synchronisation of RTP Flows](https://www.rfc-editor.org/info/rfc6051/)
