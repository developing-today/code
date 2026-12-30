# id-economy

Zero-dependency pure Roc package for in-app economies, peer-to-peer trading, and
auction houses. All balances and prices use integer minor units (`U64`) with
explicit overflow checks and no floating-point arithmetic.

Use `econ: "../package.roc"` ([`package.roc`](package.roc)) in a sibling consumer such as
[the tests](tests/package.roc).

## Modules

- **[`Currency`](Currency.roc)** — Multi-currency accounts using `U64` minor units (`u64_max`,
  `max_decimals` = `18`), bank setup and queries (`empty`, `register_currency`,
  `has_currency`, `get_currency`, `balance_of`), checked
  `checked_add` / `checked_sub` / `checked_mul_bps`, atomic `mint` / `burn` /
  `transfer`, immutable `LedgerEntry` inspection (`ledger_entries`,
  `ledger_for_account`), supply accounting and conservation checks
  (`total_supply`, `total_minted`, `total_burned`, `supply_conserved`, full
  ledger replay via `conserved`), and decimal display formatting
  (`format_minor`, `format_amount`).
- **[`Trade`](Trade.roc)** — Atomic two-phase user-to-user trade state machine
  (`Open` → `Locked` → `Confirmed` → `Executed` / `Cancelled`) driven via
  `open`, `empty_offer`, `validate_offer`, `offer_changed`, `lock`, `unlock`,
  `confirm`, `cancel`, and `apply`. Any `offer_changed` event unconditionally
  clears **both** locks and **both** confirmations, returns to `Open`, and
  bumps `revision` to block bait-and-switch updates. Inventory helpers
  (`item_balance`, `add_item`, `total_item_supply`) pair with `validate_escrow`
  and `execute` to reject duplicate items, zero quantities, stale revisions,
  overflow, and unavailable currency or items without mutating prior state.
- **[`Auction`](Auction.roc)** — Timed listings (`Status`: `Active`, `Sold`, `Buyout`,
  `ExpiredUnsold`, `Cancelled`) backed by a `Currency.Bank` escrow account via
  `new_house`, `create_listing`, `get_listing`, `minimum_next_bid`,
  `effective_price`, `place_bid`, `buyout`, `settle_expired`, and
  `cancel_listing`. Includes automatic outbid refund calculation
  (`calc_outbid_refund`), listing and sale fee splits (`calc_fee_split`,
  `0..=10000` bps), and deterministic `search` / `search_open_at` ordered by
  `(effective_price ASC, ends_at ASC, id ASC)`.

## Exported Module Surface

- **[`Currency`](Currency.roc)** (types: `CurrencySpec`, `Balance`, `SupplyTotal`, `EntryKind`, `LedgerEntry`, `Bank`; constants: `u64_max`, `max_decimals`): `empty`, `checked_add`, `checked_sub`, `checked_mul_bps`, `register_currency` (`InvalidCode`/`InvalidDecimals`/`DuplicateCurrency`), `has_currency`, `get_currency` (`UnknownCurrency`), `balance_of`, `has_balance`, `can_afford`, `mint`, `burn`, `transfer`, `total_supply` (`Overflow`), `total_minted`, `total_burned`, `supply_conserved`, `conserved`, `currency_count`, `currency_codes`, `ledger_len`, `ledger_entries`, `ledger_for_account`, `format_minor`, `format_amount`.
- **[`Trade`](Trade.roc)** (types: `Side`, `Phase`, `ItemStack`, `Offer`, `InventoryEntry`, `LedgerState`, `Session`, `Event`, `Error`): `empty_offer`, `open` (`InvalidParty`/`SameParty`), `validate_offer` (`DuplicateItem`/`ZeroItemQty`/`InvalidItemId`/`InvalidCurrency`), `offer_changed`, `lock`, `unlock`, `confirm`, `cancel`, `apply`, `item_balance`, `add_item`, `total_item_supply` (`Overflow`), `validate_escrow`, `execute`, `is_open`, `is_locked`, `is_confirmed`, `both_locked`, `both_confirmed`, `offer_for`, `is_empty_offer`, `total_offer_items` (`Overflow`).
- **[`Auction`](Auction.roc)** (types: `FeeConfig`, `Status`, `Listing`, `CreateParams`, `Refund`, `FeeSplit`, `BidOutcome`, `Settlement`, `Filter`, `House`, `Error`): `new_house` (`InvalidFeeBps`/`InvalidAccount`/`SameSystemAccount`), `calc_fee_split` (`InvalidFeeBps`), `minimum_next_bid` (`Overflow`), `calc_outbid_refund`, `effective_price`, `get_listing` (`ListingNotFound`), `create_listing`, `place_bid`, `buyout`, `settle_expired`, `cancel_listing`, `search`, `search_open_at`, `is_active`, `has_bids`, `has_buyout`, `is_open_at`, `time_remaining`, `active_count`, `seller_listings`.

## Tests

From the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-economy/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-economy/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-economy/package.roc
```

The [test manifest](tests/package.roc) imports [`package.roc`](package.roc) under the `econ` alias and runs 34 consumer `expect` assertions across [`tests/Consumer.roc`](tests/Consumer.roc) (33) and [`tests/EconomyCurrency0225z.roc`](tests/EconomyCurrency0225z.roc) (1), complementing 9 inline `expect` assertions across [`Currency.roc`](Currency.roc) (1), [`Trade.roc`](Trade.roc) (4), and [`Auction.roc`](Auction.roc) (4) (43 total).

## Host ABI & Platform Contract

`id-economy` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Currency, Trade, Auction]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC), plus `workflow_dispatch`.
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC), plus `workflow_dispatch`.
- [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff contract for producer patch series.
