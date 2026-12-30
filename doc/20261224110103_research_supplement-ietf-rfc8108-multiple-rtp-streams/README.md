# IETF RFC 8108: Sending Multiple RTP Streams in a Single RTP Session

- **Batch / Cell**: `21513-b629` / Track C (`C832-C834`)
- **Primary Source**: [RFC 8108 -- Sending Multiple RTP Streams in a Single RTP Session](https://www.rfc-editor.org/info/rfc8108/)
- **Metadata**: Standards Track, published March 2017; Authors: J. Lennox, M. Westerlund, Q. Wu, C. Perkins; Updates RFC 3550 and RFC 4585
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Multi-Stream Endpoint Scenarios (Section 3)

While RFC 3550 was originally drafted with the common assumption of one media stream (one SSRC) per endpoint per RTP session, modern real-time systems routinely transmit multiple SSRCs from a single endpoint inside one RTP session:

- **Multiple Capture Devices**: Endpoints with multiple cameras or microphones (e.g., telepresence rooms).
- **Multiple Media Types in One Session**: Multiplexing audio and video streams over a single transport session (as in WebRTC BUNDLE).
- **Multiple Stream Mixers / SFUs**: Middleboxes forwarding distinct participant streams under distinct SSRCs.
- **Multiple SSRCs per Media Source**: Simulcast, layered scalability (SVC), Forward Error Correction (FEC), or RTP retransmission (RFC 4588).

RFC 8108 updates RFC 3550 and RFC 4585 to define unambiguous RTCP scheduling, aggregation, feedback, and timeout rules for multi-SSRC endpoints.

## 2. RTCP Scheduling, Aggregation, and Feedback Rules (Section 5)

| Area                        | Normative Clarification in RFC 8108                                                                                                                                                                                              |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Per-SSRC Reporting          | By default under RFC 3550, every active SSRC runs its own RTCP reporting state machine and sends Sender/Receiver Reports (SR/RR).                                                                                                |
| Compound Packet Aggregation | Multi-SSRC endpoints may aggregate RTCP packets from multiple local SSRCs into a single compound UDP datagram, provided `AVG_RTCP_SIZE` and scheduling timers are maintained carefully so RTCP bandwidth share is not distorted. |
| AVPF/SAVPF Feedback SSRC    | Clarifies which local SSRC should populate the feedback sender SSRC field and how early/immediate feedback scheduling interacts across co-located SSRCs.                                                                         |
| Redundant Reception Reports | Identifies the quadratic RTCP reporting overhead when many co-located SSRCs report on every peer SSRC (later optimized by RTCP Reporting Groups in RFC 8861).                                                                    |

## 3. Dynamic SSRC Lifecycle and Premature Timeout Hazards (Sections 6-7)

- **Adding and Removing SSRCs**: Adding a new RTP stream mid-session follows RFC 3550 initialization rules; removing a stream should emit an RTCP `BYE` packet for that SSRC so peers promptly release state.
- **Disparate-Rate Streams & `T_rr_interval`**: Section 7.1 highlights a subtle failure mode in RTP/AVPF (RFC 4585) where `T_rr_interval` suppresses regular RTCP reports; combined with packet loss or disparate stream bitrates, peers can prematurely time out quiet SSRCs unless timeout thresholds account for `T_rr_interval`.

## 4. Implementation Audit Checklist

- Verify `AVG_RTCP_SIZE` tracks per-SSRC report sizing accurately when aggregating multiple local SSRCs into one compound RTCP packet.
- Guard SSRC timeout logic against premature eviction when `T_rr_interval` is configured under RTP/AVPF or RTP/SAVPF.
- Emit RTCP `BYE` when retiring dynamic SSRCs (such as stopped screen-share or simulcast layers).

## 5. References

- [RFC 8108 -- Sending Multiple RTP Streams in a Single RTP Session](https://www.rfc-editor.org/info/rfc8108/)
- [RFC 8861 -- Grouping RTCP Reception Statistics and Other Feedback](https://www.rfc-editor.org/info/rfc8861/)
