# id-calculator

A shared integer calculator for adapters that need consistent parsing, results, and error messages.

- `Arithmetic`: evaluate typed integer operations; failures include division by zero and out-of-range arithmetic. `Arithmetic.divide_exact` returns a reduced signed fraction without changing integer division.
- `Input`: parse operation names and integer operands.
- `Presentation`: describe a submission as a result or a displayable error.
- `Fields`: turn named form values into a calculator submission and reject malformed field sets.
- `TextEntry`: parse a one-line command and return the same response type.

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
