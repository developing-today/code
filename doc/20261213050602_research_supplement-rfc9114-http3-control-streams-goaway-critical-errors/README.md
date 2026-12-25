# Research Supplement: RFC 9114 HTTP/3 Control Streams, Critical Stream Errors & `GOAWAY` Draining

- **Batch**: `21513-b95` (`code-producer-seat`)
- **Track / Cells**: Track C (`C124`-`C126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP/3 connection-level control stream semantics and graceful shutdown from [RFC 9114: HTTP/3](https://www.rfc-editor.org/info/rfc9114/) (June 2022) and [RFC 9308: Applicability of the QUIC Transport Protocol](https://www.rfc-editor.org/info/rfc9308/). It documents unidirectional stream type negotiation, control stream invariants (`0x00`), mandatory connection error codes, and `GOAWAY` draining behavior.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Unidirectional Control Streams (`0x00`) & Critical Errors (Section 6.2.1)

HTTP/3 separates connection management onto a dedicated unidirectional QUIC stream identified by stream type **`0x00`**:

- **Mandatory First `SETTINGS` Frame**: Each peer **MUST** initiate a single control stream at connection start and send a `SETTINGS` frame as its very first frame. Receiving any other frame first is a connection error of type **`H3_MISSING_SETTINGS`**.
- **Single Control Stream Per Peer**: Receiving a second unidirectional stream claiming type `0x00` **MUST** be treated as a connection error of type **`H3_STREAM_CREATION_ERROR`**.
- **Never Close Critical Streams**: Neither sender nor receiver may close (or request closing of) a control stream. Closing either control stream at any point **MUST** trigger a connection error of type **`H3_CLOSED_CRITICAL_STREAM`**.
- **Flow-Control Credit**: Endpoints **SHOULD** grant sufficient QUIC flow-control credit so the peer's control stream never blocks.

### 2.2 Unknown Unidirectional Stream Tolerance & Extensions

- **Grease / Forward Compatibility**: A recipient **MUST NOT** treat unknown unidirectional stream types as a connection error, and **MUST** tolerate a unidirectional stream being closed or reset before its stream type header arrives.
- **No Unnegotiated State-Mutating Streams**: Implementations may speculatively send benign extension stream types, but stream types that alter protocol state or semantics (such as QPACK or stateful extensions) **MUST NOT** be sent until peer support is confirmed.

### 2.3 `GOAWAY` Graceful Connection Draining

- **Always on Control Stream**: `GOAWAY` is always sent on the control stream.
- **Direction-Specific Identifier**:
  - **Server-to-Client**: Carries a QUIC **client-initiated bidirectional stream ID** (varint). If a client receives a `GOAWAY` carrying any other stream ID type, it **MUST** treat it as a connection error of type **`H3_ID_ERROR`**.
  - **Client-to-Server**: Carries a **push ID** (varint).
- **Client Drain Behavior**: Upon receiving `GOAWAY`, the client stops opening new request streams on that connection (even if QUIC stream limits remain) and opens a new QUIC connection for new requests, letting in-flight streams finish before closing the old connection.

## 3. Server & Client Implementation Guardrails

| Hazard                                            | Root Cause                                                                | Guardrail                                                                                            |
| ------------------------------------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Connection teardown on peer extension streams     | Treating unknown unidirectional stream types as fatal                     | Ignore/cancel unknown unidirectional stream types cleanly per RFC 9114 Section 6.2                   |
| Deadlocked HTTP/3 control plane                   | QUIC stream flow-control window starves control stream `0x00`             | Provision dedicated flow-control credit for control and QPACK streams                                |
| Abrupt client failures during rolling deploys     | Closing QUIC connections immediately without `GOAWAY`                     | Send `GOAWAY` with the last accepted bidirectional stream ID and wait for in-flight streams to drain |
| Client rejects server `GOAWAY` with `H3_ID_ERROR` | Server encodes a unidirectional or server-initiated stream ID in `GOAWAY` | Ensure server-to-client `GOAWAY` always encodes a valid client-initiated bidirectional stream ID     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9114: HTTP/3](https://www.rfc-editor.org/info/rfc9114/)
- [RFC 9308: Applicability of the QUIC Transport Protocol](https://www.rfc-editor.org/info/rfc9308/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Connection teardown on peer extension streams | Treating unknown unidirectional stream types as fatal | Ignore/cancel unknown unidirectional stream types cleanly per RFC 9114 Section 6.2 |
  | Deadlocked HTTP/3 control plane | QUIC stream flow-control window starves control stream `0x00` | Provision dedicated flow-control credit for control and QPACK streams |
  | Abrupt client failures during rolling deploys | Closing QUIC connections immediately without `GOAWAY` | Send `GOAWAY` with the last accepted bidirectional stream ID and wait for in-flight streams to drain |
  | Client rejects server `GOAWAY` with `H3_ID_ERROR` | Server encodes a unidirectional or server-initiated stream ID in `GOAWAY` | Ensure server-to-client `GOAWAY` always encodes a valid client-initiated bidirectional stream ID |
