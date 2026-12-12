# Peer-authenticated Bridge batch admission

- **Date:** 2026-12-04
- **Issue:** [#19651](https://github.com/developing-today/code/issues/19651), prerequisite slice for #10192 P-WR-02.
- **Status:** implementation design; no production behavior changed by this record.
- **Verified when:** each native and hosted Bridge receive path can only commit a batch after validating an opaque transport-authentication receipt for the peer, binding, topic, and exact canonical batch digest; each event's original chain-author signature is checked independently; refusal leaves the store unchanged; a valid multi-author batch commits in order; exact replay is idempotent and altered bytes under the same operation identity refuse. Fleet runs cover native and hosted receivers. P-WR-02 remains partial until the non-test raw-caller scan is clean.

## Problem

Bridge authenticates a peer at the HTTP request or WebSocket session layer, then sends batches containing independently signed events. Native `BridgeStore::bridge_ingest` and hosted `BridgeStore.ingestBatch` currently receive raw event bytes and write them outside the fixed admission lifecycle. Existing `EventsAdmission` and `SyncAdmission` bind their signed-envelope signer to the event author, which is too restrictive for a Bridge peer relaying events by several authors. Weakening those shared signer rules would conflate transport identity and event authorship.

## Decision

Add a Bridge-specific opaque batch-receipt path. The transport verifier mints a receipt only after it establishes the authenticated peer and leg. The receipt carries:

- authenticated peer identity (the bound ID key for signed client requests, or the verified Bridge endpoint for a TLS response);
- binding/tenant scope and the specific topic/leg (`http/push`, `http/pull`, or authenticated WebSocket session);
- digest, byte length, and event count for the exact canonical batch bytes.

Receipt fields are private; raw caller strings or a decoded batch cannot construct a verified receipt. HTTP verification derives it from the body-bound Bridge proof. WebSocket verification stores the peer only after the challenge/AUTH proof succeeds and binds each later BATCH to that session identity and its exact bytes. Native pull receivers derive the receipt only after the Bridge HTTP/WebSocket transport has authenticated the configured endpoint, and bind it to the local binding and response batch.

A Bridge-specific admission adapter consumes the receipt. It validates the digest against the exact bytes, binding/topic policy, and each event's chain-author signature, then runs the fixed replay, prepare, reauthorization, and commit lifecycle before the store applies events in order. The operation identity binds peer, binding, topic, and batch digest. The adapter keeps peer identity separate from the event authors and leaves the general `EventsAdmission` and `SyncAdmission` signer-binding rules unchanged.

The hosted Worker follows the same contract: HTTP push gets a receipt from `bridgeProof`; the WebSocket receiver creates receipts only from the authenticated session; `BridgeStore` refuses unreceipted batches before mutating SQLite. The native and hosted implementations share the refusal, multi-author, and replay oracles.

## Compatibility and inventory

Any retained raw V1 compatibility entry point is named explicitly and tested. No normal V2 receiver calls raw `EventStore::ingest_batch` or `BridgeStore.ingestBatch`. P-WR-02 stays `partial` while a production raw compatibility receiver remains; it becomes `gated` only after the non-test caller scan is clean and the bypass oracle passes.

## Alternatives rejected

- Relaxing `EventsAdmission` or `SyncAdmission` so a carrier signer can silently differ from the event author: rejected because it weakens their shared signed-envelope contracts.
- Trusting decoded event authors alone: rejected because a valid event signature does not establish which Bridge peer, binding, or topic supplied the batch.
- Accepting caller-supplied peer/binding/topic fields: rejected because those fields can be forged independently of the transport proof.
- Committing events before receipt/topic/policy checks finish: rejected because a later refusal would leave unauthorized retained data.

## Change log

- 2026-12-04: Initial receipt and admission design for #19651; the native and hosted transports mint the same semantic receipt after their own authentication checks.
