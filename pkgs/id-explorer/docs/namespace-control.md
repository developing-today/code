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
