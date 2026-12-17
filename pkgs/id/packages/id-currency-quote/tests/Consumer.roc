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

expect {
    left : Quote.Rate
    left = { source: "AAA", target: "BBB", numerator: 6, denominator: 8, source_id: "sample-a", issued: 100, expires: 200 }
    request : Quote.Request
    request = { source: "AAA", target: "BBB", source_minor: 7, at_second: 100 }
    right = { ..left, numerator: 7, denominator: 9, source_id: "sample-b" }
    Quote.compare_captures(left, right, request) == Ok(LeftLower) and
        Quote.compare_captures(right, left, request) == Ok(LeftHigher) and
        Quote.compare_captures(left, { ..left, numerator: 3, denominator: 4 }, request) == Ok(Same)
}

expect {
    valid : Quote.Rate
    valid = { source: "AAA", target: "BBB", numerator: 1, denominator: 1, source_id: "sample", issued: 100, expires: 200 }
    request : Quote.Request
    request = { source: "AAA", target: "BBB", source_minor: 7, at_second: 100 }
    match (Quote.compare_captures(valid, { ..valid, issued: 90, expires: 100 }, request),
        Quote.compare_captures({ ..valid, source: "BBB", target: "AAA" }, valid, request)) {
        (Err(RightRefused(Quote.Failure.Expired)), Err(LeftRefused(Quote.Failure.DifferentDirection))) => Bool.True
        _ => Bool.False
    }
}
