# id-currency-quote

Pure, zero-dependency Roc currency quote conversion and capture comparison
helpers. Performs offline integer arithmetic on caller-supplied captured rates
expressed in target minor units per source minor unit. Currency codes are
syntactic uppercase labels only; this package does not verify registration,
economic correctness, or rate-source identity.

## Exports

- `Quote`
  - Types:
    - `Rate := { source : Str, target : Str, numerator : U64, denominator : U64, source_id : Str, issued : U64, expires : U64 }`
    - `Request := { source : Str, target : Str, source_minor : U64, at_second : U64 }`
    - `Estimate := { target_whole_minor : U64, remainder : U64, divisor : U64, captured : Rate }`
    - `Failure := [BadCode, BadAmount, BadRatio, BadSourceId, BadLifetime, DifferentDirection, BeforeIssue, Expired]`
  - Functions:
    - `estimate : Rate, Request -> Try(Estimate, Failure)`
    - `compare_captures : Rate, Rate, Request -> Try([LeftLower, Same, LeftHigher], [LeftRefused(Failure), RightRefused(Failure)])`
    - `highest_capture` (bounded comparison across a list of captured `Rate` entries)

## Testing

```sh
cd pkgs/id/packages/id-currency-quote
roc test tests/package.roc
```
