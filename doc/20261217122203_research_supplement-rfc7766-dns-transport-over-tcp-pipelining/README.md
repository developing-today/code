# RFC 7766: DNS Transport over TCP -- Connection Reuse, Pipelining, and Out-of-Order Responses

- **Track / Cells**: Track E (`E394`-`E396`)
- **Batch / Seat**: `21513-b298` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [RFC 7766: DNS Transport over TCP - Implementation Requirements](https://www.rfc-editor.org/info/rfc7766/)

## 1. Shift from Fallback to First-Class Transport

RFC 7766 (March 2016; Dickinson, Dickinson, Bellis, Mankin, and Wessels) obsoletes RFC 5966 and elevates TCP from a truncated-UDP fallback mechanism to a first-class DNS transport on equal footing with UDP:

- **UDP-First Requirement Relaxed**: Earlier specifications required non-zone-transfer queries to attempt UDP first. RFC 7766 Section 5 explicitly relaxes this: stub and recursive resolvers MAY initiate TCP queries directly without a prior UDP attempt, and SHOULD reuse an already-open TCP connection to the target server.
- **Same-Transport & Same-Connection Invariant**: Recursive and authoritative servers MUST return every response over the exact same transport -- and for TCP, over the exact same TCP connection -- on which the query arrived.
- **Universal Support Requirement**: DNS servers and clients MUST implement TCP transport to handle large DNSSEC, TXT, or SVCB/HTTPS responses without path-MTU fragmentation failures.

## 2. Connection Reuse, Pipelining, and Out-of-Order Processing

To amortize the extra RTT and state overhead of TCP compared to UDP, Section 6 and Section 7 define four core concurrency behaviors:

| Mechanism                                | RFC 7766 Requirement                                                                                                               | Operational Impact                                                                            |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| Connection reuse (Section 6.2.1)         | Clients and servers SHOULD support multiple queries/responses per TCP connection.                                                  | Eliminates per-query 3-way handshake latency and reduces TIME_WAIT socket churn.              |
| Query pipelining (Section 6.2.1.1)       | Clients SHOULD pipeline queries without waiting for prior responses; servers SHOULD process pipelined queries concurrently.        | Prevents head-of-line stalling when one query triggers slow upstream recursion.               |
| Out-of-order responses (Section 7)       | Servers are RECOMMENDED to prepare responses in parallel and transmit them as soon as ready, even out of order.                    | Eliminates strict FIFO blocking on multiplexed recursive-to-authoritative links.              |
| Idle connection teardown (Section 6.2.3) | Clients SHOULD close idle sessions unless negotiating timeouts via a signalling mechanism (such as RFC 7828 `edns-tcp-keepalive`). | Prevents server file-descriptor exhaustion while preserving warm connections when negotiated. |

### Response-to-Query Matching Discipline

Because pipelined responses may arrive out of order on a shared TCP stream, clients MUST match responses not only by the 16-bit DNS Message ID, but also by validating `QNAME`, `QCLASS`, and `QTYPE` whenever a question section is present (Section 7). Clients MUST NOT reuse an in-flight Message ID on the same TCP connection until the corresponding response is received or timed out.

## 3. Framing, Connection Limits, and Latency Optimization

- **2-Octet Length Prefix Framing**: Each DNS message over TCP is prefixed by a 2-octet big-endian unsigned length field. Implementations MUST handle partial TCP reads and coalesced writes across segment boundaries (never assuming one `recv()` equals one DNS message).
- **Connection Pooling Bounds (Section 6.2.2)**: Clients should avoid opening excessive concurrent TCP connections to the same server; servers should enforce per-client connection caps, idle timers, and graceful FIN/RST teardown under resource pressure to defend against state-exhaustion DoS attacks.
- **TCP Fast Open (TFO)**: RFC 7766 notes that TCP Fast Open reduces the penalty of closing and reopening TCP connections when combined with connection reuse and pipelining, though middlebox traversal must still fall back cleanly to standard handshake.

## 4. Relationship to Encrypted and Modern DNS Transports

RFC 7766's connection-oriented semantics (pipelining, out-of-order responses, idle timeout management, and concurrent server dispatch) directly underpin DNS-over-TLS (RFC 7858) and pair with `edns-tcp-keepalive` (RFC 7828) for explicit idle-timeout negotiation between persistent TCP/TLS peers.

| Mechanism                          | RFC 7766 Requirement                                                                                                        | Operational Impact                                                               |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Connection reuse (Section 6.2.1)   | Clients and servers SHOULD support multiple queries/responses per TCP connection.                                           | Eliminates per-query 3-way handshake latency and reduces TIME_WAIT socket churn. |
| Query pipelining (Section 6.2.1.1) | Clients SHOULD pipeline queries without waiting for prior responses; servers SHOULD process pipelined queries concurrently. | Prevents head-of-line stalling when one query triggers slow upstream recursion.  |
| Out-of-order responses (Section 7) | Servers are RECOMMENDED to prepare responses in parallel and transmit them as soon as ready, even out of order.             | Eliminates strict FIFO blocking on multiplexed recursive-to-authoritative links. |
