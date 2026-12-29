## Offline arithmetic on synthetic caller-supplied captured rates. Codes are
## syntactic uppercase labels only; this package verifies neither registration,
## economic correctness nor the identity of the rate source.
Quote := {}.{
    Rate := {
        source : Str, target : Str, numerator : U64, denominator : U64,
        source_id : Str, issued : U64, expires : U64,
    }.{}
    Request := { source : Str, target : Str, source_minor : U64, at_second : U64 }.{}
    Estimate := { target_whole_minor : U64, remainder : U64, divisor : U64, captured : Rate }.{}
    Failure := [
        BadCode, BadAmount, BadRatio, BadSourceId, BadLifetime, DifferentDirection, BeforeIssue, Expired,
    ].{}

    ## The rate is target minor units per source minor unit; its divisor
    ## is preserved, not reduced. Output is quotient + remainder/divisor,
    ## not a rounded payment amount. Lifetime is [issued, expires).
    estimate : Rate, Request -> Try(Estimate, Failure)
    estimate = |rate, request| {
        if !code(rate.source) or !code(rate.target) or !code(request.source) or !code(request.target) {
            Err(Failure.BadCode)
        } else if request.source_minor == 0 or request.source_minor > 1000000000 {
            Err(Failure.BadAmount)
        } else if rate.numerator == 0 or rate.denominator == 0 or rate.numerator > 1000000 or rate.denominator > 1000000 {
            Err(Failure.BadRatio)
        } else if !source_id(rate.source_id) {
            Err(Failure.BadSourceId)
        } else if rate.issued >= rate.expires {
            Err(Failure.BadLifetime)
        } else if request.source != rate.source or request.target != rate.target {
            Err(Failure.DifferentDirection)
        } else if request.at_second < rate.issued {
            Err(Failure.BeforeIssue)
        } else if request.at_second >= rate.expires {
            Err(Failure.Expired)
        } else {
            # Guards above cap the product at 10^15, below U64 max.
            # The positive denominator was checked before both operations.
            product = request.source_minor * rate.numerator
            Ok({
                target_whole_minor: product / rate.denominator,
                remainder: product % rate.denominator,
                divisor: rate.denominator,
                captured: rate,
            })
        }
    }
    ## Compare exact estimates for the same request; not a payment quote.
    ## A refusal identifies the first invalid capture without comparing it.
    compare_captures : Rate, Rate, Request -> Try([LeftLower, Same, LeftHigher], [LeftRefused(Failure), RightRefused(Failure)])
    compare_captures = |left, right, request| match estimate(left, request) {
        Err(reason) => Err(LeftRefused(reason))
        Ok(a) => match estimate(right, request) {
            Err(reason) => Err(RightRefused(reason))
            Ok(b) => {
                # Each remainder and divisor is at most one million.
                l = a.remainder * b.divisor
                r = b.remainder * a.divisor
                if a.target_whole_minor < b.target_whole_minor or (a.target_whole_minor == b.target_whole_minor and l < r) {
                    Ok(LeftLower)
                } else if a.target_whole_minor == b.target_whole_minor and l == r {
                    Ok(Same)
                } else {
                    Ok(LeftHigher)
                }
            }
        }
    }

    ## Pick the highest exact estimate from a bounded set of captured inputs.
    ## Equal estimates keep the first input. One invalid input refuses the
    ## whole comparison rather than silently hiding it. Offline only.
    highest_capture : List(Rate), Request, U64 ->
        Try({ index : U64, estimate : Estimate }, [NoCaptures, TooManyCaptures, RefusedAt({ index : U64, reason : Failure })])
    highest_capture = |rates, request, limit| {
        count = List.len(rates)
        if count == 0 { Err(NoCaptures) }
        else if count > limit or count > 128 { Err(TooManyCaptures) }
        else match List.first(rates) {
            Err(_) => Err(NoCaptures)
            Ok(first) => match estimate(first, request) {
                Err(reason) => Err(RefusedAt({ index: 0, reason }))
                Ok(initial) => match pick_capture(rates, request, 1, { index: 0, estimate: initial }) {
                    Ok(best) => Ok(best)
                    Err(RefusedAt(refusal)) => Err(RefusedAt(refusal))
                }
            }
        }
    }

    ## Pick the lowest exact estimate from a bounded set of captured inputs.
    ## Equal estimates keep the first input. One invalid input refuses the
    ## whole comparison rather than silently hiding it. Offline only.
    lowest_capture : List(Rate), Request, U64 ->
        Try({ index : U64, estimate : Estimate }, [NoCaptures, TooManyCaptures, RefusedAt({ index : U64, reason : Failure })])
    lowest_capture = |rates, request, limit| {
        count = List.len(rates)
        if count == 0 { Err(NoCaptures) }
        else if count > limit or count > 128 { Err(TooManyCaptures) }
        else match List.first(rates) {
            Err(_) => Err(NoCaptures)
            Ok(first) => match estimate(first, request) {
                Err(reason) => Err(RefusedAt({ index: 0, reason }))
                Ok(initial) => match pick_lowest_capture(rates, request, 1, { index: 0, estimate: initial }) {
                    Ok(best) => Ok(best)
                    Err(RefusedAt(refusal)) => Err(RefusedAt(refusal))
                }
            }
        }
    }

    ## Invert a validated captured rate so source and target codes and
    ## numerator and denominator swap while preserving metadata and lifetime.
    invert_rate : Rate -> Try(Rate, Failure)
    invert_rate = |rate| {
        if !code(rate.source) or !code(rate.target) {
            Err(Failure.BadCode)
        } else if rate.numerator == 0 or rate.denominator == 0 or rate.numerator > 1000000 or rate.denominator > 1000000 {
            Err(Failure.BadRatio)
        } else if !source_id(rate.source_id) {
            Err(Failure.BadSourceId)
        } else if rate.issued >= rate.expires {
            Err(Failure.BadLifetime)
        } else {
            Ok({
                ..rate,
                source: rate.target,
                target: rate.source,
                numerator: rate.denominator,
                denominator: rate.numerator,
            })
        }
    }

    ## True when the estimate has zero fractional remainder.
    is_exact : Estimate -> Bool
    is_exact = |est| est.remainder == 0

    ## True when the label is a syntactic 3-letter uppercase ASCII currency code.
    is_valid_code : Str -> Bool
    is_valid_code = |label| code(label)

    ## True when the rate source identifier is non-blank and at most 128 UTF-8 bytes.
    is_valid_source_id : Str -> Bool
    is_valid_source_id = |label| source_id(label)

    ## True when the rate has a valid lifetime [issued, expires) containing at_second.
    is_active_at : Rate, U64 -> Bool
    is_active_at = |rate, at_second| rate.issued < rate.expires and at_second >= rate.issued and at_second < rate.expires

    ## Seconds remaining before rate.expires when active at at_second, or 0 otherwise.
    remaining_seconds : Rate, U64 -> U64
    remaining_seconds = |rate, at_second|
        if is_active_at(rate, at_second) { rate.expires - at_second }
        else { 0 }

    ## True when the rate and request share the same directed source -> target pair.
    is_same_pair : Rate, Request -> Bool
    is_same_pair = |rate, request| rate.source == request.source and rate.target == request.target
}

