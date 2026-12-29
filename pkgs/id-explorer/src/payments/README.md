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

## Private checkout alarms

A dedicated purchase object opens `await scheduledPurchases(storage, options,
{ since, interval, limit })` from `purchase-alarm.mjs` before serving requests.
Use the same private SQL storage for the method adapter and purchase journal.
Pass the resulting projection to the provisional ledger and forward the
object's alarm to `host.alarm()`. Keep that alarm separate from the currency
ledger's checkpoint alarm. No binding, route or provider is enabled here.

Set `since` to a trusted UTC report watermark in whole seconds. A saved
cursor wins on restart. Each wake reserves the next wake and checks one
configured method in rotation, with at most one report and `limit` receipt
checks. The defaults are one minute and eight checks. Size the interval
and limit for the method windows and volume. A report only points to work.
The authenticated status query remains decisive, and a background check
cannot capture an approved order. Failed checks rejoin the durable queue.

A method that caches authenticated reversals calls the fourth argument of
`check(intent, reference, flags, observe)` synchronously once it verifies
the result. Call `observe(storage, save)` with the same private journal and
a synchronous function that writes the cache entry and returns the verified
reason. The host commits this write, its own observation time and pending
reconciliation together. An in-window reversal remains queued after the
deadline and blocks exchange until the provisional posting is resolved.
Reports, browser returns and method-supplied timestamps cannot backdate it.
Methods without a cache can return the authenticated result directly.

## Trusted wallet integration

`privateCheckout` in `private-checkout.mjs` opens the alarm-backed host.
It requires a fixed HTTPS origin, a trusted PublisherAccounts instance and
a synchronous lookup from a direct principal to its verified wallet key.
The caller supplies the same registered units, verified policy, private
method adapters, catalog and signing callbacks as `purchaseHost`. Use
`createSteamMethod` with an operator-supplied transport and verified
account link. There is no implicit network transport or key lookup.

The trusted wallet calls `mountPrivateCheckout` from `checkout-client.mjs`
with the authenticated buyer key, selected offer, trusted method metadata
and wallet approval callback. For a return, supply only the purchase ID in
place of the offer. The wallet refetches the signed terms from the private
session. Navigation and reload cannot authorize capture. The buyer must
explicitly confirm return, and the adapter checks the live wallet again
before finalizing. Background reconciliation remains independent of login.

The same-origin POST handler at `/private/purchases` is private to this
composition. Keep it outside public routing and guest capabilities. Run
`node test/purchase-view-browser.mjs` for the browser round trip through
the private handler and simulated publisher transport.

Opt in to wallet balance display with `balances: true` on the trusted
client and a private `balanceToken` resolver on the host. The host reads
both ordinary accounts through the currency library with independent
account grants. Registry labels, unit IDs, freeze status and available
and held amounts stay separate for each currency. The host rechecks
both grants and registry heads before returning either result. Hiding
or refreshing the wallet clears the display. No purchase action runs
during a balance read.

## Explicit holder exchange

The private checkout can offer an exchange once the owner policy's
method window has elapsed. Enable it only with a trusted coordinator,
the signed owner-order host or an independent conversion verifier,
and private exchange settings. The settings provide the reference
actor resolver `ledger(unit)`, the operator-selected offer lifetime in
milliseconds and a separate `approve(record, buyerSignature)` callback
for the currency owner. The client needs a trusted copy of the verified
policy and an `approve(order, hold, signal)` callback in its `exchange`
option. Neither server nor marketplace receives the holder's key.

The holder reviews the actual units, owner, amount and expiry, then
signs both the bilateral order and the exact provisional hold. A fresh
issuance trace limits the offer to the amount still held by that buyer
from that purchase. The host checks for spending before requesting the
owner's signature and checks again at admission. A changed offer needs
a new review. No price desk or automatic exchange runs here.

An admitted order is durable before either currency can reserve funds.
A private wake processes at most one interrupted order alongside normal
payment reconciliation. It delivers the existing joint decision or
requests a refund if no decision survived. Neither outcome can switch
after the decision is signed and saved. Review the order again after a
lost reply. The wallet does not expose a half-applied exchange.

## Private marketplace

Use `privateMarket({ env, market, listings, accounts, origin, walletFor })`
for same-origin POST requests to `/private/marketplace` in a private host.
Pass the registered `marketHost` and its `MarketListings` source. The host
maps each direct, signed-in publisher session to its own wallet key.
Catalog pages retain the caller's classification ceiling. An instant
purchase requires a published seller listing and a current seller offer
addressed to this buyer. Delayed delivery continues to use escrow.

Mount `mountPrivateMarket` in the trusted wallet with its buyer, operator,
catalog home signer, trusted currency resolver, session check `current`,
abort signal and buyer approval callback. The wallet verifies the seller
and listing evidence and displays terms, price and fees. Separate clicks
sign the acceptance and the payment. Retain the order ID in the private
wallet so an interrupted purchase can reopen on that order.

After a lost reply, **Check purchase status** looks up the ledger's
settled transaction even if the first signed order event has yet to
commit. **Finish delivery** sends only the order and transaction IDs.
The host checks the buyer's current wallet, historical listing access
and that exact posted payment before completing any missing delivery
events. This action cannot submit a debit. A seller withdrawing an offer
does not erase an existing receipt. Access to an item still requires a current grant check on
each use, including after a refund or chargeback. No game RPC or public
marketplace route is installed.

### App-initiated payment for an accepted order

For the private reference backend, pass `market.marketplace(orderFor)` as
the trusted currency library's `marketplace`. Use the same `marketHost`,
`env.MARKET_ORDERS`, app registry and ledger actors in one process. The
synchronous `orderFor({ app, world, key, account, unit, listing_id })`
returns the exact signed order ID selected for the authenticated reader
and app, or null when this session cannot pay it. Keep the selection
stable through delivery. Recheck the reader's live session, wallet and
app permission every time. Never take the selection from the guest.

After seller offer and buyer acceptance, `app.quote({ unit, listing_id })`
returns the order ID as the quote ID, buyer price, seller, fee and expiry.
Use that quote ID with `app.purchase`, an idempotency key, a valid-until
time no later than the order expiry and mode `direct` or `delegated`.
A direct payment needs a wallet signature. Delegation uses the signed
purchase grant and prompts separately where its conditions require.
Every payment also needs a signed app proposal. The ledger checks the
order and current selection again while committing the debit and fee.
Only the order ID returns to the app. Use the wallet's existing status
and delivery recovery for a lost reply.

This adapter covers instant digital orders, including policy-approved
provisional purchases. It cannot create an order or fund delayed delivery.
