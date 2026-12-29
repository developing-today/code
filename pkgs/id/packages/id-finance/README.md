# ID finance utilities

Use `UnitPrice.compare(left, right)` to compare package prices without
rounding. An offer contains `cost_minor` (integer minor currency units,
such as cents) and a positive `quantity`. Convert both offers to the
same currency and quantity unit **before** comparing. For example, 299
cents for three items is slightly cheaper per item than 399 cents for
four, even though both prices round to 100 cents per item.

`UnitPrice.fraction(offer)` returns reduced numerator and denominator
for an exact unit price. Either API reports `ZeroQuantity` when division
is undefined. The portable `id-foundation` ratio implementation handles
integer boundary values without a cross-product overflow. No exchange
rate, tax, shipping, discount, or unit conversions are applied here.
Existing apps have not yet migrated.

`UnitPrice.cheapest_indexed(offers)` returns the lowest exact unit price's
offer and its zero-based input index so a caller can highlight the original
row. It keeps the first equal-price offer and rejects the entire list if
any quantity is zero. Use `cheapest` if only the offer is needed.

`UnitPrice.whole_pack_cost(offer, required)` finds how many whole packs
of that single offer meet the requested quantity and reports purchased
units and exact cost. For example, buying at least five units from a
299-cent three-pack requires two packs, six units, and 598 cents.
Unrepresentable totals are refused. It does not mix offers or add fees.

`UnitPrice.cheapest_whole_pack(offers, required)` compares the exact
totals when buying whole packs from just one offer. It returns the
winning offer, its original index, and its total packs, units, and
minor currency cost. The first offer wins an exact cost tie. Malformed
or unrepresentable offers refuse the comparison with their input index.
Cheapest per unit can differ from cheapest total; no mixed offers, fees,
or real purchases are modeled.

`UnitPrice.affordable_whole_packs(offer, budget_minor, pack_cap)` returns
the largest whole-pack purchase within both the budget and the pack cap.
For example, a 299-cent three-pack, 600 cents, and a cap of four packs
produces two packs, six units, and a 598-cent cost. Free packs are still
limited by the supplied cap. An invalid quantity or unrepresentable
unit count is refused; an insufficient budget returns zero packs.

## Validation, comparison, and surplus helpers (`UnitPrice`)

- `UnitPrice.is_valid(offer)` — `Bool.True` when `offer.quantity > 0`.
- `UnitPrice.is_free(offer)` — returns `Try(Bool, [ZeroQuantity])`, `Ok(Bool.True)` when `cost_minor == 0`.
- `UnitPrice.better(left, right)` — returns `Try(Offer, [ZeroQuantity])` with the lower unit price, keeping `left` on ties.
- `UnitPrice.priciest_indexed(offers)` / `UnitPrice.priciest(offers)` — return the first highest-unit-price offer (with or without its zero-based index), rejecting the full list on `EmptyOffers` or any `ZeroQuantity`.
- `UnitPrice.surplus_units(offer, required)` — returns `Try(U64, PurchaseFailure)` with the extra units purchased when rounding up to whole packs (`0` when `required` is `0` or an exact multiple).

## Exported nominal types (`UnitPrice`)

- `UnitPrice.Offer := { cost_minor : U64, quantity : U64 }` — single offer priced in integer minor currency units for a positive quantity.
- `UnitPrice.Pick := { offer : Offer, index : U64 }` — winning offer and zero-based input index returned by `cheapest_indexed` and `priciest_indexed`.
- `UnitPrice.Purchase := { packs : U64, units : U64, cost_minor : U64 }` — whole-pack purchase summary returned by `whole_pack_cost` and `affordable_whole_packs`.
- `UnitPrice.PurchaseFailure := [ZeroQuantity, Overflow]` — failure tag for whole-pack sizing, affordability, and `surplus_units`.
- `UnitPrice.WholePackPick := { offer : Offer, index : U64, total : Purchase }` — winning single-offer whole-pack plan returned by `cheapest_whole_pack`.
- `UnitPrice.WholePackFailure := [EmptyOffers, InvalidOffer(U64, PurchaseFailure)]` — failure tag returned by `cheapest_whole_pack`, reporting the failing offer's zero-based input index.

## Manifest and consumer tests

The [package manifest](package.roc) exposes [`UnitPrice`](UnitPrice.roc) and depends only on [`id-foundation`](../id-foundation/README.md). The [test manifest](tests/package.roc) runs the compiled [external consumer](tests/Consumer.roc) (15 `expect` assertions; 0 inline `expect` assertions in [`UnitPrice.roc`](UnitPrice.roc), 15 total):

```sh
roc test pkgs/id/packages/id-finance/package.roc
roc test pkgs/id/packages/id-finance/tests/package.roc
```

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)
