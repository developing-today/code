import units.Conversion

TemperatureConsumer := {}.{}

measured : Try(Conversion.Rational, Conversion.TemperatureFailure)
measured = Conversion.convert_temperature(32001, Conversion.TemperatureUnit.Fahrenheit, Conversion.TemperatureUnit.Kelvin)

expect match measured {
    Ok(value) => value.numerator == 491671 and value.denominator == 1800
    Err(_) => Bool.False
}
