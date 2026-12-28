# Per-currency ledger

The trusted Worker calls `cloudflareLedger(env, unit)` for an internal
`LedgerCore` handle. The Worker has no public payment route in this slice.
The SQLite Durable Object binding uses the exact currency ID as its name
and verifies it on entry. An unregistered currency or missing signing
material fails closed.

## Inputs to the authority

The private reference backend reads a trusted `LEDGER_UNITS` object keyed
by currency ID. Each entry holds `issuer`, `operator`, `operator_capability`
and `authority`. The first three identify the mint signer, the operator
signer and its instrument authorization. The last pins the public key for
signed outputs, log entries and graph checkpoints. All signer IDs are raw
Ed25519 public keys encoded as lowercase hex. The corresponding authority
private key is the Worker secret `LEDGER_SIGNER` in PKCS#8 hex. The test
fixture creates temporary keys. No unit or key is provisioned by this change.

The unit can include `apps` mapping app keys to treasury controllers,
`disabled_keys`, `revoked_grants` and `fees`. The leaf signer for a delegated
or app-self operation must be in `apps`. A revoked grant cannot authorize
an operator action even when the operator key is still active. These are
trusted inputs until the registry and app binding adapters land. Fees default
to zero basis points and a zero flat amount. Rates round down in integer
units per payment leg. The first fee-bearing leg accounts for the
transaction's flat fee. Each leg commits its expected fee, including a
zero when omitted, and receives an itemized signed fee posting.

## Calling LedgerCore

- `submit({intent, signatures, chains})` proposes an ordered batch. Every
  required party signs the same intent, including its unit, submission ID,
  caller, idempotency key, expiry in Unix milliseconds and ordered ops.
  Amounts use positive decimal strings up to the unsigned 128-bit maximum.
  No conversion to floating point occurs. Authorization and settlement
  happen in one serialized operation. Retrying returns the recorded result.
  A rejected signature cannot reserve another account's nonce.
- `account(id)`, `hold(id)` and `transaction(id)` return internal records.
  A basic hold credits the owner's held balance. The signed
  `custodian: "escrow"` option credits the pool instead. Each release or
  refund consumes a hold exactly once for its amount. The trusted
  operator's signed condition decision supplies the release authority.
  Order facts and automatic expiry decisions belong to #32540.
- `log(after, limit)` reads signed journal entries in ascending sequence.
  Compensating a payment appends a link. The original signature still
  verifies over the original result, excluding its projected `reversed_by`.
- `checkpoint()` publishes the signed tip and aggregate system balances
  under the operator namespace. The first submission after a checkpoint
  schedules an alarm for the next hour. Publication retries reuse the
  durable pending bytes and binding. A graph outage leaves local accounting
  intact. A verified checkpoint uses a reserved binding rank under the
  operator's primary namespace and retains its exact signed bytes. Ordinary
  names, including lookalike paths, keep their 10,000-row allowance. Existing
  bindings retain their original rank and history.

  Each registered currency can publish four new checkpoints over a rolling
  hour under that operator (#32710). This covers the hourly tip, a pending
  retry and catch-up, with room for a manual publication. The budget uses
  publication time. The signed checkpoint retains its own timestamp. An
  identical retry returns the original binding without spending a slot.
  An exhausted budget leaves the exact pending record for the next alarm.
  Other currencies can still publish. A conflicting signed tip at an already
  bound count fails and requires investigation.

Each batch commits atomically within one currency. Multi-currency
coordination belongs to #32579. Delegation verifies signed payment scopes
under the Meadowcap attenuation rule, including path prefixes, op classes,
currency, depth, expiry and per-transaction and cumulative caps. Unknown
conditions are rejected. The broader currency-library condition language
belongs to #32554. The [payments authority](authority.md) handles caller
access, operator instruments, appeals and result signatures (#32537).

## Currency registrations in the graph

A private catalog can call `publishCurrency(storage, env, unit)` after
admission or on retry. It writes the existing signed registration and
control objects to the names shard. The operator's primary namespace owns
`currency/<unit hash>`. The hash is the same unit commitment used by
checkpoints. The newest registry binding points to the latest published
event. Each control commits to its predecessor. A regular name or version
with the same spelling cannot advance the registry.

Each invocation advances up to eight links and returns `pending` when
there is more to publish. The last binding is the retry cursor. Every
link consumes a regular slot in the existing namespace quota. A full
quota or a graph outage can delay publication. Local controls continue
to govern movements immediately. An old graph view never authorizes
a payment.

The independent reader needs the operator, trusted account home,
platform and requested unit. Supply `resolveName` and `readBlob` from
the graph read API and independent treasury and appeal authority where
applicable. `readCurrency` requires trusted `currency_id` and
`registry_head` pins and checks the current binding twice. It verifies
the primary claim, exact object bytes, all signed predecessors and each
control transition. Its default limit of 64 events can be raised up to
the namespace quota. Incomplete history fails the read.

For a past payment, `readPaymentCurrency` verifies the existing signed
outputs from `lookup(unit, tx_id)` against a separately pinned ledger
authority. It returns the requested historical state and the published
head separately. This proves the currency terms attached to the payment.
It cannot establish freshness beyond the caller's trusted pins.

For supply at a specific ledger count, `readCurrencySupply` joins
the registration to a checkpoint under the same primary claim. Pass
the current registry pins, ledger authority and count. The reader
checks the signed issuance, revoked and escrow totals without a local
registry or a privileged ledger handle.

## Verification

Run `node --test test/payments-ledger.test.mjs test/payments-checkpoint-quota.test.mjs test/r2-cdn.test.mjs` in
`pkgs/id-explorer` with the Worker dependencies installed on Fleet or CI.
The conformance function in `test/payments/conformance.mjs` takes a backend
factory. It exercises the public contract of the internal handle. The
reference backend fixture uses isolated workerd SQLite Durable Objects,
D1 and R2. Separate checks inject a journal failure and compare generated
ordered postings against a small integer model.
