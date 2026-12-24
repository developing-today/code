# Research Supplement: IETF RFC 8839 -- SDP Offer/Answer Procedures for Interactive Connectivity Establishment (ICE)

- **Track / Cells**: Track B (`B802-B804`)
- **Batch**: `21513-b605` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - IETF RFC 8839 (January 2021, obsoletes RFC 5245 and RFC 6336): _Session Description Protocol (SDP) Offer/Answer Procedures for Interactive Connectivity Establishment (ICE)_: https://www.rfc-editor.org/info/rfc8839/

## 1. Scope and Relationship to RFC 8445

RFC 8839 separates the Session Description Protocol (SDP) Offer/Answer signaling procedures for ICE from the core ICE protocol specification (RFC 8445), obsoleting RFC 5245 (the monolithic original ICE specification) and RFC 6336. It defines how ICE agents encode candidates, credentials, lite/full role indicators, and mismatch/restart signals inside SDP offers and answers.

## 2. The Eight SDP Attributes Defined in Section 5

RFC 8839 Section 5 defines eight SDP attributes:

1. **`candidate`** (media-level): Carries a transport address candidate (foundation, component-id, transport, priority, connection-address, port, candidate type such as `host`/`srflx`/`prflx`/`relay`, and optional related address/port and extensions).
2. **`remote-candidates`** (media-level): Lists the remote candidates selected by the controlling agent during a subsequent offer/answer exchange to confirm nominated candidate pairs.
3. **`ice-lite`** (session-level): MUST be included by an ICE-lite implementation and MUST NOT be included by a full ICE implementation.
4. **`ice-mismatch`** (media-level): Signals that the default destination (`c=` / `m=` address and port) in the received offer did not match any `candidate` attribute (typically due to a signaling intermediary rewriting SDP).
5. **`ice-ufrag`** (session- or media-level): Carries the ICE username fragment used in STUN connectivity-check authentication.
6. **`ice-pwd`** (session- or media-level): Carries the ICE password used for STUN message integrity.
7. **`ice-pacing`** (session-level): Indicates the minimum interval (in milliseconds) between outgoing connectivity checks (replacing RFC 6336).
8. **`ice-options`** (session-level): Advertises supported ICE extensions (for example, `trickle` for Trickle ICE).

## 3. Offer/Answer State Transitions, Mismatch, and Restarts

- **ICE termination on mismatch or unsupported answer**: If the answer does not indicate ICE support, or if the offerer detects an `ice-mismatch` attribute in the answer, the offerer MUST terminate ICE processing for the affected media stream(s) and fall back to standard SDP media handling as dictated by local policy.
- **ICE restarts**: An ICE restart is triggered by sending a new SDP offer containing updated `ice-ufrag` and `ice-pwd` values (which causes both agents to discard old check lists and start fresh connectivity checks while existing media can continue flowing until new pairs are nominated).
- **Spec-gen and WebRTC signaling implications**: Validators auditing WebRTC or SIP/SDP signaling implementations should verify mutual exclusivity of `ice-lite` vs. full-agent behavior, strict credential rotation on ICE restart, and proper handling of `ice-mismatch` when traversing legacy SBCs or ALGs.
