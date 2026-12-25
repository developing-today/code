# Research Supplement: IETF RFC 9647 - A YANG Data Model for Babel

- **Track / Cells**: Track C (`C880-C882`)
- **Batch**: `21513-b665` (`code-producer-seat`)
- **Primary Source**: IETF RFC 9647, _A YANG Data Model for Babel_ (October 2024, Standards Track), https://www.rfc-editor.org/info/rfc9647/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9647 specifies an NMDA-compatible (RFC 8342) YANG 1.1 data model for managing the Babel distance-vector routing protocol (RFC 8966) over IPv6, translating the Babel information model (RFC 9046) into concrete operational state, configuration nodes, and diagnostic actions. It highlights subtle contract boundaries between an abstract information model and a YANG schema -- most notably around read-only mandatory operational attributes and side-channel-safe cryptographic action handling.

## 2. Core Protocol & Model Mechanisms

1. **Information-Model-to-YANG Fidelity Gap**:
   - RFC 9046 mandates read-only identity attributes such as `babel-implementation-version` and `babel-self-router-id`.
   - Because YANG 1.1 cannot enforce `mandatory true` on `config false` (read-only) operational nodes in the same way as configuration inputs, RFC 9647 explicitly places the obligation on the implementing daemon to always populate those read-only nodes.
2. **Scoped IPv6 Mesh & Interface Management**:
   - Limits the data model to nodes directly useful for managing Babel over IPv6, covering interfaces, neighbor state, route tables, MAC authentication keys, and DTLS credentials.
3. **Side-Channel-Safe Cryptographic Actions**:
   - Defines sensitive RPC/action operations (such as MAC verification/testing) that require strict access control.
   - Explicitly recommends constant-time comparison between input MACs and locally generated MAC values (`Implementations SHOULD use a constant-time comparison`) to prevent timing side-channel leakage.

## 3. Design Implications for `developing-today/code`

- **Operational State Invariant Tests**: When exposing read-only status/telemetry schemas in `id-sync` or mesh routing components, schema validators alone cannot guarantee mandatory operational fields are populated at runtime; conformance tests must assert presence of required read-only fields on live snapshots.
- **Constant-Time Verification in Diagnostic Actions**: Any management RPC or test-harness action that validates MACs, tokens, or capability digests must enforce constant-time comparison rather than standard byte-slice equality.
- **Minimal Operational Surface**: Scoping management models strictly to actionable nodes (avoiding unused legacy protocol knobs) keeps state serialization compact and lowers audit overhead.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9647/`), and claims match RFC 9647.
