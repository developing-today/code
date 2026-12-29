# Research Supplement: IETF RFC 8765 -- DNS Push Notifications

- **Batch**: `21513-b431` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E571-E573`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - RFC 8765 (T. Pusateri, S. Cheshire, June 2020, Proposed Standard, DOI: `10.17487/RFC8765`): https://www.rfc-editor.org/info/rfc8765
  - RFC 8764 (Historical background -- Apple's DNS Long-Lived Queries Protocol): https://www.rfc-editor.org/info/rfc8764/
  - RFC 8766 (Discovery Proxy for Multicast DNS-Based Service Discovery): https://www.rfc-editor.org/info/rfc8766/

## 1. Purpose and Superseding LLQ

Conventional DNS is strictly pull-based, leaving clients with no standard way to receive asynchronous notifications when DNS records change (critical for wide-area DNS-SD and Discovery Proxies per RFC 8766). RFC 8765 supersedes Apple's 2005-2020 Long-Lived Queries (LLQ, documented in RFC 8764) with a Standards Track subscription mechanism layered directly on top of **DNS Stateful Operations (DSO, RFC 8490)**.

## 2. DSO Session Model and Four Core Operations

DNS Push Notification clients and servers MUST support DSO (DNS `OPCODE = 6`, four section counts set to zero, persistent TCP/TLS session). A single server can serve standard DNS queries, DNS Updates, and DNS Push Notifications on the same port. RFC 8765 defines four primary DSO TLV operations:

1. **`SUBSCRIBE` (DSO-TYPE `0x0040`)**: Client request with a unique non-zero `MESSAGE ID` specifying the target `(name, type, class)`. The server replies with a `SUBSCRIBE` response echoing `MESSAGE ID` (and optional TLVs such as `Retry Delay`). A client MUST NOT send a `SUBSCRIBE` response; doing so is a fatal protocol error requiring immediate connection abort.
2. **`PUSH` (DSO-TYPE `0x0041`)**: Unidirectional server-to-client DSO message (`MESSAGE ID = 0`, no client response) carrying one or more resource record additions or removals matching active subscriptions.
3. **`UNSUBSCRIBE`**: Cancels an active subscription on the DSO session.
4. **`RECONFIRM`**: Signals the server to re-verify whether a previously pushed record's RDATA is still valid (preventing stale registrations).

## 3. Session Coupling and Error Backoff

- Subscriptions are bound strictly to their DSO session; if the TCP/TLS session terminates, the client must re-establish subscriptions on a new session.
- On a non-zero `RCODE` in a `SUBSCRIBE` response, clients observe retry backoff (5 minutes recommended by default); for `RCODE = 9 (NOTAUTH)`, the delay applies only to names within that zone rather than other zones on the server.

## 4. Verification Checklist (Integrator)

- Confirm all RFC Editor URLs above resolve cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
