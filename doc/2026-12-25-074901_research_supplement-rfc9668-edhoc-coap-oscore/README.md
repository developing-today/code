# Research Supplement: RFC 9668 - Using EDHOC with CoAP and OSCORE

- **Batch / Track**: 21513-b669 / Track H (H883-H885)
- **Primary Source**: IETF RFC 9668, *Using Ephemeral Diffie-Hellman Over COSE (EDHOC) with the Constrained Application Protocol (CoAP) and Object Security for Constrained RESTful Environments (OSCORE)*, Proposed Standard, November 2024
- **Authors**: F. Palombini, M. Tiloca, R. Hoglund, S. Hristozov, G. Selander
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9668/ (DOI: 10.17487/RFC9668)
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9668 specifies how constrained endpoints run the lightweight Ephemeral Diffie-Hellman Over COSE (EDHOC, RFC 9528) authenticated key exchange over the Constrained Application Protocol (CoAP, RFC 7252) to establish an Object Security for Constrained RESTful Environments (OSCORE, RFC 8613) Security Context. Beyond defining standard CoAP transport bindings for EDHOC messages, RFC 9668 introduces a round-trip optimization that piggybacks EDHOC `message_3` with the first OSCORE-protected CoAP request, reducing key establishment plus the initial protected application transaction to two round trips.

## 2. Protocol Mechanics & Transport Binding

### 2.1 CoAP EDHOC Option & Combined Request Optimization

- **Two-RTT Combined Flow**: In the forward message flow (CoAP client acts as EDHOC Initiator, CoAP server acts as EDHOC Responder), the client can combine EDHOC `message_3` and the first OSCORE-protected CoAP request into a single CoAP message.
- **CoAP EDHOC Option Properties**:
  - Critical, Safe-to-Forward, and part of the Cache-Key.
  - Class U (unprotected) with respect to OSCORE so the Responder can recognize the combined trigger before decrypting the OSCORE layer.
  - Empty option value, repeatable: false (must appear at most once in a CoAP request).
- **Flow Constraint**: The combined `message_3` + OSCORE request optimization applies strictly to the forward flow; reverse message flows cannot use the EDHOC CoAP option to piggyback `message_3`.

### 2.2 Combined Authentication Strength

- Combining the 64-bit MAC inside EDHOC `message_3` with the 64-bit AEAD tag of the first OSCORE-protected CoAP request yields 128-bit online authentication strength for the initial protected transaction without inflating constrained link-layer frames with a separate handshake turn.
- Replay and freshness protections inherit from OSCORE partial IVs and EDHOC ephemeral key derivation; endpoints must derive the OSCORE Master Secret and Master Salt via the EDHOC-Exporter interface before processing the piggybacked application payload.

### 2.3 IANA Registry Governance

- Defines registration policies for authentication credential types used in EDHOC/CoAP/OSCORE deployments:
  - Range `-24` to `23`: Standards Action With Expert Review.
  - Ranges `-65536` to `-25` and `24` to `65535`: Specification Required.

## 3. Architectural Applicability to developing-today/code

- **Constrained Edge & Fleet Telemetry (`fleet`, `id`)**: When edge nodes bootstrap authenticated sessions over lossy or low-MTU links, collapsing final handshake confirmation with the first authenticated RPC mirrors RFC 9668's 2-RTT forward-flow design.
- **Explicit Outer Trigger Flag**: Signaling combined handshake-plus-payload packets via a critical, single-occurrence outer header (Class U) ensures receivers never misinterpret a combined frame as a plain encrypted request and fail cleanly if unsupported.
- **Credential Registry Discipline**: Separating compact, high-scrutiny credential encodings from extended specification-required identifiers keeps wire headers small while allowing ecosystem extensibility.

## 4. Verification & Handoff Notes

- Strictly additive documentation supplement; no runtime code, Cargo manifests, or build files modified.
- `compiled_by_producer: false`; integrator should verify clean `git am --3way` application and markdown hygiene.
