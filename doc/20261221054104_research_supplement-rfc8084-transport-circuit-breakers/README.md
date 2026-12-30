# Research Supplement: RFC 8084 (BCP 208) -- Network Transport Circuit Breakers

- **Batch**: `21513-b477` (`offset-producer-seat`, Track B: `B634-B636`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - G. Fairhurst, _Network Transport Circuit Breakers_, IETF RFC 8084 / BCP 208, Best Current Practice, March 2017: https://www.rfc-editor.org/info/rfc8084/
  - BCP 208 subseries: https://www.rfc-editor.org/info/bcp208

## Overview

RFC 8084 (BCP 208) defines Network Transport Circuit Breakers (CBs) as an automated safety mechanism of last resort for network tunnels and applications carrying non-congestion-controlled traffic (such as UDP tunnels or real-time media flows). Unlike responsive congestion control, a CB does not continuously modulate rate; it terminates or removes traffic when persistent, excessive congestion threatens network stability.

## Normative Design Requirements

1. **Measurement Period and Congestion Signal**: A CB MUST define a measurement period and detect packet loss or ECN congestion markings between ingress and egress meters.
2. **Threshold and Triggering Interval**: A CB MUST define a congestion threshold and a triggering interval spanning multiple measurement intervals (for example, three successive intervals) and many path RTTs, preventing single spurious events or long-RTT paths from causing premature trips.
3. **Reaction and Recovery**: When triggered, the ingress automatically removes the offending traffic for at least the triggering interval. Trigger events and their supporting measurements SHOULD be logged as abnormal network events; restoration typically requires operator intervention or a non-immediate backoff reset.
4. **Applicability and Security**: CBs are unsuited to arbitrary aggregates of independent congestion-controlled flows (where brief overload could trip the aggregate prematurely). Because CBs rely on ingress/egress control feedback, authenticating control messages is required to prevent attackers from forging congestion reports to mount a Denial-of-Service attack.

## Relevance to `developing-today/code`

- **Tunnel and Media Safety Guards**: Any UDP tunnel or real-time media relay that cannot apply full TCP-like congestion control should implement a multi-interval loss/liveness circuit breaker with authenticated feedback and explicit logging.
- **Avoiding Spurious Trips**: Enforcing multi-interval confirmation and RTT-aware windows prevents transient jitter from tearing down healthy long-distance links.
