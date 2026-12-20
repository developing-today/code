# id-unit-converter

Convert values without routing exact rational results through floating-point display rounding.

- `Conversion`: typed unit conversion returning a rational result or a typed failure. Use `convert_temperature_delta` for a signed difference, without the offsets or absolute-zero check of a temperature reading.
- `ConversionText`: parse a textual request and format the result, retaining exact fractions where needed.

The [manifest](package.roc) declares no package dependencies; this code performs no host effects.

## Consumer example

Use `units` as the alias in your package manifest (see [test manifest](tests/package.roc)). These excerpts are from the compiled [external consumer](tests/Consumer.roc).

```roc
import units.ConversionText
```

```roc
expect match ConversionText.convert("32.001 F -> K") {
    Ok(value) => value == "491671/1800 K"
    Err(_) => Bool.False
}
```

Use `Conversion.convert_speed` for signed thousandths of m/s, km/h, mph,
ft/s or knots. It returns a reduced rational in whole destination units.
Inputs beyond ±1,000,000 thousandths are rejected before multiplication.
This is a typed API; the text parser does not change.
