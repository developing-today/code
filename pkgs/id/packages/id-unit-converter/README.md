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
The text form accepts case-sensitive `m/s`, `km/h`, `mph`, `ft/s`, and
`kn`. For example, `3.6 km/h -> m/s` returns `1 m/s`; `1 kn -> km/h`
returns `463/250 km/h`. Speed cannot be mixed with length or temperature.

The text form also accepts the fixed-duration units `us`, `ms`,
`s`, `min`, `h`, `d`, and `wk`. For example,
`1.5 h -> min` returns `90 min`, and `-1 ms -> s` returns
`-1/1000 s`. The unit `m` remains meters. Days are fixed at
24 hours and weeks at seven days; this does not convert civil time or
account for daylight savings.

Area text units are `cm2`, `m2`, `in2`, `ft2`, `acre`,
and `ha`. Acre and foot use the international definitions. Volume text
units are `mL`, `L`, `gal-us`, `cup-us`, and `fl-oz-us`.
These last three are US customary volume, not imperial volumes or mass
ounces. For example, `1 ft2 -> in2` returns `144 in2`, and
`1 cup-us -> fl-oz-us` returns `8 fl-oz-us`.
