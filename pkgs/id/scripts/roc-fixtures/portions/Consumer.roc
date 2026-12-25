import portions.Portions

Consumer := {}.{}

## Independent exact values, including leading zeroes, omitted trailing
## fractional digits, and the largest representable quantities.
cases : List({ text : Str, places : U64, scaled : U64 })
cases = [
    { text: "000000", places: 0, scaled: 0 },
    { text: "000012.050", places: 3, scaled: 12050 },
    { text: "9", places: 2, scaled: 900 },
    { text: "0.9", places: 3, scaled: 900 },
    { text: "999999.99", places: 2, scaled: 99999999 },
    { text: "999999.999", places: 3, scaled: 999999999 },
]
expect List.all(cases, |c| Portions.amount(c.text, c.places) == c.scaled)

## Precision changes preserve representable amounts without rounding.
expect List.all(["0", "9.0", "12.3", "12.50", "999999.99"], |text| {
    centi = Portions.amount(text, 2)
    milli = Portions.amount(text, 3)
    centi < Portions.invalid and milli < Portions.invalid and
        milli == centi * 10 and milli / 10 == centi
})

## Parsing the same ingredient quantities at either supported precision
## keeps their 1:3 ratio, before any app-specific scaling is applied.
expect List.all([2.U64, 3.U64], |places| {
    smaller = Portions.amount("1.25", places)
    larger = Portions.amount("3.75", places)
    smaller > 0 and larger < Portions.invalid and larger == smaller * 3
})

expect List.all(["", ".5", "1.", "1.2.3", "+1", "-1", "1e2", "1,25", "１２", " 1", "1 ", "1234567"],
                |text| Portions.amount(text, 3) == Portions.invalid)
expect Portions.amount("12.345", 2) == Portions.invalid and Portions.amount("1", 4) == Portions.invalid
