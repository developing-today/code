# Research Supplement: IETF RFC 8836 -- Congestion Control Requirements for Interactive Real-Time Media

- **Batch**: `21513-b610` (`Track C`, cells `C808-C810`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - IETF RFC 8836 (January 2021; R. Jesup, Z. Sarker) -- https://www.rfc-editor.org/info/rfc8836/
  - IETF Datatracker (`draft-ietf-rmcat-cc-requirements`) -- https://datatracker.ietf.org/doc/draft-ietf-rmcat-cc-requirements/07/

## 1. Scope and Core Requirements

RFC 8836 defines evaluation criteria for Real-Time Media Congestion Avoidance Techniques (RMCAT) targeting interactive audio/video (such as WebRTC), explicitly excluding non-interactive streaming and multicast/broadcast.

- **Low Delay vs. Useful Share**: Algorithms must minimize transit delay while sustaining a useful bandwidth share; when those goals conflict, achieving a useful share for the active media types takes precedence over minimizing delay to the absolute floor.
- **Circuit Breakers and Routing Shifts**: Mechanisms should operate within RTP circuit-breaker bounds (and avoid congestion collapse when none is present) and react to routing changes or bottleneck shifts without building additional queue delay.
- **TCP Coexistence and AQM**: Algorithms must avoid starving competing TCP flows and avoid being starved by them, while remaining stable with low delay across single- or multi-queue Active Queue Management (AQM) bottlenecks.
- **Discontinuous Streams (VAD)**: Algorithms must remain stable when RTP streams pause (e.g., Voice Activity Detection) and rapidly regain their prior share on resumption, with ramp-up aggressiveness decaying as pause length increases.

## 2. Why Existing TFRC Mechanisms Fall Short

RFC 8836 documents why TCP Friendly Rate Control (TFRC, RFC 5348) and Small-Packet TFRC (TFRC-SP, RFC 4828) are insufficient for interactive WebRTC media:

- **Loss-Only Signal**: TFRC increases sending rate until packet loss occurs. With large network buffers (as noted in RFC 7295), loss-only control fills queues and injects unacceptable interactive delay before reacting.
- **Live Codec Packetization**: Live audio sends at fixed intervals and adapts packet size rather than packet rate, while live video emits variable-size frames that may fragment across path MTU at a nearly fixed frame cadence -- patterns where equation-based TFRC performs suboptimally.

## 3. Security Considerations

Congestion feedback signals must travel over a tamper-proof path; an on-path attacker capable of deleting, delaying, or injecting feedback messages can spoof congestion states and either starve legitimate flows or induce congestion collapse.
