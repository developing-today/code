# Research Supplement: RFC 9621 -- Architecture and Requirements for Transport Services

- **Batch**: `21513-b659` (`code-producer-seat`)
- **Track / Cells**: Track F (`F871-F873`)
- **Primary Source**: IETF RFC 9621, *Architecture and Requirements for Transport Services* (TAPS, January 2025) -- https://www.rfc-editor.org/info/rfc9621/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9621 defines the high-level Transport Services (TAPS) Architecture and common terminology shared by the Transport Services API (RFC 9622) and implementation guidelines (RFC 9623). Rather than binding applications statically to kernel TCP/UDP sockets and manual DNS resolution, TAPS introduces an asynchronous, event-driven, message-oriented transport layer capable of protocol racing, multipath migration, multistreaming, and pooled connections.

## 2. Core Architectural Concepts

1. **API Concepts vs. System-Implementation Concepts**:
   - **API Concepts**: Exposed to applications, centered on `Preconnection` (configuration of Connection Properties), `Connection` (established communication handle for sending and receiving `Message` objects and state updates), and `Connection Context` (stored properties shared across related Connections).
   - **System-Implementation Concepts**: Internal runtime machinery that resolves Endpoint Identifiers into multiple candidate IP addresses, protocols, and network paths.
2. **Protocol Racing, Multipath, and Multistreaming**:
   - A Transport Services Implementation races candidate protocol stacks and paths to pick the best available stack for current network conditions.
   - Supports automatic assignment of Messages and logical connections onto underlying multistreaming transports (`Pooled Connections`), per-message reliability/retransmission control, interface migration, and state caching under system policy.

## 3. Relevance to `developing-today/code`

- **Transport Abstraction for `fleet` and `id-sync`**: Modeling peer links around declarative requirements (reliability, ordering, multistreaming, path preference) rather than hardcoded socket types simplifies seamless fallback across QUIC, WebTransport, and TCP/TLS.
- **Connection Pooling and Interface Migration**: Separating `Preconnection` configuration from runtime candidate racing mirrors resilient mobile/desktop peer reconnection workflows.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9621/
- Companion specifications referenced: RFC 9622 (https://www.rfc-editor.org/info/rfc9622/), RFC 9623 (https://www.rfc-editor.org/info/rfc9623/)
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
