## Exact offline length and mass conversion. Input is a signed count of
## thousandths of the source unit, within +/-1,000,000. The answer is a
## reduced rational in whole destination units with positive denominator.
Conversion := {}.{
    Unit := [Millimeter, Centimeter, Meter, Kilometer, Inch, Foot, Mile, Milligram, Gram, Kilogram, Ounce, Pound].{}
    SpeedUnit := [MetersPerSecond, KilometersPerHour, MilesPerHour, FeetPerSecond, Knot].{}
    AreaUnit := [SquareCentimeter, SquareMeter, SquareInch, SquareFoot, InternationalAcre, Hectare].{}
    VolumeUnit := [Milliliter, Liter, UsLiquidGallon, UsCustomaryCup, UsFluidOunce].{}
    DurationUnit := [Microsecond, Millisecond, Second, Minute, Hour, Day, Week].{}
    EnergyUnit := [Joule, Kilojoule, Megajoule, WattHour, KilowattHour].{}
    PowerUnit := [Microwatt, Milliwatt, Watt, Kilowatt, Megawatt].{}
    PressureUnit := [Pascal, Hectopascal, Kilopascal, Bar, StandardAtmosphere].{}
    CapacityUnit := [Byte, Kilobyte, Megabyte, Gigabyte, Kibibyte, Mebibyte, Gibibyte].{}
    DataRateUnit := [BitPerSecond, KilobitPerSecond, MegabitPerSecond, GigabitPerSecond, BytePerSecond, KilobytePerSecond, MegabytePerSecond, KibibytePerSecond, MebibytePerSecond].{}
    TemperatureUnit := [Celsius, Fahrenheit, Kelvin].{}
    TemperatureFailure := [TemperatureOutOfRange, BelowAbsoluteZero].{}
    Rational := { numerator : I64, denominator : I64 }.{}
    Failure := [OutOfRange, DifferentDimensions].{}

    convert : I64, Unit, Unit -> Try(Rational, Failure)
    convert = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            from = unit_info(source)
            into = unit_info(destination)
            if from.is_length != into.is_length {
                Err(Failure.DifferentDimensions)
            } else if thousandths == 0 {
                Ok({ numerator: 0, denominator: 1 })
            } else {
                # Range checked before negation or multiplication. The
                # maximum numerator magnitude is 1,609,344,000,000,000,000
                # and the maximum denominator is 1,609,344,000,000,000,
                # both strictly below I64 max.
                magnitude = if thousandths < 0 { 0 - thousandths } else { thousandths }
                raw_numerator = magnitude * from.factor
                raw_denominator = 1000 * into.factor
                divisor = gcd(raw_numerator, raw_denominator)
                reduced = raw_numerator / divisor
                numerator = if thousandths < 0 { 0 - reduced } else { reduced }
                Ok({ numerator, denominator: raw_denominator / divisor })
            }
        }
    }

    ## Convert signed thousandths of a data rate to an exact ratio in
    ## destination units. Decimal prefixes and binary prefixes do not mix.
    convert_data_rate : I64, DataRateUnit, DataRateUnit -> Try(Rational, Failure)
    convert_data_rate = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * data_rate_factor(source), 1000 * data_rate_factor(destination)))
        }
    }

    ## Exact whole-unit speed, from a signed count of source thousandths.
    ## Bounds prevent overflow before the ratio is reduced.
    convert_speed : I64, SpeedUnit, SpeedUnit -> Try(Rational, Failure)
    convert_speed = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * speed_factor(source), 1000 * speed_factor(destination)))
        }
    }

    ## Exact whole-unit area, from a signed count of source thousandths.
    ## The acre and foot use international, not US survey, definitions.
    convert_area : I64, AreaUnit, AreaUnit -> Try(Rational, Failure)
    convert_area = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * area_factor(source), 1000 * area_factor(destination)))
        }
    }

    ## Exact whole-unit volume, from a signed count of source thousandths.
    ## US liquid measures are customary, not imperial or labelling units.
    convert_volume : I64, VolumeUnit, VolumeUnit -> Try(Rational, Failure)
    convert_volume = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * volume_factor(source), 1000 * volume_factor(destination)))
        }
    }

    ## Fixed elapsed durations, not civil time. A day is 24 hours and a
    ## week is seven days. One million input thousandths still fits I64.
    convert_duration : I64, DurationUnit, DurationUnit -> Try(Rational, Failure)
    convert_duration = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * duration_factor(source), 1000 * duration_factor(destination)))
        }
    }

    ## Signed thousandths of source energy to exact whole destination energy.
    ## Ratios use joules, so 1 Wh = 3,600 J and the cap keeps all products in I64.
    convert_energy : I64, EnergyUnit, EnergyUnit -> Try(Rational, Failure)
    convert_energy = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * energy_factor(source), 1000 * energy_factor(destination)))
        }
    }

    ## Exact signed power quantities or differences, not energy. Factors
    ## are microwatts; the largest scaled numerator is 10^18.
    convert_power : I64, PowerUnit, PowerUnit -> Try(Rational, Failure)
    convert_power = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * power_factor(source), 1000 * power_factor(destination)))
        }
    }

    ## Exact conversion of signed pressure readings or differences. This
    ## applies no reference offset and does not infer gauge versus absolute.
    convert_pressure : I64, PressureUnit, PressureUnit -> Try(Rational, Failure)
    convert_pressure = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * pressure_factor(source), 1000 * pressure_factor(destination)))
        }
    }

    ## Exact signed storage differences; decimal and binary units are
    ## explicit and do not depend on which capacity a host labels "GB".
    convert_capacity : I64, CapacityUnit, CapacityUnit -> Try(Rational, Failure)
    convert_capacity = |thousandths, source, destination| {
        if thousandths < (0 - 1000000) or thousandths > 1000000 {
            Err(Failure.OutOfRange)
        } else {
            Ok(reduce_ratio(thousandths * capacity_factor(source), 1000 * capacity_factor(destination)))
        }
    }

    ## Convert signed thousandths of a source degree; output is the exact
    ## number of whole destination degrees as a reduced signed fraction.
    ## Both source signs are bounded to 1,000,000,000 thousandths; actual
    ## physical validity is then checked at absolute zero.
    convert_temperature : I64, TemperatureUnit, TemperatureUnit -> Try(Rational, TemperatureFailure)
    convert_temperature = |thousandths, source, destination| {
        if thousandths < (0 - 1000000000) or thousandths > 1000000000 {
            Err(TemperatureFailure.TemperatureOutOfRange)
        } else {
            # Scale Kelvin millidegrees by 9 to hold exact F→K without division.
            kelvin_ninths = match source {
                TemperatureUnit.Kelvin => thousandths * 9
                TemperatureUnit.Celsius => (thousandths + 273150) * 9
                TemperatureUnit.Fahrenheit => (thousandths - 32000) * 5 + 2458350
            }
            if kelvin_ninths < 0 { Err(TemperatureFailure.BelowAbsoluteZero) }
            else {
                celsius_ninths = kelvin_ninths - 2458350
                output = match destination {
                    TemperatureUnit.Kelvin => reduce_ratio(kelvin_ninths, 9000)
                    TemperatureUnit.Celsius => reduce_ratio(celsius_ninths, 9000)
                    TemperatureUnit.Fahrenheit => reduce_ratio(celsius_ninths + 160000, 5000)
                }
                Ok(output)
            }
        }
    }

    ## Convert a signed change in temperature, not an absolute reading.
    ## No freezing-point offset or absolute-zero floor applies to a change.
    convert_temperature_delta : I64, TemperatureUnit, TemperatureUnit -> Try(Rational, TemperatureFailure)
    convert_temperature_delta = |thousandths, source, destination| {
        if thousandths < (0 - 1000000000) or thousandths > 1000000000 {
            Err(TemperatureFailure.TemperatureOutOfRange)
        } else {
            delta_ninths = match source {
                TemperatureUnit.Fahrenheit => thousandths * 5
                TemperatureUnit.Celsius | TemperatureUnit.Kelvin => thousandths * 9
            }
            denominator = match destination {
                TemperatureUnit.Fahrenheit => 5000
                TemperatureUnit.Celsius | TemperatureUnit.Kelvin => 9000
            }
            Ok(reduce_ratio(delta_ninths, denominator))
        }
    }

    ## Whether `unit` measures length rather than mass.
    is_length_unit : Unit -> Bool
    is_length_unit = |unit| unit_info(unit).is_length

    ## Whether `unit` measures mass rather than length.
    is_mass_unit : Unit -> Bool
    is_mass_unit = |unit| !unit_info(unit).is_length

    ## Whether two `Unit` values share the same physical dimension (both length or both mass).
    same_dimension : Unit, Unit -> Bool
    same_dimension = |a, b| unit_info(a).is_length == unit_info(b).is_length

    ## Whether a capacity unit uses IEC binary prefixes (KiB/MiB/GiB) rather than SI decimal.
    is_binary_capacity : CapacityUnit -> Bool
    is_binary_capacity = |unit| match unit {
        CapacityUnit.Kibibyte | CapacityUnit.Mebibyte | CapacityUnit.Gibibyte => Bool.True
        CapacityUnit.Byte | CapacityUnit.Kilobyte | CapacityUnit.Megabyte | CapacityUnit.Gigabyte => Bool.False
    }

    ## Whether a data-rate unit uses IEC binary prefixes (KiB/s, MiB/s) rather than SI decimal.
    is_binary_data_rate : DataRateUnit -> Bool
    is_binary_data_rate = |unit| match unit {
        DataRateUnit.KibibytePerSecond | DataRateUnit.MebibytePerSecond => Bool.True
        DataRateUnit.BitPerSecond
        | DataRateUnit.KilobitPerSecond
        | DataRateUnit.MegabitPerSecond
        | DataRateUnit.GigabitPerSecond
        | DataRateUnit.BytePerSecond
        | DataRateUnit.KilobytePerSecond
        | DataRateUnit.MegabytePerSecond => Bool.False
    }

    ## Whether a reduced rational represents an exact integer (`denominator == 1`).
    is_exact_integer : Rational -> Bool
    is_exact_integer = |value| value.denominator == 1

    ## Whether a rational equals zero.
    is_zero_rational : Rational -> Bool
    is_zero_rational = |value| value.numerator == 0

    ## Whether a rational is strictly negative.
    is_negative_rational : Rational -> Bool
    is_negative_rational = |value| value.numerator < 0

    ## Whole-unit quotient truncated toward zero (returns 0 if denominator is 0).
    truncate_whole : Rational -> I64
    truncate_whole = |value| if value.denominator == 0 { 0 } else { value.numerator / value.denominator }
}

