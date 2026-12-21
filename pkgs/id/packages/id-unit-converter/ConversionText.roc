import Conversion

## Bounded offline grammar: NUMBER UNIT -> UNIT (one ASCII space between tokens).
## NUMBER is [+-]?[0-9]+ with an optional dot and one to three following digits.
## Exact case-sensitive units: mm cm m km in ft mi mg g kg oz lb C F K,
## m/s km/h mph ft/s kn for speed, us ms s min h d wk for duration,
## cm2 m2 in2 ft2 acre ha for area, and mL L gal-us cup-us fl-oz-us for volume.
## Result is a reduced fraction or integer followed by the target unit.
ConversionText := {}.{
    Failure := [TooLong, BadStructure, BadNumber, UnknownUnit, DifferentDimensions, OutOfRange, BelowAbsoluteZero].{}

    convert : Str -> Try(Str, Failure)
    convert = |request| {
        if Str.count_utf8_bytes(request) > 64 {
            Err(Failure.TooLong)
        } else {
            fields = Str.split_on(request, " ")
            if List.len(fields) != 4 or field(fields, 2) != "->" {
                Err(Failure.BadStructure)
            } else {
                match parse_number(field(fields, 0)) {
                    Err(problem) => Err(problem)
                    Ok(amount) => convert_units(amount, field(fields, 1), field(fields, 3))
                }
            }
        }
    }
}

TextUnit := [Physical(Conversion.Unit), Temperature(Conversion.TemperatureUnit), Speed(Conversion.SpeedUnit), Duration(Conversion.DurationUnit), Area(Conversion.AreaUnit), Volume(Conversion.VolumeUnit)].{}

field : List(Str), U64 -> Str
field = |fields, index| List.get(fields, index) ?? ""

parse_unit : Str -> Try(TextUnit, ConversionText.Failure)
parse_unit = |raw| match raw {
    "mm" => Ok(TextUnit.Physical(Conversion.Unit.Millimeter))
    "cm" => Ok(TextUnit.Physical(Conversion.Unit.Centimeter))
    "m" => Ok(TextUnit.Physical(Conversion.Unit.Meter))
    "km" => Ok(TextUnit.Physical(Conversion.Unit.Kilometer))
    "in" => Ok(TextUnit.Physical(Conversion.Unit.Inch))
    "ft" => Ok(TextUnit.Physical(Conversion.Unit.Foot))
    "mi" => Ok(TextUnit.Physical(Conversion.Unit.Mile))
    "mg" => Ok(TextUnit.Physical(Conversion.Unit.Milligram))
    "g" => Ok(TextUnit.Physical(Conversion.Unit.Gram))
    "kg" => Ok(TextUnit.Physical(Conversion.Unit.Kilogram))
    "oz" => Ok(TextUnit.Physical(Conversion.Unit.Ounce))
    "lb" => Ok(TextUnit.Physical(Conversion.Unit.Pound))
    "m/s" => Ok(TextUnit.Speed(Conversion.SpeedUnit.MetersPerSecond))
    "km/h" => Ok(TextUnit.Speed(Conversion.SpeedUnit.KilometersPerHour))
    "mph" => Ok(TextUnit.Speed(Conversion.SpeedUnit.MilesPerHour))
    "ft/s" => Ok(TextUnit.Speed(Conversion.SpeedUnit.FeetPerSecond))
    "kn" => Ok(TextUnit.Speed(Conversion.SpeedUnit.Knot))
    "us" => Ok(TextUnit.Duration(Conversion.DurationUnit.Microsecond))
    "ms" => Ok(TextUnit.Duration(Conversion.DurationUnit.Millisecond))
    "s" => Ok(TextUnit.Duration(Conversion.DurationUnit.Second))
    "min" => Ok(TextUnit.Duration(Conversion.DurationUnit.Minute))
    "h" => Ok(TextUnit.Duration(Conversion.DurationUnit.Hour))
    "d" => Ok(TextUnit.Duration(Conversion.DurationUnit.Day))
    "wk" => Ok(TextUnit.Duration(Conversion.DurationUnit.Week))
    "cm2" => Ok(TextUnit.Area(Conversion.AreaUnit.SquareCentimeter))
    "m2" => Ok(TextUnit.Area(Conversion.AreaUnit.SquareMeter))
    "in2" => Ok(TextUnit.Area(Conversion.AreaUnit.SquareInch))
    "ft2" => Ok(TextUnit.Area(Conversion.AreaUnit.SquareFoot))
    "acre" => Ok(TextUnit.Area(Conversion.AreaUnit.InternationalAcre))
    "ha" => Ok(TextUnit.Area(Conversion.AreaUnit.Hectare))
    "mL" => Ok(TextUnit.Volume(Conversion.VolumeUnit.Milliliter))
    "L" => Ok(TextUnit.Volume(Conversion.VolumeUnit.Liter))
    "gal-us" => Ok(TextUnit.Volume(Conversion.VolumeUnit.UsLiquidGallon))
    "cup-us" => Ok(TextUnit.Volume(Conversion.VolumeUnit.UsCustomaryCup))
    "fl-oz-us" => Ok(TextUnit.Volume(Conversion.VolumeUnit.UsFluidOunce))
    "C" => Ok(TextUnit.Temperature(Conversion.TemperatureUnit.Celsius))
    "F" => Ok(TextUnit.Temperature(Conversion.TemperatureUnit.Fahrenheit))
    "K" => Ok(TextUnit.Temperature(Conversion.TemperatureUnit.Kelvin))
    _ => Err(ConversionText.Failure.UnknownUnit)
}

