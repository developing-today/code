# IETF RFC 8825: Overview: Real-Time Protocols for Browser-Based Applications

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track B (`B814-B816`)
- Batch: `21513-b615` (`code-producer-seat`)

## Overview

IETF RFC 8825 (_Overview: Real-Time Protocols for Browser-Based Applications_, H. Alvestrand, January 2021, Proposed Standard, RTCWEB Working Group) is the top-level **applicability statement** for Web Real-Time Communication (WebRTC). Rather than defining a new wire protocol itself, RFC 8825 specifies the normative set of IETF RFCs and W3C specifications that WebRTC browsers and non-browser WebRTC endpoints MUST implement to achieve interoperable real-time audio, video, and data communication.

## Architecture & Functional Groups

RFC 8825 organizes WebRTC into six core functional layers while intentionally leaving signaling and application-level session orchestration ("media service") to web applications ("let a thousand flowers bloom"):

1. **Data Transport**: ICE/NAT traversal, UDP/TCP/TURN relays, and congestion control (detailed in RFC 8835 and RFC 8836).
2. **Data Framing and Securing**: Mandatory SRTP media transport (RFC 8834), DTLS-SRTP key exchange, and SCTP-over-DTLS data channels (RFC 8831, RFC 8832), governed by the threat analysis in RFC 8826 and security architecture in RFC 8827.
3. **Data Formats**: Audio and video codecs negotiated between endpoints so browsers can adopt newly specified codecs automatically without modifying existing JavaScript applications.
4. **Connection Management**:
   - WebRTC **browsers** MUST implement JSEP (RFC 8829).
   - Non-browser **WebRTC endpoints** MUST implement the network-layer mechanisms referenced by RFC 8829 -- specifically **BUNDLE** (RFC 8843), **`rtcp-mux`** (RFC 5761), and **Trickle ICE** (RFC 8838) -- without needing to expose browser JavaScript APIs.
5. **Presentation and Control**:
   - Mediated locally between the browser, OS, and UI; WebRTC browsers MUST implement both the W3C **WebRTC PeerConnection API** and the W3C **Media Capture and Streams API**.
6. **Local System Support Functions**:
   - Local media processing such as echo cancellation, noise suppression, and **Automatic Gain Control (AGC)** (normalizing speaking voices into a consistent dB range) operate locally without wire-protocol standardization.

## Engineering Takeaways

- Use RFC 8825 as the compliance checklist when separating **browser requirements** (full JSEP + W3C APIs) from **server/gateway endpoint requirements** (network-layer BUNDLE, `rtcp-mux`, Trickle ICE, DTLS-SRTP, and SCTP-over-DTLS).
- Keep signaling transport decoupled from the media transport layer so codec and transport upgrades remain transparent to web application logic.

## Primary Sources

- IETF RFC 8825 -- Overview: Real-Time Protocols for Browser-Based Applications (RFC Editor): https://www.rfc-editor.org/info/rfc8825/
- IETF RTCWEB Working Group Document List: https://datatracker.ietf.org/wg/rtcweb/
