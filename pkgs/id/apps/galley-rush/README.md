# Galley Rush

A deterministic two-cook hotseat game for the `id` world, browser WASM and
line-oriented host. Each round shows one kitchen ticket. Cook A and Cook B
lock a dish choice; the second lock resolves the single shared oven slot.
Matching the ticket scores a point. Any disagreement burns that one dish.
There is no timer, background tick, online seat assignment or hidden
information in this first slice.

## Play

- Choose `0` Soup, `1` Stew or `2` Tart for the active cook.
- `Tab` swaps cooks. A cook can lock only once per round.
- On touch, tap one of the three recipe cells on the third displayed row.
- At widths below 48 layout columns, the compact view keeps the ticket and all
  three recipe targets on short, stable rows for phone screens.
- The eight round ticket sequence is derived from the saved seed. Six or more
  matched tickets saves the service.
- `R` or `reset` starts the shift again. Each action is a manual game step.
- The line host also accepts explicit commands such as `a soup` and `b tart`,
  plus `records`, `reset` and `quit`.

The manifest advertises `roc-world`, `roc-web-wasm` and `roc-stdio`. This game
is hotseat only in this slice; it does not claim paired network seats. Its
version-1 save contains a bounded set of counters and at most two pending
claims. The result record includes the app id, round result and summary.

## Build and check

```sh
cd game && roc test main.roc
cd ../program && ./build.sh
cd ../web && ./build.sh
cd ../stdio && ./build.sh
```

Build and test the compiled hosts on Fleet; no generated WebAssembly binaries
are committed.
