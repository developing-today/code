# Research Supplement: RFC 2177 -- IMAP4 IDLE Command

- **Batch**: `21513-b475` (`offset-producer-seat`, Track C: `C631-C633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - B. Leiba, _IMAP4 IDLE command_, IETF RFC 2177, Standards Track, June 1997: https://www.rfc-editor.org/info/rfc2177/
  - DOI: https://doi.org/10.17487/RFC2177

## Overview

RFC 2177 defines the `IDLE` extension for IMAP4, enabling a server to push real-time mailbox updates (such as new message arrivals or flag changes) to a connected client without requiring the client to poll repeatedly using `NOOP` or `CHECK`. The `IDLE` capability was later incorporated directly into IMAP4rev2 (RFC 9051).

## Protocol Exchange and State Machine

1. **Capability Negotiation**: A server advertises `IDLE` in its `CAPABILITY` response. Once a mailbox is selected, the client may issue `<tag> IDLE`.
2. **Continuation and Server Push**: The server responds with a command continuation request (for example, `+ idling`). While in the idle state, the server may transmit untagged mailbox responses (`EXISTS`, `EXPUNGE`, `FETCH`) immediately as changes occur.
3. **Termination with `DONE`**: The client exits the idle state by sending the literal line `DONE` (without a tag). The server then concludes the command with a tagged completion response (`<tag> OK IDLE terminated`).
4. **Inactivity Timeout Constraint**: Because IMAP servers may enforce a 30-minute inactivity autologout timer, RFC 2177 advises clients to terminate and re-issue `IDLE` at least every 29 minutes (earlier in practice when NAT or firewall idle timeouts are shorter).

## Relevance to `developing-today/code`

- **Long-Lived Push Connections**: The `IDLE` / `+ continuation` / `DONE` handshake illustrates clean bidirectional cancellation on a line-oriented TCP protocol, avoiding half-open command ambiguity when switching back to request/response mode.
- **Keepalive Budgets**: Respecting the 29-minute upper bound (and tighter NAT/proxy timers) prevents silent connection drops in event-driven mail or notification sync daemons.
