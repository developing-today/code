# id-calculator

A shared integer calculator for adapters that need consistent parsing, results, and error messages.

- `Arithmetic`: evaluate typed integer operations (`Operation`: `Add`, `Subtract`, `Multiply`, `Divide`) bounded to `[min_value, max_magnitude]` (`-1,000,000,000` to `1,000,000,000`, checked with `is_within_range`); exports `eval`, `divide_exact` (reduced signed fraction independent of truncating integer division), `negate`, `abs`, `div_rem` (truncating quotient and signed remainder), `clamp`, `sign`, `is_zero`, and `square`, with `ArithmeticError` (`DivisionByZero`, `OutOfRange`).
- `Input`: `Input.evaluate` parses operation names and integer operands (`Input.Failure`: `{ code, field }`).
- `Presentation`: `Presentation.submit` describes a submission as a `Presentation.Response` (`outcome` and displayable `summary`).
- `Fields`: `Fields.submit` and `Fields.extract` (returning `Fields.Extracted`) turn named form values (`Fields.Entry`, built via `text_entry`) into a calculator submission using `operation_field`, `left_field`, `right_field`, and `required_fields`, rejecting malformed field sets (`Fields.ShapeFailure`: `Missing`, `Duplicate`, `NotText`).
- `TextEntry`: `TextEntry.parse` (returning `TextEntry.Parsed`) and `TextEntry.submit` parse a one-line command bounded by `max_command_bytes` and `expected_arity` (`TextEntry.Failure`: `TooLong`, `WrongArity`) and return the same `Presentation.Response` type.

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
