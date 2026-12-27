import currency.Quote

Consumer := {}.{}

synthetic : Quote.Rate
synthetic = { source: "XXX", target: "ZZZ", numerator: 11, denominator: 4, source_id: "example-remote-capture", issued: 7, expires: 16 }

request : Quote.Request
request = { source: "XXX", target: "ZZZ", source_minor: 5, at_second: 15 }

expect match Quote.estimate(synthetic, request) {
    Ok(quote) => quote.target_whole_minor == 13 and quote.remainder == 3 and quote.divisor == 4 and
        quote.captured.source_id == "example-remote-capture" and quote.captured.expires == 16
    Err(_) => Bool.False
}
expect match Quote.estimate(synthetic, { ..request, at_second: 16 }) {
    Err(Quote.Failure.Expired) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate(synthetic, { ..request, source: "ZZZ", target: "XXX" }) {
    Err(Quote.Failure.DifferentDirection) => Bool.True
    _ => Bool.False
}
