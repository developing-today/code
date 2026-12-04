# Rust Bridge receipt lifecycle

- **Date:** 2026-12-04
- **Issue:** [#19697](https://github.com/developing-today/code/issues/19697), follow-up to #19651 and prerequisite work for #10192 P-WR-02.
- **Status:** initial Rust integration design; implementation has not started.
- **Scope:** native Rust Bridge receivers. The hosted Worker has no replay/hooks/reauthorization pipeline equivalent; a separate hosted lifecycle slice will be filed after this Rust slice, and P-WR-02 stays partial until both sides and the compatibility scan are complete.
- **Verified when:** native Bridge batches authenticated by an opaque transport receipt pass the fixed ledger, ordered hooks, commit-time authorization, and outbox lifecycle before one ordered store transaction; peer and every event author are checked for revocation before hooks and again at commit. Fleet tests prove refusal leaves the store unchanged, an exact replay is already committed, changed bytes do not reuse the operation, and one peer can relay multiple authors without changing their identities.

## Problem

PR #19699 added receipt checks at the native HTTP/WebSocket and hosted HTTP/WebSocket receive seams. The native receipt gate binds peer, binding, topic, and exact batch bytes, but currently delegates directly to `EventStore::ingest_batch`. `AdmissionPipeline::run` accepts only an `Envelope`; using `EventsAdmission` or `SyncAdmission` unchanged would require the carrier signer to sign an envelope whose payload is the Bridge batch, and would continue to couple shared signer rules to the wrong transport contract. `SyncAdmission` also covers one event per carrier and its current `Reauthorizer` receives no event-author claims.

The hosted Worker has no equivalent durable ledger, prepare hooks, commit-time reauthorizer, or outbox pipeline today. This design therefore makes the native pipeline extension a bounded slice and keeps the hosted requirement as a separate, explicitly tracked follow-up.

## Decision

Add a Bridge-specific, preverified carrier entry point that composes with the existing `AdmissionPipeline` after the Bridge adapter has validated its sealed transport receipt. The ordinary signed-envelope `AdmissionGate::admit` and `AdmissionPipeline::run` paths remain unchanged.

The Bridge adapter constructs a canonical descriptor envelope over the exact batch bytes. Its stable identity includes the Bridge domain, tenant/binding, peer key, topic, payload digest, and length. The descriptor is not treated as a peer-signed envelope: the Bridge receipt verifier supplies the transport proof, and `AdmissionGate` checks the descriptor's canonical shape, payload digest/length, signer-directory binding, tenant scope, authorizer, and domain/size policy. The Bridge adapter independently decodes every event and verifies each original chain-author signature before the pipeline begins.

The descriptor and the sealed receipt feed a stable operation ID derived from peer, binding, topic, and batch digest. The pipeline then runs its existing replay ledger, deterministically ordered prepare hooks, commit-time reauthorization, ordered commit closure, and outbox delivery. `PrepareInput` and `CommitInput` also carry immutable Bridge claims: peer ID, binding, topic, and the decoded author key set. The default reauthorizer method remains source-compatible and delegates to the current receipt/context check; the Bridge reauthorizer overrides the claims-aware method to re-check B02 peer and author revocation at the commit boundary.

The commit closure is the only writer. It calls the receipt-aware store adapter with the same raw bytes used to build the descriptor, so a later mutation of the decoded batch cannot substitute other events. The EventStore's existing ordered transactional ingest remains the commit mechanism.

## Invariants and refusal behavior

- A request cannot choose a peer, binding, or topic by supplying strings: the Bridge adapter consumes the opaque receipt from the successful HTTP proof or authenticated WebSocket/TLS transport.
- A receipt can authorize only its exact byte sequence. The adapter checks the receipt digest, canonical batch encoding, and decoded event signatures before hooks.
- The operation identity binds peer, binding, topic, and digest. Exact retry resolves through the existing ledger; changed bytes cannot alias the prior operation.
- B02 admission checks run before hooks and again immediately before store mutation for the transport peer and every event author.
- Hook veto, invalid receipt, bad event signature, unauthorized tenant/topic, revocation, or replay mismatch performs no store mutation. A commit failure remains an unknown outcome in the ledger, matching the existing pipeline contract.
- `EventsAdmission` and `SyncAdmission` keep their signer-binding rules unchanged.

## Compatibility and scope boundary

Raw EventStore ingest remains available to explicitly named compatibility and fixture callers. The normal Rust V2 Bridge receive paths must call only the new receipt-aware pipeline adapter. The P-WR-02 inventory remains `partial` while hosted V2 or compatibility paths lack the fixed lifecycle and while any normal raw caller remains.

This slice does not implement a hosted JavaScript lifecycle. It will record the exact remaining hosted work as a live, enqueued follow-up in the same delivery pass.

## Alternatives rejected

- Relaxing `EventsAdmission` or `SyncAdmission` so a transport peer may silently differ from an event author: rejected because it weakens their envelope signer contract.
- Calling `AdmissionPipeline::run` with a peer-signed envelope: rejected because the current Bridge proof transcript is not the signed-envelope preimage, and the WebSocket AUTH covers the session challenge rather than each BATCH.
- Treating a decoded event author's valid signature as proof of the transport peer: rejected because it does not establish binding or topic authority.
- Rechecking revocation only inside the commit closure: rejected because the pipeline would classify a clean refusal as a commit failure with an unknown outcome.

## Change log

- 2026-12-04: Initial design for the Rust Bridge carrier lifecycle slice after PR #19699 merged its receipt gate.

---

## 2026-12-04T18-54-00Z Decision: preserve the signed-envelope pipeline entry point

`AdmissionPipeline::run` remains the signed-envelope path and retains its full gate and signer-binding checks. The native Bridge adapter will use a separate explicit preverified-carrier entry point only after `VerifiedBridgeBatchReceipt` validates peer, tenant, topic, and exact bytes and the adapter verifies all chain authors. That entry point reuses the same replay ledger, prepare cursor, hooks, commit-time reauthorization, ordered commit closure, and outbox machinery. It does not relax `EventsAdmission` or `SyncAdmission`.

The gate's carrier variant checks canonical descriptor shape, the descriptor payload digest/length, peer/context equality, tenant authorization, and the Bridge domain/size policy. The transport receipt is the peer proof for this variant; the descriptor is not presented as a peer-signed `Envelope`. The operation ID is a domain-separated digest over peer, binding, topic, and batch digest. A claims value passed to hooks and commit-time reauthorization identifies the peer, topic, binding, and decoded author-key set. The reauthorizer checks B02 for both peer and every author immediately before commit.

This PR implements the Rust-native path only. The hosted Worker has no operation ledger, ordered hooks, or commit-time reauthorization implementation to reuse; its follow-up must add and test an equivalent durable lifecycle rather than labeling its current receipt check as complete. A separate hosted issue will be opened and enqueued in the same delivery pass. P-WR-02 remains `partial` until that issue and the raw compatibility scan pass.
