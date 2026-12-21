# Research Supplement: RFC 9149 TLS Ticket Requests

- **Batch**: `21513-b221` (`code-producer-seat`)
- **Track / Tasks**: Track B (`B292`, `B293`, `B294`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 9149, _TLS Ticket Requests_, T. Pauly, D. Schinazi, and C.A. Wood, Standards Track, April 2022: https://www.rfc-editor.org/info/rfc9149/

## 1. Motivation and Scope (B292)

In TLS 1.3 (RFC 8446) and DTLS 1.3 (RFC 9147), servers send `NewSessionTicket` messages at their own discretion using static or heuristic counts. RFC 9149 defines the **`ticket_request` (code point `58`)** extension so clients can communicate how many session tickets they actually want -- reducing wasted ticket generation on servers while letting clients avoid ticket reuse across parallel HTTP connections or Happy Eyeballs (RFC 8305) connection racing.

Clients that do not intend to resume a connection can explicitly decline tickets by requesting a count of `0`.

## 2. Wire Format and Handshake Placement (B293)

RFC 9149 defines two structures carried in `ticket_request(58)`:

```text
struct {
    uint8 new_session_count;
    uint8 resumption_count;
} ClientTicketRequest;

struct {
    uint8 expected_count;
} ServerTicketRequestHint;
```

| Handshake Message                   | Allowed?                                                      | Semantics                                                                                                                                                     |
| :---------------------------------- | :------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `ClientHello`                       | Yes (`ClientTicketRequest`)                                   | `new_session_count`: desired tickets if the server performs a full handshake. `resumption_count`: desired tickets if the server resumes the presented ticket. |
| `EncryptedExtensions`               | Required if server uses extension (`ServerTicketRequestHint`) | `expected_count`: hint of how many `NewSessionTicket` messages the server expects to send on this connection.                                                 |
| `ServerHello` / `HelloRetryRequest` | **MUST NOT** be sent                                          | Client MUST abort with an `illegal_parameter` alert if present in either message.                                                                             |

### `HelloRetryRequest` Consistency

If a client receives a `HelloRetryRequest`, the presence or absence of `ticket_request` MUST be preserved in the second `ClientHello`, and if present, the client MUST NOT alter the `ClientTicketRequest` counts.

## 3. Client Count Strategy, Performance, and DoS Protection (B294)

- **Fresh vs. resumed connections**: On a fresh connection, clients typically set `new_session_count` to their target cache size and `resumption_count` to `0`. On a routine resumption, `resumption_count = 1` replaces the consumed ticket without over-provisioning, whereas a client racing N parallel connections may request `resumption_count = N`.
- **Full-handshake fallback**: If a client presented a ticket but the server forced a fresh handshake (for example, to refresh client-certificate authentication), other cached tickets derived from the same original session are likely invalid, so requesting a higher `new_session_count` re-primes the cache.
- **Server caps and pacing**: Servers SHOULD NOT send more tickets than requested and MUST enforce an upper bound on tickets per connection to prevent CPU/bandwidth DoS attacks. Servers should also prioritize sending application data ahead of `NewSessionTicket` messages when the transport congestion window is constrained.

## 4. Implementation Checklist for Spec-Gen Tooling

- Enforce a strict server-side maximum cap (`min(server_limit, requested_count)`) when honoring `ticket_request(58)`.
- Abort with `illegal_parameter` on clients if `ticket_request` appears in `ServerHello` or `HelloRetryRequest`.
- Allow one-shot or non-resuming clients to send `{new_session_count: 0, resumption_count: 0}` to eliminate unnecessary ticket issuance.
