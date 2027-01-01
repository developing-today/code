# id-portions

Zero-dependency pure Roc fixed-point portion scaling and ratio package.

`package.roc` exports one module: `Portions`.

## Module

### `Portions` (`Portions.roc`)

Fixed-point decimal parser, formatter, and integer splitter for Bill Split and Recipe Scaler. Parses digit by digit without passing through floating point.

- **Values**:
  - `invalid : U64` — Sentinel (`1000000000`) above every valid input, including the largest six-digit whole quantity with three fractional places.
- **Functions**:
  - `amount : Str, U64 -> U64` — Parse a non-negative ASCII decimal string scaled to `places` fractional digits (`0..3`, input length `<= 16` bytes, up to 6 whole digits); returns `invalid` on malformed or out-of-range input.
  - `is_valid : U64 -> Bool` — Returns `Bool.True` when a parsed or computed fixed-point amount is strictly below `invalid`.
  - `format : U64, U64 -> Try(Str, [InvalidAmount, InvalidPlaces])` — Format a valid fixed-point integer back to canonical decimal text without floats.
  - `split_even : U64, U64 -> Try({ share : U64, remainder : U64 }, [InvalidAmount, ZeroWays])` — Split a valid fixed-point total evenly into integer shares plus exact remainder.
  - `parse : Str, U64 -> Try(U64, [InvalidAmount])` — Parse fixed-point decimal text into a `Try` result instead of returning the `invalid` sentinel.
  - `add : U64, U64 -> Try(U64, [InvalidAmount, Overflow])` — Checked fixed-point addition rejecting `invalid` sentinels and sums reaching `invalid`.
  - `sub : U64, U64 -> Try(U64, [InvalidAmount, Underflow])` — Checked fixed-point subtraction rejecting `invalid` sentinels and negative results.
  - `split_shares : U64, U64 -> Try(List(U64), [InvalidAmount, ZeroWays, TooManyWays])` — Split a valid fixed-point total into up to 64 integer shares whose sum equals the total, distributing any remainder `+1` to the earliest shares in order.

## Testing

Run the package test suite from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-portions/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-portions/package.roc
```

- [package.roc](package.roc) exports `[Portions]` with `44` inline `expect` assertions in [Portions.roc](Portions.roc).

## Host ABI & Platform Contract

- **Pure Roc library package:** [`package.roc`](./package.roc) declares `package [Portions] {}` with zero package dependencies, no `app.toml` manifest, and no direct host effects.
- **Host ABI boundary:** Runtime host entrypoints and memory/ABI contracts are owned by embedding apps and platforms documented in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Capability & wants protocol:** Any runtime capability requests (`wants`) are negotiated by host applications under [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), never directly by this pure package.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`; `5`–`180` minute per-job timeouts)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`; `5`–`60` minute per-job timeouts)
- **Patch-series exchange contract:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)

## Plaza, Web Wasm, and Stdio ABI Cross-References

Pure `Portions` logic compiles unchanged across embedding apps targeting any of the pinned host ABIs:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols (`plaza_abi_version() -> 1`, plus paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) implemented across [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports (`web_abi_version() -> 1`; 12 required exports plus 2 optional diagnostic exports: `web_error_ptr`, `web_error_len`) implemented across [`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
