import foundation.Clamp
import foundation.Decimal
import foundation.Duration
import foundation.Ratio
import foundation.Summary
import foundation.Tokens
import foundation.ByteSize
import foundation.Slug
import foundation.Pagination
import foundation.Percent
import foundation.Interval
import foundation.Ascii
import foundation.JsonString
import foundation.Sat
import foundation.Quota
import foundation.RangeWindow
import foundation.RateScale
import foundation.WindowStep
import foundation.RingIndex
import foundation.Align
import foundation.HistogramBucket
import foundation.Stride
import foundation.AspectRatio
import foundation.BitMask
import foundation.GridCoord
import foundation.ByteRange
import foundation.ChunkPlan
import foundation.FixedPoint
import foundation.SpanWindow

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

expect {
    sub_hour = List.map_with_index(List.repeat(Bool.True, 3600), |_, second_index| second_index)
    List.all(sub_hour, |n| Duration.parse_compact(Duration.format_compact(n)) == Ok(n))
        and Duration.parse_compact(Duration.format_compact(3600)) == Ok(3600)
        and Duration.parse_compact(Duration.format_compact(18446744073709551615)) == Ok(18446744073709551615)
}

expect Duration.parse_compact("02:07") == Ok(127)
    and Duration.parse_compact("2:7") == Err(InvalidDuration)
    and Duration.parse_compact("60:00") == Err(InvalidDuration)
    and Duration.parse_compact("2:60") == Err(InvalidDuration)
    and Duration.parse_compact(":00") == Err(InvalidDuration)
    and Duration.parse_compact("002:07") == Err(InvalidDuration)
    and Duration.parse_compact("é:00") == Err(InvalidDuration)
    and Duration.parse_compact("5124095576030431:00:16") == Err(Overflow)
    and Duration.parse("2:07") == Err(InvalidDuration)

## Clamp keeps values inside a range and never overflows when it saturates.
expect Clamp.value(3, 5, 10) == Ok(5) and Clamp.value(12, 5, 10) == Ok(10) and Clamp.add_sat(18446744073709551615, 1) == 18446744073709551615 and Clamp.sub_sat(3, 5) == 0

## ByteSize and Slug: unit conversion refuses overflow; slugs are lowercase and hyphenated.
expect ByteSize.from_kib(4) == Ok(4096) and ByteSize.from_gib(18446744073709551615) == Err(Overflow) and ByteSize.fits(512, 1024)
expect Slug.normalize("Hello, Roc World!") == Ok("hello-roc-world")

## Pagination, Percent, Interval: one public behaviour each, through the package.
expect Pagination.total_pages(0, 10) == 1
expect Percent.from_bps(0) == Ok(0)
expect Interval.new(10, 5) == Err(InvertedBounds)

## Ascii, JsonString and Sat: the primitives that sibling packages import instead of copying.
expect Ascii.trim("  id \t") == "id" and Ascii.byte_at([7], 3) == 0
expect JsonString.quote("say \"hi\"\n") == "\"say \\\"hi\\\"\\n\""
expect Sat.add(Sat.u64_max, 1) == Sat.u64_max and Sat.sub(1, 2) == 0 and Sat.max(3, 8) == 8

## Quota: one public behaviour each, through the package.
expect Quota.init(0, 7_500, 9_000) == Err(InvalidLimit)

## RangeWindow, RateScale: one public behaviour each, through the package.
expect RangeWindow.init(10, 5) == Err(InvertedRange)
expect RateScale.per_second_to_per_minute(25) == 1_500

## WindowStep: one public behaviour each, through the package.
expect WindowStep.init(0, 0, 10) == Err(InvalidConfig)

expect RingIndex.init(0) == Err(InvalidCapacity)

expect Align.align_up(17, 8) == Ok(24)

expect HistogramBucket.init(0, 0, 4) == Err(InvalidConfig)

expect {
    match Stride.init(3, 4) {
        Ok(grid) => Stride.to_index(grid, 2, 1) == Ok(9)
        Err(_) => Bool.False
    }
}

expect {
    match AspectRatio.init(16, 9) {
        Ok(wide) => AspectRatio.scale_to_width(wide, 1600) == Ok({ width: 1600, height: 900 })
        Err(_) => Bool.False
    }
}

## BitMask: one public behaviour each, through the package.
expect BitMask.is_empty(BitMask.empty) == Bool.True

## GridCoord: one public behaviour each, through the package.
expect GridCoord.init(0, 4) == Err(InvalidGrid)

## ByteRange: one public behaviour each, through the package.
expect ByteRange.init(10, 5) == Err(InvalidRange)

## ChunkPlan, FixedPoint, SpanWindow: one public behaviour each, through the package.
expect ChunkPlan.init(100, 0) == Err(InvalidChunkSize)
expect FixedPoint.init(100, 0) == Err(InvalidScale)
expect SpanWindow.init(10, 5) == Err(InvertedSpan)
