## Pure minute-offset daily time window primitives for scheduling, overlap, and gap queries.
TimeWindow := {}.{
    MINUTES_PER_DAY : U64
    MINUTES_PER_DAY = 1440

    Window : {
        start_min : U64,
        end_min : U64,
    }

    ## Create a validated half-open daily window `[start_min, end_min)` within `0..1440`.
    create : U64, U64 -> Try(Window, [InvalidOrder, OutOfDayBounds])
    create = |start_min, end_min| {
        if end_min > MINUTES_PER_DAY {
            Err(OutOfDayBounds)
        } else if start_min >= end_min {
            Err(InvalidOrder)
        } else {
            Ok({
                start_min: start_min,
                end_min: end_min,
            })
        }
    }

    ## Duration of the window in minutes.
    duration_min : Window -> U64
    duration_min = |w| {
        if w.end_min > w.start_min {
            w.end_min - w.start_min
        } else {
            0
        }
    }

    ## True when minute offset `minute` falls inside `[start_min, end_min)`.
    contains_minute : Window, U64 -> Bool
    contains_minute = |w, minute| minute >= w.start_min and minute < w.end_min

    ## True when two windows share at least one minute of overlap.
    overlaps : Window, Window -> Bool
    overlaps = |a, b| a.start_min < b.end_min and b.start_min < a.end_min

    ## Return the overlapping sub-window, or `Err(Disjoint)` if the windows do not overlap.
    intersection : Window, Window -> Try(Window, [Disjoint])
    intersection = |a, b| {
        if !overlaps(a, b) {
            Err(Disjoint)
        } else {
            s = if a.start_min > b.start_min { a.start_min } else { b.start_min }
            e = if a.end_min < b.end_min { a.end_min } else { b.end_min }
            Ok({ start_min: s, end_min: e })
        }
    }

    ## Minutes separating two non-overlapping windows (0 when overlapping or adjacent).
    gap_min : Window, Window -> U64
    gap_min = |a, b| {
        if overlaps(a, b) {
            0
        } else if a.end_min <= b.start_min {
            b.start_min - a.end_min
        } else {
            a.start_min - b.end_min
        }
    }
}

expect TimeWindow.create(600, 600) == Err(InvalidOrder)
expect TimeWindow.create(700, 600) == Err(InvalidOrder)
expect TimeWindow.create(600, 1441) == Err(OutOfDayBounds)
expect TimeWindow.create(540, 630) == Ok({ start_min: 540, end_min: 630 })
expect TimeWindow.duration_min({ start_min: 540, end_min: 630 }) == 90
expect TimeWindow.contains_minute({ start_min: 540, end_min: 630 }, 540)
expect !TimeWindow.contains_minute({ start_min: 540, end_min: 630 }, 630)
expect TimeWindow.overlaps({ start_min: 540, end_min: 630 }, { start_min: 600, end_min: 700 })
expect !TimeWindow.overlaps({ start_min: 540, end_min: 600 }, { start_min: 600, end_min: 660 })
expect TimeWindow.intersection({ start_min: 540, end_min: 630 }, { start_min: 600, end_min: 700 }) == Ok({ start_min: 600, end_min: 630 })
expect TimeWindow.intersection({ start_min: 540, end_min: 600 }, { start_min: 600, end_min: 660 }) == Err(Disjoint)
expect TimeWindow.gap_min({ start_min: 540, end_min: 600 }, { start_min: 615, end_min: 660 }) == 15
expect TimeWindow.gap_min({ start_min: 615, end_min: 660 }, { start_min: 540, end_min: 600 }) == 15
expect TimeWindow.gap_min({ start_min: 540, end_min: 630 }, { start_min: 600, end_min: 700 }) == 0
