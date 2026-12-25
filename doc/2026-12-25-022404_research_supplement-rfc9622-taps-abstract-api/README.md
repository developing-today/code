# Research Supplement: RFC 9622 -- An Abstract Application Programming Interface (API) for Transport Services

- **Batch**: `21513-b659` (`code-producer-seat`)
- **Track / Cells**: Track G (`G871-G873`)
- **Primary Source**: IETF RFC 9622, *An Abstract Application Programming Interface (API) for Transport Services* (TAPS, January 2025) -- https://www.rfc-editor.org/info/rfc9622/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9622 specifies the abstract Application Programming Interface for the Transport Services Architecture defined in RFC 9621 (with non-prescriptive implementation guidance in RFC 9623 and prior transport feature analysis in RFC 8095, RFC 8922, and RFC 8923). It exposes a unified, protocol-independent, asynchronous, message-oriented interface over both datagram and stream-oriented transports, allowing implementations to select and race protocol stacks dynamically at runtime without changing application code.

## 2. Core API Primitives and Guarantees

1. **Four-Part API Model**:
   - Structured around **Objects** (such as `Preconnection`, `Connection`, `Listener`, `Message`), **Actions** invoked by the application, asynchronous **Events** emitted back to the application, and **Parameters** configuring both.
2. **Message Orientation and Unified Lifecycle**:
   - Unifies Connection establishment and closing across datagram and stream transports.
   - Uses application-assisted framing and deframing where the underlying transport does not natively preserve message boundaries.
3. **Path Selection, Protocol Override Restraint, and First-Order Security**:
   - Supports selecting among alternate network paths using network metadata such as Provisioning Domain (PvD) information (RFC 7556).
   - Allows explicit transport-specific features or stack overrides (e.g., for servers listening on a specific protocol), while discouraging forced Protocol Stack selection in general use to preserve portability.
   - Treats security properties as first-order transport features, supporting persistent cryptographic identities and transport Security Parameters across multiple Connections.

## 3. Relevance to `developing-today/code`

- **SDK & Runtime Transport Interfaces**: Aligning `id-runtime` and hosted-worker client abstractions with RFC 9622's message-framed, event-driven lifecycle avoids leaking stream-vs-datagram framing quirks into application handlers.
- **First-Order Security Configuration**: Binding cryptographic identities and security parameters directly into connection setup prevents insecure-by-default fallbacks during protocol racing.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9622/
- Companion specifications referenced: RFC 9621 (https://www.rfc-editor.org/info/rfc9621/), RFC 9623 (https://www.rfc-editor.org/info/rfc9623/)
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
