# id-sim

Pure Roc primitives for deterministic game and simulation state. The host
supplies clocks, input and storage; this package does not perform I/O.

`BitBoard` represents up to 64 cells as one `U64` mask. `set`, `clear` and
`toggle` reject positions outside the mask so a wrapped shift cannot alias a
different cell. Every operation is constant time.

Use `sim: "../package.roc"` from a sibling consumer directory such as
[`tests`](tests/package.roc). The consumer checks all 64 one-cell masks against
the invariant that exactly the selected cell is occupied.

Run `roc test packages/id-sim/tests/package.roc` from `pkgs/id` with the pinned
repository compiler on Fleet.
