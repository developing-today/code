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

## Exported Module Surface

- **`Currency`** (types: `CurrencySpec`, `Balance`, `SupplyTotal`, `EntryKind`, `LedgerEntry`, `Bank`; constants: `u64_max`, `max_decimals`): `empty`, `checked_add`, `checked_sub`, `checked_mul_bps`, `register_currency` (`InvalidCode`/`InvalidDecimals`/`DuplicateCurrency`), `has_currency`, `get_currency` (`UnknownCurrency`), `balance_of`, `has_balance`, `can_afford`, `mint`, `burn`, `transfer`, `total_supply` (`Overflow`), `total_minted`, `total_burned`, `supply_conserved`, `conserved`, `currency_count`, `currency_codes`, `ledger_len`, `ledger_entries`, `ledger_for_account`, `format_minor`, `format_amount`.
- **`Trade`** (types: `Side`, `Phase`, `ItemStack`, `Offer`, `InventoryEntry`, `LedgerState`, `Session`, `Event`, `Error`): `empty_offer`, `open` (`InvalidParty`/`SameParty`), `validate_offer` (`DuplicateItem`/`ZeroItemQty`/`InvalidItemId`/`InvalidCurrency`), `offer_changed`, `lock`, `unlock`, `confirm`, `cancel`, `apply`, `item_balance`, `add_item`, `total_item_supply` (`Overflow`), `validate_escrow`, `execute`, `is_open`, `is_locked`, `is_confirmed`, `both_locked`, `both_confirmed`, `offer_for`, `is_empty_offer`, `total_offer_items` (`Overflow`).
- **`Auction`** (types: `FeeConfig`, `Status`, `Listing`, `CreateParams`, `Refund`, `FeeSplit`, `BidOutcome`, `Settlement`, `Filter`, `House`, `Error`): `new_house` (`InvalidFeeBps`/`InvalidAccount`/`SameSystemAccount`), `calc_fee_split` (`InvalidFeeBps`), `minimum_next_bid` (`Overflow`), `calc_outbid_refund`, `effective_price`, `get_listing` (`ListingNotFound`), `create_listing`, `place_bid`, `buyout`, `settle_expired`, `cancel_listing`, `search`, `search_open_at`, `is_active`, `has_bids`, `has_buyout`, `is_open_at`, `time_remaining`, `active_count`, `seller_listings`.

## Tests

```sh
cd pkgs/id/packages/id-economy
roc test tests/package.roc
```
