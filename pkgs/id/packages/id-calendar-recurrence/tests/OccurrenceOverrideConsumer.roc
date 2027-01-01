import cal.OccurrenceOverride

OccurrenceOverrideConsumer := {}.{}

occ : U64 -> OccurrenceOverride.Occurrence
occ = |minute| { recurrence_id: minute, start: minute, duration: 30, summary: "Original" }

expect {
    # A shifted instance keeps the old ID, even when it coincides with
    # an unaffected occurrence; cancellation removes just its own ID.
    first = { recurrence_id: 100, action: Replace({ start: 200, duration: 45, summary: "Moved" }) }
    third = { recurrence_id: 300, action: Cancel }
    expected = [{ recurrence_id: 100, start: 200, duration: 45, summary: "Moved" }, occ(200)]
    OccurrenceOverride.apply([occ(300), occ(200), occ(100)], [third, first]) == Ok(expected)
        and OccurrenceOverride.apply([occ(100), occ(300), occ(200)], [first, third]) == Ok(expected)
}

expect OccurrenceOverride.apply([occ(100), occ(200)], [{ recurrence_id: 300, action: Cancel }]) == Err(UnknownIdentity)
expect OccurrenceOverride.apply([occ(100), occ(100)], []) == Err(DuplicateIdentity)
expect OccurrenceOverride.apply([occ(100)], [{ recurrence_id: 100, action: Cancel }, { recurrence_id: 100, action: Replace({ start: 200, duration: 30, summary: "Duplicate" }) }]) == Err(DuplicateIdentity)
expect OccurrenceOverride.apply([occ(100)], [{ recurrence_id: 100, action: Replace({ start: 200, duration: 0, summary: "Invalid" }) }]) == Err(InvalidOccurrence)
expect OccurrenceOverride.apply([occ(18446744073709551615)], []) == Err(InvalidOccurrence)
expect OccurrenceOverride.apply(List.repeat(occ(100), 367), []) == Err(TooMany)
expect OccurrenceOverride.apply([occ(100)], [{ recurrence_id: 100, action: Cancel }]) == Ok([])
