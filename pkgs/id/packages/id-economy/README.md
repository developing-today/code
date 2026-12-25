# id-economy

Zero-dependency pure Roc package for in-app economies, peer-to-peer trading, and
auction houses. All balances and prices use integer minor units (`U64`) with
explicit overflow checks and no floating-point arithmetic.

Use `econ: "../package.roc"` in a sibling consumer such as
[the tests](tests/package.roc).

## Modules

- **`Currency`** — Multi-currency accounts using `U64` minor units (`u64_max`,
  `max_decimals` = `18`), bank setup and queries (`empty`, `register_currency`,
  `has_currency`, `get_currency`, `balance_of`), checked
  `checked_add` / `checked_sub` / `checked_mul_bps`, atomic `mint` / `burn` /
  `transfer`, immutable `LedgerEntry` inspection (`ledger_entries`,
  `ledger_for_account`), supply accounting and conservation checks
  (`total_supply`, `total_minted`, `total_burned`, `supply_conserved`, full
  ledger replay via `conserved`), and decimal display formatting
  (`format_minor`, `format_amount`).
- **`Trade`** — Atomic two-phase user-to-user trade state machine
  (`Open` → `Locked` → `Confirmed` → `Executed` / `Cancelled`) driven via
  `open`, `empty_offer`, `validate_offer`, `offer_changed`, `lock`, `unlock`,
  `confirm`, `cancel`, and `apply`. Any `offer_changed` event unconditionally
  clears **both** locks and **both** confirmations, returns to `Open`, and
  bumps `revision` to block bait-and-switch updates. Inventory helpers
  (`item_balance`, `add_item`, `total_item_supply`) pair with `validate_escrow`
  and `execute` to reject duplicate items, zero quantities, stale revisions,
  overflow, and unavailable currency or items without mutating prior state.
- **`Auction`** — Timed listings (`Status`: `Active`, `Sold`, `Buyout`,
  `ExpiredUnsold`, `Cancelled`) backed by a `Currency.Bank` escrow account via
  `new_house`, `create_listing`, `get_listing`, `minimum_next_bid`,
  `effective_price`, `place_bid`, `buyout`, `settle_expired`, and
  `cancel_listing`. Includes automatic outbid refund calculation
  (`calc_outbid_refund`), listing and sale fee splits (`calc_fee_split`,
  `0..=10000` bps), and deterministic `search` / `search_open_at` ordered by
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
## Exported functions and constants

- `Currency`
  - Constants: `u64_max : U64`, `max_decimals : U8`.
  - Accounts and ledger: `empty`, `register_currency`, `has_currency`, `get_currency`, `balance_of`, `mint`, `burn`, `transfer`, `total_supply`, `total_minted`, `total_burned`, `supply_conserved`, `conserved`, `ledger_entries`, `ledger_for_account`.
  - Checked arithmetic and formatting: `checked_add`, `checked_sub`, `checked_mul_bps`, `format_minor`, `format_amount`.
- `Trade`
  - Session lifecycle: `empty_offer`, `open`, `validate_offer`, `offer_changed`, `lock`, `unlock`, `confirm`, `cancel`, `apply`.
  - Escrow and item ledger: `item_balance`, `add_item`, `total_item_supply`, `validate_escrow`, `execute`.
- `Auction`
  - House and listings: `new_house`, `calc_fee_split`, `minimum_next_bid`, `calc_outbid_refund`, `effective_price`, `get_listing`, `create_listing`, `place_bid`, `buyout`, `settle_expired`, `cancel_listing`, `search`, `search_open_at`.
