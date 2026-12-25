import units.ConversionText
import units.Conversion

Consumer := {}.{}

requested : Conversion.Unit
requested = Conversion.Unit.Ounce

exact : Try(Conversion.Rational, Conversion.Failure)
exact = Conversion.convert(250, Conversion.Unit.Pound, requested)

expect match exact {
    Ok(value) => value.numerator == 4 and value.denominator == 1
    Err(_) => Bool.False
}

expect match ConversionText.convert("32.001 F -> K") {
    Ok(value) => value == "491671/1800 K"
    Err(_) => Bool.False
}

delta_is : Try(Conversion.Rational, Conversion.TemperatureFailure), I64, I64 -> Bool
delta_is = |result, numerator, denominator| match result {
    Ok(ratio) => ratio.numerator == numerator and ratio.denominator == denominator
    Err(_) => Bool.False
}

expect delta_is(Conversion.convert_temperature_delta(9000, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Celsius), 5, 1)

expect delta_is(Conversion.convert_temperature_delta(0 - 1, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Kelvin), 0 - 1, 1800)

expect delta_is(Conversion.convert_temperature_delta(0 - 1, Conversion.TemperatureUnit.Celsius, Conversion.TemperatureUnit.Fahrenheit), 0 - 9, 5000)

expect delta_is(Conversion.convert_temperature_delta(0, Conversion.TemperatureUnit.Kelvin, Conversion.TemperatureUnit.Fahrenheit), 0, 1) and
    delta_is(Conversion.convert_temperature_delta(0 - 1000000000, Conversion.TemperatureUnit.Kelvin, Conversion.TemperatureUnit.Celsius), 0 - 1000000, 1)

