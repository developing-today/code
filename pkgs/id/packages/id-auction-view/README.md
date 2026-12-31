# Auction bid table

Project an authoritative game snapshot into a bounded page of bids.
Amounts are unsigned game-unit integers. Higher amounts lead; an equal
amount is ordered by earliest authoritative receipt sequence. Both the
receipt sequence and bid ID must be unique, including outside the visible
page. Ranks are one-based and only rank one is marked leading.

A snapshot may contain at most 64 bids, and a page at most 32. An offset
past the end returns an empty page. The caller chooses display labels
and is responsible for fetching a consistent snapshot between pages.
This package does not place, price, authorize, or settle any bids.

## Exposed module (`BidTable`)

[`package.roc`](package.roc) exposes a single module, `BidTable` ([`BidTable.roc`](BidTable.roc)):

- `Bid`: `{ id : Str, label : Str, amount : U64, sequence : U64 }`
- `Row`: `{ bid : Bid, rank : U64, leading : Bool }`
- `Page`: `{ rows : List(Row), total : U64, more : Bool }`
- `Failure`: `TooManyBids` | `BadBid` | `DuplicateId` | `DuplicateSequence` | `BadLimit`
- `BidTable.project : List(Bid), U64, U64 -> Try(Page, Failure)`: validates and
  ranks `bids` into `{ rows, total, more }` where each `Row` carries
  `{ bid, rank, leading }`.
- Validation order and bounds: `limit` must be `1..=32` (`BadLimit`), `bids` may
  contain at most 64 entries (`TooManyBids`), every bid must have `amount > 0`,
  a non-blank `id` of at most 48 UTF-8 bytes, and a non-blank `label` of at
  most 120 UTF-8 bytes (`BadBid`), and all `id` and `sequence` values must be
  unique across the full snapshot (`DuplicateId`, then `DuplicateSequence`).
  If validation succeeds and `offset >= List.len(bids)`, `project` returns
  `Ok({ rows: [], total: List.len(bids), more: Bool.False })`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-auction-view/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-auction-view/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-auction-view/tests/package.roc
```

- [`package.roc`](package.roc) exports `[BidTable]` with zero package dependencies (`0` inline `expect` assertions in [`BidTable.roc`](BidTable.roc)).
- [`tests/package.roc`](tests/package.roc) (`package [Consumer] { auction: "../package.roc" }`) runs `8` `expect` cases in [`tests/Consumer.roc`](tests/Consumer.roc) covering empty snapshots, ranking and tie-break ordering, paginated `offset`/`limit` slicing, out-of-range offsets, and all five `Failure` variants (`BadLimit`, `TooManyBids`, `BadBid`, `DuplicateId`, `DuplicateSequence`).

## Host ABI & Platform Contract

[`package.roc`](package.roc) declares `package [BidTable] {}` with zero host dependencies and zero runtime capability requirements (`purity = "pure"`, `permissions = []`). Downstream apps embedding `id-auction-view` inherit no extra host surface or capability grants under [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), or the [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governance contract.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
