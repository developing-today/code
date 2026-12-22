# ID ratio recipe

Zero-dependency proportional whole-unit batch allocation and integer inventory planning. Exposes `Batch` and `Stock` (`package.roc`).

This package performs integer proportional allocation and inventory planning only; it does not convert physical units or modify existing app behavior.

## Public API

### `Batch` (`Batch.roc`)

- Types:
  - `Failure := [TooManyParts, NoPositiveWeight, Overflow]`
- `Batch.allocate : List(U64), U64 -> Try(List(U64), Failure)`
  - Call as `Batch.allocate(weights, units)`.
  - Apportions `units` whole units in proportion to `weights` using largest fractional remainders, preserving input order. Tied remainders favor earlier entries; zero weights receive `0`; outputs sum to `units` on success.
  - Accepts at most 64 weights (`TooManyParts`) and requires at least one positive weight (`NoPositiveWeight`; empty or all-zero lists fail with `NoPositiveWeight`). A zero-sized batch (`units == 0`) with valid positive weights returns all zeros.
  - Returns `Err(Failure.Overflow)` if summing `weights` or multiplying any weight by `units` exceeds `U64`.
  - Example: `Batch.allocate([1, 1, 1], 2)` returns `Ok([1, 1, 0])`.
- `Batch.allocate_reduced : List(U64), U64 -> Try(List(U64), Failure)`
  - Call as `Batch.allocate_reduced(weights, units)`.
  - Checks `List.len(weights) <= 64` (`TooManyParts`), divides all weights by their greatest common divisor (`NoPositiveWeight` if the GCD is `0`), and delegates to `Batch.allocate`.
  - Preserves order, ties, zero weights, and quotas while avoiding intermediate overflow when weights share large common factors. Still returns `Err(Failure.Overflow)` if the reduced sum or a reduced `weight * units` product exceeds `U64`.

### `Stock` (`Stock.roc`)

- Types:
  - `Ingredient := { per_batch : U64, available : U64 }`
  - `ReservedIngredient := { per_batch : U64, available : U64, reserved : U64 }`
  - `Plan := { batches : U64, remaining : List(U64) }`
  - `Failure := [TooManyParts, NoRequirement]`
  - `ShortageFailure := [TooManyParts, NoRequirement, Overflow]`
  - `ConsumeFailure := [TooManyParts, NoRequirement, InsufficientStock]`
  - `ReserveFailure := [TooManyParts, NoRequirement, ReserveExceedsStock]`
  - `ReservedConsumeFailure := [TooManyParts, NoRequirement, ReserveExceedsStock, InsufficientStock]`
- Common recipe validation: at most 64 entries (`TooManyParts`) and at least one entry with `per_batch > 0` (`NoRequirement`). Entries with `per_batch == 0` are optional and retain their stock. Outputs preserve input order.
- `Stock.fit : List(Ingredient) -> Try(Plan, Failure)`
  - Plans the maximum whole batches from `available` stock and returns `Ok({ batches, remaining })`.
  - Example: 7 clay (`per_batch: 3`) and 5 fiber (`per_batch: 2`) yield `batches: 2` and `remaining: [1, 1]`.
- `Stock.shortages : List(Ingredient), U64 -> Try(List(U64), ShortageFailure)`
  - Call as `Stock.shortages(ingredients, batches)`.
  - Returns the additional stock needed for each ingredient to reach `batches` whole batches (`0` for optional or already-covered entries).
  - Example: 7 clay (`per_batch: 3`) and 5 fiber (`per_batch: 2`) targeting `3` batches return `Ok([2, 1])`.
  - Returns `Err(ShortageFailure.Overflow)` if any `per_batch * batches` exceeds `U64`.
- `Stock.consume : List(Ingredient), U64 -> Try(List(U64), ConsumeFailure)`
  - Call as `Stock.consume(ingredients, batches)`.
  - Returns remaining stock after consuming exactly `batches` whole batches, or `Err(ConsumeFailure.InsufficientStock)` if any required ingredient cannot cover the request (no partial consumption). Zero batches on a valid recipe return original `available` amounts unchanged.
- `Stock.fit_reserving : List(ReservedIngredient) -> Try(Plan, ReserveFailure)`
  - Validates `List.len(ingredients) <= 64` (`TooManyParts`), then checks that no entry has `reserved > available` (`ReserveExceedsStock`, including optional entries), then requires at least one entry with `per_batch > 0` (`NoRequirement`).
  - Plans whole batches using spendable stock (`available - reserved`) and returns `remaining` including the protected `reserved` amounts.
- `Stock.consume_reserving : List(ReservedIngredient), U64 -> Try(List(U64), ReservedConsumeFailure)`
  - Call as `Stock.consume_reserving(ingredients, batches)`.
  - Validates via `fit_reserving` (propagating `TooManyParts`, `ReserveExceedsStock`, and `NoRequirement`), then returns `Err(ReservedConsumeFailure.InsufficientStock)` if `batches > plan.batches`. Remaining amounts include reserves. Zero batches still validate ingredients and reserves.
- `Stock.shortages_reserving : List(ReservedIngredient), U64 -> Try(List(U64), ShortageFailure)`
  - Call as `Stock.shortages_reserving(ingredients, batches)`.
  - Computes additional stock needed to satisfy `reserved + per_batch * batches` for each ingredient. An underfunded reserve (`reserved > available`) is reported as a positive shortage rather than an error, including on optional ingredients or at zero batches.
  - Returns `Err(ShortageFailure.Overflow)` if `reserved + per_batch * batches` exceeds `U64` for any required ingredient.

## Verification

Run the consumer test package with the repository-pinned Roc compiler:

```sh
cd pkgs/id && roc test packages/id-ratio-recipe/tests/package.roc
```