duration_factor : Conversion.DurationUnit -> I64
duration_factor = |unit| match unit {
    Conversion.DurationUnit.Microsecond => 1
    Conversion.DurationUnit.Millisecond => 1000
    Conversion.DurationUnit.Second => 1000000
    Conversion.DurationUnit.Minute => 60000000
    Conversion.DurationUnit.Hour => 3600000000
    Conversion.DurationUnit.Day => 86400000000
    Conversion.DurationUnit.Week => 604800000000
}

energy_factor : Conversion.EnergyUnit -> I64
energy_factor = |unit| match unit {
    Conversion.EnergyUnit.Joule => 1
    Conversion.EnergyUnit.Kilojoule => 1000
    Conversion.EnergyUnit.Megajoule => 1000000
    Conversion.EnergyUnit.WattHour => 3600
    Conversion.EnergyUnit.KilowattHour => 3600000
}

power_factor : Conversion.PowerUnit -> I64
power_factor = |unit| match unit {
    Conversion.PowerUnit.Microwatt => 1
    Conversion.PowerUnit.Milliwatt => 1000
    Conversion.PowerUnit.Watt => 1000000
    Conversion.PowerUnit.Kilowatt => 1000000000
    Conversion.PowerUnit.Megawatt => 1000000000000
}

pressure_factor : Conversion.PressureUnit -> I64
pressure_factor = |unit| match unit {
    Conversion.PressureUnit.Pascal => 1
    Conversion.PressureUnit.Hectopascal => 100
    Conversion.PressureUnit.Kilopascal => 1000
    Conversion.PressureUnit.Bar => 100000
    Conversion.PressureUnit.StandardAtmosphere => 101325
}