convert_units : I64, Str, Str -> Try(Str, ConversionText.Failure)
convert_units = |amount, source, destination| match parse_unit(source) {
    Err(problem) => Err(problem)
    Ok(from_unit) => match parse_unit(destination) {
        Err(problem) => Err(problem)
        Ok(to_unit) => match (from_unit, to_unit) {
            (TextUnit.Physical(from), TextUnit.Physical(into)) => match Conversion.convert(amount, from, into) {
                Ok(value) => Ok(render(value, destination))
                Err(Conversion.Failure.OutOfRange) => Err(ConversionText.Failure.OutOfRange)
                Err(Conversion.Failure.DifferentDimensions) => Err(ConversionText.Failure.DifferentDimensions)
            }
            (TextUnit.Speed(from_speed), TextUnit.Speed(to_speed)) => match Conversion.convert_speed(amount, from_speed, to_speed) {
                Ok(value) => Ok(render(value, destination))
                Err(Conversion.Failure.OutOfRange) => Err(ConversionText.Failure.OutOfRange)
                Err(Conversion.Failure.DifferentDimensions) => Err(ConversionText.Failure.DifferentDimensions)
            }
            (TextUnit.Duration(from_time), TextUnit.Duration(to_time)) => match Conversion.convert_duration(amount, from_time, to_time) {
                Ok(value) => Ok(render(value, destination))
                Err(Conversion.Failure.OutOfRange) => Err(ConversionText.Failure.OutOfRange)
                Err(Conversion.Failure.DifferentDimensions) => Err(ConversionText.Failure.DifferentDimensions)
            }
            (TextUnit.Area(from_area), TextUnit.Area(to_area)) => match Conversion.convert_area(amount, from_area, to_area) {
                Ok(value) => Ok(render(value, destination))
                Err(Conversion.Failure.OutOfRange) => Err(ConversionText.Failure.OutOfRange)
                Err(Conversion.Failure.DifferentDimensions) => Err(ConversionText.Failure.DifferentDimensions)
            }
            (TextUnit.Volume(from_volume), TextUnit.Volume(to_volume)) => match Conversion.convert_volume(amount, from_volume, to_volume) {
                Ok(value) => Ok(render(value, destination))
                Err(Conversion.Failure.OutOfRange) => Err(ConversionText.Failure.OutOfRange)
                Err(Conversion.Failure.DifferentDimensions) => Err(ConversionText.Failure.DifferentDimensions)
            }
            (TextUnit.Temperature(from_temp), TextUnit.Temperature(to_temp)) => match Conversion.convert_temperature(amount, from_temp, to_temp) {
                Ok(value) => Ok(render(value, destination))
                Err(Conversion.TemperatureFailure.TemperatureOutOfRange) => Err(ConversionText.Failure.OutOfRange)
                Err(Conversion.TemperatureFailure.BelowAbsoluteZero) => Err(ConversionText.Failure.BelowAbsoluteZero)
            }
            _ => Err(ConversionText.Failure.DifferentDimensions)
        }
    }
}

