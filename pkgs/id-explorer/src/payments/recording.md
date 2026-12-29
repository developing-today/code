# Verifying a transfer recording

A `transfer-recording` is an immutable graph file with format `record`
and label `id.ledger/transfer-recording/v1`. Its single source is the
operator's published checkpoint descriptor. The JSON payload contains the
public record and its Ed25519 authority signature under domain `recording`.
Use the ledger's canonical `signingBytes` for signatures. The graph address
covers the exact encoded file.

## Producer

Call `createRecording({tx, proposal, settlement, checkpoint, secret, policy})`
inside the authority after verifying the journal prefix through the signed
checkpoint tip. Pass the exact stored proposal, signed settlement journal
entry, published checkpoint including its binding, and authority signing
key. The resulting signature attests that this settlement's sequence and
entry hash belong to this checkpoint. That claim relies on the authority
which scanned the ordered journal. No Merkle proof is implied.
`recordingObject(signed)` returns the descriptor ID, file and bytes.

The projection binds the signed intent through the settled output digest.
The issuer rechecks the ordered operations, actor signatures and historical
capability chain commitments. The graph contains public IDs, scoped actor
references, monetary postings and applicable transaction links. Hold terms,
funding references, caller credentials, private grant paths and device
metadata stay outside the projection. A provisional currency uses its unit
identity. Conversion records an exchange.

## Public verifier

`verifyRecording({id,file,bytes}, options)` needs the following independently
sourced inputs.

- Supply the expected `tx_id`, `unit`, operator signer `operator` and
  authority key `authority`. Obtain the keys from the trusted operator
  namespace. Never derive the pins from the file under inspection.
- `resolve(name)` returns `{record,signature,binding}` for the actual
  checkpoint in that namespace. Preserve the exact JSON field order.
  The binding must include the resolved `target`, `name`, `namespaceId`
  and `claimId`.
- `lookup(unit, tx_id)` returns the current public verification response
  including `recording`, the descriptor ID. Use the authoritative lookup
  for freshness. A previously copied response cannot prove that no later
  signatures or contestations exist.
- Optionally supply `now` in Unix milliseconds for receipt deadlines.

Inspect `elements` to distinguish content, authority, checkpoint, lookup,
outputs, amounts, counter-signatures and contests. Missing evidence may
leave other checks verified. The aggregate `verified` requires all applicable
checks to pass. It allows honestly reported unsigned parties and approved
withholding. A valid recording can still be contested. Read `contested`
and each party's `receipts` entry separately.

For public transfers, charges, grants and instant orders, both publication
and verification reconcile each gross debit, net credit and fee in order.
A mismatch marks `amounts` broken even when the output signature verifies.
A rotated app can retain its original treasury address. Checking that
identity link still requires historical app binding evidence.

The immutable recording names the signed output digest that later evidence
binds. Each result signature, contestation and appeal is an independent
signed journal event. Per-leg `legs` labels distinguish both-signed,
one-signed and unsigned. `counts` gives exact transaction-level totals.
If multiple signatures on a transaction with more than two parties exceed
this vocabulary, the global `countersignatures` label is null. A Class B
confirmation also names the next intent. Class C expects no acknowledgment.

## Amount visibility

Amounts are public by default. The inactive withheld format requires an
explicit operator signature over `{unit, operator, tx_id, digest,
visibility: "withheld"}` using domain `recording-visibility` for this
transaction only. The graph then carries the commitment and signatures
without amounts or postings. Activation requires the corresponding admin
decision and a redacted lookup with `visibility: "withheld"` that omits
the full signed output body. The verifier reports withheld amounts and
outputs because it cannot recompute an undisclosed output set. The
current host never enables this path.

Run `node --test test/payments-recording.test.mjs` in `pkgs/id-explorer`
on Fleet or CI.

## Public owner conversion check

Use `verifyPublicConversion` with a registry-pinned verified policy and
the transaction IDs of the issuance, conversion and release. The lookup,
name resolver and blob reader have the same interface as
`verifyPublicPayment`. Use only public reads. No method credentials,
buyer session, private order, or signing key belongs in this call.