# Factors are bits per second; the largest scaled input is 10^15.
data_rate_factor : Conversion.DataRateUnit -> I64
data_rate_factor = |unit| match unit {
    Conversion.DataRateUnit.BitPerSecond => 1
    Conversion.DataRateUnit.KilobitPerSecond => 1000
    Conversion.DataRateUnit.MegabitPerSecond => 1000000
    Conversion.DataRateUnit.GigabitPerSecond => 1000000000
    Conversion.DataRateUnit.BytePerSecond => 8
    Conversion.DataRateUnit.KilobytePerSecond => 8 * 1000
    Conversion.DataRateUnit.MegabytePerSecond => 8 * 1000000
    Conversion.DataRateUnit.KibibytePerSecond => 8 * 1024
    Conversion.DataRateUnit.MebibytePerSecond => 8 * 1048576
}

capacity_factor : Conversion.CapacityUnit -> I64
capacity_factor = |unit| match unit {
    Conversion.CapacityUnit.Byte => 1
    Conversion.CapacityUnit.Kilobyte => 1000
    Conversion.CapacityUnit.Megabyte => 1000000
    Conversion.CapacityUnit.Gigabyte => 1000000000
    Conversion.CapacityUnit.Kibibyte => 1024
    Conversion.CapacityUnit.Mebibyte => 1048576
    Conversion.CapacityUnit.Gibibyte => 1073741824
}

