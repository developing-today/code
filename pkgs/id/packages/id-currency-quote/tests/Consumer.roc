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
    comparison_request : Quote.Request
    comparison_request = { source: "AAA", target: "BBB", source_minor: 7, at_second: 100 }
    right = { ..left, numerator: 7, denominator: 9, source_id: "sample-b" }
    match (Quote.compare_captures(left, right, comparison_request),
        Quote.compare_captures(right, left, comparison_request),
        Quote.compare_captures(left, { ..left, numerator: 3, denominator: 4 }, comparison_request)) {
        (Ok(LeftLower), Ok(LeftHigher), Ok(Same)) => Bool.True
        _ => Bool.False
    }
}

expect {
    valid : Quote.Rate
    valid = { source: "AAA", target: "BBB", numerator: 1, denominator: 1, source_id: "sample", issued: 100, expires: 200 }
    comparison_request : Quote.Request
    comparison_request = { source: "AAA", target: "BBB", source_minor: 7, at_second: 100 }
    match (Quote.compare_captures(valid, { ..valid, issued: 90, expires: 100 }, comparison_request),
        Quote.compare_captures({ ..valid, source: "BBB", target: "AAA" }, valid, comparison_request)) {
        (Err(RightRefused(Quote.Failure.Expired)), Err(LeftRefused(Quote.Failure.DifferentDirection))) => Bool.True
        _ => Bool.False
    }
}

expect {
    a = { ..synthetic, numerator: 2, denominator: 3, source_id: "lower" }
    b = { ..synthetic, numerator: 3, denominator: 4, source_id: "earliest" }
    c = { ..synthetic, numerator: 6, denominator: 8, source_id: "later equivalent" }
    one = { ..request, source_minor: 1 }
    match Quote.highest_capture([a, b, c], one, 3) {
        Ok(choice) => choice.index == 1 and choice.estimate.captured.source_id == "earliest"
            and choice.estimate.target_whole_minor == 0 and choice.estimate.remainder == 3 and choice.estimate.divisor == 4
        _ => Bool.False
    }
}

expect {
    expired = { ..synthetic, expires: 15 }
    match (Quote.highest_capture([synthetic, expired], request, 2),
        Quote.highest_capture([synthetic, expired], request, 1),
        Quote.highest_capture([], request, 10),
        Quote.highest_capture(List.repeat(synthetic, 129), request, 129)) {
        (Err(RefusedAt(problem)), Err(TooManyCaptures), Err(NoCaptures), Err(TooManyCaptures)) =>
            match problem.reason {
                Quote.Failure.Expired => problem.index == 1
                _ => Bool.False
            }
        _ => Bool.False
    }
}
