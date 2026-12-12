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
