# ID circuits

Zero-dependency arithmetic models for ideal circuits. Exposes `Divider`, `Series`, `Runtime`, and `Parallel` (`package.roc`).

All calculations are exact ideal-circuit arithmetic. They do not model component loads, tolerances, temperature, power ratings, heating, source losses, battery discharge curves, transient/variable loads, component selection, or electrical safety.

## Public API

### `Divider` (`Divider.roc`)

- Types:
  - `Millivolts := { numerator : U64, denominator : U64 }`
  - `Failure := [ZeroResistance, Overflow]`
- `Divider.unloaded : U64, U64, U64 -> Try(Millivolts, Failure)`
  - Call as `Divider.unloaded(input_mv, upper_r, lower_r)`.
  - Computes the ideal unloaded output voltage across `lower_r` as a reduced fraction `{ numerator, denominator }` in millivolts. Both resistances must use the same unit; supply is in millivolts.
  - Returns `Err(Failure.ZeroResistance)` if `upper_r == 0` or `lower_r == 0`.
  - Checks `upper_r + lower_r` for `U64` overflow, reduces both `lower_r / (upper_r + lower_r)` and `input_mv / ratio_denominator` via GCD before multiplying, and returns `Err(Failure.Overflow)` if the sum or final product still exceeds `U64`.
  - Examples: 9,000 mV across equal resistors yields `4500/1` mV; 1,000 mV across a 2:1 divider yields `1000/3` mV without rounding.

### `Series` (`Series.roc`)

- Types:
  - `Failure := [Empty, TooManyResistors, Overflow, ZeroResistance]`
  - `Current := { whole_microamps : U64, remainder : U64, denominator : U64 }`
  - `Drop := { whole_microvolts : U64, remainder : U64, denominator : U64 }`
- `Series.resistance : List(U64) -> Try(U64, Failure)`
  - Returns the exact sum of 1–64 whole-ohm nonnegative resistances.
  - Returns `Err(Failure.Empty)` for an empty list, `Err(Failure.TooManyResistors)` when `List.len(ohms) > 64`, and `Err(Failure.Overflow)` if the sum exceeds `U64`. Zero-ohm entries are allowed.
- `Series.current : U64, List(U64) -> Try(Current, Failure)`
  - Call as `Series.current(microvolts, ohms)`.
  - Divides nonnegative `microvolts` by total whole ohms, returning `{ whole_microamps, remainder, denominator }` where `denominator` is the total resistance (non-reduced).
  - Propagates `Series.resistance` errors and returns `Err(Failure.ZeroResistance)` if total resistance is zero (even when `microvolts == 0`).
- `Series.voltage_drops : U64, List(U64) -> Try(List(Drop), Failure)`
  - Call as `Series.voltage_drops(microvolts, ohms)`.
  - Returns an exact ideal DC voltage drop `{ whole_microvolts, remainder, denominator }` for each resistor in input order, widening the intermediate product to `U128` before dividing by total resistance (`denominator`).
  - Individual zero-ohm entries have a zero drop; an all-zero chain returns `Err(Failure.ZeroResistance)`.

### `Runtime` (`Runtime.roc`)

- Types:
  - `Failure := [EnergyOutOfRange, LoadOutOfRange, FractionOutOfRange, DurationOutOfRange]`
  - `RemainingFailure := [EnergyOutOfRange, LoadOutOfRange, FractionOutOfRange, DurationOutOfRange, InsufficientEnergy]`
- Model limits:
  - Stored energy (`energy_mwh` / `available_mwh`): `0..=1_000_000_000_000` mWh
  - Constant load (`load_mw`): `1..=1_000_000_000` mW
  - Effective fraction (`effective_bps`): `1..=10_000` basis points
  - Duration (`duration_min`): `0..=1_000_000` minutes (`1..=1_000_000` for `load_for`)
- `Runtime.minutes : U64, U64, U64 -> Try(U64, Failure)`
  - Call as `Runtime.minutes(energy_mwh, load_mw, effective_bps)`.
  - Validates `load_mw` (`LoadOutOfRange`), `effective_bps` (`FractionOutOfRange`), then `energy_mwh` (`EnergyOutOfRange`). Floors to whole minutes; zero stored energy yields `0`. Example: 100 Wh (`100_000` mWh) at 50 W (`50_000` mW) with `8_000` bps (80%) gives `96` minutes.
- `Runtime.energy_for : U64, U64, U64 -> Try(U64, Failure)`
  - Call as `Runtime.energy_for(duration_min, load_mw, effective_bps)`.
  - Validates `load_mw` (`LoadOutOfRange`), `effective_bps` (`FractionOutOfRange`), then `duration_min` (`DurationOutOfRange`), rounds the required stored energy up to whole mWh, and returns `Err(Failure.EnergyOutOfRange)` if the ceiling exceeds `1_000_000_000_000` mWh.
- `Runtime.load_for : U64, U64, U64 -> Try(U64, Failure)`
  - Call as `Runtime.load_for(energy_mwh, duration_min, effective_bps)`.
  - Validates `duration_min` (`1..=1_000_000`, `DurationOutOfRange`), `effective_bps` (`FractionOutOfRange`), then `energy_mwh` (`EnergyOutOfRange`). Returns the highest whole-milliwatt load that lasts `duration_min`, capped at `1_000_000_000` mW (`0` means no positive whole-milliwatt load fits).
- `Runtime.remaining_energy : U64, U64, U64, U64 -> Try(U64, RemainingFailure)`
  - Call as `Runtime.remaining_energy(available_mwh, duration_min, load_mw, effective_bps)`.
  - Checks `available_mwh <= 1_000_000_000_000` (`RemainingFailure.EnergyOutOfRange`), then delegates to `energy_for(duration_min, load_mw, effective_bps)`. Maps `Failure.LoadOutOfRange`, `Failure.FractionOutOfRange`, and `Failure.DurationOutOfRange` to the corresponding `RemainingFailure` variants, and maps both `Failure.EnergyOutOfRange` and `required > available_mwh` to `Err(RemainingFailure.InsufficientEnergy)`.

### `Parallel` (`Parallel.roc`)

- Types:
  - `Ohms := { numerator : U64, denominator : U64 }`
  - `Failure := [Overflow]`
- `Parallel.equivalent : U64, U64 -> Try(Ohms, Failure)`
  - Call as `Parallel.equivalent(first, second)`.
  - Returns the reduced exact equivalent resistance `{ numerator, denominator }` for two ideal parallel branches with whole-ohm inputs (e.g., `6` and `9` give `18/5`).
  - A zero-ohm branch shorts the pair and returns `Ok({ numerator: 0, denominator: 1 })`.
  - Widens intermediate product and sum to `U128`, reduces by GCD, and returns `Err(Failure.Overflow)` only if the reduced numerator or denominator still exceeds `U64`.

## Verification

Run the consumer test package with the repository-pinned Roc compiler:

```sh
cd pkgs/id && roc test packages/id-circuits/tests/package.roc
```
