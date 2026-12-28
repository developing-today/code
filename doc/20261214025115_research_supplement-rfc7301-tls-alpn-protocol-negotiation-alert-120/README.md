# Research Supplement: RFC 7301 -- TLS Application-Layer Protocol Negotiation (ALPN)

- **Batch**: `21513-b138` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B181`-`B183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the TLS `application_layer_protocol_negotiation` extension handshake flow, fatal alert signaling (`no_application_protocol(120)`), and protocol-binding invariants from [RFC 7301: Transport Layer Security (TLS) Application-Layer Protocol Negotiation Extension](https://www.rfc-editor.org/info/rfc7301/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Zero-Extra-RTT Handshake Negotiation

- **ClientHello / ServerHello Exchange**: ALPN performs application-layer protocol selection entirely inside the standard TLS `ClientHello` / `ServerHello` exchange (no extra application round trip). The client advertises an ordered list of supported protocol identifiers in the `application_layer_protocol_negotiation` extension, and the server selects at most one supported identifier and echoes it back in `ServerHello`.
- **Fatal Alert `no_application_protocol(120)`**: RFC 7301 defines `enum { no_application_protocol(120), (255) } AlertDescription;`. When the server supports none of the protocols offered by the client in ALPN, it aborts the handshake with the fatal `no_application_protocol` alert (code `120`) rather than silently downgrading or guessing an incompatible framing layer.

### 2.2 Definitive Protocol Binding

- **No Post-Selection Protocol Drift**: RFC 7301 specifies that the protocol identified in the `ServerHello` `application_layer_protocol_negotiation` extension **SHALL be definitive for the connection** (until renegotiated in pre-TLS 1.3 contexts). The server **SHALL NOT** respond with one selected protocol and subsequently speak a different protocol for application data exchange.
- **Cross-Protocol Confusion Prevention**: Binding the application protocol inside the authenticated TLS handshake prevents cross-protocol downgrade/confusion attacks (for example, routing an `h2` or `doq` client onto an `http/1.1` handler on the same port).

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                                                   | Guardrail                                                                                                                   |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| Silent framing corruption on mismatched protocols | Ignoring the client's ALPN list and falling back to a default server protocol instead of sending alert `120` | Reject non-overlapping ALPN offers with fatal `no_application_protocol(120)` whenever strict protocol selection is required |
| Cross-protocol confusion on shared TLS listeners  | Dispatching application data by payload sniffing rather than the negotiated `ServerHello` ALPN value         | Dispatch handlers strictly from the TLS-negotiated ALPN token and forbid switching protocols mid-connection                 |
| Unregistered or conflicting protocol IDs          | Inventing ad-hoc ALPN strings that collide with IANA-registered tokens                                       | Use IANA-registered ALPN Protocol IDs (e.g., `http/1.1`, `h2`, `h3`, `doq`) or namespace private tokens explicitly          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7301: Transport Layer Security (TLS) Application-Layer Protocol Negotiation Extension -- RFC Editor](https://www.rfc-editor.org/info/rfc7301/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cross-protocol confusion on shared TLS listeners | Dispatching application data by payload sniffing rather than the negotiated `ServerHello` ALPN value | Dispatch handlers strictly from the TLS-negotiated ALPN token and forbid switching protocols mid-connection |
  | Unregistered or conflicting protocol IDs | Inventing ad-hoc ALPN strings that collide with IANA-registered tokens | Use IANA-registered ALPN Protocol IDs (e.g., `http/1.1`, `h2`, `h3`, `doq`) or namespace private tokens explicitly |
