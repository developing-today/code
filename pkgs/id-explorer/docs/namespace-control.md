# Transfer and dispute interface

The private catalog runs #32493 and #32494 against the same transaction.
The only accepted input is a signed command. The catalog verifies the
actor signature, pins the host key and the current era, obtains its own
authorization receipt and rechecks authority under the SQLite write lock.
A refusal rolls back the journal and every projection together.

Both handlers receive the same synchronous context. They must throw on
invalid input and return a JSON description of the applied outcome.

- `sql(query,...args)` returns an array of rows from the account catalog.
- `event` contains `schema, actor, namespace, era, operation, at, nonce, data`.
  The actor is one authenticated ID account. The namespace and era are
  graph IDs. Each handler validates the exact fields of its own data.
- `id` is the graph ID of the countersigned command. `now` is the server
  time in integer milliseconds. `trust` supplies synchronous, verified
  account, group and operator evidence. No evidence is taken on trust
  from command data.
- `root` and `lookup(namespace)` return the current
  `{namespace, owner, era, classification, claimClass, raw, normalized}`.
  `acts(principal)` tests the current actor's direct authority for this
  operation. It never accepts a delegate. `operator` is a trusted boolean.
- `freeze(namespace)` returns `none`, `control` or `full`. All voluntary
  transfers and merge operations must test every affected namespace.
  The default control freeze permits reading and flags new publications.
  Emergency full freezes also block reads and publication.
- `move(namespace, recipient, reason)` changes the ownership era, clears
  verified status and records both principals. Only an adjudicated
  forced transfer can bypass a dispute freeze. The dispute handler
  invokes `force(recipient)` within the operator decision transaction.
- `priorOwner(account)` reads historical ownership. `rename(raw, until)`
  installs the replacement and a bounded redirect. `revokeClaim()`
  withdraws the string. Neither rewrites original signed receipts.
- `record(id)` reads a prior signed command and receipt by graph ID,
  including `event` and `now`. It is private to the transaction.

The existing account primary is permanent. Explicit, authenticated
account consolidation can preserve it as an alias under the survivor.
Federation links alone never trigger consolidation. The server records
the change without handling payment or providing a reversal window.

## Dormancy and succession

The #32495 catalog records operator detections on a signed `detect`
command. An unused name becomes eligible after 90 days. A used one
requires 24 calendar months of verified account inactivity. Policy can
change the timers. A notice at 12 further months changes no ownership.
The private `dormant` list checks the current era, classification and
use before displaying a record. Delivery uses a separate notice outbox.

An interested account signs `request-claim`. A separate owner or operator
signature approves that request. A stale request cannot transfer a name.
A succession designation names a successor and a graph commitment to the
conditions. Its owner can cancel it. Only an operator can activate it,
after independent verification of the current conditions. Recovery without
a designation goes through the dispute process.

Standing facts record a direction and evidence. They confer no rights or
holding quota. The independent bulk rate policy defaults to 64 successful
new claims per account in a rolling minute. Supply `bulkPolicy` with
`limit` and `windowMs` to configure this at the authority. Failed writes
and idempotent retries consume no additional capacity.
