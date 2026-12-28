# Retaining a signed release on a native host

The native fixture in [#34398](https://github.com/developing-today/code/pull/34398) reopens a SQLite file but uses a test-only object store with no write exclusion. A second writer can race an inventory update. Use the same SQLite table for a native host adapter to [#32476](https://github.com/developing-today/code/issues/32476). Keep classification, account checks, encryption, retention and the decision to pin in the existing boot cache. Keep the object store separate from public ordered reads. The host owns the path, account key and policy.

Use a bounded wait for an exclusive SQLite writer and commit the encrypted rows and inventory together. A failed operation must leave the prior selection usable. Only the operation holding the lease can touch the rows in that transaction. Never expose a database connection to a guest.

Run the existing signed pack scenario on the adapter and the browser. Exercise overlapping writers including independent processes, a failed write, restart, sign-out, denial and a delayed callback. Measure cold and warm requests on actual packs. This work cannot enable a new release or offline grant.
