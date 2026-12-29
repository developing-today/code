# Seller currency listings

A world treasury can list its signed offer in the seller catalog.
The existing desk and registry determine the pair, permitted funding
and rate. The operator desk remains closed. The private host supplies
the ledger and authenticated catalog.

1. Commit the signed opening on the world desk. Read the corresponding
   graph file with `desk.object(offerId)`. Store it under the seller's
   access policy alongside the terms. Publishing a listing grants no
   access to either file.
2. Configure `MarketListings` with `currency: id => desk.resolve(id)`
   and give that catalog to `CurrencyDesk` as `listings`. The ordinary
   graph reader must verify the descriptor, visibility and current access.
3. Sign the seller listing with purpose `currency`, fulfilment
   `instant-digital` and the single offer ID in `objects`. Copy the
   exact payment unit and amount from the signed offer. Its window must
   contain the listing window. The catalog rejects an expired or
   withdrawn offer and excludes this path from entitlement checkout.
4. Resolve the buyer from the authenticated host. Use
   `desk.quoteListing(listingId, buyer)`. Bind both signatures to
   the returned listing, offer, parties, units, amounts, funding and
   expiry together with a fresh `idempotency_key`. An ordinary desk
   quote cannot authorize a listing order.
5. Call `desk.authorize(signed)` and `exchange.settle(order)`. Each
   unit holds its exact leg. Both units follow one durable decision.
   A change to the listing, seller authority, offer or access before
   commitment prevents a new release.
6. For an admitted order interrupted by a crash, the trusted coordinator
   can call `exchange.recoverListing(orderId)`. It derives both units
   from the signed journal. Without a committed decision it refunds
   the holds. A committed release survives later withdrawal. Repeated
   recovery cannot pay either party again.

The private service does not publish a rate, expose a public checkout,
or transfer real funds. Keep reconciliation handles inside the trusted
coordinator. The Fleet exercises use two separate SQLite units and
independent keys.

```sh
node --experimental-transform-types --test test/payments-exchange*.test.mjs test/payments-market*.test.mjs
```
