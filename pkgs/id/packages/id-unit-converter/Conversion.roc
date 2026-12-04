## Exact offline length and mass conversion. Input is a signed count of
## thousandths of the source unit, within +/-1,000,000. The answer is a
## reduced rational in whole destination units with positive denominator.
Conversion := {}.{
    Unit := [Millimeter, Centimeter, Meter, Kilometer, Inch, Foot, Mile, Milligram, Gram, Kilogram, Ounce, Pound].{}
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
