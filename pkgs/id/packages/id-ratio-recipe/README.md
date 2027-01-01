# ID ratio recipe

`Batch.allocate(weights, units)` apportions whole units using the largest
fractional remainders. For example, `[1, 1, 1]` and `2` yields
`[1, 1, 0]` because ties favor earlier entries. Outputs sum to the exact
requested total on success. Zero weights get zero; input order is retained.

Supply at most 64 weights and at least one positive weight. A zero-sized
batch with positive weights produces zeros. If adding the weights or
multiplying any weight by the requested units would exceed `U64`, the
function returns `Overflow`. A caller with large common factors can reduce
the weights first. The helper does not convert physical units or change
existing app behavior.

Use `Batch.allocate_reduced` to reduce large, proportional weights before
allocating. It divides all weights by their common divisor without
changing order, ties, zero weights or quotas. This can avoid intermediate
overflow for inputs such as two equal maximum weights. If the reduced
sum or a reduced product still exceeds `U64`, it returns `Overflow`.
The original `Batch.allocate` keeps its existing checked-input behavior.

Use `Stock.fit` to plan whole batches from available ingredients.
For example, stock of 7 clay and 5 fiber with requirements of 3 and 2
per batch produces two batches with one clay and one fiber left. Stock
is returned in input order. Zero-requirement entries retain all available
stock; a recipe needs at least one nonzero requirement and at most 64
entries. This is integer inventory planning, not unit conversion.

`Stock.shortages(ingredients, batches)` returns the additional stock
needed to reach a chosen whole-batch count, in the original ingredient
order. With 7 clay and 5 fiber and respective requirements of 3 and 2,
a target of 3 batches returns shortages of 2 clay and 1 fiber. Optional
and already-covered ingredients return zero. The same recipe validation
applies, and an unrepresentable total requirement returns `Overflow`
rather than a partial answer.

`Stock.consume(ingredients, batches)` returns stock left after exactly
that many batches. It preserves stock order and optional entries.
If any ingredient cannot cover the request, the whole plan returns
`InsufficientStock`; nothing is partially consumed. A valid recipe at
zero batches returns all original amounts unchanged.

`Stock.fit_reserving(ingredients)` plans whole batches while protecting a
`reserved` amount for each ingredient. It returns all remaining stock,
including reserves, in the original order. A reserve larger than available
stock is invalid, including for an optional ingredient.

`Stock.consume_reserving(ingredients, batches)` spends exactly that many
whole batches while protecting every reserve. Remaining numbers include
reserved stock and preserve input order. It refuses the entire request
if that many batches would draw on a reserve. A zero request still
validates the ingredients and reserves.

`Stock.shortages_reserving(ingredients, batches)` gives the additional
stock needed for the chosen batches and each ingredient's protected
reserve. A missing reserve is a shortfall even on an optional ingredient
or at zero batches. An unrepresentable combined requirement is refused.

`Stock.fit_with_limits(ingredients)` returns the ordinary whole-batch
plan and the zero-based input indices of all equally limiting required
ingredients. With 7 clay and 5 fiber for requirements of 3 and 2,
both indices are limiting because each supports exactly two batches.
Optional ingredients are excluded even when their stock is zero.
Restock every limiting ingredient to raise the current batch ceiling;
use `shortages` to calculate quantities for a chosen target.

Use `Stock.fit_reserving_with_limits` when stock includes protected
reserves. Capacity is calculated from stock above the reserve, while
the returned remaining stock includes the reserve. An ingredient may
be limiting even when plenty remains on the shelf. If there is no
reserve, this reports the same limiting indices as `fit_with_limits`.

## Exported modules and API

- **`Batch`** (`Batch.roc`)
  - Types: `Failure := [TooManyParts, NoPositiveWeight, Overflow]`.
  - Functions: `allocate : List(U64), U64 -> Try(List(U64), Failure)`, `allocate_reduced : List(U64), U64 -> Try(List(U64), Failure)`, `weight_sum : List(U64) -> Try(U64, Failure)` (checked sum rejecting empty, all-zero, or overflowing inputs), `reduce_weights : List(U64) -> Try(List(U64), Failure)` (divides every weight by the list GCD while preserving order), and `active_parts : List(U64) -> U64` (counts strictly positive weights).
- **`Stock`** (`Stock.roc`)
  - Types: `Ingredient := { per_batch : U64, available : U64 }`, `Plan := { batches : U64, remaining : List(U64) }`, `ExplainedPlan := { plan : Plan, limiting_indices : List(U64) }`, `ReservedIngredient := { per_batch : U64, available : U64, reserved : U64 }`, `Failure := [TooManyParts, NoRequirement]`, `ShortageFailure := [TooManyParts, NoRequirement, Overflow]`, `ConsumeFailure := [TooManyParts, NoRequirement, InsufficientStock]`, `ReserveFailure := [TooManyParts, NoRequirement, ReserveExceedsStock]`, and `ReservedConsumeFailure := [TooManyParts, NoRequirement, ReserveExceedsStock, InsufficientStock]`.
  - Functions: `fit`, `fit_with_limits`, `shortages`, `consume`, `fit_reserving`, `fit_reserving_with_limits`, `consume_reserving`, and `shortages_reserving`.

## Testing

Run both the package and consumer test suites from the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-ratio-recipe/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-ratio-recipe/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-ratio-recipe/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-ratio-recipe/tests/package.roc
```

- [package.roc](package.roc) exports `[Batch, Stock]` with zero package dependencies (18 inline `expect` assertions in [Batch.roc](Batch.roc); 0 in [Stock.roc](Stock.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `ratios` alias (`package [Consumer] { ratios: "../package.roc" }`).
- [tests/Consumer.roc](tests/Consumer.roc) exercises `Batch` and `Stock` with 27 `expect` assertions (45 `expect` assertions total across package and consumer tests).

## Host ABI & Platform Contract

- **Pure Roc library package:** [`package.roc`](./package.roc) declares `package [Batch, Stock] {}` with zero package dependencies, no `app.toml` manifest, and no direct host effects.
- **Host ABI boundary:** Runtime host entrypoints and memory/ABI contracts are owned by embedding apps and platforms documented in [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Capability & wants protocol:** Any runtime capability requests (`wants`) are negotiated by host applications under [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), never directly by this pure package.

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
