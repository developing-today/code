# Game auction snapshot inspector

Paste rows from a game snapshot as `row|ID|label|amount|sequence`. `amount`,
`sequence`, `offset`, and `limit` are canonical unsigned 32-bit decimal
numbers (`0`–`4294967295`, 1–10 ASCII digits with no leading zeros). Labels
can contain spaces but not pipes or line breaks.

## Commands and limits

Implemented in [`main.roc`](main.roc) over [`BidTable.roc`](../../packages/id-auction-view/BidTable.roc):

- `row|ID|label|amount|sequence`: append a bid row (returns `ROW IMPORTED` on success).
- `page|offset|limit`: set zero-based `offset` and page `limit` (startup defaults: `offset=0`, `limit=4`; valid `limit` is `1`–`32`; returns `PAGE`).
- `clear`: reset `bids` and `offset` to empty/`0` (`CLEARED local snapshot`).
- `look` (or blank line): re-render the current page without changing state.
- `help`: print the inline command summary.
- `quit`: emit `BYE auction-inspector`.

Snapshot capacity is capped at `64` bids (`BidTable.project`). Rejected
commands leave the snapshot unchanged and report one of: `ERROR invalid amount or sequence`,
`ERROR invalid page number`, `ERROR invalid page size`,
`ERROR snapshot capacity reached`, `ERROR invalid snapshot row`,
`ERROR duplicate bid ID`, `ERROR duplicate receipt sequence`,
`ERROR unknown command`, or `AUCTION ERROR invalid snapshot`.

Each frame prints `AUCTION total=<N> offset=<O> more=yes|no`, ranked rows as
`<rank>. <label> <amount>` (with ` (leading)` on the top rank), and the
reply line.

## Build and verify on Fleet

The tool displays a consistent local snapshot, flags duplicates, and
never places a bid or contacts a service. It can be scripted with a
fixture transcript for debugging sorting and page boundaries. Build
and run [`smoke.py`](smoke.py) on Fleet:

```bash
bash build.sh
python3 -B smoke.py ./auction-inspector
```

`build.sh` compiles [`main.roc`](main.roc) for `x64musl` into
`./auction-inspector`, and `smoke.py` prints `ID_AUCTION_INSPECTOR_NATIVE_OK`
when all assertions pass.

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1).
