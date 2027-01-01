# id-unit-converter

Convert values without routing exact rational results through floating-point display rounding.

- `Conversion`: typed unit conversion returning a reduced `Rational` (`{ numerator : I64, denominator : I64 }`) or a typed failure (`Failure := [OutOfRange, DifferentDimensions]` or `TemperatureFailure := [TemperatureOutOfRange, BelowAbsoluteZero]`). Use `convert_temperature_delta` for a signed difference, without the offsets or absolute-zero check of a temperature reading.
- `ConversionText`: parse a textual request (`"<number> <from> -> <to>"`) and format the result, retaining exact fractions where needed.

The [manifest](package.roc) declares no package dependencies; this code performs no host effects.

## Consumer example

Use `units` as the alias in your package manifest (see [test manifest](tests/package.roc), which exposes both [Consumer](tests/Consumer.roc) for text conversions and [TemperatureConsumer](tests/TemperatureConsumer.roc) for typed temperature conversions). These excerpts are from the compiled [external consumer](tests/Consumer.roc).

```roc
import units.ConversionText
```

```roc
expect match ConversionText.convert("32.001 F -> K") {
    Ok(value) => value == "491671/1800 K"
    Err(_) => Bool.False
}
```

## Typed conversion families (`Conversion`)

All typed entry points take a signed `I64` count of source thousandths and return exact whole destination units as a reduced `Rational`:

| Function                                            | Unit type                                                                                       | `ConversionText` tokens                                              |
| --------------------------------------------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `convert`                                           | `Unit` (length and mass)                                                                        | `mm`, `cm`, `m`, `km`, `in`, `ft`, `mi`, `mg`, `g`, `kg`, `oz`, `lb` |
| `convert_speed`                                     | `SpeedUnit`                                                                                     | `m/s`, `km/h`, `mph`, `ft/s`, `kn`                                   |
| `convert_duration`                                  | `DurationUnit`                                                                                  | `us`, `ms`, `s`, `min`, `h`, `d`, `wk`                               |
| `convert_area`                                      | `AreaUnit`                                                                                      | `cm2`, `m2`, `in2`, `ft2`, `acre`, `ha`                              |
| `convert_volume`                                    | `VolumeUnit`                                                                                    | `mL`, `L`, `gal-us`, `cup-us`, `fl-oz-us`                            |
| `convert_temperature` / `convert_temperature_delta` | `TemperatureUnit` (`Celsius`, `Fahrenheit`, `Kelvin`)                                           | `C`, `F`, `K` (readings only; deltas are typed-only)                 |
| `convert_energy`                                    | `EnergyUnit` (`Joule`, `Kilojoule`, `Megajoule`, `WattHour`, `KilowattHour`)                    | Typed-only (`ConversionText` returns `UnknownUnit`)                  |
| `convert_power`                                     | `PowerUnit` (`Microwatt`, `Milliwatt`, `Watt`, `Kilowatt`, `Megawatt`)                          | Typed-only                                                           |
| `convert_pressure`                                  | `PressureUnit` (`Pascal`, `Hectopascal`, `Kilopascal`, `Bar`, `StandardAtmosphere`)             | Typed-only                                                           |
| `convert_capacity`                                  | `CapacityUnit` (`Byte`, `Kilobyte`, `Megabyte`, `Gigabyte`, `Kibibyte`, `Mebibyte`, `Gibibyte`) | Typed-only                                                           |
| `convert_data_rate`                                 | `DataRateUnit` (`BitPerSecond`..`MebibytePerSecond`; decimal and binary prefixes do not mix)    | Typed-only                                                           |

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

## Unit and rational helpers (`Conversion`)

- `Conversion.is_length_unit(unit)` — `Bool.True` when a `Unit` measures length (otherwise mass).
- `Conversion.same_dimension(a, b)` — `Bool.True` when two `Unit` values share the same physical dimension.
- `Conversion.is_zero(r)` — `Bool.True` when `r.numerator == 0`.
- `Conversion.is_negative(r)` — `Bool.True` when `r.numerator < 0`.
- `Conversion.is_whole(r)` — `Bool.True` when `r.denominator == 1`.
- `Conversion.trunc_whole(r)` — whole-unit integer part of `r` truncated toward zero (returns `0` if `r.denominator == 0`).

## Testing

Run both the package and consumer test suites from the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-unit-converter/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-unit-converter/tests/package.roc
```

- [package.roc](package.roc) exports `[Conversion, ConversionText]` with 59 inline `expect` assertions (42 in [Conversion.roc](Conversion.roc) and 17 in [ConversionText.roc](ConversionText.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `units` alias (`package [Consumer, TemperatureConsumer] { units: "../package.roc" }`).
- [tests/Consumer.roc](tests/Consumer.roc) exercises text and typed conversions with 73 `expect` assertions.
- [tests/TemperatureConsumer.roc](tests/TemperatureConsumer.roc) covers typed temperature conversions with 1 `expect` assertion (133 `expect` assertions total across package and consumer tests).

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` UTC.
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` UTC.