expect match (
    Conversion.convert_temperature_delta(1000000001, Conversion.TemperatureUnit.Kelvin, Conversion.TemperatureUnit.Fahrenheit),
    Conversion.convert_temperature(0 - 1, Conversion.TemperatureUnit.Kelvin, Conversion.TemperatureUnit.Fahrenheit),
) {
    (Err(Conversion.TemperatureFailure.TemperatureOutOfRange), Err(Conversion.TemperatureFailure.BelowAbsoluteZero)) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert_speed(3600, Conversion.SpeedUnit.KilometersPerHour, Conversion.SpeedUnit.MetersPerSecond) {
    Ok(value) => value.numerator == 1 and value.denominator == 1
    Err(_) => Bool.False
}
expect match Conversion.convert_speed(1000, Conversion.SpeedUnit.Knot, Conversion.SpeedUnit.KilometersPerHour) {
    Ok(value) => value.numerator == 463 and value.denominator == 250
    Err(_) => Bool.False
}
expect match Conversion.convert_speed(0 - 1000, Conversion.SpeedUnit.MilesPerHour, Conversion.SpeedUnit.FeetPerSecond) {
    Ok(value) => value.numerator == 0 - 22 and value.denominator == 15
    Err(_) => Bool.False
}
expect match Conversion.convert_speed(1000000, Conversion.SpeedUnit.MetersPerSecond, Conversion.SpeedUnit.KilometersPerHour) {
    Ok(value) => value.numerator == 3600 and value.denominator == 1
    Err(_) => Bool.False
}
expect match Conversion.convert_speed(0, Conversion.SpeedUnit.Knot, Conversion.SpeedUnit.MilesPerHour) {
    Ok(value) => value.numerator == 0 and value.denominator == 1
    Err(_) => Bool.False
}
expect match Conversion.convert_speed(1000001, Conversion.SpeedUnit.MetersPerSecond,
    Conversion.SpeedUnit.MilesPerHour) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert_speed(0 - 1000000, Conversion.SpeedUnit.MetersPerSecond,
    Conversion.SpeedUnit.KilometersPerHour) {
    Ok(value) => value.numerator == 0 - 3600 and value.denominator == 1
    Err(_) => Bool.False
}
expect match Conversion.convert_speed(0 - 1000001, Conversion.SpeedUnit.MetersPerSecond,
    Conversion.SpeedUnit.MilesPerHour) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

volume_ratio_is : Try(Conversion.Rational, Conversion.Failure), I64, I64 -> Bool
volume_ratio_is = |result, numerator, denominator| match result {
    Ok(value) => value.numerator == numerator and value.denominator == denominator
    Err(_) => Bool.False
}

expect volume_ratio_is(Conversion.convert_volume(1000, Conversion.VolumeUnit.UsLiquidGallon, Conversion.VolumeUnit.Liter), 473176473, 125000000)
expect volume_ratio_is(Conversion.convert_volume(1000, Conversion.VolumeUnit.UsFluidOunce, Conversion.VolumeUnit.Milliliter), 473176473, 16000000)
expect volume_ratio_is(Conversion.convert_volume(1000, Conversion.VolumeUnit.UsCustomaryCup, Conversion.VolumeUnit.UsFluidOunce), 8, 1)
expect volume_ratio_is(Conversion.convert_volume(1000, Conversion.VolumeUnit.UsLiquidGallon, Conversion.VolumeUnit.UsFluidOunce), 128, 1)
expect volume_ratio_is(Conversion.convert_volume(1, Conversion.VolumeUnit.Milliliter, Conversion.VolumeUnit.Liter), 1, 1000000)
expect volume_ratio_is(Conversion.convert_volume(0, Conversion.VolumeUnit.Liter, Conversion.VolumeUnit.UsLiquidGallon), 0, 1)
expect volume_ratio_is(Conversion.convert_volume(1000000, Conversion.VolumeUnit.UsLiquidGallon, Conversion.VolumeUnit.Liter), 473176473, 125000)
expect volume_ratio_is(Conversion.convert_volume(0 - 1000000, Conversion.VolumeUnit.UsLiquidGallon, Conversion.VolumeUnit.Liter), 0 - 473176473, 125000)
expect match Conversion.convert_volume(1000001, Conversion.VolumeUnit.UsLiquidGallon, Conversion.VolumeUnit.Liter) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

area_ratio_is : Try(Conversion.Rational, Conversion.Failure), I64, I64 -> Bool
area_ratio_is = |result, numerator, denominator| match result {
    Ok(value) => value.numerator == numerator and value.denominator == denominator
    Err(_) => Bool.False
}

expect area_ratio_is(Conversion.convert_area(1000, Conversion.AreaUnit.InternationalAcre, Conversion.AreaUnit.SquareFoot), 43560, 1)
expect area_ratio_is(Conversion.convert_area(1000, Conversion.AreaUnit.InternationalAcre, Conversion.AreaUnit.SquareMeter), 316160658, 78125)
expect area_ratio_is(Conversion.convert_area(1000, Conversion.AreaUnit.SquareInch, Conversion.AreaUnit.SquareCentimeter), 16129, 2500)
expect area_ratio_is(Conversion.convert_area(1000, Conversion.AreaUnit.SquareFoot, Conversion.AreaUnit.SquareInch), 144, 1)
expect area_ratio_is(Conversion.convert_area(1, Conversion.AreaUnit.SquareCentimeter, Conversion.AreaUnit.Hectare), 1, 100000000000)
expect area_ratio_is(Conversion.convert_area(1000000, Conversion.AreaUnit.Hectare, Conversion.AreaUnit.SquareMeter), 10000000, 1)
expect area_ratio_is(Conversion.convert_area(0 - 1000000, Conversion.AreaUnit.Hectare, Conversion.AreaUnit.SquareMeter), 0 - 10000000, 1)
expect area_ratio_is(Conversion.convert_area(0, Conversion.AreaUnit.SquareInch, Conversion.AreaUnit.SquareMeter), 0, 1)
expect match Conversion.convert_area(0 - 1000001, Conversion.AreaUnit.Hectare, Conversion.AreaUnit.SquareMeter) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert_duration(1000, Conversion.DurationUnit.Week, Conversion.DurationUnit.Hour) {
    Ok(ratio) => ratio.numerator == 168 and ratio.denominator == 1
    _ => Bool.False
}

expect match Conversion.convert_duration(-1250, Conversion.DurationUnit.Minute, Conversion.DurationUnit.Hour) {
    Ok(ratio) => ratio.numerator == -1 and ratio.denominator == 48
    _ => Bool.False
}

expect match Conversion.convert_duration(1, Conversion.DurationUnit.Microsecond, Conversion.DurationUnit.Week) {
    Ok(ratio) => ratio.numerator == 1 and ratio.denominator == 604800000000000
    _ => Bool.False
}

expect match Conversion.convert_duration(1000000, Conversion.DurationUnit.Week, Conversion.DurationUnit.Microsecond) {
    Ok(ratio) => ratio.numerator == 604800000000000 and ratio.denominator == 1
    _ => Bool.False
}

expect match Conversion.convert_duration(1000001, Conversion.DurationUnit.Day, Conversion.DurationUnit.Hour) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert_energy(1000, Conversion.EnergyUnit.KilowattHour, Conversion.EnergyUnit.Megajoule) {
    Ok(ratio) => ratio.numerator == 18 and ratio.denominator == 5
    _ => Bool.False
}

expect match Conversion.convert_energy(-1250, Conversion.EnergyUnit.WattHour, Conversion.EnergyUnit.Kilojoule) {
    Ok(ratio) => ratio.numerator == -9 and ratio.denominator == 2
    _ => Bool.False
}

expect match Conversion.convert_energy(1, Conversion.EnergyUnit.Joule, Conversion.EnergyUnit.KilowattHour) {
    Ok(ratio) => ratio.numerator == 1 and ratio.denominator == 3600000000
    _ => Bool.False
}

expect match Conversion.convert_energy(1000000, Conversion.EnergyUnit.KilowattHour, Conversion.EnergyUnit.Joule) {
    Ok(ratio) => ratio.numerator == 3600000000 and ratio.denominator == 1
    _ => Bool.False
}

expect match Conversion.convert_energy(0, Conversion.EnergyUnit.Megajoule, Conversion.EnergyUnit.WattHour) {
    Ok(ratio) => ratio.numerator == 0 and ratio.denominator == 1
    _ => Bool.False
}

expect match Conversion.convert_energy(-1000001, Conversion.EnergyUnit.KilowattHour, Conversion.EnergyUnit.Joule) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert_pressure(1000, Conversion.PressureUnit.StandardAtmosphere, Conversion.PressureUnit.Kilopascal) {
    Ok(ratio) => ratio.numerator == 4053 and ratio.denominator == 40
    _ => Bool.False
}
expect match Conversion.convert_pressure(-750, Conversion.PressureUnit.Bar, Conversion.PressureUnit.Hectopascal) {
    Ok(ratio) => ratio.numerator == -750 and ratio.denominator == 1
    _ => Bool.False
}
expect match Conversion.convert_pressure(1, Conversion.PressureUnit.Pascal, Conversion.PressureUnit.StandardAtmosphere) {
    Ok(ratio) => ratio.numerator == 1 and ratio.denominator == 101325000
    _ => Bool.False
}
expect match Conversion.convert_pressure(1000000, Conversion.PressureUnit.StandardAtmosphere, Conversion.PressureUnit.Pascal) {
    Ok(ratio) => ratio.numerator == 101325000 and ratio.denominator == 1
    _ => Bool.False
}
expect match Conversion.convert_pressure(-1000001, Conversion.PressureUnit.Bar, Conversion.PressureUnit.Pascal) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

expect match Conversion.convert_capacity(1000, Conversion.CapacityUnit.Gibibyte, Conversion.CapacityUnit.Mebibyte) {
    Ok(ratio) => ratio.numerator == 1024 and ratio.denominator == 1
    _ => Bool.False
}

expect match Conversion.convert_capacity(1000, Conversion.CapacityUnit.Kibibyte, Conversion.CapacityUnit.Kilobyte) {
    Ok(ratio) => ratio.numerator == 128 and ratio.denominator == 125
    _ => Bool.False
}

expect match Conversion.convert_capacity(-1000, Conversion.CapacityUnit.Gigabyte, Conversion.CapacityUnit.Megabyte) {
    Ok(ratio) => ratio.numerator == -1000 and ratio.denominator == 1
    _ => Bool.False
}

expect match Conversion.convert_capacity(1, Conversion.CapacityUnit.Byte, Conversion.CapacityUnit.Gibibyte) {
    Ok(ratio) => ratio.numerator == 1 and ratio.denominator == 1073741824000
    _ => Bool.False
}

expect match Conversion.convert_capacity(1000001, Conversion.CapacityUnit.Gibibyte, Conversion.CapacityUnit.Byte) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

expect rate_is(1000, Conversion.DataRateUnit.MegabitPerSecond, Conversion.DataRateUnit.MegabytePerSecond, 1, 8)
expect rate_is(1000, Conversion.DataRateUnit.MegabytePerSecond, Conversion.DataRateUnit.MegabitPerSecond, 8, 1)
expect rate_is(1000, Conversion.DataRateUnit.MebibytePerSecond, Conversion.DataRateUnit.MegabitPerSecond, 131072, 15625)
expect rate_is(-1250, Conversion.DataRateUnit.KibibytePerSecond, Conversion.DataRateUnit.KilobitPerSecond, -256, 25)
expect rate_is(0, Conversion.DataRateUnit.GigabitPerSecond, Conversion.DataRateUnit.MegabytePerSecond, 0, 1)
expect rate_is(1000000, Conversion.DataRateUnit.GigabitPerSecond, Conversion.DataRateUnit.BitPerSecond, 1000000000000, 1)
expect match Conversion.convert_data_rate(-1000001, Conversion.DataRateUnit.GigabitPerSecond, Conversion.DataRateUnit.BitPerSecond) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

rate_is : I64, Conversion.DataRateUnit, Conversion.DataRateUnit, I64, I64 -> Bool
rate_is = |amount, from, into, numerator, denominator| match Conversion.convert_data_rate(amount, from, into) {
    Ok(ratio) => ratio.numerator == numerator and ratio.denominator == denominator
    Err(_) => Bool.False
}

power_is : I64, Conversion.PowerUnit, Conversion.PowerUnit, I64, I64 -> Bool
power_is = |amount, source, destination, numerator, denominator| match Conversion.convert_power(amount, source, destination) {
    Ok(ratio) => ratio.numerator == numerator and ratio.denominator == denominator
    Err(_) => Bool.False
}

expect power_is(1250, Conversion.PowerUnit.Kilowatt, Conversion.PowerUnit.Watt, 1250, 1)
expect power_is(-1250, Conversion.PowerUnit.Watt, Conversion.PowerUnit.Kilowatt, -1, 800)
expect power_is(1, Conversion.PowerUnit.Milliwatt, Conversion.PowerUnit.Watt, 1, 1000000)
expect power_is(1000000, Conversion.PowerUnit.Megawatt, Conversion.PowerUnit.Microwatt, 1000000000000000, 1)
expect power_is(0, Conversion.PowerUnit.Megawatt, Conversion.PowerUnit.Microwatt, 0, 1)
expect match Conversion.convert_power(-1000001, Conversion.PowerUnit.Megawatt, Conversion.PowerUnit.Microwatt) {
    Err(Conversion.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}

expect match (
    ConversionText.convert("3.6 km/h -> m/s"),
    ConversionText.convert("-1 mph -> ft/s"),
    ConversionText.convert("1 kn -> km/h"),
    ConversionText.convert("1000 m/s -> km/h"),
) {
    (Ok("1 m/s"), Ok("-22/15 ft/s"), Ok("463/250 km/h"), Ok("3600 km/h")) => Bool.True
    _ => Bool.False
}

expect match (
    ConversionText.convert("1000.001 m/s -> km/h"),
    ConversionText.convert("1 m -> m/s"),
    ConversionText.convert("1 kn -> K"),
    ConversionText.convert("1 M/S -> m/s"),
) {
    (Err(ConversionText.Failure.OutOfRange), Err(ConversionText.Failure.DifferentDimensions),
        Err(ConversionText.Failure.DifferentDimensions), Err(ConversionText.Failure.UnknownUnit)) => Bool.True
    _ => Bool.False
}

expect match (
    ConversionText.convert("1.5 h -> min"),
    ConversionText.convert("-1 ms -> s"),
    ConversionText.convert("0.001 us -> us"),
    ConversionText.convert("1 wk -> d"),
    ConversionText.convert("1000 wk -> us"),
) {
    (Ok("90 min"), Ok("-1/1000 s"), Ok("1/1000 us"), Ok("7 d"), Ok("604800000000000 us")) => Bool.True
    _ => Bool.False
}

expect match (
    ConversionText.convert("1000.001 wk -> us"),
    ConversionText.convert("1 m -> min"),
    ConversionText.convert("1 h -> km/h"),
    ConversionText.convert("1 H -> min"),
) {
    (Err(ConversionText.Failure.OutOfRange), Err(ConversionText.Failure.DifferentDimensions),
        Err(ConversionText.Failure.DifferentDimensions), Err(ConversionText.Failure.UnknownUnit)) => Bool.True
    _ => Bool.False
}

expect match (
    ConversionText.convert("1 ft2 -> in2"),
    ConversionText.convert("-0.5 ha -> m2"),
    ConversionText.convert("1 m2 -> cm2"),
    ConversionText.convert("1 acre -> ft2"),
    ConversionText.convert("1 gal-us -> cup-us"),
    ConversionText.convert("1 cup-us -> fl-oz-us"),
    ConversionText.convert("0.125 L -> mL"),
) {
    (Ok("144 in2"), Ok("-5000 m2"), Ok("10000 cm2"), Ok("43560 ft2"),
        Ok("16 cup-us"), Ok("8 fl-oz-us"), Ok("125 mL")) => Bool.True
    _ => Bool.False
}

expect match (
    ConversionText.convert("1000.001 m2 -> cm2"),
    ConversionText.convert("1 m -> m2"),
    ConversionText.convert("1 oz -> fl-oz-us"),
    ConversionText.convert("1 gal -> L"),
) {
    (Err(ConversionText.Failure.OutOfRange), Err(ConversionText.Failure.DifferentDimensions),
        Err(ConversionText.Failure.DifferentDimensions), Err(ConversionText.Failure.UnknownUnit)) => Bool.True
    _ => Bool.False
}
