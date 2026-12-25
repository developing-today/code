# Deletion request authority and delivery attestation (#26543)

## Request and intent

Issue [#26543](https://github.com/developing-today/code/issues/26543) identifies that the graph deletion state machine accepted caller-chosen actor labels for grant and decline, even though its evidence signature only proved that a key signed that label. It also calls out mutable/reused request identities, a reasoned retry that could omit its delivery envelope, and the grant evidence action name.

This design closes the local state-machine authorization boundary without implementing graph authority discovery or network delivery. The trusted delivery boundary must resolve tag authors, group administrators, and server owners, then attest to that exact recipient set.

## Design

- A server constructs its local `DeletionStateMachine` with the configured delivery-service public key via `with_delivery_authority`. `new` intentionally has no delivery trust anchor and therefore refuses reasoned requests.
- `sign_request_delivery` signs a canonical payload containing the object ID, request ID, reason, recipient Ed25519 keys, and delivery signer. The state machine verifies the signature against its pinned key before accepting or extending a reasoned request.
- Grant and decline require the action signing key to be one of the attested recipients. The evidence actor is the canonical `ed25519:<public-key-hex>` identity derived from that signing key; the caller-supplied label is not used as authority.
- Request IDs are stable: an exact retry of an existing delivery is idempotent, a legacy `Request` can be upgraded with its first attested envelope, a changed envelope is rejected, and a declined request cannot be reopened with a reused ID.
- A grant is recorded as `delete_request_granted`, distinct from policy/admin deletion and recognized as a true-delete event by the federation verifier.

The machine does not discover real authorities. The code that resolves the authority directory must treat the delivery signing key as a server trust anchor and must attest only recipients derived from authoritative tag, group, and server-owner state. No production caller of this local API exists in the current tree; this caller contract is therefore explicit at the API and constructor boundaries.

## Verified when

- An untrusted signer cannot author a delivery attestation, even in a single atomic request-plus-grant batch.
- A trusted delivery attestation with a recipient key is accepted, but a non-recipient or a forged actor label cannot grant or decline.
- Request-ID reuse, envelope mutation, and retry without a retained envelope have deterministic tests; grant evidence and federation recognition use `delete_request_granted`.
- Focused `id-core` deletion tests, the `id-events` deletion model test, federated-delete tests, and rustfmt check pass.

## Implementation notes

An initial key-membership-only check was rejected during adversarial review: the caller could choose its own key in `delivered_to`, making membership meaningless. The pinned delivery attestation is the provenance proof that closes that path. Authority discovery remains outside this bounded slice.

---

## 2026-12-16T18-35-25Z Update: implementation and focused verification

Implemented the pinned delivery attestation, authenticated signer checks, stable request IDs, legacy-request envelope upgrade, and the `delete_request_granted` action name. The registered tests now include the full `id-core` graph-deletion integration set.

Verified with `cargo test` for the three changed `id-core` integration targets, the three other graph-deletion integration targets, the `graph::federated_delete` unit tests, and `id-events`'s `deletion_state_machine` model test. Rustfmt check passes for the six changed Rust files. The global suite-registry checker still reports 91 unrelated pre-existing unwired test suites; no deletion test appears in its violation output after registration.
