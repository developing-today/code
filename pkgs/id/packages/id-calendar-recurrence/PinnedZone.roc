## Pinned current timezone rule subset originally used by cal-personal.
## Calendar minute indexes use the shared apps' March 0000 epoch, not Unix
## time. Named offsets are checked against 2025b-derived rules, not full
## historical IANA tzdb. Unknown or pre-rule annotations are refused.
PinnedZone := {}.{
    minutes_per_day : U64
    minutes_per_day = 1440

    byte_at : List(U8), U64 -> U8
    byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

    local_at : U64, U64, U64, U64, U64 -> U64
    local_at = |y, mo, d, h, mi| day_number(y, mo, d) * minutes_per_day + h * 60 + mi

    tzdb_version : Str
    tzdb_version = "2025b"

    ## One zone's current rules: its standard offset (`east` of UTC or west),
    ## the daylight saving it adds, and when that starts and ends. A transition
    ## is the `week`th (5 = last) `day` (0 = Monday) of `mon`, at `time` minutes
    ## of local wall-clock time, which may pass midnight (`1440` is the next
    ## day's 00:00). The start is in standard time and the end in daylight time,
    ## as in a POSIX TZ string. `since` is the first year these rules held.
    Zone : {
        name : Str,
        east : Bool,
        std : U64,
        save : U64,
        smon : U64,
        sweek : U64,
        sday : U64,
        stime : U64,
        emon : U64,
        eweek : U64,
        eday : U64,
        etime : U64,
        since : U64,
    }

    DstRule : { save : U64, smon : U64, sweek : U64, sday : U64, stime : U64, emon : U64, eweek : U64, eday : U64, etime : U64 }

    no_dst : DstRule
    no_dst = { save: 0, smon: 0, sweek: 0, sday: 0, stime: 0, emon: 0, eweek: 0, eday: 0, etime: 0 }

    ## United States and Canada since 2007: second Sunday of March 02:00 to first
    ## Sunday of November 02:00.
    us_dst : DstRule
    us_dst = { save: 60, smon: 3, sweek: 2, sday: 6, stime: 120, emon: 11, eweek: 1, eday: 6, etime: 120 }

    ## European Union and the UK since 1996: last Sunday of March to last Sunday
    ## of October, both at 01:00 UTC, which `std_hours` turns into local time.
    eu_dst : U64 -> DstRule
    eu_dst = |std_hours| {
        at = 60 + std_hours * 60
        { save: 60, smon: 3, sweek: 5, sday: 6, stime: at, emon: 10, eweek: 5, eday: 6, etime: at + 60 }
    }

    ## South-eastern Australia since 2008: first Sunday of October 02:00 to first
    ## Sunday of April 03:00.
    au_dst : DstRule
    au_dst = { save: 60, smon: 10, sweek: 1, sday: 6, stime: 120, emon: 4, eweek: 1, eday: 6, etime: 180 }

    ## Lord Howe since 2008: first Sunday of October 02:00 standard to
    ## first Sunday of April 02:00 daylight, with a 30-minute saving.
    ## IANA 2025b australasia, rules LH and zone Australia/Lord_Howe:
    ## https://data.iana.org/time-zones/tzdb-2025b/australasia
    lh_dst : DstRule
    lh_dst = { save: 30, smon: 10, sweek: 1, sday: 6, stime: 120, emon: 4, eweek: 1, eday: 6, etime: 120 }

    ## New Zealand since 2008: last Sunday of September 02:00 to first Sunday of
    ## April 03:00.
    nz_dst : DstRule
    nz_dst = { save: 60, smon: 9, sweek: 5, sday: 6, stime: 120, emon: 4, eweek: 1, eday: 6, etime: 180 }

    ## Chile since 2023: from the first Saturday of September at 24:00 to the
    ## first Saturday of April at 24:00.
    cl_dst : DstRule
    cl_dst = { save: 60, smon: 9, sweek: 1, sday: 5, stime: 1440, emon: 4, eweek: 1, eday: 5, etime: 1440 }

    ## Israel since 2013: the Friday before the last Sunday of March at 02:00
    ## (the fourth Thursday at 26:00) to the last Sunday of October 02:00.
    il_dst : DstRule
    il_dst = { save: 60, smon: 3, sweek: 4, sday: 3, stime: 1560, emon: 10, eweek: 5, eday: 6, etime: 120 }

    zone_of : Str, Bool, U64, U64, DstRule -> Zone
    zone_of = |name, is_east, std, since, rule| {
        name: name,
        east: is_east,
        std: std,
        save: rule.save,
        smon: rule.smon,
        sweek: rule.sweek,
        sday: rule.sday,
        stime: rule.stime,
        emon: rule.emon,
        eweek: rule.eweek,
        eday: rule.eday,
        etime: rule.etime,
        since: since,
    }

    west : Str, U64, U64, DstRule -> Zone
    west = |name, std, since, rule| zone_of(name, Bool.False, std, since, rule)

    east : Str, U64, U64, DstRule -> Zone
    east = |name, std, since, rule| zone_of(name, Bool.True, std, since, rule)

    ## The pinned zones: each one's current rules and the year they took effect.
    zones : List(Zone)
    zones = [
        west("America/New_York", 300, 2007, us_dst),
        west("America/Detroit", 300, 2007, us_dst),
        west("America/Toronto", 300, 2007, us_dst),
        west("America/Chicago", 360, 2007, us_dst),
        west("America/Winnipeg", 360, 2007, us_dst),
        west("America/Denver", 420, 2007, us_dst),
        west("America/Edmonton", 420, 2007, us_dst),
        west("America/Phoenix", 420, 1970, no_dst),
        west("America/Los_Angeles", 480, 2007, us_dst),
        west("America/Vancouver", 480, 2007, us_dst),
        west("America/Anchorage", 540, 2007, us_dst),
        west("Pacific/Honolulu", 600, 1970, no_dst),
        west("America/Halifax", 240, 2007, us_dst),
        west("America/St_Johns", 210, 2012, us_dst),
        west("America/Puerto_Rico", 240, 1970, no_dst),
        west("America/Mexico_City", 360, 2023, no_dst),
        west("America/Bogota", 300, 1994, no_dst),
        west("America/Lima", 300, 1995, no_dst),
        west("America/Santiago", 240, 2023, cl_dst),
        west("America/Sao_Paulo", 180, 2020, no_dst),
        west("America/Argentina/Buenos_Aires", 180, 2010, no_dst),
        east("Europe/London", 0, 1996, eu_dst(0)),
        east("Europe/Dublin", 0, 1996, eu_dst(0)),
        east("Europe/Lisbon", 0, 1996, eu_dst(0)),
        east("Atlantic/Reykjavik", 0, 1970, no_dst),
        east("Europe/Paris", 60, 1996, eu_dst(1)),
        east("Europe/Berlin", 60, 1996, eu_dst(1)),
        east("Europe/Madrid", 60, 1996, eu_dst(1)),
        east("Europe/Rome", 60, 1996, eu_dst(1)),
        east("Europe/Amsterdam", 60, 1996, eu_dst(1)),
        east("Europe/Brussels", 60, 1996, eu_dst(1)),
        east("Europe/Vienna", 60, 1996, eu_dst(1)),
        east("Europe/Zurich", 60, 1996, eu_dst(1)),
        east("Europe/Stockholm", 60, 1996, eu_dst(1)),
        east("Europe/Oslo", 60, 1996, eu_dst(1)),
        east("Europe/Copenhagen", 60, 1996, eu_dst(1)),
        east("Europe/Warsaw", 60, 1996, eu_dst(1)),
        east("Europe/Prague", 60, 1996, eu_dst(1)),
        east("Europe/Budapest", 60, 1996, eu_dst(1)),
        east("Europe/Athens", 120, 1996, eu_dst(2)),
        east("Europe/Helsinki", 120, 1996, eu_dst(2)),
        east("Europe/Bucharest", 120, 1997, eu_dst(2)),
        east("Europe/Sofia", 120, 1997, eu_dst(2)),
        east("Europe/Kyiv", 120, 1996, eu_dst(2)),
        east("Europe/Istanbul", 180, 2017, no_dst),
        east("Europe/Moscow", 180, 2015, no_dst),
        east("Asia/Jerusalem", 120, 2013, il_dst),
        east("Africa/Lagos", 60, 1970, no_dst),
        east("Africa/Johannesburg", 120, 1970, no_dst),
        east("Africa/Nairobi", 180, 1970, no_dst),
        east("Asia/Dubai", 240, 1970, no_dst),
        east("Asia/Karachi", 300, 2010, no_dst),
        east("Asia/Kolkata", 330, 1970, no_dst),
        east("Asia/Kathmandu", 345, 1987, no_dst),
        east("Asia/Dhaka", 360, 2010, no_dst),
        east("Asia/Bangkok", 420, 1970, no_dst),
        east("Asia/Jakarta", 420, 1970, no_dst),
        east("Asia/Shanghai", 480, 1992, no_dst),
        east("Asia/Hong_Kong", 480, 1980, no_dst),
        east("Asia/Singapore", 480, 1982, no_dst),
        east("Asia/Taipei", 480, 1980, no_dst),
        east("Asia/Manila", 480, 1979, no_dst),
        east("Australia/Perth", 480, 2010, no_dst),
        east("Asia/Tokyo", 540, 1970, no_dst),
        east("Asia/Seoul", 540, 1989, no_dst),
        east("Australia/Darwin", 570, 1970, no_dst),
        east("Australia/Adelaide", 570, 2008, au_dst),
        east("Australia/Brisbane", 600, 1993, no_dst),
        east("Australia/Sydney", 600, 2008, au_dst),
        east("Australia/Melbourne", 600, 2008, au_dst),
        east("Australia/Hobart", 600, 2008, au_dst),
        east("Australia/Lord_Howe", 630, 2008, lh_dst),
        east("Pacific/Auckland", 720, 2008, nz_dst),
    ]

    ## Windows zone names that calendar clients write as a `TZID`, with the IANA
    ## zone each one stands for in CLDR's windowsZones mapping.
    zone_aliases : List({ alias : Str, name : Str })
    zone_aliases = [
        { alias: "Eastern Standard Time", name: "America/New_York" },
        { alias: "Central Standard Time", name: "America/Chicago" },
        { alias: "Mountain Standard Time", name: "America/Denver" },
        { alias: "US Mountain Standard Time", name: "America/Phoenix" },
        { alias: "Pacific Standard Time", name: "America/Los_Angeles" },
        { alias: "Alaskan Standard Time", name: "America/Anchorage" },
        { alias: "Hawaiian Standard Time", name: "Pacific/Honolulu" },
        { alias: "Atlantic Standard Time", name: "America/Halifax" },
        { alias: "Newfoundland Standard Time", name: "America/St_Johns" },
        { alias: "GMT Standard Time", name: "Europe/London" },
        { alias: "W. Europe Standard Time", name: "Europe/Berlin" },
        { alias: "Romance Standard Time", name: "Europe/Paris" },
        { alias: "Central Europe Standard Time", name: "Europe/Budapest" },
        { alias: "Central European Standard Time", name: "Europe/Warsaw" },
        { alias: "GTB Standard Time", name: "Europe/Bucharest" },
        { alias: "FLE Standard Time", name: "Europe/Kyiv" },
        { alias: "Russian Standard Time", name: "Europe/Moscow" },
        { alias: "Israel Standard Time", name: "Asia/Jerusalem" },
        { alias: "Arabian Standard Time", name: "Asia/Dubai" },
        { alias: "India Standard Time", name: "Asia/Kolkata" },
        { alias: "China Standard Time", name: "Asia/Shanghai" },
        { alias: "Singapore Standard Time", name: "Asia/Singapore" },
        { alias: "Tokyo Standard Time", name: "Asia/Tokyo" },
        { alias: "Korea Standard Time", name: "Asia/Seoul" },
        { alias: "AUS Eastern Standard Time", name: "Australia/Sydney" },
        { alias: "E. Australia Standard Time", name: "Australia/Brisbane" },
        { alias: "Cen. Australia Standard Time", name: "Australia/Adelaide" },
        { alias: "W. Australia Standard Time", name: "Australia/Perth" },
        { alias: "New Zealand Standard Time", name: "Pacific/Auckland" },
        { alias: "South Africa Standard Time", name: "Africa/Johannesburg" },
    ]

    ## The pinned zone a `TZID` names, by IANA name or Windows alias, or `""`.
    canonical_zone : Str -> Str
    canonical_zone = |tzid| {
        match List.find_first(zones, |z| z.name == tzid) {
            Ok(z) => z.name
            Err(_) => match List.find_first(zone_aliases, |a| a.alias == tzid) {
                Ok(a) => a.name
                Err(_) => ""
            }
        }
    }

    zone_named = |name| match List.find_first(zones, |z| z.name == name) {
        Ok(z) => Ok(z)
        Err(_) => Err(NotFound)
    }

    zone_since : Str -> U64
    zone_since = |name| match zone_named(name) {
        Ok(z) => z.since
        Err(_) => 0
    }

    ## The day of the `week`th (5 = last) `wd` (0 = Monday) of a month.
    nth_weekday : U64, U64, U64, U64 -> U64
    nth_weekday = |year, month, week, wd| {
        first = day_number(year, month, 1)
        if week >= 5 {
            last = first + days_in_month(year, month) - 1
            last - (weekday(last) + 7 - wd) % 7
        } else {
            first + (wd + 7 - weekday(first)) % 7 + 7 * (week - 1)
        }
    }

    ## The year's daylight saving start (standard wall time) and end (daylight
    ## wall time), as calendar minutes.
    dst_bounds : Zone, U64 -> { start : U64, end : U64 }
    dst_bounds = |z, year| {
        start: nth_weekday(year, z.smon, z.sweek, z.sday) * minutes_per_day + z.stime,
        end: nth_weekday(year, z.emon, z.eweek, z.eday) * minutes_per_day + z.etime,
    }

    ## Whether daylight saving is on at standard wall time `std_minute`.
    dst_at_std : Zone, U64 -> Bool
    dst_at_std = |z, std_minute| {
        if z.save == 0 {
            Bool.False
        } else {
            bounds = dst_bounds(z, civil_from_days(std_minute / minutes_per_day).year)
            end_std = bounds.end - z.save
            if bounds.start < bounds.end {
                std_minute >= bounds.start and std_minute < end_std
            } else {
                std_minute < end_std or std_minute >= bounds.start
            }
        }
    }

    ## A wall-clock minute in `name` as UTC. A time the spring change skips is
    ## read with the offset before the change, and a time the autumn change
    ## repeats is read as its first, daylight instance (RFC 5545 section 3.3.5).
    to_utc : Str, U64 -> U64
    to_utc = |name, local| match zone_named(name) {
        Err(_) => local
        Ok(z) => {
            dst = if z.save == 0 {
                Bool.False
            } else {
                bounds = dst_bounds(z, civil_from_days(local / minutes_per_day).year)
                if bounds.start < bounds.end {
                    local >= bounds.start + z.save and local < bounds.end
                } else {
                    local < bounds.end or local >= bounds.start + z.save
                }
            }
            std_minute = if dst { local - z.save } else { local }
            if z.east { std_minute - z.std } else { std_minute + z.std }
        }
    }

    ## A UTC minute as wall-clock time in `name`.
    to_local : Str, U64 -> U64
    to_local = |name, utc| match zone_named(name) {
        Err(_) => utc
        Ok(z) => {
            std_minute = if z.east { utc + z.std } else { utc - z.std }
            if dst_at_std(z, std_minute) { std_minute + z.save } else { std_minute }
        }
    }

    parse_ixdtf_instant : Str -> Try({ zone : Str, local : U64, utc : U64 }, Str)
    parse_ixdtf_instant = |text| {
        b = Str.to_utf8(text)
        y = digits(b, 0, 4)
        mo = digits(b, 5, 2)
        d = digits(b, 8, 2)
        h = digits(b, 11, 2)
        mi = digits(b, 14, 2)
        seps = byte_at(b, 4) == 45 and byte_at(b, 7) == 45 and byte_at(b, 10) == 84 and byte_at(b, 13) == 58
        has_secs = byte_at(b, 16) == 58
        sec = if has_secs { digits(b, 17, 2) } else { { ok: Bool.True, value: 0 } }
        off_at = if has_secs { 19 } else { 16 }
        sign = byte_at(b, off_at)
        off_h = digits(b, off_at + 1, 2)
        off_m = digits(b, off_at + 4, 2)
        zulu = sign == 90
        numeric = (sign == 43 or sign == 45) and off_h.ok and off_m.ok and byte_at(b, off_at + 3) == 58 and off_h.value <= 23 and off_m.value <= 59
        zone_at = if zulu { off_at + 1 } else { off_at + 6 }
        name_at = if byte_at(b, zone_at + 1) == 33 { zone_at + 2 } else { zone_at + 1 }
        len = List.len(b)
        fields_ok = y.ok and mo.ok and d.ok and h.ok and mi.ok and sec.ok and seps
        if !fields_ok or y.value < 1 or mo.value < 1 or mo.value > 12 or d.value < 1 or h.value > 23 or mi.value > 59 or sec.value > 59 {
            Err("SYNTAX")
        } else if d.value > days_in_month(y.value, mo.value) {
            Err("SYNTAX")
        } else if !(zulu or numeric) or byte_at(b, zone_at) != 91 or len < name_at + 2 or byte_at(b, len - 1) != 93 {
            Err("SYNTAX")
        } else if sec.value != 0 {
            Err("SECONDS")
        } else {
            name = Str.from_utf8_lossy(List.sublist(b, { start: name_at, len: len - 1 - name_at }))
            stamp = local_at(y.value, mo.value, d.value, h.value, mi.value)
            size = off_h.value * 60 + off_m.value
            # RFC 9557 §2: -00:00, like Z, is a UTC instant without a
            # claim about the local offset. Explicit +00:00 still asserts it.
            instant_only = zulu or (numeric and sign == 45 and size == 0)
            utc = if instant_only { stamp } else if sign == 43 { stamp - size } else { stamp + size }
            if name == "UTC" or name == "Etc/UTC" {
                if instant_only or size == 0 {
                    Ok({ zone: "", local: utc, utc })
                } else {
                    Err("INCONSISTENT")
                }
            } else {
                match zone_named(name) {
                    Err(_) => Err("ZONE")
                    Ok(_) => {
                        wall = to_local(name, utc)
                        if civil_from_days(wall / minutes_per_day).year < zone_since(name) {
                            Err("HISTORY")
                        } else if instant_only or wall == stamp {
                            Ok({ zone: name, local: wall, utc })
                        } else {
                            Err("INCONSISTENT")
                        }
                    }
                }
            }
        }
    }

    ## Days since 0000-03-01, after H. Hinnant's `days_from_civil`; every year
    ## from 1 on gives a positive count, so U64 arithmetic is safe.
    day_number : U64, U64, U64 -> U64
    day_number = |year, month, day| {
        y = if month <= 2 { year - 1 } else { year }
        era = y / 400
        yoe = y - era * 400
        mp = (month + 9) % 12
        doy = (153 * mp + 2) / 5 + day - 1
        doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        era * 146097 + doe
    }

    civil_from_days : U64 -> { year : U64, month : U64, day : U64 }
    civil_from_days = |z| {
        era = z / 146097
        doe = z - era * 146097
        yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
        doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
        mp = (5 * doy + 2) / 153
        day = doy - (153 * mp + 2) / 5 + 1
        month = if mp < 10 { mp + 3 } else { mp - 9 }
        year = yoe + era * 400 + (if month <= 2 { 1 } else { 0 })
        { year, month, day }
    }

    ## Monday is 0. Day 0 (0000-03-01) was a Wednesday.
    weekday : U64 -> U64
    weekday = |day| (day + 2) % 7

    leap_year : U64 -> Bool
    leap_year = |year| year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)

    days_in_month : U64, U64 -> U64
    days_in_month = |year, month| match month {
        2 => if leap_year(year) { 29 } else { 28 }
        4 | 6 | 9 | 11 => 30
        _ => 31
    }

    digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
    digits = |bytes, start, count| {
        if count > 18 or start + count > List.len(bytes) {
            { ok: Bool.False, value: 0 }
        } else {
            List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
                if acc.ok and b >= 48 and b <= 57 {
                    { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
                } else {
                    { ok: Bool.False, value: 0 }
                }
            })
        }
    }
}
