# id-currency-quote

Pure, zero-dependency Roc currency quote conversion and capture comparison
helpers. Performs offline integer arithmetic on caller-supplied captured rates
expressed in target minor units per source minor unit. Currency codes are
syntactic uppercase labels only; this package does not verify registration,
economic correctness, or rate-source identity.

## Exports

- [`Quote`](Quote.roc) (exported by [`package.roc`](package.roc))
  - Types:
    - `Rate := { source : Str, target : Str, numerator : U64, denominator : U64, source_id : Str, issued : U64, expires : U64 }`
    - `Request := { source : Str, target : Str, source_minor : U64, at_second : U64 }`
    - `Estimate := { target_whole_minor : U64, remainder : U64, divisor : U64, captured : Rate }`
    - `Failure := [BadCode, BadAmount, BadRatio, BadSourceId, BadLifetime, DifferentDirection, BeforeIssue, Expired]`
  - Functions:
    - `estimate : Rate, Request -> Try(Estimate, Failure)`
    - `compare_captures : Rate, Rate, Request -> Try([LeftLower, Same, LeftHigher], [LeftRefused(Failure), RightRefused(Failure)])`
    - `highest_capture : List(Rate), Request, U64 -> Try({ index : U64, estimate : Estimate }, [NoCaptures, TooManyCaptures, RefusedAt({ index : U64, reason : Failure })])` — picks the highest exact estimate from a bounded list (capped at `limit` and `128`, keeping the first on ties; refuses the whole list if any entry fails).
    - `lowest_capture : List(Rate), Request, U64 -> Try({ index : U64, estimate : Estimate }, [NoCaptures, TooManyCaptures, RefusedAt({ index : U64, reason : Failure })])` — picks the lowest exact estimate under the same bounded validation and tie-breaking rules.
    - `invert_rate : Rate -> Try(Rate, Failure)` — validates `rate` and swaps `source`/`target` and `numerator`/`denominator` while preserving `source_id` and lifetime.
    - `is_exact : Estimate -> Bool` — `Bool.True` when `estimate.remainder == 0`.
    - `is_valid_code : Str -> Bool` — `Bool.True` when the label is a 3-letter uppercase ASCII currency code.
    - `is_valid_source_id : Str -> Bool` — `Bool.True` when the rate source identifier is non-blank and at most 128 UTF-8 bytes.
    - `is_active_at : Rate, U64 -> Bool` — `Bool.True` when `rate` has a valid lifetime `[issued, expires)` containing `at_second`.
    - `remaining_seconds : Rate, U64 -> U64` — seconds remaining before `rate.expires` when active at `at_second`, or `0` otherwise.
    - `is_same_pair : Rate, Request -> Bool` — `Bool.True` when `rate` and `request` share the same directed `source -> target` pair.

## Testing

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-currency-quote/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-currency-quote/package.roc
```

The [test manifest](tests/package.roc) imports [`package.roc`](package.roc) under the `currency` alias and runs [`tests/Consumer.roc`](tests/Consumer.roc) (10 `expect` assertions), complementing 28 inline `expect` assertions in [`Quote.roc`](Quote.roc) (38 total).

## Host ABI & Platform Contract

[`package.roc`](package.roc) declares `package [Quote] {}` with zero host dependencies and zero runtime capability requirements (`purity = "pure"`, `permissions = []`). Downstream apps embedding `id-currency-quote` inherit no extra host surface or capability grants under [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), or the [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governance contract.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