UnitInfo : { is_length : Bool, factor : I64 }

# Length factors in nanometers; mass factors in nanograms. International
# inch = 25.4 mm, foot = 12 in, mile = 5,280 ft; avoirdupois pound =
# 453.59237 g and ounce = one sixteenth of a pound. Not fluid ounces.
unit_info : Conversion.Unit -> UnitInfo
unit_info = |unit| match unit {
    Conversion.Unit.Millimeter => { is_length: Bool.True, factor: 1000000 }
    Conversion.Unit.Centimeter => { is_length: Bool.True, factor: 10000000 }
    Conversion.Unit.Meter => { is_length: Bool.True, factor: 1000000000 }
    Conversion.Unit.Kilometer => { is_length: Bool.True, factor: 1000000000000 }
    Conversion.Unit.Inch => { is_length: Bool.True, factor: 25400000 }
    Conversion.Unit.Foot => { is_length: Bool.True, factor: 304800000 }
    Conversion.Unit.Mile => { is_length: Bool.True, factor: 1609344000000 }
    Conversion.Unit.Milligram => { is_length: Bool.False, factor: 1000000 }
    Conversion.Unit.Gram => { is_length: Bool.False, factor: 1000000000 }
    Conversion.Unit.Kilogram => { is_length: Bool.False, factor: 1000000000000 }
    Conversion.Unit.Ounce => { is_length: Bool.False, factor: 28349523125 }
    Conversion.Unit.Pound => { is_length: Bool.False, factor: 453592370000 }
}

# Exact nanometers per hour. The maximum magnitude after scaling
# by the input cap is 3,600,000,000,000,000,000, below I64 maximum.
speed_factor : Conversion.SpeedUnit -> I64
speed_factor = |unit| match unit {
    Conversion.SpeedUnit.MetersPerSecond => 3600000000000
    Conversion.SpeedUnit.KilometersPerHour => 1000000000000
    Conversion.SpeedUnit.MilesPerHour => 1609344000000
    Conversion.SpeedUnit.FeetPerSecond => 1097280000000
    Conversion.SpeedUnit.Knot => 1852000000000
}

# Hundredths of a square millimeter, not a squared linear-conversion
# scale factor. The largest scaled magnitude is 10^18, below I64 maximum.
area_factor : Conversion.AreaUnit -> I64
area_factor = |unit| match unit {
    Conversion.AreaUnit.SquareCentimeter => 10000
    Conversion.AreaUnit.SquareMeter => 100000000
    Conversion.AreaUnit.SquareInch => 64516
    Conversion.AreaUnit.SquareFoot => 144 * 64516
    Conversion.AreaUnit.InternationalAcre => 43560 * 144 * 64516
    Conversion.AreaUnit.Hectare => 1000000000000
}