pick_capture : List(Quote.Rate), Quote.Request, U64, { index : U64, estimate : Quote.Estimate } ->
    Try({ index : U64, estimate : Quote.Estimate }, [RefusedAt({ index : U64, reason : Quote.Failure })])
pick_capture = |rates, request, index, best| match List.get(rates, index) {
    Err(_) => Ok(best)
    Ok(rate) => match Quote.estimate(rate, request) {
        Err(reason) => Err(RefusedAt({ index, reason }))
        Ok(candidate) => {
            prior = best.estimate.captured
            # Both terms are validated and the nonzero request amount is common.
            wins = rate.numerator * prior.denominator > prior.numerator * rate.denominator
            next = if wins { { index, estimate: candidate } } else { best }
            pick_capture(rates, request, index + 1, next)
        }
    }
}

pick_lowest_capture : List(Quote.Rate), Quote.Request, U64, { index : U64, estimate : Quote.Estimate } ->
    Try({ index : U64, estimate : Quote.Estimate }, [RefusedAt({ index : U64, reason : Quote.Failure })])
pick_lowest_capture = |rates, request, index, best| match List.get(rates, index) {
    Err(_) => Ok(best)
    Ok(rate) => match Quote.estimate(rate, request) {
        Err(reason) => Err(RefusedAt({ index, reason }))
        Ok(candidate) => {
            prior = best.estimate.captured
            # Both terms are validated and the nonzero request amount is common.
            wins = rate.numerator * prior.denominator < prior.numerator * rate.denominator
            next = if wins { { index, estimate: candidate } } else { best }
            pick_lowest_capture(rates, request, index + 1, next)
        }
    }
}

code : Str -> Bool
code = |label| Str.count_utf8_bytes(label) == 3 and List.all(Str.to_utf8(label), |byte| byte >= 65 and byte <= 90)

source_id : Str -> Bool
source_id = |label| Str.count_utf8_bytes(label) <= 128 and Str.trim(label) != ""

rate_fixture : Quote.Rate
rate_fixture = { source: "AAA", target: "BBB", numerator: 6, denominator: 8, source_id: "synthetic-case-1", issued: 100, expires: 200 }
request_fixture : Quote.Request
request_fixture = { source: "AAA", target: "BBB", source_minor: 7, at_second: 100 }

