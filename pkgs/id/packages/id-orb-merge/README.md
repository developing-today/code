# Orb Merge contact phase

`Contact.check(orbs)` validates the canonical input guard (at most 64 orbs;
`Failure` is `TooMany`, `BadOrb(U64)`, or `NonCanonicalOrder(U64)`),
`Contact.radius(tier)` maps tiers 1–10 to integer radii (returning `BadTier`
otherwise), and `Contact.resolve(orbs)` handles one contact after a host has
moved orbs.
Orbs have strictly increasing nonzero IDs, integer centers from 0 to 65,535,
and tiers 1–10. A pair at the exact radius sum counts as touching. A tier-10
orb never merges beyond the cap. Ties choose the lowest lexicographic ID
pair, retain the smaller ID, and use the floor of each midpoint coordinate.
Later chain merges are separate ticks. The resulting score delta is the
new tier squared. This module does not integrate velocity or gravity,
resolve unequal-body collisions, move walls, or render the game.

`Drop.land(arena, orbs, piece)` (returning `BadArena`, `BadPiece`, `BadStack(Contact.Failure)`, `Outside(U64)`, `Full`, or `TopOut` on failure) computes the first vertical landing against the floor or any
existing circle. Side-wall clipping, highest support, stable support ties
and top-out are explicit. Integer vertical contact rounds down by less than
one unit when necessary so the contact resolver sees the settled overlap.
It does not simulate sideways bouncing, settling the stack, or real time.

`Game` (`Game.new(seed)`, `Game.preview(state)`, `Game.play(state, x)` returning
`Outcome` `Placed` / `Joined(U64)` / `Blocked` or `Failure` `Ended` / `TurnLimit`
/ `BadState` / `BadColumn`, and `Game.arena`) composes a seeded three-orb preview,
an 800×900 arena, a vertical drop,
and at most one same-tier merge per turn. The preview never advances the seed.
A blocked drop tops out without consuming a turn or orb. Clamp a newly merged
larger orb inside the arena; other settled orbs are unchanged. A run permits
256 accepted drops. This is a discrete puzzle core, not a rigid-body simulator.

## Exported modules and API

Exported by [`package.roc`](package.roc) (`package [Contact, Drop, Game] {}`):

- **`Contact`** ([`Contact.roc`](Contact.roc))
  - Types: `Orb := { id : U64, tier : U64, x : U64, y : U64 }`, `Merged := { kept : U64, removed : U64, result : Orb, orbs : List(Orb), points : U64 }`, `Step := [Idle, Collision(Merged)]`, `Failure := [TooMany, BadOrb(U64), NonCanonicalOrder(U64)]`.
  - Functions: `check`, `resolve`, `radius`.
- **`Drop`** ([`Drop.roc`](Drop.roc))
  - Types: `Arena := { width : U64, height : U64 }`, `Piece := { id : U64, tier : U64, x : U64 }`, `Support := [Floor, Stack(U64)]`, `Landing := { orb : Contact.Orb, support : Support, orbs : List(Contact.Orb) }`, `Failure := [BadArena, BadPiece, BadStack(Contact.Failure), Outside(U64), Full, TopOut]`.
  - Functions: `land`.
- **`Game`** ([`Game.roc`](Game.roc))
  - Types: `State := { seed : U64, orbs : List(Contact.Orb), turns : U64, points : U64, over : Bool }`, `Outcome := [Placed, Joined(U64), Blocked]`, `Turn := { state : State, outcome : Outcome }`, `Failure := [Ended, TurnLimit, BadState, BadColumn]`.
  - Values & functions: `arena : Drop.Arena`, `new`, `preview`, `play`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-orb-merge/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-orb-merge/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-orb-merge/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-orb-merge/tests/package.roc
```

- [package.roc](package.roc) exports `[Contact, Drop, Game]` with zero package dependencies (`0` inline `expect` assertions across `Contact.roc`, `Drop.roc`, and `Game.roc`).
- The [consumer test manifest](tests/package.roc) (`package [Consumer] { orb: "../package.roc" }`) runs [`tests/Consumer.roc`](tests/Consumer.roc) (`28` `expect` assertions).

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [Contact, Drop, Game] {}` with zero external package dependencies, zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14 `web_*` exports + linear `memory`, `web_abi_version() -> 1`), or native stdio apps targeting [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