# Half-picoliters keep every factor integral. The US gallon is exactly
# 231 cubic international inches; there are 16 customary cups and 128
# US fluid ounces per gallon. Scaled numerator magnitude stays below 7.572e18.
volume_factor : Conversion.VolumeUnit -> I64
volume_factor = |unit| match unit {
    Conversion.VolumeUnit.Milliliter => 2000000000
    Conversion.VolumeUnit.Liter => 2000000000000
    Conversion.VolumeUnit.UsLiquidGallon => 7570823568000
    Conversion.VolumeUnit.UsCustomaryCup => 7570823568000 / 16
    Conversion.VolumeUnit.UsFluidOunce => 7570823568000 / 128
}

gcd : I64, I64 -> I64
gcd = |a, b| if b == 0 { a } else { gcd(b, a % b) }

is_rational : Try(Conversion.Rational, Conversion.Failure), I64, I64 -> Bool
is_rational = |result, n, d| match result {
    Ok(value) => value.numerator == n and value.denominator == d
    Err(_) => Bool.False
}

expect is_rational(Conversion.convert(1000, Conversion.Unit.Mile, Conversion.Unit.Meter), 201168, 125)
expect is_rational(Conversion.convert(1000, Conversion.Unit.Pound, Conversion.Unit.Gram), 45359237, 100000)
expect is_rational(Conversion.convert(1000, Conversion.Unit.Ounce, Conversion.Unit.Gram), 45359237, 1600000)
expect is_rational(Conversion.convert(1000, Conversion.Unit.Meter, Conversion.Unit.Mile), 125, 201168)
expect is_rational(Conversion.convert(0 - 125, Conversion.Unit.Foot, Conversion.Unit.Inch), 0 - 3, 2)
expect is_rational(Conversion.convert(250, Conversion.Unit.Meter, Conversion.Unit.Centimeter), 25, 1)
expect is_rational(Conversion.convert(1000, Conversion.Unit.Pound, Conversion.Unit.Ounce), 16, 1)
expect is_rational(Conversion.convert(1000000, Conversion.Unit.Mile, Conversion.Unit.Millimeter), 1609344000, 1)
expect is_rational(Conversion.convert(1, Conversion.Unit.Millimeter, Conversion.Unit.Mile), 1, 1609344000)
expect is_rational(Conversion.convert(1, Conversion.Unit.Milligram, Conversion.Unit.Kilogram), 1, 1000000000)
expect is_rational(Conversion.convert(1, Conversion.Unit.Kilometer, Conversion.Unit.Meter), 1, 1)
expect is_rational(Conversion.convert(0, Conversion.Unit.Gram, Conversion.Unit.Pound), 0, 1)

expect match Conversion.convert(0, Conversion.Unit.Meter, Conversion.Unit.Gram) {
    Err(Conversion.Failure.DifferentDimensions) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert(1000001, Conversion.Unit.Mile, Conversion.Unit.Meter) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert(0 - 1000001, Conversion.Unit.Pound, Conversion.Unit.Gram) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}


# Callers guarantee a positive denominator and a numerator above I64
# minimum, so this absolute value is safe.
reduce_ratio : I64, I64 -> Conversion.Rational
reduce_ratio = |numerator, denominator| {
    magnitude = if numerator < 0 { 0 - numerator } else { numerator }
    divisor = gcd(magnitude, denominator)
    { numerator: numerator / divisor, denominator: denominator / divisor }
}

temperature_is : Try(Conversion.Rational, Conversion.TemperatureFailure), I64, I64 -> Bool
temperature_is = |result, expected_numerator, expected_denominator| match result {
    Ok(value) => value.numerator == expected_numerator and value.denominator == expected_denominator
    Err(_) => Bool.False
}

below_zero : Try(Conversion.Rational, Conversion.TemperatureFailure) -> Bool
below_zero = |result| match result {
    Err(Conversion.TemperatureFailure.BelowAbsoluteZero) => Bool.True
    _ => Bool.False
}