expect match Quote.estimate(rate_fixture, request_fixture) {
    Ok(estimate) => estimate.target_whole_minor == 5 and estimate.remainder == 2 and estimate.divisor == 8 and
        estimate.captured.source == "AAA" and estimate.captured.target == "BBB" and
        estimate.captured.numerator == 6 and estimate.captured.denominator == 8 and
        estimate.captured.source_id == "synthetic-case-1" and estimate.captured.issued == 100 and estimate.captured.expires == 200
    Err(_) => Bool.False
}
expect match Quote.estimate({ ..rate_fixture, numerator: 1000000, denominator: 1 }, { ..request_fixture, source_minor: 1000000000, at_second: 199 }) {
    Ok(estimate) => estimate.target_whole_minor == 1000000000000000 and estimate.remainder == 0 and estimate.divisor == 1
    Err(_) => Bool.False
}
expect match Quote.estimate({ ..rate_fixture, numerator: 1, denominator: 1000000 }, { ..request_fixture, source_minor: 1 }) {
    Ok(estimate) => estimate.target_whole_minor == 0 and estimate.remainder == 1 and estimate.divisor == 1000000
    Err(_) => Bool.False
}
expect match Quote.estimate(rate_fixture, { ..request_fixture, at_second: 200 }) {
    Err(Quote.Failure.Expired) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate(rate_fixture, { ..request_fixture, at_second: 99 }) {
    Err(Quote.Failure.BeforeIssue) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate(rate_fixture, { ..request_fixture, source: "BBB", target: "AAA" }) {
    Err(Quote.Failure.DifferentDirection) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate(rate_fixture, { ..request_fixture, target: "B9B" }) {
    Err(Quote.Failure.BadCode) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate({ ..rate_fixture, source: "aaA" }, request_fixture) {
    Err(Quote.Failure.BadCode) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate(rate_fixture, { ..request_fixture, source_minor: 0 }) {
    Err(Quote.Failure.BadAmount) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate(rate_fixture, { ..request_fixture, source_minor: 1000000001 }) {
    Err(Quote.Failure.BadAmount) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate({ ..rate_fixture, denominator: 0 }, request_fixture) {
    Err(Quote.Failure.BadRatio) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate({ ..rate_fixture, numerator: 1000001 }, request_fixture) {
    Err(Quote.Failure.BadRatio) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate({ ..rate_fixture, source_id: "  " }, request_fixture) {
    Err(Quote.Failure.BadSourceId) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate({ ..rate_fixture, source_id: Str.join_with(List.repeat("x", 129), "") }, request_fixture) {
    Err(Quote.Failure.BadSourceId) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate({ ..rate_fixture, expires: 100 }, request_fixture) {
    Err(Quote.Failure.BadLifetime) => Bool.True
    _ => Bool.False
}
expect match Quote.invert_rate(rate_fixture) {
    Ok(inverted) => inverted.source == "BBB" and inverted.target == "AAA" and
        inverted.numerator == 8 and inverted.denominator == 6 and
        inverted.source_id == "synthetic-case-1" and inverted.issued == 100 and inverted.expires == 200
    Err(_) => Bool.False
}
expect match Quote.invert_rate({ ..rate_fixture, numerator: 0 }) {
    Err(Quote.Failure.BadRatio) => Bool.True
    _ => Bool.False
}
expect match Quote.estimate(rate_fixture, { ..request_fixture, source_minor: 4 }) {
    Ok(est) => Quote.is_exact(est)
    Err(_) => Bool.False
}
expect match Quote.estimate(rate_fixture, request_fixture) {
    Ok(est) => !Quote.is_exact(est)
    Err(_) => Bool.False
}
expect Quote.is_valid_code("USD") and !Quote.is_valid_code("usD") and !Quote.is_valid_code("US") and !Quote.is_valid_code("US1")
expect Quote.is_valid_source_id("synthetic-case-1") and !Quote.is_valid_source_id("   ")
expect Quote.is_active_at(rate_fixture, 100) and Quote.is_active_at(rate_fixture, 199)
expect !Quote.is_active_at(rate_fixture, 99) and !Quote.is_active_at(rate_fixture, 200)
expect !Quote.is_active_at({ ..rate_fixture, expires: 100 }, 100)
expect Quote.remaining_seconds(rate_fixture, 100) == 100 and Quote.remaining_seconds(rate_fixture, 175) == 25
expect Quote.remaining_seconds(rate_fixture, 99) == 0 and Quote.remaining_seconds(rate_fixture, 200) == 0
expect Quote.is_same_pair(rate_fixture, request_fixture)
expect !Quote.is_same_pair(rate_fixture, { ..request_fixture, source: "BBB", target: "AAA" })
