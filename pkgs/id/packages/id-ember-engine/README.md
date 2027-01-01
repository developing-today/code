# Ember Engine core

Simulation state is held in `Engine.State` (`{ ore : U64, wood : U64, fuel : U64, ingots : U64, total : U64, ticks : U64, kiln : Bool, bellows : Bool }`). Initialize with `Engine.start({})`, then call `Engine.gather` (+3 ore, +2 wood,
capped at 999) and `Engine.build_kiln` for six ore and four wood.
Call `Engine.fuel` to feed one wood for four units of fuel. Each productive tick
consumes one fuel and one ore for one ingot. Call `Engine.build_bellows` to spend
four ingots on bellows and produce two at a time when there is enough ore and
storage. `Engine.milestone` returns `Bool.True` once lifetime ingots reach twenty.

Call `Engine.advance(state, ticks)` with 1–60 ticks. Fallible actions return
`Failure` (`BadDuration`, `InsufficientOre`, `InsufficientWood`, `NeedKiln`,
`NeedIngots`, or `AlreadyBuilt`). A dry, blocked or unbuilt workshop still
counts elapsed game ticks but does not burn fuel. Ore, wood, fuel and
stored ingots cap at 999; lifetime ingots and elapsed game ticks saturate.
There are no wall-clock reads, I/O, offline accrual, hosts or deployment.

For local persistence, `Engine.snapshot` and `Engine.restore` (both returning `Invalid` on malformed state/text) use `EE1` followed by decimal
ore, wood, fuel, stored ingots, lifetime ingots, ticks, and upgrade level
(0 none, 1 kiln, 2 bellows), separated by colons. The format is canonical.
Restore refuses unknown versions, overflow, invalid field widths, or
inconsistent upgrade and production counts. A snapshot is not proof of
how the player obtained that state.

## Package Manifest & Testing

- **Package manifest ([`package.roc`](package.roc))**: `package [Engine] {}` ([`Engine.roc`](Engine.roc), 0 inline `expect`s).
- **Consumer test manifest ([`tests/package.roc`](tests/package.roc))**: `package [Consumer] { ember: "../package.roc" }` running [`tests/Consumer.roc`](tests/Consumer.roc) (30 `expect`s).

From the repository root with the pinned Roc toolchain:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-ember-engine/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-ember-engine/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-ember-engine/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-ember-engine/tests/package.roc
```

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [Engine] {}` with zero external package dependencies, zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14 `web_*` exports + linear `memory`, `web_abi_version() -> 1`), or native stdio apps targeting [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
