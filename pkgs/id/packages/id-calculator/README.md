# id-calculator

A shared integer calculator for adapters that need consistent parsing, results, and error messages.

- [`Arithmetic`](Arithmetic.roc): evaluate typed integer operations (`Operation`: `Add`, `Subtract`, `Multiply`, `Divide`) bounded to `[min_value, max_magnitude]` (`-1,000,000,000` to `1,000,000,000`, checked with `is_within_range`); exports `eval`, `divide_exact` (reduced signed fraction independent of truncating integer division), `negate`, `abs`, `div_rem` (truncating quotient and signed remainder), `clamp`, `sign`, `is_zero`, and `square`, with `ArithmeticError` (`DivisionByZero`, `OutOfRange`).
- [`Input`](Input.roc): `Input.evaluate` parses operation names and integer operands (`Input.Failure`: `{ code, field }`).
- [`Presentation`](Presentation.roc): `Presentation.submit` describes a submission as a `Presentation.Response` (`outcome` and displayable `summary`).
- [`Fields`](Fields.roc): `Fields.submit` and `Fields.extract` (returning `Fields.Extracted`) turn named form values (`Fields.Entry`, built via `text_entry`) into a calculator submission using `operation_field`, `left_field`, `right_field`, and `required_fields`, rejecting malformed field sets (`Fields.ShapeFailure`: `Missing`, `Duplicate`, `NotText`).
- [`TextEntry`](TextEntry.roc): `TextEntry.parse` (returning `TextEntry.Parsed`) and `TextEntry.submit` parse a one-line command bounded by `max_command_bytes` and `expected_arity` (`TextEntry.Failure`: `TooLong`, `WrongArity`) and return the same `Presentation.Response` type.

The [manifest](package.roc) declares no package dependencies; this code performs no host effects.

## Consumer example

Use `calc` as the alias in your package manifest (see [test manifest](tests/package.roc)). These excerpts are from the compiled [external consumer](tests/Consumer.roc).

```roc
import calc.Presentation
```

```roc
view : Presentation.Response
view = Presentation.submit("multiply", "-6", "7")

expect match view.outcome {
    Ok(value) => value == "-42" and view.summary == "Result: -42"
    _ => Bool.False
}
```

## Testing

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-calculator/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-calculator/package.roc
```

The [test manifest](tests/package.roc) imports [`package.roc`](package.roc) under the `calc` alias and runs [`tests/Consumer.roc`](tests/Consumer.roc) (15 `expect` assertions), complementing 66 inline `expect` assertions across `Arithmetic.roc` (20), `Input.roc` (19), `Presentation.roc` (7), `Fields.roc` (5), and `TextEntry.roc` (15) (81 total).

## Host ABI & Platform Contract

[`package.roc`](package.roc) declares `package [Arithmetic, Input, Presentation, Fields, TextEntry] {}` with zero host dependencies and zero runtime capability requirements (`purity = "pure"`, `permissions = []`). Downstream apps embedding `id-calculator` inherit no extra host surface or capability grants under [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), or the [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governance contract.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
