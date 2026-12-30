# IETF RFC 8083: Multimedia Congestion Control Circuit Breakers for Unicast RTP

- **Primary Source**: [IETF RFC 8083](https://www.rfc-editor.org/info/rfc8083/) -- _Multimedia Congestion Control: Circuit Breakers for Unicast RTP Sessions_, C. Perkins, V. Singh (March 2017, Proposed Standard; builds on RFC 3550)
- **Batch / Track**: `21513-b620` / Track C (`C820-C822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Role

Unicast RTP (RFC 3550) carries real-time audio and video over UDP without built-in TCP congestion control. While adaptive congestion controllers should normally adjust media bitrate well before severe packet loss occurs, RFC 8083 defines a mandatory last-resort **RTP circuit breaker**: a minimal set of conditions under which a sender must cease transmitting to prevent persistent congestion collapse on shared networks.

## 2. The Four RTP/AVP Circuit Breakers

1. **Circuit Breaker #1 -- RTCP Timeout**:
   - Triggers when the sender stops receiving RTCP Receiver Reports (RR) or Sender Reports (SR) from the peer for a prolonged number of RTCP reporting intervals (`k` non-reporting intervals), indicating either loss of return path or severe congestion blocking control feedback.
2. **Circuit Breaker #2 -- Media Timeout**:
   - Triggers when incoming RTCP reports show that the highest extended sequence number received has not advanced across consecutive reporting intervals despite ongoing transmission, signaling that media packets are no longer reaching the receiver.
3. **Circuit Breaker #3 -- Congestion**:
   - Evaluates the sender's media rate against a TCP-friendly throughput upper bound derived from the RFC 5348 throughput equation using the measured loss event rate and round-trip time `T_r`, with retransmission timeout approximated as `t_RTO = 4 * T_r` and recommended `b = 1` (packets acknowledged per TCP ACK). Persistent excess above the bound trips the breaker.
4. **Circuit Breaker #4 -- Media Usability**:
   - Protects the network when packet loss or delay degrades the stream beyond the point where the media is usable by the application, even if lower-level counters have not yet tripped another breaker.

## 3. Operational, Profile, and Security Considerations

- **Ceasing Transmission**: When any circuit breaker triggers, the application must stop sending on the affected RTP flow (or across bundled RTP flows when streams share a transport).
- **Profile and Signal Extensions**: RFC 8083 specifies how faster feedback profiles (`RTP/AVPF`, `RTP/SAVPF`), RTCP Extended Reports (XR), and Explicit Congestion Notification (ECN) interact with reporting intervals and loss/congestion estimates.
- **RTCP Authentication**: Because spoofed RTCP packets could falsely trip a circuit breaker and cause denial of service, RFC 8083 emphasizes authenticating RTCP packets (see RFC 7201).
