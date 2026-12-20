import foundation.Decimal
import foundation.Duration
import foundation.Ratio
import foundation.Summary
import foundation.Tokens

Consumer := {}.{}

largest : U64
largest = 18446744073709551615

boundaries : List(U64)
boundaries = [0, 1, 9, 10, 59, 60, 99, 100, 3599, 3600, 86400, largest - 1, largest]

## Oracle: exact integer round trips across decimal point and hour boundaries.
expect List.all(boundaries, |value|
    List.all([0, 1, 2, 4, 9, 18, 19], |places|
        Decimal.parse(Decimal.format(value, places) ?? "", places) == Ok(value)
    )
)
expect Decimal.format(7, 4) == Ok("0.0007")
expect Decimal.parse("4.2", 2) == Ok(420)
expect Decimal.parse("184467440737095516.16", 2) == Err(Overflow)
expect Decimal.parse("1.00", 1) == Err(Precision)
expect Decimal.parse("1.2.3", 2) == Err(InvalidNumber)
expect Decimal.parse("1.", 2) == Err(InvalidNumber)
expect Decimal.parse(".1", 2) == Err(InvalidNumber)
expect Decimal.parse("-5", 0) == Err(InvalidNumber)
expect Decimal.format(1, 20) == Err(InvalidScale)
expect Decimal.add(125, 375) == Ok(500)
expect Decimal.add(largest, 1) == Err(Overflow)
expect Decimal.sub(500, 125) == Ok(375)
expect Decimal.sub(124, 125) == Err(Underflow)
expect Decimal.rescale_up(42, 2, 4) == Ok(4200)
expect Decimal.rescale_up(42, 2, 2) == Ok(42)
expect Decimal.rescale_up(42, 3, 2) == Err(NarrowingScale)
expect Decimal.rescale_up(42, 2, 20) == Err(InvalidScale)
expect Decimal.rescale_up(largest, 0, 1) == Err(Overflow)
expect Decimal.format_trimmed(1200, 2) == Ok("12")
expect Decimal.format_trimmed(1250, 2) == Ok("12.5")
expect Decimal.format_trimmed(7, 4) == Ok("0.0007")
expect Decimal.format_trimmed(0, 3) == Ok("0")
expect Decimal.format_trimmed(1, 20) == Err(InvalidScale)
expect List.all(boundaries, |value| Duration.parse(Duration.format(value)) == Ok(value))
expect Duration.format(90061) == "25:01:01"
expect Duration.parse("1:2:03") == Err(InvalidDuration)
expect Duration.parse("0:60:00") == Err(InvalidDuration)
expect Duration.parse("5124095576030431:00:16") == Err(Overflow)

## Oracle: direct cross multiplication on a bounded domain, plus U64 bounds.
sample : List(U64)
sample = [1, 2, 3, 5, 8]

expect List.all(sample, |a| List.all(sample, |b| List.all(sample, |c| List.all(sample, |d| {
    expected = if a * d < c * b { Less } else if a * d == c * b { Equal } else { Greater }
    Ratio.compare(a, b, c, d) == Ok(expected)
}))))
expect Ratio.compare(largest - 1, largest, largest - 2, largest - 1) == Ok(Greater)
expect Ratio.compare(0, 0, 0, 1) == Err(ZeroDenominator)
expect Ratio.nearest(largest, 2) == Ok(9223372036854775808)
expect match Ratio.reduce(0, 5) {
    Ok(f) => f.numerator == 0 and f.denominator == 1
    Err(_) => Bool.False
}

## Oracle: aggregating two partitions gives the same statistics as one pass.
expect match Summary.collect([3, 8, 1, 2]) {
    Ok(stats) => {
        left = Summary.combine(Summary.one(3), Summary.one(8))
        right = Summary.combine(Summary.one(1), Summary.one(2))
        combined = Summary.combine(left ?? Summary.one(0), right ?? Summary.one(0))
        match combined {
            Err(_) => Bool.False
            Ok(part) =>
                part.low == stats.low and part.high == stats.high and
                part.count == stats.count and part.total == stats.total and
                stats.low == 1 and stats.high == 8 and stats.count == 4 and
                stats.total == 14 and Summary.mean(stats) == Ok(4)
        }
    }
    Err(_) => Bool.False
}
expect match Summary.collect([]) {
    Err(Empty) => Bool.True
    _ => Bool.False
}
expect match Summary.collect([largest, 1]) {
    Err(Overflow) => Bool.True
    _ => Bool.False
}

## Oracle: command and line fixtures preserve UTF-8, count bytes and retain blank lines.
expect Tokens.arg(Tokens.words(" one   two "), 1) == "two"
expect Tokens.arg([], 0) == ""
expect match Tokens.command("  add   café ", 14, 1) {
    Ok(cmd) => cmd.name == "add" and cmd.args == ["café"]
    Err(_) => Bool.False
}
expect match Tokens.command("é", 1, 0) {
    Err(TooLong) => Bool.True
    _ => Bool.False
}
expect match Tokens.command("a b", 3, 0) {
    Err(TooManyArguments) => Bool.True
    _ => Bool.False
}
expect match Tokens.command("   ", 3, 0) {
    Err(EmptyCommand) => Bool.True
    _ => Bool.False
}
expect Tokens.lines("a\r\nb\rc\n\nd") == ["a", "b", "c", "", "d"]

## Oracle: Duration.parts and Duration.from_hms form an exact bijection across boundaries.
expect List.all(boundaries, |value| {
    p = Duration.parts(value)
    Duration.from_hms(p.hours, p.minutes, p.seconds) == Ok(value)
})
expect Duration.from_hms(0, 60, 0) == Err(InvalidDuration)
expect Duration.from_hms(0, 0, 60) == Err(InvalidDuration)
expect Duration.from_hms(5124095576030431, 0, 15) == Ok(largest)
expect Duration.from_hms(5124095576030431, 0, 16) == Err(Overflow)
expect Duration.format_compact(0) == "0:00"
expect Duration.format_compact(59) == "0:59"
expect Duration.format_compact(60) == "1:00"
expect Duration.format_compact(3599) == "59:59"
expect Duration.format_compact(3600) == "1:00:00"
expect Duration.format_compact(90061) == "25:01:01"
