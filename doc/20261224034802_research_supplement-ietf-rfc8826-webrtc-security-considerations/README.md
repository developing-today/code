# IETF RFC 8826: Security Considerations for WebRTC

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track E (`E811-E813`)
- Batch: `21513-b614` (`offset-producer-seat`)

## Overview

IETF RFC 8826 (_Security Considerations for WebRTC_, E. Rescorla, January 2021, Proposed Standard) defines the threat model for Web Real-Time Communication (WebRTC) deployed in web browsers and analyzes the security threats arising from allowing untrusted web origins to establish real-time peer-to-peer media and data flows. It serves as the foundational threat analysis paired with RFC 8827 (_WebRTC Security Architecture_).

## Core Threat Model & Security Analysis

1. **Browser Threat Model**:
   - The core browser security guarantee is that users can safely visit arbitrary websites and execute JavaScript provided by those sites without compromising the user's host, local network, or other web origins.
   - Traffic over plaintext HTTP must be assumed attacker-controlled; an on-path attacker on an unsecured network can inject an `IFRAME` or redirect to an HTTP calling service and forge JavaScript to initiate unauthorized calls ("bugging" the user's device).
2. **Access to Local Resources (Camera, Microphone, Screen)**:
   - Browsers strictly mediate access to local devices and keying material. Scripts cannot silently capture camera or microphone streams without explicit user consent, and browsers avoid unsafe "click here to bypass security checks" dialogs that users routinely dismiss.
   - RFC 8826 evaluates individual, callee-oriented, and cryptographic consent models and highlights the UI difficulty of scoping consent in multi-party calling scenarios.
3. **Same-Origin Policy (SOP) & Network-Level Abuse**:
   - Under SOP (RFC 6454), scripts from origin A cannot read responses from origin B unless explicitly permitted via CORS or WebSockets (RFC 6455).
   - Because WebRTC opens direct UDP/TCP flows to arbitrary peers, browsers must enforce **communications consent** before transmitting non-ICE packets so a malicious webpage cannot turn the browser into a DDoS reflector or pivot into internal networks behind a firewall/NAT.
   - Ongoing consent requires explicit **consent freshness** (specified in RFC 7675), since passive ICE keepalive indications do not prove the remote peer still wishes to receive traffic.
4. **Communications Security & Protocol Masking**:
   - Communicating peers must be able to establish channels protected against both passive eavesdropping (message recovery) and active tampering (message modification) for both media and data channels, using well-understood mechanisms such as SRTP (RFC 3711), DTLS (RFC 6347), and DTLS-SRTP (RFC 5763).
   - RFC 8826 also considers cross-protocol misinterpretation attacks where attacker-controlled payloads could be parsed by non-WebRTC servers if framing/masking and consent checks are absent.
5. **Malicious Peers Boundary**:
   - RFC 8826 explicitly notes that confidentiality protocols cannot prevent a malicious authorized peer from recording received media and redistributing it out-of-band.

## Engineering Takeaways

- Enforce HTTPS-only origins for any WebRTC calling or media-capture workflow; never downgrade signaling or media-permission pages to HTTP.
- Treat ICE connectivity checks and RFC 7675 consent freshness as mandatory network-safety controls, not optional NAT traversal optimizations.
- Pair RFC 8826's threat model with RFC 8827 (DTLS-SRTP, SCTP-over-DTLS, identity assertions) and RFC 8828 (IP address privacy) when auditing browser or gateway WebRTC deployments.

## Primary Sources

- IETF RFC 8826 -- Security Considerations for WebRTC (RFC Editor): https://www.rfc-editor.org/info/rfc8826/
- IETF RTCWEB Working Group Document List: https://datatracker.ietf.org/wg/rtcweb/