Check the three individual reports as well as `pair`. Each payment
must independently pass its checkpoint and output verification. Pairing
also requires a matching issuance ID and policy, the method window,
opposing holds for one exchange, a shared time, exact amounts,
and corresponding escrow debits, sink and recipient. Missing evidence
cannot establish a pair. A verified historical pair confers no right to
reserve funds, convert again or resume a contract. Those decisions
still require current authority and a complete journal.

When the two deliveries have different timestamps, supply the trusted
coordinator public key as `coordinator` and the signed release evidence as
`proof`. The proof contains only the coordinator's signed decision and
the two ledger-signed application receipts. The decision must precede
or coincide with both deliveries. Its time controls the method window.
A supplied pin or proof always requires this full verification, even if
the timestamps happen to coincide.

## Historical owner releases

The private purchase host admits both signed sets of terms through
`ownerOrder` against a fresh, authenticated issuance trace. Reservation
still requires that exact tip at the provisional participant. Recovery
does not create an exchange or permit a fresh hold without admission.

When an exchange coordinator is present, replay needs its completed
release. `completedRelease` authenticates the original holder and owner,
the two prepared proofs, the signed decision and both application
receipts. The purchase host checks the signed terms and matches the
decision time, exchange ID, unit authorities, purchase and descriptor
pins against the same bytes verified by `verifyPublicConversion`.
An incomplete decision or a missing counterpart recording prevents
replay. Retry after the normal checkpoint publisher catches up. No
replay step submits a settlement or publishes the private order nonce.

## Public purchase return check

For a hosted reversal, call `verifyPublicReturn` with the verified policy,
buyer public key, purchase ID, issuance transaction ID and `revocations`
in settlement order. Supply the same public readers as for conversion.
The result reports each verification separately. Aggregate verification
requires that the revocation postings cover the exact original amount,
refer to that specific issuance descriptor and use one signed observation
inside the method window. A delayed debit can still satisfy that rule.

This check covers up to 64 revocation transactions per request. Missing
batches, an incomplete amount or missing publications cannot establish
the aggregate. Read each report's contest and signature status separately.
The check covers currency postings only. Entitlement withdrawals and the
complete private allocation trace have their own authorities.

## Private receipt inbox

A trusted wallet can mount `mountReceiptInbox` from `receipt-inbox.mjs`.
Supply the authenticated `account`, currency `unit`, pinned `authority`,
an abort `signal` and a synchronous `current(account, unit)`. Abort on
logout, permission loss or wallet change. The host's `phase(tx_id)`
supplies the existing review loader, phase signer and optional successor
intent. The user may explicitly contest even a matching result. The
separate `signEscalation(record)` signs only the
`escalate` domain on a direct user action.

Bind `privateReceipts` from `private-receipts.mjs` at the same origin's
private POST path `/private/receipts`. A host provides its account catalog,
wallet resolver, LedgerCore, pinned unit operator and authority, public
graph readers, a synchronous per-wallet `allowed(account, unit, tx_id)`
check and `audiences(account, unit, tx_id)` returning permitted escalation
destinations. Use only world review until an applicable referral.
The ledger independently enforces routing. A late acknowledgment and an
escalation retain the original settlement. An escalation or an elapsed
deadline never removes a pending item.

A private notification may supply `tx_id` when mounting the inbox.
The `locate` action takes exactly the wallet account, unit and transaction
ID. It looks up one unresolved party by transaction ID, using the same
conditions as the regular queue. It returns only that item and its
selection cursor, including for receipts beyond page one. A resolved
or non-applicable receipt returns no item. Verification and escalation
reopen the authenticated page. Refresh stays on the selected transaction
even after the party signs or contests. The phase loader and signer must
also enforce current access and bind the transaction independently.

Queue responses contain only receipt coordinates, timing, publication
reference and audience status. Select a receipt to check the published
recording against the operator namespace and current authority response.
The verification panel reports each element separately. A missing
checkpoint leaves the receipt available for review. Neither publication
nor settlement waits for an acknowledgment. The inbox never exposes
private intent, admin identities or signing material to an app. Amounts
remain public by default. This adapter does not activate withholding or
install any route on a public worker.
