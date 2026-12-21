# id-economy

Zero-dependency pure Roc package for in-app economies, peer-to-peer trading, and
auction houses. All balances and prices use integer minor units (`U64`) with
explicit overflow checks and no floating-point arithmetic.

Use `econ: "../package.roc"` in a sibling consumer such as
[the tests](tests/package.roc).

## Modules

- **`Currency`** — Multi-currency accounts using `U64` minor units, checked
  `checked_add` / `checked_sub` / `checked_mul_bps`, atomic `mint` / `burn` /
  `transfer`, immutable `LedgerEntry` log, supply conservation checks
  (`supply_conserved`, full ledger replay via `conserved`), and decimal display
  formatting (`format_minor`, `format_amount`).
- **`Trade`** — Atomic two-phase user-to-user trade state machine
  (`Open` → `Locked` → `Confirmed` → `Executed` / `Cancelled`). Any
  `offer_changed` event unconditionally clears **both** locks and **both**
  confirmations, returns to `Open`, and bumps `revision` to block
  bait-and-switch updates. `validate_escrow` and `execute` reject duplicate
  items, zero quantities, stale revisions, overflow, and unavailable currency
  or items without mutating prior state.
- **`Auction`** — Timed listings backed by a `Currency.Bank` escrow account,
  minimum bid increments, instant buyout, automatic outbid refund calculation
  and escrow transfer, listing and sale fee basis points (`0..=10000`), expiry
  settlement (`Sold` or `ExpiredUnsold`), seller cancellation (no bids), and
  deterministic `search` / `search_open_at` ordered by
  `(effective_price ASC, ends_at ASC, id ASC)`.

## Tests

```sh
cd pkgs/id/packages/id-economy
roc test tests/package.roc
```
