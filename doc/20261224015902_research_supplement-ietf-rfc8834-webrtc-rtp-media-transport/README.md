# Research Supplement: IETF RFC 8834 -- Media Transport and Use of RTP in WebRTC

- **Batch**: `21513-b610` (`Track B`, cells `B808-B810`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - IETF RFC 8834 (Standards Track, January 2021; C. Perkins, M. Westerlund, J. Ott) -- https://www.rfc-editor.org/info/rfc8834/
  - IETF Datatracker (`draft-ietf-rtcweb-rtp-usage`) -- https://datatracker.ietf.org/doc/draft-ietf-rtcweb-rtp-usage/26/

## 1. Mandatory RTP Profile and Security Boundary

RFC 8834 specifies how RTP and RTCP are used in the WebRTC framework and which profiles and extensions endpoints must implement. While non-secure `RTP/AVP` (RFC 3551) and `RTP/AVPF` (RFC 4585) cannot directly interoperate with secure profiles due to SRTP authentication tags and payload encryption, WebRTC mandates the secure feedback profile `RTP/SAVPF` (RFC 5124) with DTLS-SRTP key establishment, and requires that `RTP/SAVPF` be explicitly signaled.

## 2. Conferencing and Feedback Extensions

RFC 8834 adopts general-utility RTP/RTCP extensions rather than WebRTC-only mechanisms to ease gateway interoperability:

- **Picture Loss Indication (PLI, RFC 4585 Section 6.3.1)**: Media-sending WebRTC endpoints MUST understand and react to PLI feedback messages as a loss-tolerance mechanism; receivers MAY send PLI.
- **Optional Feedback Extensions**: Full Intra Request (FIR), Slice Loss Indication (SLI, where receivers of SLI SHOULD attempt to repair lost slices), Reference Picture Selection Indication (RPSI), and Temporal-Spatial Trade-off Request/Notification (TSTR) are optional.
- **RTCP Extended Reports (RTCP XR)**: Implementations MAY generate RTCP XR packets for detailed monitoring; their use SHOULD be signaled, and endpoints MUST ignore unexpected or unsupported RTCP XR packets.
- **RTP MID Header Extension**: Endpoints using SDP BUNDLE multiplexing MUST implement the RTP `MID` header extension over the RFC 5285 generic header-extension framework and negotiate it via signaling before use.

## 3. Transport Robustness Trade-Offs

Loss-resilience tools such as RTP retransmission and FEC reduce media-quality degradation under packet loss but add bandwidth overhead. RFC 8834 cautions that retransmissions increase forward RTP bitrate and can worsen packet loss if the original drops were triggered by network congestion rather than random link errors.
