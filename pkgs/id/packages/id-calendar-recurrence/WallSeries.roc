import PinnedZone
import OccurrenceOverride

## Finite same-wall-clock recurrence over the existing pinned rule subset.
## The caller persists zone and tzdb version; original IDs are UTC starts.
## This helper does not parse RRULE or alter existing Shared UTC saves.
WallSeries := {}.{
    Rule : { local_start : U64, zone : Str, tzdb_version : Str, interval_days : U64, count : U64, duration : U64, summary : Str }
    Failure := [InvalidCount, InvalidInterval, InvalidDuration, UnknownZone, WrongRules, OutsideProfile, SearchLimit, InvalidWindow].{
        is_eq : Failure, Failure -> Bool
        is_eq = |a,b| rank(a) == rank(b)
        rank : Failure -> U64
        rank = |f| match f {
            InvalidCount => 0
            InvalidInterval => 1
            InvalidDuration => 2
            UnknownZone => 3
            WrongRules => 4
            OutsideProfile => 5
            SearchLimit => 6
            InvalidWindow => 7
        }
    }

    ## COUNT includes explicit DTSTART, including its RFC 5545 pre-gap
    ## interpretation. Generated nonexistent wall minutes do not count.
    ## Repeated wall minutes use the earlier occurrence (first fold).
    ## A bounded search that cannot complete returns an error, never a
    ## silently shortened series. The supported civil years are 1..9999.
    occurrences : Rule -> Try(List(OccurrenceOverride.Occurrence), Failure)
    occurrences = |rule| {
        canonical = if rule.zone == "UTC" or rule.zone == "Etc/UTC" { "UTC" } else { PinnedZone.canonical_zone(rule.zone) }
        if rule.count < 1 or rule.count > 366 {
            Err(Failure.InvalidCount)
        } else if rule.interval_days < 1 or rule.interval_days > 366 {
            Err(Failure.InvalidInterval)
        } else if rule.duration < 1 or rule.duration > 14 * 1440 {
            Err(Failure.InvalidDuration)
        } else if rule.tzdb_version != PinnedZone.tzdb_version {
            Err(Failure.WrongRules)
        } else if canonical == "" {
            Err(Failure.UnknownZone)
        } else {
            first = PinnedZone.local_at(1, 1, 1, 0, 0)
            end = PinnedZone.local_at(9999, 12, 31, 23, 59)
            if rule.local_start < first or rule.local_start > end {
                Err(Failure.OutsideProfile)
            } else {
                since = if canonical == "UTC" { 1 } else { PinnedZone.zone_since(canonical) }
                start_year = PinnedZone.civil_from_days(rule.local_start / 1440).year
                if start_year < since {
                    Err(Failure.OutsideProfile)
                } else {
                    step = rule.interval_days * 1440
                    base : { rows : List(OccurrenceOverride.Occurrence), outside : Bool }
                    base = { rows: [], outside: Bool.False }
                    # Indexed fold over a bounded candidate list; candidates
                    # only advance while COUNT has not been satisfied.
                    result = List.fold(List.map_with_index(List.repeat(0.U8, rule.count * 8), |_, i| i), base, |acc, i| {
                        if acc.outside or List.len(acc.rows) == rule.count {
                            acc
                        } else if i * step > end - rule.local_start {
                            { ..acc, outside: Bool.True }
                        } else {
                            local = rule.local_start + i * step
                            utc = PinnedZone.to_utc(canonical, local)
                            if i != 0 and PinnedZone.to_local(canonical, utc) != local {
                                acc
                            } else if utc < first or utc > end or rule.duration > end - utc + 1 {
                                { ..acc, outside: Bool.True }
                            } else {
                                { ..acc, rows: List.append(acc.rows, { recurrence_id: utc, start: utc, duration: rule.duration, summary: rule.summary }) }
                            }
                        }
                    })
                    if result.outside {
                        Err(Failure.OutsideProfile)
                    } else if List.len(result.rows) != rule.count {
                        Err(Failure.SearchLimit)
                    } else {
                        Ok(result.rows)
                    }
                }
            }
        }
    }

    window : Rule, U64, U64 -> Try(List(OccurrenceOverride.Occurrence), Failure)
    window = |rule, from, to| {
        if to <= from { Err(Failure.InvalidWindow) }
        else match occurrences(rule) {
            Err(reason) => Err(reason)
            Ok(rows) => Ok(List.keep_if(rows, |entry| entry.start < to and entry.start + entry.duration > from))
        }
    }
}
