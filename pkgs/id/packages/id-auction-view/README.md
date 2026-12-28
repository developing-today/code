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

`package.roc` exposes a single module, `BidTable` (`BidTable.roc`), with types
`Bid`, `Row`, `Page`, and `Failure`:

- `BidTable.project(bids, offset, limit) -> Try(Page, Failure)`: validates and
  ranks `bids` into `{ rows, total, more }` where each `Row` carries
  `{ bid, rank, leading }`.
- Validation and bounds: `limit` must be `1..=32` (`BadLimit`), `bids` may
  contain at most 64 entries (`TooManyBids`), every bid must have `amount > 0`,
  a non-blank `id` of at most 48 UTF-8 bytes, and a non-blank `label` of at
  most 120 UTF-8 bytes (`BadBid`), and all `id` and `sequence` values must be
  unique across the full snapshot (`DuplicateId`, `DuplicateSequence`).

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
