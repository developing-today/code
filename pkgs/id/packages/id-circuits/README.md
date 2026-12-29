# ID circuits

`Divider.unloaded(input_mv, upper_r, lower_r)` calculates the ideal unloaded
output across the lower resistor. The two positive resistances must use
the same unit; supply is in millivolts. The result is a reduced fraction
`{ numerator, denominator }` in millivolts. For example, 9,000 mV across
two equal resistors gives `4500/1` mV; 1,000 mV across a 2:1 divider gives
`1000/3` mV, without rounding.

The helper checks the resistance sum and reduces before multiplying; if
the result still cannot fit in the integer representation, it returns
`Overflow`. It does not model loads, tolerance, temperature, ratings,
or safe installation. Existing calculator code is unchanged.

`Series.resistance` returns the exact sum of 1–64 whole-ohm resistances,
refusing overflow. Zero-ohm terms may be present. `Series.current`
divides nonnegative microvolts by the total whole ohms and returns
the whole microamps plus an exact remainder/denominator. A zero total
resistance is an error even at zero voltage. This ideal arithmetic does
not estimate component ratings, heating, source losses, or safety.

Runtime.minutes accepts stored milliwatt-hours, constant positive
milliwatts, and an effective fraction in basis points (1–10,000).
It floors at whole minutes. Runtime.energy_for accepts required minutes,
the same load and fraction, and rounds up stored milliwatt-hours.
For example, 100 Wh at 50 W with an 80% effective fraction gives 96 minutes.
The energy limit is 1,000,000,000,000 mWh; load is capped at 1,000,000,000
mW and requested sizing duration at 1,000,000 minutes. This models only
the supplied effective fraction, not product performance or sizing for
safety-critical use. It does not estimate transient or variable loads.

`Series.voltage_drops(microvolts, ohms)` gives an exact ideal-model
voltage drop for each resistor in input order. Interpret every result
as whole microvolts plus remainder divided by denominator. Individual
zero-ohm entries have no drop; an all-zero chain is undefined. No
component tolerances, power ratings, or physical safety limits are modeled.

`Runtime.load_for(energy_mwh, duration_min, effective_bps)` returns the
highest whole-milliwatt load that can last the requested positive number of
minutes in the same ideal model. Zero means no whole-milliwatt load fits.
The result is capped at the model limit of 1,000,000,000 mW.

`Runtime.remaining_energy(available_mwh, duration_min, load_mw, effective_bps)`
subtracts the amount calculated by `energy_for`, rounding the required
energy up to a whole mWh. It returns `InsufficientEnergy` if the segment
does not fit, and does not model battery behavior outside the ideal model.

`Parallel.equivalent(first, second)` returns the reduced equivalent for
two ideal parallel branches with whole-ohm inputs. For example, 6 Ω and
9 Ω give 18/5 Ω. A zero-ohm branch gives 0/1 Ω. The helper widens the
intermediate product and sum, then reports `Overflow` only if the reduced
fraction cannot fit. This is ideal arithmetic, not component selection or
an electrical safety check.

`Runtime.remaining_after(available_mwh, effective_bps, segments)` applies
up to 64 simulated load segments in order. Each segment rounds its
required energy up independently. The first invalid or unaffordable
segment is reported by zero-based index, without returning a partial
balance. This conservative ideal model is for software previews, not
physical battery sizing or safety-critical decisions.

### Explain a simulated load sequence

With the effective fraction set to 10,000 basis points and 9 mWh
available, a one-minute 61 mW segment charges 2 mWh after rounding up.
A following two-minute 60 mW segment charges another 2 mWh, so
`remaining_after` returns 5 mWh. With only 3 mWh available, it reports
`SegmentFailed(1, InsufficientEnergy)` instead of a negative balance.

Splitting a segment can increase the rounded cost. For example, two
one-minute 61 mW segments charge 4 mWh, but one two-minute segment at
the same modeled load charges 3 mWh. Preserve segment boundaries when
comparing results so different rounding does not look like more
available energy. These small integers illustrate the model only.

### Exported API and nominal types

- **`Divider`** (`Divider.roc`):
  - Nominal types: `Millivolts` (`{ numerator : U64, denominator : U64 }`), `Failure` (`ZeroResistance`, `Overflow`).
  - Functions: `unloaded`, `ratio` (reduced gain fraction across `upper_r` and `lower_r`), `is_whole_mv`, `floor_mv`.
- **`Parallel`** (`Parallel.roc`):
  - Nominal types: `Ohms` (`{ numerator : U64, denominator : U64 }`), `Failure` (`Overflow`).
  - Functions: `equivalent`, `symmetric_equivalent` (two equal branches), `is_short`, `is_whole`, `floor_ohms`, `ceil_ohms`.
- **`Series`** (`Series.roc`):
  - Nominal types: `Failure` (`Empty`, `TooManyResistors`, `Overflow`, `ZeroResistance`), `Current` (`{ whole_microamps, remainder, denominator }`), `Drop` (`{ whole_microvolts, remainder, denominator }`).
  - Functions: `resistance`, `current`, `voltage_drops`, `uniform_resistance`, `current_is_exact`, `drop_is_exact`.
- **`Runtime`** (`Runtime.roc`):
  - Nominal types: `Failure` (`EnergyOutOfRange`, `LoadOutOfRange`, `FractionOutOfRange`, `DurationOutOfRange`), `RemainingFailure` (`EnergyOutOfRange`, `LoadOutOfRange`, `FractionOutOfRange`, `DurationOutOfRange`, `InsufficientEnergy`), `LoadSegment` (`{ duration_min : U64, load_mw : U64 }`), `SequenceFailure` (`TooManySegments`, `EnergyOutOfRange`, `FractionOutOfRange`, `SegmentFailed(U64, RemainingFailure)`).
  - Functions: `minutes`, `energy_for`, `load_for`, `remaining_energy`, `remaining_after`.

## Testing

```sh
cd pkgs/id/packages/id-circuits
roc test tests/package.roc
```

The [consumer suite](tests/package.roc) exposes 2 test modules (`Consumer` and `RuntimeConsumer`).