expect temperature_is(Conversion.convert_temperature(0, Conversion.TemperatureUnit.Celsius, Conversion.TemperatureUnit.Fahrenheit), 32, 1)
expect temperature_is(Conversion.convert_temperature(100000, Conversion.TemperatureUnit.Celsius, Conversion.TemperatureUnit.Fahrenheit), 212, 1)
expect temperature_is(Conversion.convert_temperature(212000, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Celsius), 100, 1)
expect temperature_is(Conversion.convert_temperature(0 - 40000, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Celsius), 0 - 40, 1)
expect temperature_is(Conversion.convert_temperature(0 - 40000, Conversion.TemperatureUnit.Celsius, Conversion.TemperatureUnit.Fahrenheit), 0 - 40, 1)
expect temperature_is(Conversion.convert_temperature(0, Conversion.TemperatureUnit.Kelvin, Conversion.TemperatureUnit.Fahrenheit), 0 - 45967, 100)
expect temperature_is(Conversion.convert_temperature(0 - 459670, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Kelvin), 0, 1)
expect temperature_is(Conversion.convert_temperature(0 - 273150, Conversion.TemperatureUnit.Celsius, Conversion.TemperatureUnit.Kelvin), 0, 1)
expect below_zero(Conversion.convert_temperature(0 - 273151, Conversion.TemperatureUnit.Celsius, Conversion.TemperatureUnit.Fahrenheit))
expect below_zero(Conversion.convert_temperature(0 - 459671, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Celsius))
expect below_zero(Conversion.convert_temperature(0 - 1, Conversion.TemperatureUnit.Kelvin, Conversion.TemperatureUnit.Fahrenheit))
expect temperature_is(Conversion.convert_temperature(32001, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Celsius), 1, 1800)
expect temperature_is(Conversion.convert_temperature(31999, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Celsius), 0 - 1, 1800)
expect temperature_is(Conversion.convert_temperature(273151, Conversion.TemperatureUnit.Kelvin, Conversion.TemperatureUnit.Kelvin), 273151, 1000)
expect temperature_is(Conversion.convert_temperature(1000000000, Conversion.TemperatureUnit.Kelvin, Conversion.TemperatureUnit.Kelvin), 1000000, 1)

expect match Conversion.convert_temperature(1000000001, Conversion.TemperatureUnit.Celsius, Conversion.TemperatureUnit.Kelvin) {
    Err(Conversion.TemperatureFailure.TemperatureOutOfRange) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert_temperature(0 - 1000000001, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Kelvin) {
    Err(Conversion.TemperatureFailure.TemperatureOutOfRange) => Bool.True
    _ => Bool.False
}

expect Conversion.is_length_unit(Conversion.Unit.Meter) == Bool.True
expect Conversion.is_mass_unit(Conversion.Unit.Meter) == Bool.False
expect Conversion.is_mass_unit(Conversion.Unit.Kilogram) == Bool.True
expect Conversion.same_dimension(Conversion.Unit.Inch, Conversion.Unit.Kilometer) == Bool.True
expect Conversion.same_dimension(Conversion.Unit.Inch, Conversion.Unit.Gram) == Bool.False
expect Conversion.is_binary_capacity(Conversion.CapacityUnit.Mebibyte) == Bool.True
expect Conversion.is_binary_capacity(Conversion.CapacityUnit.Megabyte) == Bool.False
expect Conversion.is_binary_data_rate(Conversion.DataRateUnit.KibibytePerSecond) == Bool.True
expect Conversion.is_binary_data_rate(Conversion.DataRateUnit.MegabitPerSecond) == Bool.False
expect Conversion.is_exact_integer({ numerator: 16, denominator: 1 }) == Bool.True
expect Conversion.is_exact_integer({ numerator: 3, denominator: 2 }) == Bool.False
expect Conversion.is_zero_rational({ numerator: 0, denominator: 1 }) == Bool.True
expect Conversion.is_negative_rational({ numerator: 0 - 3, denominator: 2 }) == Bool.True
expect Conversion.truncate_whole({ numerator: 7, denominator: 2 }) == 3
expect Conversion.truncate_whole({ numerator: 0 - 7, denominator: 2 }) == 0 - 3