render : Conversion.Rational, Str -> Str
render = |value, label| {
    number = if value.denominator == 1 { value.numerator.to_str() }
        else { Str.join_with([value.numerator.to_str(), value.denominator.to_str()], "/") }
    Str.join_with([number, label], " ")
}

parse_number : Str -> Try(I64, ConversionText.Failure)
parse_number = |raw| {
    parts = Str.split_on(raw, ".")
    whole_bytes = Str.to_utf8(field(parts, 0))
    first = List.get(whole_bytes, 0) ?? 0
    signed = first == 43 or first == 45
    # Consume the sign in the digit fold; both signs still require whole digits.
    width = List.len(whole_bytes)
    fraction = Str.to_utf8(field(parts, 1))
    places = List.len(fraction)
    dotted = List.len(parts) == 2
    if width == 0 or (signed and width == 1) or List.len(parts) > 2 or (dotted and (places < 1 or places > 3)) {
        Err(ConversionText.Failure.BadNumber)
    } else {
        match digits(whole_bytes, signed) {
            Err(problem) => Err(problem)
            Ok(whole) => match digits(fraction, Bool.False) {
                Err(problem) => Err(problem)
                Ok(tail) => {
                    scale = if places == 1 { 100 } else if places == 2 { 10 } else { 1 }
                    value = whole * 1000 + tail * scale
                    Ok(if first == 45 { 0 - value } else { value })
                }
            }
        }
    }
}

digits : List(U8), Bool -> Try(I64, ConversionText.Failure)
digits = |bytes, has_sign| List.fold_with_index(bytes, Ok(0), |total, byte, index|
    if has_sign and index == 0 { total }
    else if byte < 48 or byte > 57 { Err(ConversionText.Failure.BadNumber) }
    else match total {
        Err(problem) => Err(problem)
        Ok(value) => {
            # Keep parsing all digits after saturating beyond both core bounds.
            next = value * 10 + (byte - 48).to_i64()
            Ok(if next > 1000001 { 1000001 } else { next })
        }
    })

is_output : Str, Str -> Bool
is_output = |input, expected| match ConversionText.convert(input) {
    Ok(result) => result == expected
    Err(_) => Bool.False
}

expect is_output("1.25 mi -> km", "12573/6250 km")
expect is_output("32.001 F -> K", "491671/1800 K")
expect is_output("-0.125 ft -> in", "-3/2 in")
expect is_output("+0002 lb -> oz", "32 oz")
expect is_output("-0.000 kg -> g", "0 g")
expect is_output("-273.150 C -> K", "0 K")
expect is_output("1000000 K -> K", "1000000 K")

expect match ConversionText.convert("1 m -> g") {
    Err(ConversionText.Failure.DifferentDimensions) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("1 m -> C") {
    Err(ConversionText.Failure.DifferentDimensions) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("-273.151 C -> K") {
    Err(ConversionText.Failure.BelowAbsoluteZero) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("1000.001 mi -> km") {
    Err(ConversionText.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("99999999999999999999999999 F -> K") {
    Err(ConversionText.Failure.OutOfRange) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("1.0001 m -> cm") {
    Err(ConversionText.Failure.BadNumber) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("1e2 m -> cm") {
    Err(ConversionText.Failure.BadNumber) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("1 m -> CM") {
    Err(ConversionText.Failure.UnknownUnit) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("1 m => cm") {
    Err(ConversionText.Failure.BadStructure) => Bool.True
    _ => Bool.False
}
expect match ConversionText.convert("9999999999999999999999999999999999999999999999999999999999999999999 m -> cm") {
    Err(ConversionText.Failure.TooLong) => Bool.True
    _ => Bool.False
}
