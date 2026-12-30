# Research Supplement: IETF RFC 8490 -- DNS Stateful Operations (DSO)

- **Batch**: `21513-b429` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E568-E570`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - RFC 8490 (R. Bellis, S. Cheshire, J. Dickinson, S. Dickinson, T. Lemon, T. Pusateri, March 2019, Proposed Standard, DOI: `10.17487/RFC8490`): https://www.rfc-editor.org/info/rfc8490
  - RFC 7766 (Updated by RFC 8490 and RFC 9103): https://www.rfc-editor.org/info/rfc7766/

## 1. Motivation and Standards Updates

Traditional DNS over UDP is stateless and request-response oriented, whereas persistent TCP and TLS transports (RFC 7766) benefit from long-lived sessions, server-initiated notifications, and explicit session-timeout negotiation. RFC 8490 defines **DNS Stateful Operations (DSO)** to manage persistent stateful DNS sessions cleanly:

- **Updates RFC 1035**: Allocates a new DNS header `OPCODE` for DSO with distinct message semantics and a new result code.
- **Updates RFC 7766**: Redefines a DNS session over connection-oriented transports, updates connection-reuse guidance, and introduces an explicit mechanism for negotiating session idle timeouts and keepalives.

## 2. TLV Framing and Core Operations

Unlike standard DNS messages structured into Question/Answer/Authority/Additional RR sections, DSO messages carry operations inside persistent sessions using **Type-Length-Value (TLV)** syntax:

- **Primary and Additional TLVs**: Each DSO message conveys a primary operation TLV (such as Keepalive, Retry Delay, or extension operations like DNS Push Notifications) optionally accompanied by modifier TLVs.
- **Keepalive and Inactivity Timers**: Replaces ad-hoc TCP idle timeouts from RFC 7766 with negotiated inactivity and keepalive intervals so clients and servers agree on when to keep a TCP/TLS session open versus tear it down cleanly.
- **Bidirectional / Unidirectional Messages**: Supports both request-response DSO exchanges and unidirectional messages where no response is expected, enabling long-lived subscriptions and service-discovery protocols (e.g., DNS-SD push notifications).

## 3. Operational Takeaways

- Implementations supporting DNS over TCP or DoT should prefer RFC 8490 session-lifetime negotiation over static RFC 7766 idle timers to reduce connection churn while avoiding stale half-open sockets.
- Because DSO changes DNS header `OPCODE` semantics, middleboxes and firewalls performing deep DNS inspection must be audited for RFC 8490 compatibility.

## 4. Verification Checklist (Integrator)

- Confirm both RFC Editor URLs above resolve cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
