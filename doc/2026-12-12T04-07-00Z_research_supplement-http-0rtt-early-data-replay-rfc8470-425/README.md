# Track C Supplement (C55-C57): HTTP/QUIC 0-RTT Early Data, Replay Risks & 425 Too Early (RFC 8470)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Networking, P2P, Sync & Transport) -- `C55`, `C56`, `C57`
- **Created**: 2026-12-12T04:07:00Z

## 1. Scope & Motivation

TLS 1.3 and QUIC 0-RTT allow clients resuming a session to send HTTP requests in the
very first flight of packets ("early data"), shaving a full round trip off mobile and
high-latency reconnects. However, 0-RTT data lacks forward-secrecy replay protection:
an on-path network attacker can duplicate early-data packets, causing a server or
cluster to process the same request multiple times unless replay mitigations are
enforced.

## 2. RFC 8470 Server Mitigation Strategies (`C55`)

| Mitigation                                     | Layer           | Behavior                                                                                   | Trade-Offs                                                                                             |
| ---------------------------------------------- | --------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------ |
| **Reject Early Data at TLS Layer**             | TLS / QUIC      | Server declines 0-RTT during handshake; all early data is discarded and resent after 1-RTT | Cannot selectively reject per-request; loses 0-RTT latency benefit for safe `GET`s                     |
| **Delay Processing Until Handshake Completes** | Server / Proxy  | Buffers early-data request and executes it only after 1-RTT client Finished completes      | Eliminates replay window on that connection without extra client round trip, at cost of buffering      |
| **Return `425 Too Early`**                     | HTTP (RFC 8470) | Signals that the server refuses to process an early-data request that might be replayed    | Lets clients/proxies automatically retry after handshake completes while still accelerating safe reads |

Primary references:

- RFC 8470 (Using Early Data in HTTP): https://www.rfc-editor.org/info/rfc8470/
- RFC 9175 (CoAP Echo / Proxy `425 Too Early` reference to RFC 8470): https://www.rfc-editor.org/info/rfc9175/

## 3. Consistency Across Distributed Server Instances (`C56`)

Per RFC 8470, disabling early data, delaying requests until handshake completion, and
rejecting with `425 Too Early` are all equally valid replay mitigations, and different
server instances behind a load balancer may apply different strategies (for instance,
switching based on load) while remaining protocol-consistent. Critically, anti-replay
filters at the TLS layer reduce but do **not** completely eliminate replay across
distributed server pools; servers MUST NOT act on non-idempotent early data before
the handshake completes.

## 4. API & Sync Recommendations for ID (`C57`)

1. **Restrict 0-RTT Execution to Strictly Safe, Read-Only Operations**: Permit early
   data only for side-effect-free `GET`/`HEAD` requests (such as immutable blob fetches
   by content hash).
2. **Reject Non-Idempotent Early-Data Mutations with `425 Too Early`**: Any `POST`,
   `PUT`, `PATCH`, or `DELETE` arriving with early-data indicators (e.g., `Early-Data: 1`
   from a TLS-terminating reverse proxy) should be rejected with `425 Too Early` unless
   protected by an explicit idempotency key and delayed until handshake completion.
3. **Never Replay-Risk Auth or Billing Endpoints**: Disable early data entirely on
   token-exchange, password/passkey verification, and state-transition endpoints.
   | Mitigation | Layer | Behavior | Trade-Offs |
   | --- | --- | --- | --- |
   | **Reject Early Data at TLS Layer** | TLS / QUIC | Server declines 0-RTT during handshake; all early data is discarded and resent after 1-RTT | Cannot selectively reject per-request; loses 0-RTT latency benefit for safe `GET`s |
   | **Delay Processing Until Handshake Completes** | Server / Proxy | Buffers early-data request and executes it only after 1-RTT client Finished completes | Eliminates replay window on that connection without extra client round trip, at cost of buffering |
   | **Return `425 Too Early`** | HTTP (RFC 8470) | Signals that the server refuses to process an early-data request that might be replayed | Lets clients/proxies automatically retry after handshake completes while still accelerating safe reads |
