import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocCap

## cal-personal: a personal calendar with RFC 5545 iCalendar import and export.
##
## Starter Conformance Library slice 2, first app (#21552). The calendar is
## deterministic: the same commands give the same calendar on every platform.
## Only alarms touch the outside world: they ask the host for `time.now` and
## then for one `schedule.at` fire per event, and a platform without those
## capabilities still stores and exports them.
##
## - Events with a start, a duration, a title and an optional recurrence.
## - RFC 5545 `.ics` import and export: `VEVENT` with `UID`, `DTSTART`
##   (date, floating or UTC date-time), `DTEND` or `DURATION`, `SUMMARY`,
##   `RRULE` (`FREQ` daily to yearly, `INTERVAL`, `COUNT`, `UNTIL`, weekly
##   `BYDAY`) and `EXDATE`. Lines are unfolded on import and folded at 75
##   octets on export; text escapes round-trip.
## - Alarms: `alarm <uid> <minutes>` sets one reminder that many minutes
##   before each instance, carried as a `VALARM` with a relative `TRIGGER`.
##   Each alarmed event keeps its next fire within the host's 30 day horizon
##   scheduled, and a fire schedules the instance after it.
## - Recurrence expansion: months without the start's day and February 29 in
##   common years are skipped and not counted, as RFC 5545 section 3.3.10
##   says, and `DTSTART` is always the first instance.
## - Month grid and agenda views.
##
## This slice stores every time in UTC at minute resolution. A floating time
## is read as UTC. An event whose times name a `TZID` other than UTC, or whose
## `RRULE` uses a part this slice does not expand, is skipped on import and
## counted with its reason, never guessed. The pinned tzdb dependency is a
## later slice of #21552.

Event : {
    uid : Str,
    summary : Str,
    all_day : Bool,
    start : U64,
    duration : U64,
    freq : Str,
    interval : U64,
    count : U64,
    until : U64,
    byday : List(U64),
    exdates : List(U64),
    has_alarm : Bool,
    lead : U64,
}

## One alarm the host holds: schedule `sid`, asked for by request `req`, fires
## at `at` (Unix ms) for the instance of `uid` that starts at minute `start`.
Alarm : { sid : Str, req : Str, uid : Str, at : U64, start : U64 }

Occurrence : {
    start : U64,
    duration : U64,
    all_day : Bool,
    uid : Str,
    summary : Str,
}

Model : {
    events : List(Event),
    next_id : U64,
    month : U64,
    agenda_from : U64,
    agenda_days : U64,
    pending : List(Str),
    exported : Bool,
    steps : U64,
    last_msg : Str,
    cap : RocCap,
    has_now : Bool,
    now_ms : U64,
    next_sid : U64,
    scheduled : List(Alarm),
    fired : U64,
    refused : U64,
}

Draft : {
    uid : Str,
    summary : Str,
    has_start : Bool,
    all_day : Bool,
    start : U64,
    has_end : Bool,
    end : U64,
    has_duration : Bool,
    duration : U64,
    rrule : Str,
    exdates : List(U64),
    problem : Str,
    in_alarm : Bool,
    has_alarm : Bool,
    lead : U64,
}

Rule : {
    ok : Bool,
    problem : Str,
    freq : Str,
    interval : U64,
    count : U64,
    until : U64,
    byday : List(U64),
}

Stamp : { ok : Bool, all_day : Bool, minute : U64, problem : Str }

Tally : { model : Model, added : U64, replaced : U64, skipped : U64, reasons : List(Str) }

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

minutes_per_day : U64
minutes_per_day = 1440

## Month cursor for a fresh calendar: December 2026, as `year * 12 + month - 1`.
default_month : U64
default_month = 2026 * 12 + 11

init : U64 -> Model
init = |_seed| {
    events: [],
    next_id: 1,
    month: default_month,
    agenda_from: day_number(2026, 12, 1),
    agenda_days: 7,
    pending: [],
    exported: Bool.False,
    steps: 0,
    last_msg: "READY cal-personal month=2026-12 events=0",
    cap: RocCap.empty,
    has_now: Bool.False,
    now_ms: 0,
    next_sid: 1,
    scheduled: [],
    fired: 0,
    refused: 0,
}

## The outstanding `time.now`, `schedule.at` and `schedule.cancel` requests.
wants : Model -> Str
wants = |model| {
    requests = RocCap.requests(model.cap)
    if List.is_empty(requests) {
        "{}"
    } else {
        encode_json_safe(RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "subscribe", value: RocJson.Array([]) },
            { key: "requests", value: RocJson.Array(requests) },
        ]))
    }
}

# --- Command dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    raw_bytes = Str.to_utf8(raw_ev)
    head = first_word_upper(raw_bytes)
    if byte_at(trim_bytes(raw_bytes), 0) == 123 {
        handle_host_event(model, raw_ev)
    } else if head == "IMPORT" {
        body = after_first_word(raw_bytes)
        want_now(done(import_ics(model, body)))
    } else if head == "ICS" {
        want_now(done(handle_ics_line(model, bytes_to_str(ics_payload(raw_bytes)))))
    } else {
        cmd = Line.parse_line(bytes_to_str(raw_bytes))
        next = match cmd.command {
            "" => model
            "add" => handle_add(model, cmd.args)
            "allday" => handle_allday(model, cmd.args)
            "repeat" => handle_repeat(model, cmd.args)
            "skip" => handle_skip(model, cmd.args)
            "remove" => handle_remove(model, cmd.args)
            "alarm" => handle_alarm(model, cmd.args)
            "month" => handle_month(model, cmd.args)
            "next" => show_month(model, model.month + 1)
            "prev" => show_month(model, if model.month > 0 { model.month - 1 } else { 0 })
            "agenda" => handle_agenda(model, cmd.args)
            "export" => {
                text = export_ics(model.events)
                {
                    ..model,
                    exported: Bool.True,
                    last_msg: "EXPORTED events=${U64.to_str(List.len(model.events))} bytes=${U64.to_str(Str.count_utf8_bytes(text))}",
                }
            }
            "help" => { ..model, last_msg: help_text }
            "quit" => { ..model, last_msg: "BYE cal-personal" }
            _ => { ..model, last_msg: "ERROR: unknown_command ${cmd.command}" }
        }
        if cmd.command == "" {
            next
        } else if cmd.command == "export" {
            { ..next, steps: next.steps + 1 }
        } else if List.any(["add", "allday", "repeat", "skip", "remove", "alarm"], |c| c == cmd.command) {
            want_now(done(next))
        } else {
            done(next)
        }
    }
}

help_text : Str
help_text = "COMMANDS: add <YYYY-MM-DD> <HH:MM> <minutes> <title> | allday <YYYY-MM-DD> <days> <title> | repeat <uid> daily|weekly|monthly|yearly [every N] [count N] [until YYYY-MM-DD] [on MO,WE] | skip <uid> <YYYY-MM-DD> | alarm <uid> <minutes>|off | remove <uid> | month <YYYY-MM> | next | prev | agenda <YYYY-MM-DD> [days] | import <ics> | ics <content line> | export | quit"

## Count a step and drop the export listing from the next view.
done : Model -> Model
done = |model| { ..model, exported: Bool.False, steps: model.steps + 1 }

handle_add : Model, List(Str) -> Model
handle_add = |model, args| {
    date = parse_dash_date(arg(args, 0))
    time = parse_hhmm(arg(args, 1))
    minutes = parse_u64_or(arg(args, 2), 0)
    title = join_from(args, 3)
    if !date.ok {
        { ..model, last_msg: "ERROR: invalid_date" }
    } else if !time.ok {
        { ..model, last_msg: "ERROR: invalid_time" }
    } else if title == "" {
        { ..model, last_msg: "ERROR: missing_title" }
    } else {
        start = date.value * minutes_per_day + time.value
        add_event(model, start, minutes, Bool.False, title)
    }
}

handle_allday : Model, List(Str) -> Model
handle_allday = |model, args| {
    date = parse_dash_date(arg(args, 0))
    days = parse_u64_or(arg(args, 1), 0)
    title = join_from(args, 2)
    if !date.ok {
        { ..model, last_msg: "ERROR: invalid_date" }
    } else if days == 0 {
        { ..model, last_msg: "ERROR: invalid_days" }
    } else if title == "" {
        { ..model, last_msg: "ERROR: missing_title" }
    } else {
        add_event(model, date.value * minutes_per_day, days * minutes_per_day, Bool.True, title)
    }
}

add_event : Model, U64, U64, Bool, Str -> Model
add_event = |model, start, duration, all_day, title| {
    fresh = fresh_uid(model.events, model.next_id)
    uid = fresh.uid
    event = {
        uid: uid,
        summary: title,
        all_day: all_day,
        start: start,
        duration: duration,
        freq: "",
        interval: 1,
        count: 0,
        until: 0,
        byday: [],
        exdates: [],
        has_alarm: Bool.False,
        lead: 0,
    }
    {
        ..model,
        events: List.append(model.events, event),
        next_id: fresh.next + 1,
        last_msg: "ADDED ${uid} ${describe_start(event)} ${title}",
    }
}

handle_repeat : Model, List(Str) -> Model
handle_repeat = |model, args| {
    uid = arg(args, 0)
    freq = upper_str(arg(args, 1))
    if !has_event(model, uid) {
        { ..model, last_msg: "ERROR: unknown_event ${uid}" }
    } else if freq != "DAILY" and freq != "WEEKLY" and freq != "MONTHLY" and freq != "YEARLY" {
        { ..model, last_msg: "ERROR: invalid_frequency" }
    } else {
        opts = repeat_options(List.drop_first(args, 2), { ok: Bool.True, problem: "", freq: freq, interval: 1, count: 0, until: 0, byday: [] })
        if !opts.ok {
            { ..model, last_msg: "ERROR: ${opts.problem}" }
        } else if opts.count > 0 and opts.until > 0 {
            { ..model, last_msg: "ERROR: count_and_until" }
        } else if opts.freq != "WEEKLY" and !List.is_empty(opts.byday) {
            { ..model, last_msg: "ERROR: on_needs_weekly" }
        } else {
            events = List.map(model.events, |e| {
                if e.uid == uid {
                    { ..e, freq: opts.freq, interval: opts.interval, count: opts.count, until: opts.until, byday: opts.byday }
                } else {
                    e
                }
            })
            { ..model, events: events, last_msg: "REPEAT ${uid} ${rule_text(opts)}" }
        }
    }
}

repeat_options : List(Str), Rule -> Rule
repeat_options = |args, acc| {
    if !acc.ok or List.is_empty(args) {
        acc
    } else {
        key = arg(args, 0)
        value = arg(args, 1)
        rest = List.drop_first(args, 2)
        if key == "every" {
            n = parse_u64_or(value, 0)
            if n == 0 { { ..acc, ok: Bool.False, problem: "invalid_every" } } else { repeat_options(rest, { ..acc, interval: n }) }
        } else if key == "count" {
            n = parse_u64_or(value, 0)
            if n == 0 { { ..acc, ok: Bool.False, problem: "invalid_count" } } else { repeat_options(rest, { ..acc, count: n }) }
        } else if key == "until" {
            d = parse_dash_date(value)
            if !d.ok { { ..acc, ok: Bool.False, problem: "invalid_until" } } else { repeat_options(rest, { ..acc, until: d.value * minutes_per_day + minutes_per_day - 1 }) }
        } else if key == "on" {
            days = parse_byday(Str.to_utf8(upper_str(value)))
            if !days.ok { { ..acc, ok: Bool.False, problem: "invalid_on" } } else { repeat_options(rest, { ..acc, byday: days.days }) }
        } else {
            { ..acc, ok: Bool.False, problem: "unknown_option ${key}" }
        }
    }
}

handle_skip : Model, List(Str) -> Model
handle_skip = |model, args| {
    uid = arg(args, 0)
    date = parse_dash_date(arg(args, 1))
    if !has_event(model, uid) {
        { ..model, last_msg: "ERROR: unknown_event ${uid}" }
    } else if !date.ok {
        { ..model, last_msg: "ERROR: invalid_date" }
    } else {
        events = List.map(model.events, |e| {
            if e.uid == uid {
                at = date.value * minutes_per_day + e.start % minutes_per_day
                { ..e, exdates: insert_sorted_unique(e.exdates, at) }
            } else {
                e
            }
        })
        { ..model, events: events, last_msg: "SKIPPED ${uid} ${fmt_date(date.value)}" }
    }
}

handle_remove : Model, List(Str) -> Model
handle_remove = |model, args| {
    uid = arg(args, 0)
    if !has_event(model, uid) {
        { ..model, last_msg: "ERROR: unknown_event ${uid}" }
    } else {
        { ..model, events: List.keep_if(model.events, |e| e.uid != uid), last_msg: "REMOVED ${uid}" }
    }
}

handle_month : Model, List(Str) -> Model
handle_month = |model, args| {
    bytes = Str.to_utf8(arg(args, 0))
    if List.len(bytes) != 7 or byte_at(bytes, 4) != 45 {
        { ..model, last_msg: "ERROR: invalid_month" }
    } else {
        year = digits(bytes, 0, 4)
        month = digits(bytes, 5, 2)
        if !year.ok or !month.ok or year.value < 1 or month.value < 1 or month.value > 12 {
            { ..model, last_msg: "ERROR: invalid_month" }
        } else {
            show_month(model, year.value * 12 + month.value - 1)
        }
    }
}

show_month : Model, U64 -> Model
show_month = |model, month| {
    clamped = if month < 12 { 12 } else { month }
    count = List.len(month_occurrences(model.events, clamped))
    { ..model, month: clamped, last_msg: "MONTH ${fmt_month(clamped)} occurrences=${U64.to_str(count)}" }
}

handle_agenda : Model, List(Str) -> Model
handle_agenda = |model, args| {
    date = parse_dash_date(arg(args, 0))
    days = if arg(args, 1) == "" { 7 } else { parse_u64_or(arg(args, 1), 0) }
    if !date.ok {
        { ..model, last_msg: "ERROR: invalid_date" }
    } else if days == 0 or days > 366 {
        { ..model, last_msg: "ERROR: invalid_days" }
    } else {
        next = { ..model, agenda_from: date.value, agenda_days: days }
        count = List.len(agenda_occurrences(next))
        { ..next, last_msg: "AGENDA ${fmt_date(date.value)} days=${U64.to_str(days)} occurrences=${U64.to_str(count)}" }
    }
}

has_event : Model, Str -> Bool
has_event = |model, uid| uid != "" and List.any(model.events, |e| e.uid == uid)

# --- Alarms ----------------------------------------------------------------

## At most this many events carry an alarm, which keeps the scheduled fires
## and the cancels in flight under the host's 64 pending schedules.
max_alarms : U64
max_alarms = 32

## The longest lead an alarm takes: four weeks, inside the host's 30 day
## scheduling horizon.
max_lead : U64
max_lead = 40320

## How far ahead a fire is scheduled: the host's 30 day horizon.
horizon_minutes : U64
horizon_minutes = 30 * minutes_per_day

## The Unix epoch, 1970-01-01T00:00Z, as a calendar minute.
epoch_minute : U64
epoch_minute = 719468 * minutes_per_day

## `alarm <uid> <minutes>` reminds that many minutes before every instance;
## `alarm <uid> off` drops the reminder.
handle_alarm : Model, List(Str) -> Model
handle_alarm = |model, args| {
    uid = arg(args, 0)
    value = arg(args, 1)
    lead = parse_u64_or(value, max_lead + 1)
    if !has_event(model, uid) {
        { ..model, last_msg: "ERROR: unknown_event ${uid}" }
    } else if value == "off" {
        events = List.map(model.events, |e| if e.uid == uid { { ..e, has_alarm: Bool.False, lead: 0 } } else { e })
        { ..model, events: events, last_msg: "ALARM_OFF ${uid}" }
    } else if lead > max_lead {
        { ..model, last_msg: "ERROR: invalid_minutes" }
    } else if alarm_count(model.events, uid) >= max_alarms {
        { ..model, last_msg: "ERROR: too_many_alarms" }
    } else {
        events = List.map(model.events, |e| if e.uid == uid { { ..e, has_alarm: Bool.True, lead: lead } } else { e })
        { ..model, events: events, last_msg: "ALARM ${uid} ${U64.to_str(lead)}m before" }
    }
}

## Alarmed events other than `uid`.
alarm_count : List(Event), Str -> U64
alarm_count = |events, uid| List.len(List.keep_if(events, |e| e.has_alarm and e.uid != uid))

## Ask the host for the time when alarms may need scheduling or cancelling.
## One `time.now` at a time: its answer reschedules everything.
want_now : Model -> Model
want_now = |model| {
    needed = List.any(model.events, |e| e.has_alarm) or !List.is_empty(model.scheduled)
    waiting = List.any(RocCap.requests(model.cap), |doc| RocCap.string_field(doc, "cap") == "time.now")
    if !needed or waiting {
        model
    } else {
        issued = RocCap.issue(model.cap, "time.now")
        { ..model, cap: RocCap.attach(issued.session, issued.id, RocCap.now_request(issued.id)) }
    }
}

## A host event: a capability result or a schedule fire.
handle_host_event : Model, Str -> Model
handle_host_event = |model, raw| match RocJson.decode(raw) {
    Err(_) => model
    Ok(event) => {
        cap = json_str_or(event, "cap", "")
        if cap == "result" {
            id = json_str_or(event, "id", "")
            answered = RocCap.answered(model.cap, id)
            ok = json_bool_or(event, "ok", Bool.False)
            after = { ..model, cap: RocCap.done(model.cap, id) }
            if answered == "time.now" {
                now = match RocJson.get(event, "value") {
                    Ok(value) => json_u64_or(value, "now", 0)
                    Err(_) => 0
                }
                if ok and now > 0 {
                    reschedule({ ..after, has_now: Bool.True, now_ms: max_u64(now, model.now_ms) })
                } else {
                    after
                }
            } else if answered == "schedule.at" {
                if ok {
                    after
                } else {
                    { ..after, scheduled: List.keep_if(after.scheduled, |a| a.req != id), refused: after.refused + 1 }
                }
            } else if answered == "schedule.cancel" {
                after
            } else {
                model
            }
        } else if cap == "schedule" and json_str_or(event, "event", "") == "fired" {
            sid = json_str_or(event, "id", "")
            match List.find_first(model.scheduled, |a| a.sid == sid) {
                Err(_) => model
                Ok(alarm) => {
                    rest = List.keep_if(model.scheduled, |a| a.sid != sid)
                    fired = {
                        ..model,
                        scheduled: rest,
                        has_now: Bool.True,
                        now_ms: max_u64(model.now_ms, alarm.at),
                        fired: model.fired + 1,
                        last_msg: alarm_message(model, alarm),
                    }
                    done(reschedule(fired))
                }
            }
        } else {
            model
        }
    }
}

alarm_message : Model, Alarm -> Str
alarm_message = |model, alarm| {
    summary = match List.find_first(model.events, |e| e.uid == alarm.uid) {
        Ok(e) => e.summary
        Err(_) => ""
    }
    when = "${fmt_date(alarm.start / minutes_per_day)} ${fmt_hhmm(alarm.start % minutes_per_day)}"
    Line.format_line("ALARM ${alarm.uid} ${summary} at ${when}")
}

## The next fire of one alarmed event after `now_ms`, within the horizon.
next_fire : Event, U64 -> List({ uid : Str, at : U64, start : U64 })
next_fire = |e, now_ms| {
    from = now_ms / 60000 + 1 + epoch_minute + e.lead
    match List.first(occurrences(e, from, from + horizon_minutes)) {
        Ok(start) => [{ uid: e.uid, at: (start - e.lead - epoch_minute) * 60000, start: start }]
        Err(_) => []
    }
}

## Bring the host's schedules in line with the next fire of every alarmed
## event: cancel the ones no longer wanted, ask for the new ones, and leave
## the ones already right alone.
reschedule : Model -> Model
reschedule = |model| {
    alarmed = List.take_first(List.keep_if(model.events, |e| e.has_alarm), max_alarms)
    desired = List.fold(alarmed, [], |acc, e| List.concat(acc, next_fire(e, model.now_ms)))
    same = |a, d| a.uid == d.uid and a.at == d.at
    keep = List.keep_if(model.scheduled, |a| List.any(desired, |d| same(a, d)))
    stale = List.keep_if(model.scheduled, |a| !List.any(desired, |d| same(a, d)))
    fresh = List.keep_if(desired, |d| !List.any(model.scheduled, |a| same(a, d)))
    cancelled = List.fold(stale, model.cap, |session, a| {
        issued = RocCap.issue(session, "schedule.cancel")
        RocCap.attach(issued.session, issued.id, RocCap.schedule_cancel_request(issued.id, a.sid))
    })
    List.fold(fresh, { ..model, cap: cancelled, scheduled: keep }, |acc, d| {
        sid = "alarm-${U64.to_str(acc.next_sid)}"
        issued = RocCap.issue(acc.cap, "schedule.at")
        {
            ..acc,
            cap: RocCap.attach(issued.session, issued.id, RocCap.schedule_at_request(issued.id, sid, d.at)),
            next_sid: acc.next_sid + 1,
            scheduled: List.append(acc.scheduled, { sid: sid, req: issued.id, uid: d.uid, at: d.at, start: d.start }),
        }
    })
}

# --- Line-mode import ------------------------------------------------------

## `ics <line>` collects one content line at a time, so a line-mode shell can
## paste a calendar; `END:VCALENDAR` imports what was collected.
handle_ics_line : Model, Str -> Model
handle_ics_line = |model, line| {
    pending = List.append(model.pending, line)
    if upper_str(bytes_to_str(trim_bytes(Str.to_utf8(line)))) == "END:VCALENDAR" {
        imported = import_ics({ ..model, pending: [] }, Str.to_utf8(Str.join_with(pending, "\n")))
        imported
    } else {
        { ..model, pending: pending, last_msg: "ICS_LINES ${U64.to_str(List.len(pending))}" }
    }
}

# --- iCalendar import ------------------------------------------------------

import_ics : Model, List(U8) -> Model
import_ics = |model, bytes| {
    lines = unfold(split_lines(bytes, 0, List.len(bytes), [], []), [])
    drafts = collect_drafts(lines, 0, Bool.False, 0, empty_draft, [])
    tally = List.fold(drafts, { model: model, added: 0, replaced: 0, skipped: 0, reasons: [] }, admit_draft)
    reasons = if List.is_empty(tally.reasons) { "" } else { " reasons=${Str.join_with(tally.reasons, ",")}" }
    {
        ..tally.model,
        last_msg: "IMPORTED added=${U64.to_str(tally.added)} replaced=${U64.to_str(tally.replaced)} skipped=${U64.to_str(tally.skipped)}${reasons}",
    }
}

empty_draft : Draft
empty_draft = {
    uid: "",
    summary: "",
    has_start: Bool.False,
    all_day: Bool.False,
    start: 0,
    has_end: Bool.False,
    end: 0,
    has_duration: Bool.False,
    duration: 0,
    rrule: "",
    exdates: [],
    problem: "",
    in_alarm: Bool.False,
    has_alarm: Bool.False,
    lead: 0,
}

## Split on LF and drop a trailing CR from each physical line.
split_lines : List(U8), U64, U64, List(U8), List(List(U8)) -> List(List(U8))
split_lines = |bytes, idx, len, current, acc| {
    if idx >= len {
        if List.is_empty(current) { acc } else { List.append(acc, strip_cr(current)) }
    } else {
        b = byte_at(bytes, idx)
        if b == 10 {
            split_lines(bytes, idx + 1, len, [], List.append(acc, strip_cr(current)))
        } else {
            split_lines(bytes, idx + 1, len, List.append(current, b), acc)
        }
    }
}

strip_cr : List(U8) -> List(U8)
strip_cr = |line| {
    len = List.len(line)
    if len > 0 and byte_at(line, len - 1) == 13 { List.drop_last(line, 1) } else { line }
}

## RFC 5545 section 3.1: a line that starts with a space or a tab continues
## the line before it, without that first character.
unfold : List(List(U8)), List(List(U8)) -> List(List(U8))
unfold = |lines, acc| match List.first(lines) {
    Err(_) => acc
    Ok(line) => {
        rest = List.drop_first(lines, 1)
        first = byte_at(line, 0)
        continues = !List.is_empty(line) and (first == 32 or first == 9)
        if continues and !List.is_empty(acc) {
            previous = List.last(acc) ?? []
            joined = List.concat(previous, List.drop_first(line, 1))
            unfold(rest, List.append(List.drop_last(acc, 1), joined))
        } else if List.is_empty(line) {
            unfold(rest, acc)
        } else {
            unfold(rest, List.append(acc, line))
        }
    }
}

## Walk the logical lines; `depth` counts components nested in a `VEVENT`
## (such as `VALARM`), whose properties are not the event's.
collect_drafts : List(List(U8)), U64, Bool, U64, Draft, List(Draft) -> List(Draft)
collect_drafts = |lines, idx, in_event, depth, draft, acc| {
    if idx >= List.len(lines) {
        acc
    } else {
        line = List.get(lines, idx) ?? []
        prop = parse_property(line)
        next_idx = idx + 1
        if prop.name == "BEGIN" {
            component = upper_str(prop.value)
            if !in_event and component == "VEVENT" {
                collect_drafts(lines, next_idx, Bool.True, 0, empty_draft, acc)
            } else if in_event {
                opened = if depth == 0 { { ..draft, in_alarm: component == "VALARM" and !draft.has_alarm } } else { draft }
                collect_drafts(lines, next_idx, Bool.True, depth + 1, opened, acc)
            } else {
                collect_drafts(lines, next_idx, Bool.False, 0, draft, acc)
            }
        } else if prop.name == "END" and in_event {
            if depth > 0 {
                closed = if depth == 1 { { ..draft, in_alarm: Bool.False } } else { draft }
                collect_drafts(lines, next_idx, Bool.True, depth - 1, closed, acc)
            } else {
                collect_drafts(lines, next_idx, Bool.False, 0, empty_draft, List.append(acc, draft))
            }
        } else if in_event and depth == 0 {
            collect_drafts(lines, next_idx, Bool.True, 0, apply_property(draft, prop), acc)
        } else if in_event and depth == 1 and draft.in_alarm {
            collect_drafts(lines, next_idx, Bool.True, 1, apply_alarm_property(draft, prop), acc)
        } else {
            collect_drafts(lines, next_idx, in_event, depth, draft, acc)
        }
    }
}

Property : { name : Str, params : List({ key : Str, value : Str }), value : Str }

## Split `NAME;PARAM=V;PARAM=V:value` at the first colon outside quotes.
parse_property : List(U8) -> Property
parse_property = |line| {
    len = List.len(line)
    colon = find_unquoted_colon(line, 0, len, Bool.False)
    head = List.sublist(line, { start: 0, len: colon })
    value = if colon >= len { [] } else { List.sublist(line, { start: colon + 1, len: len - colon - 1 }) }
    parts = split_bytes(head, 59)
    name = upper_bytes(List.first(parts) ?? [])
    params = List.map(List.drop_first(parts, 1), |part| {
        pair = split_once(part, 61)
        { key: bytes_to_str(upper_bytes(pair.left)), value: bytes_to_str(unquote(pair.right)) }
    })
    { name: bytes_to_str(name), params: params, value: bytes_to_str(value) }
}

find_unquoted_colon : List(U8), U64, U64, Bool -> U64
find_unquoted_colon = |line, idx, len, quoted| {
    if idx >= len {
        len
    } else {
        b = byte_at(line, idx)
        if b == 34 {
            find_unquoted_colon(line, idx + 1, len, !quoted)
        } else if b == 58 and !quoted {
            idx
        } else {
            find_unquoted_colon(line, idx + 1, len, quoted)
        }
    }
}

unquote : List(U8) -> List(U8)
unquote = |bytes| {
    len = List.len(bytes)
    if len >= 2 and byte_at(bytes, 0) == 34 and byte_at(bytes, len - 1) == 34 {
        List.sublist(bytes, { start: 1, len: len - 2 })
    } else {
        bytes
    }
}

param_value : Property, Str -> Str
param_value = |prop, key| match List.find_first(prop.params, |p| p.key == key) {
    Ok(p) => p.value
    Err(_) => ""
}

apply_property : Draft, Property -> Draft
apply_property = |draft, prop| {
    match prop.name {
        "UID" => { ..draft, uid: Line.format_line(unescape_text(prop.value)) }
        "SUMMARY" => { ..draft, summary: Line.format_line(unescape_text(prop.value)) }
        "DTSTART" => {
            stamp = parse_stamp(prop)
            if stamp.ok {
                { ..draft, has_start: Bool.True, all_day: stamp.all_day, start: stamp.minute }
            } else {
                note_problem(draft, stamp.problem)
            }
        }
        "DTEND" => {
            stamp = parse_stamp(prop)
            if stamp.ok {
                { ..draft, has_end: Bool.True, end: stamp.minute }
            } else {
                note_problem(draft, stamp.problem)
            }
        }
        "DURATION" => {
            parsed = parse_duration(Str.to_utf8(prop.value))
            if parsed.ok {
                { ..draft, has_duration: Bool.True, duration: parsed.value }
            } else {
                note_problem(draft, "duration")
            }
        }
        "RRULE" => { ..draft, rrule: prop.value }
        # An override instance shares its master's UID, so admitting it
        # would replace the whole series. It is skipped and counted instead.
        "RECURRENCE-ID" => note_problem(draft, "recurrence_id")
        "EXDATE" => {
            values = split_bytes(Str.to_utf8(prop.value), 44)
            List.fold(values, draft, |d, value| {
                stamp = parse_stamp({ name: "EXDATE", params: prop.params, value: bytes_to_str(value) })
                if stamp.ok {
                    { ..d, exdates: insert_sorted_unique(d.exdates, stamp.minute) }
                } else {
                    note_problem(d, stamp.problem)
                }
            })
        }
        _ => draft
    }
}

## The first `VALARM` whose `TRIGGER` is a duration at or before the start
## (`-PT15M`, `PT0S`) becomes the event's alarm. A trigger after the start,
## at an absolute time, relative to the end or longer than four weeks leaves
## the event without one; the event itself still imports.
apply_alarm_property : Draft, Property -> Draft
apply_alarm_property = |draft, prop| {
    if prop.name != "TRIGGER" or draft.has_alarm {
        draft
    } else if upper_str(param_value(prop, "VALUE")) == "DATE-TIME" or upper_str(param_value(prop, "RELATED")) == "END" {
        draft
    } else {
        bytes = Str.to_utf8(prop.value)
        before = byte_at(bytes, 0) == 45
        parsed = parse_duration(if before { List.drop_first(bytes, 1) } else { bytes })
        if parsed.ok and parsed.value <= max_lead and (before or parsed.value == 0) {
            { ..draft, has_alarm: Bool.True, lead: parsed.value }
        } else {
            draft
        }
    }
}

note_problem : Draft, Str -> Draft
note_problem = |draft, problem| if draft.problem == "" { { ..draft, problem: problem } } else { draft }

## A date (`VALUE=DATE` or eight digits), a floating date-time or a UTC
## date-time. A `TZID` other than UTC cannot be resolved without the pinned
## tzdb, so it is refused with its name rather than read as UTC.
parse_stamp : Property -> Stamp
parse_stamp = |prop| {
    tzid = param_value(prop, "TZID")
    bytes = Str.to_utf8(prop.value)
    len = List.len(bytes)
    date = parse_compact_date(bytes)
    if !date.ok {
        { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "bad_date" }
    } else if len == 8 {
        { ok: Bool.True, all_day: Bool.True, minute: date.value * minutes_per_day, problem: "" }
    } else if (len == 15 or len == 16) and byte_at(bytes, 8) == 84 {
        utc = len == 16 and byte_at(bytes, 15) == 90
        hour = digits(bytes, 9, 2)
        minute = digits(bytes, 11, 2)
        second = digits(bytes, 13, 2)
        if len == 16 and !utc {
            { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "bad_date" }
        } else if !hour.ok or !minute.ok or !second.ok or hour.value > 23 or minute.value > 59 or second.value > 60 {
            { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "bad_time" }
        } else if !utc and tzid != "" and !utc_zone(tzid) {
            { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "tzid:${Line.format_line(tzid)}" }
        } else {
            { ok: Bool.True, all_day: Bool.False, minute: date.value * minutes_per_day + hour.value * 60 + minute.value, problem: "" }
        }
    } else {
        { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "bad_date" }
    }
}

utc_zone : Str -> Bool
utc_zone = |tzid| {
    zone = upper_str(tzid)
    zone == "UTC" or zone == "ETC/UTC" or zone == "GMT" or zone == "ETC/GMT" or zone == "Z"
}

## RFC 5545 section 3.3.6: `P[nW]` or `P[nD][T[nH][nM][nS]]`, positive only.
parse_duration : List(U8) -> { ok : Bool, value : U64 }
parse_duration = |bytes| {
    len = List.len(bytes)
    start = if byte_at(bytes, 0) == 43 { 1 } else { 0 }
    if len < start + 2 or byte_at(bytes, start) != 80 {
        { ok: Bool.False, value: 0 }
    } else {
        duration_loop(bytes, start + 1, len, 0, 0, Bool.False, Bool.False)
    }
}

duration_loop : List(U8), U64, U64, U64, U64, Bool, Bool -> { ok : Bool, value : U64 }
duration_loop = |bytes, idx, len, number, total, in_time, any| {
    if idx >= len {
        { ok: any and number == 0, value: total }
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            if number > max_duration_number {
                { ok: Bool.False, value: 0 }
            } else {
                duration_loop(bytes, idx + 1, len, number * 10 + (b - 48).to_u64(), total, in_time, any)
            }
        } else if b == 84 and !in_time {
            duration_loop(bytes, idx + 1, len, 0, total, Bool.True, any)
        } else {
            unit = if b == 87 and !in_time {
                10080
            } else if b == 68 and !in_time {
                1440
            } else if b == 72 and in_time {
                60
            } else if b == 77 and in_time {
                1
            } else if b == 83 and in_time {
                0
            } else {
                99999
            }
            if unit == 99999 or total > max_duration_minutes {
                { ok: Bool.False, value: 0 }
            } else {
                duration_loop(bytes, idx + 1, len, 0, total + number * unit, in_time, Bool.True)
            }
        }
    }
}

## Digit runs and running totals in a `DURATION` stay far below U64 overflow:
## a component is at most ten digits and the total at most about 190,000 years.
max_duration_number : U64
max_duration_number = 999999999

max_duration_minutes : U64
max_duration_minutes = 100000000000

## The first `ev<n>` UID at or after `n` that no event already uses.
fresh_uid : List(Event), U64 -> { uid : Str, next : U64 }
fresh_uid = |events, n| {
    uid = "ev${U64.to_str(n)}"
    if List.any(events, |e| e.uid == uid) { fresh_uid(events, n + 1) } else { { uid: uid, next: n } }
}

## Turn one parsed `VEVENT` into an event, or count why it was skipped.
admit_draft : Tally, Draft -> Tally
admit_draft = |tally, draft| {
    rule = if draft.rrule == "" { no_rule } else { parse_rrule(Str.to_utf8(draft.rrule)) }
    problem = if draft.problem != "" {
        draft.problem
    } else if !draft.has_start {
        "no_dtstart"
    } else if !rule.ok {
        rule.problem
    } else if rule.freq != "WEEKLY" and !List.is_empty(rule.byday) {
        "rrule:BYDAY"
    } else {
        ""
    }
    if problem != "" {
        {
            ..tally,
            skipped: tally.skipped + 1,
            reasons: if List.any(tally.reasons, |r| r == problem) { tally.reasons } else { List.append(tally.reasons, problem) },
        }
    } else {
        model = tally.model
        duration = if draft.has_duration {
            draft.duration
        } else if draft.has_end and draft.end > draft.start {
            draft.end - draft.start
        } else if draft.all_day {
            minutes_per_day
        } else {
            0
        }
        fresh = fresh_uid(model.events, model.next_id)
        uid = if draft.uid == "" { fresh.uid } else { draft.uid }
        until = if rule.until == 0 {
            0
        } else if rule.until % minutes_per_day == 0 and draft.all_day {
            rule.until + minutes_per_day - 1
        } else {
            rule.until
        }
        event = {
            uid: uid,
            summary: draft.summary,
            all_day: draft.all_day,
            start: draft.start,
            duration: duration,
            freq: rule.freq,
            interval: rule.interval,
            count: rule.count,
            until: until,
            byday: rule.byday,
            exdates: draft.exdates,
            has_alarm: draft.has_alarm,
            lead: draft.lead,
        }
        next_id = if draft.uid == "" { fresh.next + 1 } else { model.next_id }
        if List.any(model.events, |e| e.uid == uid) {
            events = List.map(model.events, |e| if e.uid == uid { event } else { e })
            { ..tally, model: { ..model, events: events, next_id: next_id }, replaced: tally.replaced + 1 }
        } else {
            { ..tally, model: { ..model, events: List.append(model.events, event), next_id: next_id }, added: tally.added + 1 }
        }
    }
}

no_rule : Rule
no_rule = { ok: Bool.True, problem: "", freq: "", interval: 1, count: 0, until: 0, byday: [] }

## The `RRULE` parts this slice expands. Any other part, or a `BYDAY` entry
## with an ordinal such as `2MO`, is refused by name.
parse_rrule : List(U8) -> Rule
parse_rrule = |bytes| {
    parts = split_bytes(bytes, 59)
    rule = List.fold(parts, { ok: Bool.True, problem: "", freq: "", interval: 1, count: 0, until: 0, byday: [] }, |acc, part| {
        if !acc.ok or List.is_empty(part) {
            acc
        } else {
            pair = split_once(part, 61)
            key = bytes_to_str(upper_bytes(pair.left))
            value = upper_bytes(pair.right)
            match key {
                "FREQ" => {
                    freq = bytes_to_str(value)
                    if freq == "DAILY" or freq == "WEEKLY" or freq == "MONTHLY" or freq == "YEARLY" {
                        { ..acc, freq: freq }
                    } else {
                        { ..acc, ok: Bool.False, problem: "rrule:FREQ=${Line.format_line(freq)}" }
                    }
                }
                "INTERVAL" => {
                    n = parse_u64_or(bytes_to_str(value), 0)
                    if n == 0 { { ..acc, ok: Bool.False, problem: "rrule:INTERVAL" } } else { { ..acc, interval: n } }
                }
                "COUNT" => {
                    n = parse_u64_or(bytes_to_str(value), 0)
                    if n == 0 { { ..acc, ok: Bool.False, problem: "rrule:COUNT" } } else { { ..acc, count: n } }
                }
                "UNTIL" => {
                    stamp = parse_stamp({ name: "UNTIL", params: [], value: bytes_to_str(value) })
                    if stamp.ok { { ..acc, until: stamp.minute } } else { { ..acc, ok: Bool.False, problem: "rrule:UNTIL" } }
                }
                "BYDAY" => {
                    days = parse_byday(value)
                    if days.ok { { ..acc, byday: days.days } } else { { ..acc, ok: Bool.False, problem: "rrule:BYDAY" } }
                }
                "WKST" => if bytes_to_str(value) == "MO" { acc } else { { ..acc, ok: Bool.False, problem: "rrule:WKST" } }
                _ => { ..acc, ok: Bool.False, problem: "rrule:${Line.format_line(key)}" }
            }
        }
    })
    if rule.ok and rule.freq == "" {
        { ..rule, ok: Bool.False, problem: "rrule:FREQ" }
    } else if rule.ok and rule.count > 0 and rule.until > 0 {
        { ..rule, ok: Bool.False, problem: "rrule:COUNT+UNTIL" }
    } else {
        rule
    }
}

weekday_codes : List(Str)
weekday_codes = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]

parse_byday : List(U8) -> { ok : Bool, days : List(U64) }
parse_byday = |bytes| {
    parts = split_bytes(bytes, 44)
    List.fold(parts, { ok: !List.is_empty(parts), days: [] }, |acc, part| {
        code = bytes_to_str(part)
        index = index_of_code(weekday_codes, code, 0)
        if !acc.ok or index >= 7 {
            { ok: Bool.False, days: [] }
        } else {
            { ok: Bool.True, days: insert_sorted_unique(acc.days, index) }
        }
    })
}

index_of_code : List(Str), Str, U64 -> U64
index_of_code = |codes, code, idx| match List.get(codes, idx) {
    Err(_) => 7
    Ok(candidate) => if candidate == code { idx } else { index_of_code(codes, code, idx + 1) }
}

## RFC 5545 section 3.3.11: `\\`, `\;`, `\,` and `\n` (or `\N`). A newline
## becomes a space, since a summary is one line here.
unescape_text : Str -> Str
unescape_text = |text| bytes_to_str(unescape_loop(Str.to_utf8(text), 0, []))

unescape_loop : List(U8), U64, List(U8) -> List(U8)
unescape_loop = |bytes, idx, acc| {
    if idx >= List.len(bytes) {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b == 92 and idx + 1 < List.len(bytes) {
            next = byte_at(bytes, idx + 1)
            out = if next == 110 or next == 78 { 32 } else { next }
            unescape_loop(bytes, idx + 2, List.append(acc, out))
        } else {
            unescape_loop(bytes, idx + 1, List.append(acc, b))
        }
    }
}

# --- iCalendar export ------------------------------------------------------

## The calendar as RFC 5545 text: CRLF line ends, lines folded at 75 octets.
## `DTSTAMP` is required and the app has no clock, so it repeats `DTSTART`.
export_ics : List(Event) -> Str
export_ics = |events| {
    header = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//developing-today//id cal-personal//EN", "CALSCALE:GREGORIAN"]
    body = List.fold(events, [], |acc, e| List.concat(acc, event_lines(e)))
    lines = List.concat(List.concat(header, body), ["END:VCALENDAR"])
    Str.join_with(List.map(lines, fold_line), "")
}

event_lines : Event -> List(Str)
event_lines = |e| {
    start_line = if e.all_day { "DTSTART;VALUE=DATE:${fmt_ics_date(e.start / minutes_per_day)}" } else { "DTSTART:${fmt_ics_stamp(e.start)}" }
    duration_line = if e.all_day and e.duration % minutes_per_day == 0 {
        "DURATION:P${U64.to_str(e.duration / minutes_per_day)}D"
    } else {
        "DURATION:PT${U64.to_str(e.duration)}M"
    }
    rule_lines = if e.freq == "" { [] } else { ["RRULE:${rrule_value(e)}"] }
    exdate_lines = if List.is_empty(e.exdates) {
        []
    } else if e.all_day {
        ["EXDATE;VALUE=DATE:${Str.join_with(List.map(e.exdates, |x| fmt_ics_date(x / minutes_per_day)), ",")}"]
    } else {
        ["EXDATE:${Str.join_with(List.map(e.exdates, fmt_ics_stamp), ",")}"]
    }
    List.concat(
        List.concat(
            ["BEGIN:VEVENT", "UID:${escape_text(e.uid)}", "DTSTAMP:${fmt_ics_stamp(e.start)}", start_line, duration_line],
            List.concat(rule_lines, exdate_lines),
        ),
        List.concat(["SUMMARY:${escape_text(e.summary)}"], List.append(alarm_lines(e), "END:VEVENT")),
    )
}

## A `DISPLAY` alarm with its lead as a relative `TRIGGER`.
alarm_lines : Event -> List(Str)
alarm_lines = |e| {
    if !e.has_alarm {
        []
    } else {
        trigger = if e.lead == 0 { "TRIGGER:PT0M" } else { "TRIGGER:-PT${U64.to_str(e.lead)}M" }
        description = if e.summary == "" { "Reminder" } else { escape_text(e.summary) }
        ["BEGIN:VALARM", "ACTION:DISPLAY", "DESCRIPTION:${description}", trigger, "END:VALARM"]
    }
}

rrule_value : Event -> Str
rrule_value = |e| {
    parts = List.concat(
        List.concat(
            ["FREQ=${e.freq}"],
            if e.interval > 1 { ["INTERVAL=${U64.to_str(e.interval)}"] } else { [] },
        ),
        List.concat(
            if List.is_empty(e.byday) { [] } else { ["BYDAY=${Str.join_with(List.map(e.byday, code_of), ",")}"] },
            if e.count > 0 {
                ["COUNT=${U64.to_str(e.count)}"]
            } else if e.until > 0 {
                if e.all_day { ["UNTIL=${fmt_ics_date(e.until / minutes_per_day)}"] } else { ["UNTIL=${fmt_ics_stamp(e.until)}"] }
            } else {
                []
            },
        ),
    )
    Str.join_with(parts, ";")
}

rule_text : Rule -> Str
rule_text = |rule| rrule_value({
    uid: "",
    summary: "",
    all_day: Bool.False,
    start: 0,
    duration: 0,
    freq: rule.freq,
    interval: rule.interval,
    count: rule.count,
    until: rule.until,
    byday: rule.byday,
    exdates: [],
    has_alarm: Bool.False,
    lead: 0,
})

code_of : U64 -> Str
code_of = |index| List.get(weekday_codes, index) ?? "MO"

escape_text : Str -> Str
escape_text = |text| bytes_to_str(escape_loop(Str.to_utf8(text), 0, []))

escape_loop : List(U8), U64, List(U8) -> List(U8)
escape_loop = |bytes, idx, acc| {
    if idx >= List.len(bytes) {
        acc
    } else {
        b = byte_at(bytes, idx)
        next = if b == 92 or b == 59 or b == 44 { List.concat(acc, [92, b]) } else { List.append(acc, b) }
        escape_loop(bytes, idx + 1, next)
    }
}

## Fold one content line: at most 75 octets per physical line, never inside
## a UTF-8 sequence, each continuation led by a space (RFC 5545 section 3.1).
fold_line : Str -> Str
fold_line = |line| bytes_to_str(fold_loop(Str.to_utf8(line), 0, 75, []))

fold_loop : List(U8), U64, U64, List(U8) -> List(U8)
fold_loop = |bytes, start, limit, acc| {
    len = List.len(bytes)
    if len - start <= limit {
        List.concat(List.concat(acc, List.sublist(bytes, { start: start, len: len - start })), [13, 10])
    } else {
        cut = char_boundary(bytes, start + limit, start)
        chunk = List.sublist(bytes, { start: start, len: cut - start })
        fold_loop(bytes, cut, 74, List.concat(List.concat(acc, chunk), [13, 10, 32]))
    }
}

char_boundary : List(U8), U64, U64 -> U64
char_boundary = |bytes, idx, floor| {
    b = byte_at(bytes, idx)
    if idx > floor + 1 and b >= 128 and b < 192 { char_boundary(bytes, idx - 1, floor) } else { idx }
}

# --- Recurrence expansion --------------------------------------------------

## Instance starts of one event in `[from, to)`, in order. COUNT counts every
## instance from `DTSTART`, including ones an `EXDATE` later removes.
occurrences : Event, U64, U64 -> List(U64)
occurrences = |e, from, to| {
    k0 = first_period(e, from)
    expand_loop(e, from, to, k0, k0 + 50000, 0, [])
}

## A period index at or before the first one that can reach `from`, so a
## window years after `DTSTART` does not walk every period before it. A COUNT
## rule must count from `DTSTART`, so it always starts at zero. Months are
## taken as 31 days and years as 366, which only ever undershoots.
first_period : Event, U64 -> U64
first_period = |e, from| {
    if e.count > 0 or e.freq == "" or from <= e.start {
        0
    } else {
        gap = from / minutes_per_day - e.start / minutes_per_day
        span = match e.freq {
            "DAILY" => e.interval
            "WEEKLY" => 7 * e.interval
            "MONTHLY" => 31 * e.interval
            "YEARLY" => 366 * e.interval
            _ => 0
        }
        periods = if span == 0 { 0 } else { gap / span }
        if periods > 0 { periods - 1 } else { 0 }
    }
}

expand_loop : Event, U64, U64, U64, U64, U64, List(U64) -> List(U64)
expand_loop = |e, from, to, k, last, emitted, acc| {
    if k > last or (e.freq == "" and k > 0) {
        acc
    } else {
        step = consume(period_candidates(e, k), e, from, to, emitted, acc)
        if step.stop { step.acc } else { expand_loop(e, from, to, k + 1, last, step.emitted, step.acc) }
    }
}

consume : List(U64), Event, U64, U64, U64, List(U64) -> { stop : Bool, emitted : U64, acc : List(U64) }
consume = |candidates, e, from, to, emitted, acc| {
    List.fold(candidates, { stop: Bool.False, emitted: emitted, acc: acc }, |state, c| {
        if state.stop {
            state
        } else if c >= to or (e.count > 0 and state.emitted >= e.count) or (e.until > 0 and c > e.until) {
            { ..state, stop: Bool.True }
        } else {
            keep = c >= from and !List.any(e.exdates, |x| x == c)
            { stop: Bool.False, emitted: state.emitted + 1, acc: if keep { List.append(state.acc, c) } else { state.acc } }
        }
    })
}

period_candidates : Event, U64 -> List(U64)
period_candidates = |e, k| {
    day0 = e.start / minutes_per_day
    tod = e.start % minutes_per_day
    step = k * e.interval
    match e.freq {
        "DAILY" => [(day0 + step) * minutes_per_day + tod]
        "WEEKLY" =>
            if List.is_empty(e.byday) {
                [(day0 + 7 * step) * minutes_per_day + tod]
            } else {
                base = day0 - weekday(day0) + 7 * step
                days = List.keep_if(List.map(e.byday, |wd| (base + wd) * minutes_per_day + tod), |c| c >= e.start)
                if k == 0 and !List.any(days, |d| d == e.start) { List.prepend(days, e.start) } else { days }
            }
        "MONTHLY" => {
            civil = civil_from_days(day0)
            index = civil.year * 12 + civil.month - 1 + step
            year = index / 12
            month = index % 12 + 1
            if civil.day <= days_in_month(year, month) { [day_number(year, month, civil.day) * minutes_per_day + tod] } else { [] }
        }
        "YEARLY" => {
            civil = civil_from_days(day0)
            year = civil.year + step
            if civil.day <= days_in_month(year, civil.month) { [day_number(year, civil.month, civil.day) * minutes_per_day + tod] } else { [] }
        }
        _ => if k == 0 { [e.start] } else { [] }
    }
}

## Every instance in `[from, to)` across events, ordered by start then UID.
window_occurrences : List(Event), U64, U64 -> List(Occurrence)
window_occurrences = |events, from, to| {
    List.fold(events, [], |acc, e| {
        List.fold(occurrences(e, from, to), acc, |inner, start| {
            insert_occurrence(inner, { start: start, duration: e.duration, all_day: e.all_day, uid: e.uid, summary: e.summary })
        })
    })
}

insert_occurrence : List(Occurrence), Occurrence -> List(Occurrence)
insert_occurrence = |list, item| {
    before = List.keep_if(list, |o| o.start < item.start or (o.start == item.start and !(str_lt(item.uid, o.uid))))
    after = List.drop_first(list, List.len(before))
    List.concat(List.append(before, item), after)
}

str_lt : Str, Str -> Bool
str_lt = |a, b| bytes_lt(Str.to_utf8(a), Str.to_utf8(b), 0)

bytes_lt : List(U8), List(U8), U64 -> Bool
bytes_lt = |a, b, idx| {
    if idx >= List.len(b) {
        Bool.False
    } else if idx >= List.len(a) {
        Bool.True
    } else {
        x = byte_at(a, idx)
        y = byte_at(b, idx)
        if x < y { Bool.True } else if x > y { Bool.False } else { bytes_lt(a, b, idx + 1) }
    }
}

month_occurrences : List(Event), U64 -> List(Occurrence)
month_occurrences = |events, month| {
    year = month / 12
    m = month % 12 + 1
    first = day_number(year, m, 1)
    window_occurrences(events, first * minutes_per_day, (first + days_in_month(year, m)) * minutes_per_day)
}

agenda_occurrences : Model -> List(Occurrence)
agenda_occurrences = |model| window_occurrences(model.events, model.agenda_from * minutes_per_day, (model.agenda_from + model.agenda_days) * minutes_per_day)

# --- Proleptic Gregorian dates ---------------------------------------------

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

# --- Views -----------------------------------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    in_month = month_occurrences(model.events, model.month)
    grid = month_grid(model.month, in_month)
    agenda = agenda_occurrences(model)
    agenda_items = if List.is_empty(agenda) {
        [Ui.item_text("(nothing scheduled)")]
    } else {
        List.map(agenda, |o| Ui.item_text(agenda_line(o)))
    }
    root = Ui.document([
        Ui.page("Calendar", [
            Ui.heading(1, "Calendar ${fmt_month(model.month)}"),
            Ui.alert("info", model.last_msg),
            Ui.table(fmt_month(model.month), grid),
            Ui.panel("Agenda from ${fmt_date(model.agenda_from)} (${U64.to_str(model.agenda_days)} days)", [
                Ui.list("unordered", agenda_items),
            ]),
            Ui.status_bar_text(
                "cal-personal",
                "events=${U64.to_str(List.len(model.events))} month_occurrences=${U64.to_str(List.len(in_month))} alarms=${U64.to_str(List.len(model.scheduled))} vp=${U64.to_str(w)}x${U64.to_str(h)}",
            ),
        ]),
    ])
    Ui.render_json(Ui.doc("Calendar", root, [
        Ui.action("prev", "prev", "Previous month"),
        Ui.action("next", "next", "Next month"),
        Ui.action("export", "export", "Export .ics"),
    ]))
}

## Week rows, Monday first, padded with empty cells outside the month.
month_grid = |month, occs| {
    year = month / 12
    m = month % 12 + 1
    first = day_number(year, m, 1)
    last = first + days_in_month(year, m)
    grid_start = first - weekday(first)
    weeks = (last - grid_start + 6) / 7
    header = Ui.row(List.map(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"], Ui.header_cell))
    rows = List.map(list_indices(List.repeat(0, weeks)), |week| {
        Ui.row(List.map(list_indices(List.repeat(0, 7)), |col| {
            day = grid_start + week * 7 + col
            if day < first or day >= last {
                Ui.data_cell("")
            } else {
                titles = List.map(List.keep_if(occs, |o| o.start / minutes_per_day == day), |o| o.summary)
                label = U64.to_str(civil_from_days(day).day)
                Ui.data_cell(if List.is_empty(titles) { label } else { "${label} ${Str.join_with(titles, "; ")}" })
            }
        }))
    })
    List.prepend(rows, header)
}

list_indices : List(U64) -> List(U64)
list_indices = |items| List.map_with_index(items, |_item, idx| idx)

agenda_line : Occurrence -> Str
agenda_line = |o| {
    day = o.start / minutes_per_day
    name = List.get(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"], weekday(day)) ?? ""
    when = if o.all_day {
        "all day"
    } else {
        end = o.start + o.duration
        "${fmt_hhmm(o.start % minutes_per_day)}-${fmt_hhmm(end % minutes_per_day)}"
    }
    "${fmt_date(day)} ${name} ${when} ${o.summary} [${o.uid}]"
}

describe_start : Event -> Str
describe_start = |e| {
    day = fmt_date(e.start / minutes_per_day)
    if e.all_day { "${day} all-day" } else { "${day} ${fmt_hhmm(e.start % minutes_per_day)}" }
}

stdio_view : Model -> Str
stdio_view = |model| {
    occs = month_occurrences(model.events, model.month)
    header = "CAL month=${fmt_month(model.month)} events=${U64.to_str(List.len(model.events))} occurrences=${U64.to_str(List.len(occs))}"
    agenda = List.map(List.take_first(occs, 40), |o| "  ${agenda_line(o)}")
    lines = Line.format_lines(List.concat(List.prepend(agenda, header), [model.last_msg]))
    if model.exported {
        # Folded export lines keep their trailing spaces: a fold can split
        # right after one, and trimming it would change the unfolded value.
        export_lines = List.keep_if(Str.split_on(export_ics(model.events), "\r\n"), |line| line != "")
        Str.concat(lines, Str.concat("\n", Str.join_with(List.map(export_lines, Line.sanitize), "\n")))
    } else {
        lines
    }
}

# --- Records, snapshot, restore --------------------------------------------

records : Model -> Str
records = |model| {
    occs = month_occurrences(model.events, model.month)
    encode_json_safe(RocJson.Object([
        { key: "app_id", value: RocJson.String("cal-personal") },
        { key: "month", value: RocJson.String(fmt_month(model.month)) },
        { key: "events", value: RocJson.Number(U64.to_str(List.len(model.events))) },
        { key: "month_occurrences", value: RocJson.Number(U64.to_str(List.len(occs))) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "alarms_scheduled", value: RocJson.Number(U64.to_str(List.len(model.scheduled))) },
        { key: "alarms_fired", value: RocJson.Number(U64.to_str(model.fired)) },
        { key: "alarms_refused", value: RocJson.Number(U64.to_str(model.refused)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        { key: "ics", value: RocJson.String(export_ics(model.events)) },
    ]))
}

## The events travel as their own `.ics` export, so a restore is an import.
snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("CAL1") },
    { key: "ics", value: RocJson.String(export_ics(model.events)) },
    { key: "next_id", value: RocJson.Number(U64.to_str(model.next_id)) },
    { key: "month", value: RocJson.Number(U64.to_str(model.month)) },
    { key: "agenda_from", value: RocJson.Number(U64.to_str(model.agenda_from)) },
    { key: "agenda_days", value: RocJson.Number(U64.to_str(model.agenda_days)) },
    { key: "pending", value: RocJson.Array(List.map(model.pending, |line| RocJson.String(line))) },
    { key: "exported", value: RocJson.Bool(model.exported) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "counter", value: RocJson.Number(U64.to_str(RocCap.counter(model.cap))) },
    { key: "requests", value: RocJson.Array(RocCap.requests(model.cap)) },
    { key: "has_now", value: RocJson.Bool(model.has_now) },
    { key: "now_ms", value: RocJson.Number(U64.to_str(model.now_ms)) },
    { key: "next_sid", value: RocJson.Number(U64.to_str(model.next_sid)) },
    { key: "scheduled", value: RocJson.Array(List.map(model.scheduled, alarm_json)) },
    { key: "fired", value: RocJson.Number(U64.to_str(model.fired)) },
    { key: "refused", value: RocJson.Number(U64.to_str(model.refused)) },
]))

alarm_json : Alarm -> RocJson
alarm_json = |a| RocJson.Object([
    { key: "sid", value: RocJson.String(a.sid) },
    { key: "req", value: RocJson.String(a.req) },
    { key: "uid", value: RocJson.String(a.uid) },
    { key: "at", value: RocJson.Number(U64.to_str(a.at)) },
    { key: "start", value: RocJson.Number(U64.to_str(a.start)) },
])

## A scheduled alarm from a snapshot, kept only when its ids are ones the
## app could have made.
alarm_from_json : RocJson -> List(Alarm)
alarm_from_json = |doc| {
    sid = json_str_or(doc, "sid", "")
    req = json_str_or(doc, "req", "")
    uid = Line.format_line(json_str_or(doc, "uid", ""))
    if Str.starts_with(sid, "alarm-") and Str.count_utf8_bytes(sid) <= 26 and Str.starts_with(req, "r") and uid != "" {
        [{ sid: sid, req: req, uid: uid, at: json_u64_or(doc, "at", 0), start: json_u64_or(doc, "start", 0) }]
    } else {
        []
    }
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "CAL1" {
            init(0)
        } else {
            base = init(0)
            imported = import_ics(base, Str.to_utf8(json_str_or(obj, "ics", "")))
            pending = match RocJson.get(obj, "pending") {
                Ok(v) => match RocJson.as_array(v) {
                    Ok(items) => List.map(items, |item| match RocJson.as_string(item) {
                        Ok(s) => Line.format_line(s)
                        Err(_) => ""
                    })
                    Err(_) => []
                }
                Err(_) => []
            }
            month = json_u64_or(obj, "month", default_month)
            days = json_u64_or(obj, "agenda_days", 7)
            requests = match RocJson.get(obj, "requests") {
                Ok(v) => match RocJson.as_array(v) {
                    Ok(items) => items
                    Err(_) => []
                }
                Err(_) => []
            }
            scheduled = match RocJson.get(obj, "scheduled") {
                Ok(v) => match RocJson.as_array(v) {
                    Ok(items) => List.take_first(List.fold(items, [], |acc, item| List.concat(acc, alarm_from_json(item))), max_alarms * 2)
                    Err(_) => []
                }
                Err(_) => []
            }
            {
                events: imported.events,
                next_id: max_u64(json_u64_or(obj, "next_id", 1), imported.next_id),
                month: if month < 12 { default_month } else { month },
                agenda_from: max_u64(json_u64_or(obj, "agenda_from", base.agenda_from), 1),
                agenda_days: if days == 0 or days > 366 { 7 } else { days },
                pending: pending,
                exported: json_bool_or(obj, "exported", Bool.False),
                steps: json_u64_or(obj, "steps", 0),
                last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY cal-personal")),
                cap: RocCap.from_pending(json_u64_or(obj, "counter", 0), requests),
                has_now: json_bool_or(obj, "has_now", Bool.False),
                now_ms: json_u64_or(obj, "now_ms", 0),
                next_sid: max_u64(json_u64_or(obj, "next_sid", 1), 1),
                scheduled: scheduled,
                fired: json_u64_or(obj, "fired", 0),
                refused: json_u64_or(obj, "refused", 0),
            }
        }
}

# --- Formatting and parsing helpers ----------------------------------------

pad2 : U64 -> Str
pad2 = |n| if n < 10 { "0${U64.to_str(n)}" } else { U64.to_str(n) }

pad4 : U64 -> Str
pad4 = |n| if n < 10 { "000${U64.to_str(n)}" } else if n < 100 { "00${U64.to_str(n)}" } else if n < 1000 { "0${U64.to_str(n)}" } else { U64.to_str(n) }

fmt_date : U64 -> Str
fmt_date = |day| {
    c = civil_from_days(day)
    "${pad4(c.year)}-${pad2(c.month)}-${pad2(c.day)}"
}

fmt_ics_date : U64 -> Str
fmt_ics_date = |day| {
    c = civil_from_days(day)
    "${pad4(c.year)}${pad2(c.month)}${pad2(c.day)}"
}

fmt_ics_stamp : U64 -> Str
fmt_ics_stamp = |minute| {
    tod = minute % minutes_per_day
    "${fmt_ics_date(minute / minutes_per_day)}T${pad2(tod / 60)}${pad2(tod % 60)}00Z"
}

fmt_hhmm : U64 -> Str
fmt_hhmm = |tod| "${pad2(tod / 60)}:${pad2(tod % 60)}"

fmt_month : U64 -> Str
fmt_month = |month| "${pad4(month / 12)}-${pad2(month % 12 + 1)}"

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

valid_ymd : U64, U64, U64 -> Bool
valid_ymd = |year, month, day| year >= 1 and month >= 1 and month <= 12 and day >= 1 and day <= days_in_month(year, month)

## `YYYY-MM-DD` as a day number.
parse_dash_date : Str -> { ok : Bool, value : U64 }
parse_dash_date = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 10 or byte_at(bytes, 4) != 45 or byte_at(bytes, 7) != 45 {
        { ok: Bool.False, value: 0 }
    } else {
        ymd(digits(bytes, 0, 4), digits(bytes, 5, 2), digits(bytes, 8, 2))
    }
}

## `YYYYMMDD` (the first eight bytes of an iCalendar date or date-time).
parse_compact_date : List(U8) -> { ok : Bool, value : U64 }
parse_compact_date = |bytes| ymd(digits(bytes, 0, 4), digits(bytes, 4, 2), digits(bytes, 6, 2))

ymd : { ok : Bool, value : U64 }, { ok : Bool, value : U64 }, { ok : Bool, value : U64 } -> { ok : Bool, value : U64 }
ymd = |y, m, d| {
    if y.ok and m.ok and d.ok and valid_ymd(y.value, m.value, d.value) {
        { ok: Bool.True, value: day_number(y.value, m.value, d.value) }
    } else {
        { ok: Bool.False, value: 0 }
    }
}

parse_hhmm : Str -> { ok : Bool, value : U64 }
parse_hhmm = |text| {
    bytes = Str.to_utf8(text)
    hour = digits(bytes, 0, 2)
    minute = digits(bytes, 3, 2)
    if List.len(bytes) == 5 and byte_at(bytes, 2) == 58 and hour.ok and minute.ok and hour.value < 24 and minute.value < 60 {
        { ok: Bool.True, value: hour.value * 60 + minute.value }
    } else {
        { ok: Bool.False, value: 0 }
    }
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 12 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
    }
}

insert_sorted_unique : List(U64), U64 -> List(U64)
insert_sorted_unique = |list, value| {
    if List.any(list, |x| x == value) {
        list
    } else {
        before = List.keep_if(list, |x| x < value)
        List.concat(List.append(before, value), List.drop_first(list, List.len(before)))
    }
}

max_u64 : U64, U64 -> U64
max_u64 = |a, b| if a > b { a } else { b }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

join_from : List(Str), U64 -> Str
join_from = |args, idx| Str.join_with(List.drop_first(args, idx), " ")

first_word_upper : List(U8) -> Str
first_word_upper = |bytes| {
    trimmed = trim_bytes(bytes)
    end = find_blank(trimmed, 0, List.len(trimmed))
    bytes_to_str(upper_bytes(List.sublist(trimmed, { start: 0, len: end })))
}

## The text after the `ICS` word and its one delimiter, with only a trailing
## line break removed, so a folded continuation keeps its leading space.
ics_payload : List(U8) -> List(U8)
ics_payload = |bytes| {
    len = List.len(bytes)
    start = trim_start(bytes, 0, len)
    word_end = find_blank(bytes, start, len)
    end = trim_newlines(bytes, len, word_end)
    if word_end >= end { [] } else { List.sublist(bytes, { start: word_end + 1, len: end - word_end - 1 }) }
}

trim_newlines : List(U8), U64, U64 -> U64
trim_newlines = |bytes, end, floor| {
    if end > floor and (byte_at(bytes, end - 1) == 10 or byte_at(bytes, end - 1) == 13) { trim_newlines(bytes, end - 1, floor) } else { end }
}

## Everything after the first word, with its line breaks kept.
after_first_word : List(U8) -> List(U8)
after_first_word = |bytes| {
    trimmed = trim_bytes(bytes)
    len = List.len(trimmed)
    end = find_blank(trimmed, 0, len)
    if end >= len { [] } else { List.sublist(trimmed, { start: end + 1, len: len - end - 1 }) }
}

find_byte : List(U8), U8, U64, U64 -> U64
find_byte = |bytes, needle, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == needle { idx } else { find_byte(bytes, needle, idx + 1, len) }

find_blank : List(U8), U64, U64 -> U64
find_blank = |bytes, idx, len|
    if idx >= len { len } else if is_blank(byte_at(bytes, idx)) { idx } else { find_blank(bytes, idx + 1, len) }

## Trim spaces, tabs, CR and LF from both ends.
trim_bytes : List(U8) -> List(U8)
trim_bytes = |bytes| {
    len = List.len(bytes)
    start = trim_start(bytes, 0, len)
    end = trim_end(bytes, len, start)
    List.sublist(bytes, { start: start, len: end - start })
}

is_blank : U8 -> Bool
is_blank = |b| b == 32 or b == 9 or b == 10 or b == 13

trim_start : List(U8), U64, U64 -> U64
trim_start = |bytes, idx, len| if idx < len and is_blank(byte_at(bytes, idx)) { trim_start(bytes, idx + 1, len) } else { idx }

trim_end : List(U8), U64, U64 -> U64
trim_end = |bytes, end, floor| if end > floor and is_blank(byte_at(bytes, end - 1)) { trim_end(bytes, end - 1, floor) } else { end }

split_bytes : List(U8), U8 -> List(List(U8))
split_bytes = |bytes, sep| {
    parts = List.fold(bytes, { done: [], current: [] }, |acc, b| {
        if b == sep { { done: List.append(acc.done, acc.current), current: [] } } else { { ..acc, current: List.append(acc.current, b) } }
    })
    List.append(parts.done, parts.current)
}

split_once : List(U8), U8 -> { left : List(U8), right : List(U8) }
split_once = |bytes, sep| {
    len = List.len(bytes)
    pos = find_byte(bytes, sep, 0, len)
    if pos >= len {
        { left: bytes, right: [] }
    } else {
        { left: List.sublist(bytes, { start: 0, len: pos }), right: List.sublist(bytes, { start: pos + 1, len: len - pos - 1 }) }
    }
}

upper_bytes : List(U8) -> List(U8)
upper_bytes = |bytes| List.map(bytes, |b| if b >= 97 and b <= 122 { b - 32 } else { b })

upper_str : Str -> Str
upper_str = |text| bytes_to_str(upper_bytes(Str.to_utf8(text)))

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_bool_or : RocJson, Str, Bool -> Bool
json_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_wide_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

## Like `parse_u64_or`, for stored numbers such as Unix milliseconds: up to
## 18 digits, which stays below U64 overflow.
parse_wide_or : Str, U64 -> U64
parse_wide_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 18 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
    }
}

# --- Tests -----------------------------------------------------------------

sample_ics : Str
sample_ics =
    "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:VEVENT\r\nUID:standup@example.com\r\nDTSTART:20261201T090000Z\r\nDURATION:PT15M\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH;COUNT=6\r\nEXDATE:20261208T090000Z\r\nSUMMARY:Standup\\, team A\r\nBEGIN:VALARM\r\nTRIGGER:-PT5M\r\nACTION:DISPLAY\r\nDESCRIPTION:not the event\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:rent@example.com\r\nDTSTART;VALUE=DATE:20260131\r\nRRULE:FREQ=MONTHLY\r\nSUMMARY:Rent\r\n  due\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:berlin@example.com\r\nDTSTART;TZID=Europe/Berlin:20261210T100000\r\nDTEND;TZID=Europe/Berlin:20261210T110000\r\nSUMMARY:Berlin call\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"

imported_sample : Model
imported_sample = update(init(0), 1, "import ${sample_ics}")

day_starts : Model, Str, U64, U64 -> List(Str)
day_starts = |model, uid, from, to| match List.find_first(model.events, |e| e.uid == uid) {
    Ok(e) => List.map(occurrences(e, from * minutes_per_day, to * minutes_per_day), |m| fmt_date(m / minutes_per_day))
    Err(_) => []
}

# Calendar arithmetic: known weekdays, leap rules, and a round trip.
expect weekday(day_number(1970, 1, 1)) == 3
expect weekday(day_number(2026, 12, 1)) == 1
expect weekday(day_number(2026, 12, 24)) == 3
expect days_in_month(2024, 2) == 29 and days_in_month(2100, 2) == 28 and days_in_month(2000, 2) == 29
expect fmt_date(day_number(2026, 12, 24)) == "2026-12-24" and fmt_date(day_number(2000, 2, 29)) == "2000-02-29"
expect day_number(1970, 1, 1) == 719468

# Import: a VALARM's properties stay out, a folded line unfolds, a TZID
# event is skipped with its reason, and escapes are read.
expect imported_sample.last_msg == "IMPORTED added=2 replaced=0 skipped=1 reasons=tzid:Europe/Berlin"
expect List.map(imported_sample.events, |e| e.summary) == ["Standup, team A", "Rent due"]

# Weekly BYDAY with COUNT: the EXDATE removes Dec 8 but still counts.
expect day_starts(imported_sample, "standup@example.com", day_number(2026, 11, 1), day_number(2027, 2, 1)) == ["2026-12-01", "2026-12-03", "2026-12-10", "2026-12-15", "2026-12-17"]

# Monthly on the 31st skips the months without one.
expect day_starts(imported_sample, "rent@example.com", day_number(2026, 1, 1), day_number(2027, 1, 1)) == ["2026-01-31", "2026-03-31", "2026-05-31", "2026-07-31", "2026-08-31", "2026-10-31", "2026-12-31"]

# The month view counts both events' December instances.
expect List.len(month_occurrences(imported_sample.events, 2026 * 12 + 11)) == 6

# Export: the recurrence, the exception and the escapes survive, every line
# ends in CRLF, and importing the export gives the same export.
expect {
    text = export_ics(imported_sample.events)
    again = update(init(0), 1, "import ${text}")
    Str.contains(text, "RRULE:FREQ=WEEKLY;BYDAY=TU,TH;COUNT=6\r\n")
    and Str.contains(text, "EXDATE:20261208T090000Z\r\n")
    and Str.contains(text, "SUMMARY:Standup\\, team A\r\n")
    and Str.contains(text, "DTSTART;VALUE=DATE:20260131\r\n")
    and Str.ends_with(text, "END:VCALENDAR\r\n")
    and export_ics(again.events) == text
    and again.last_msg == "IMPORTED added=2 replaced=0 skipped=0"
}

# Importing the same UID again replaces the event rather than adding one.
expect {
    twice = update(imported_sample, 1, "import ${sample_ics}")
    twice.last_msg == "IMPORTED added=0 replaced=2 skipped=1 reasons=tzid:Europe/Berlin" and List.len(twice.events) == 2
}

# Commands: a yearly event on February 29 appears only in leap years.
expect {
    m1 = update(init(0), 1, "allday 2024-02-29 1 Leap party")
    m2 = update(m1, 1, "repeat ev1 yearly")
    day_starts(m2, "ev1", day_number(2024, 1, 1), day_number(2033, 1, 1)) == ["2024-02-29", "2028-02-29", "2032-02-29"]
    and m2.last_msg == "REPEAT ev1 FREQ=YEARLY"
}

# Commands: daily with a count, an interval, and a skipped day.
expect {
    m1 = update(init(0), 1, "add 2026-12-07 09:30 15 Standup")
    m2 = update(m1, 1, "repeat ev1 daily every 2 count 4")
    m3 = update(m2, 1, "skip ev1 2026-12-09")
    day_starts(m3, "ev1", day_number(2026, 12, 1), day_number(2027, 1, 1)) == ["2026-12-07", "2026-12-11", "2026-12-13"]
    and Str.contains(export_ics(m3.events), "RRULE:FREQ=DAILY;INTERVAL=2;COUNT=4\r\nEXDATE:20261209T093000Z\r\n")
}

# Commands: weekly on two days until a date (inclusive).
expect {
    m1 = update(init(0), 1, "add 2026-12-01 18:00 60 Climbing")
    m2 = update(m1, 1, "repeat ev1 weekly on TU,FR until 2026-12-11")
    day_starts(m2, "ev1", day_number(2026, 12, 1), day_number(2027, 1, 1)) == ["2026-12-01", "2026-12-04", "2026-12-08", "2026-12-11"]
}

# Rules this slice does not expand are refused by name, not guessed.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART:20261201T090000Z\nRRULE:FREQ=MONTHLY;BYDAY=2MO\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nDTSTART:20261201T090000Z\nRRULE:FREQ=MONTHLY;BYMONTHDAY=1,15\nEND:VEVENT\nBEGIN:VEVENT\nUID:c\nSUMMARY:no start\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    m.last_msg == "IMPORTED added=0 replaced=0 skipped=3 reasons=rrule:BYDAY,rrule:BYMONTHDAY,no_dtstart"
}

# Folding: a long UTF-8 summary folds to lines of at most 75 octets without
# splitting a character, and unfolds back to the same summary.
expect {
    title = Str.join_with(List.repeat("Café crème ☕ planning", 8), " ")
    m1 = update(init(0), 1, "add 2026-12-02 10:00 30 ${title}")
    text = export_ics(m1.events)
    lines = Str.split_on(text, "\r\n")
    again = update(init(0), 1, "import ${text}")
    List.all(lines, |line| Str.count_utf8_bytes(line) <= 75)
    and List.map(again.events, |e| e.summary) == [title]
}

# Line mode: `ics` lines collect until END:VCALENDAR, then import.
expect {
    lines = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:x@example.com", "DTSTART:20261215T120000Z", "DTEND:20261215T130000Z", "SUMMARY:Lunch", "END:VEVENT", "END:VCALENDAR"]
    m = List.fold(lines, init(0), |acc, line| update(acc, 1, "ics ${line}"))
    m.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and List.is_empty(m.pending)
    and List.map(m.events, |e| e.duration) == [60]
}

# Line mode keeps a folded continuation's leading space, reads an escaped
# UID, and skips a RECURRENCE-ID override instead of replacing its master.
expect {
    lines = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:a\\,b", "DTSTART:20261215T120000Z", "SUMMARY:Lunch with", "  team", "END:VEVENT", "BEGIN:VEVENT", "UID:a\\,b", "RECURRENCE-ID:20261215T120000Z", "DTSTART:20261215T140000Z", "SUMMARY:Moved", "END:VEVENT", "END:VCALENDAR"]
    m = List.fold(lines, init(0), |acc, line| update(acc, 1, "ics ${line}"))
    m.last_msg == "IMPORTED added=1 replaced=0 skipped=1 reasons=recurrence_id"
    and List.map(m.events, |e| e.uid) == ["a,b"]
    and List.map(m.events, |e| e.summary) == ["Lunch with team"]
}

# A generated UID never takes one an imported event already uses.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:ev1\nDTSTART:20261201T090000Z\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART:20261202T090000Z\nEND:VEVENT\nEND:VCALENDAR"
    m1 = update(init(0), 1, "import ${ics}")
    m2 = update(m1, 1, "add 2026-12-03 10:00 30 Next")
    List.map(m2.events, |e| e.uid) == ["ev1", "ev2", "ev3"]
}

# COUNT and UNTIL together are refused on the command as on import.
expect {
    m1 = update(init(0), 1, "add 2026-12-07 09:30 15 Standup")
    update(m1, 1, "repeat ev1 daily count 3 until 2026-12-31").last_msg == "ERROR: count_and_until"
}

# Oversized numbers are refused rather than overflowing.
expect !parse_duration(Str.to_utf8("PT99999999999999999999M")).ok
expect !parse_duration(Str.to_utf8("P99999999W99999999D")).ok
expect parse_u64_or("99999999999999999999", 7) == 7
expect parse_wide_or("1796774400000", 7) == 1796774400000 and parse_wide_or("9999999999999999999", 7) == 7
expect !digits(Str.to_utf8("123456789012345678901234"), 0, 24).ok

# A window far past DTSTART is reached without walking every period.
expect {
    m1 = update(init(0), 1, "add 2026-12-07 09:30 15 Standup")
    m2 = update(m1, 1, "repeat ev1 daily")
    m3 = update(update(init(0), 1, "add 2026-12-07 09:30 15 Review"), 1, "repeat ev1 weekly every 2")
    day_starts(m2, "ev1", day_number(2400, 1, 1), day_number(2400, 1, 4)) == ["2400-01-01", "2400-01-02", "2400-01-03"]
    and day_starts(m3, "ev1", day_number(2400, 1, 1), day_number(2400, 2, 1)) == ["2400-01-03", "2400-01-17", "2400-01-31"]
}

# The export in the stdio view keeps a folded line's trailing space.
expect {
    title = Str.concat(Str.join_with(List.repeat("a", 66), ""), " bbbbbbbbbbbbbbbbbbbb")
    m = update(update(init(0), 1, "add 2026-12-02 10:00 30 ${title}"), 1, "export")
    Str.contains(stdio_view(m), "SUMMARY:${Str.join_with(List.repeat("a", 66), "")} \n")
}

# Navigation, agenda and errors.
expect {
    m1 = update(imported_sample, 1, "month 2026-02")
    m2 = update(m1, 1, "next")
    m3 = update(m2, 1, "agenda 2026-12-01 10")
    m1.last_msg == "MONTH 2026-02 occurrences=0"
    and m2.last_msg == "MONTH 2026-03 occurrences=1"
    and m3.last_msg == "AGENDA 2026-12-01 days=10 occurrences=3"
    and update(init(0), 1, "add 2026-02-30 10:00 30 Nope").last_msg == "ERROR: invalid_date"
    and update(init(0), 1, "repeat ev9 daily").last_msg == "ERROR: unknown_event ev9"
}

# Views: semantic JSON, records carry the export, stdio has no escapes.
expect {
    v = view(imported_sample)
    r = records(imported_sample)
    s = stdio_view(update(imported_sample, 1, "export"))
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(r, "\"app_id\":\"cal-personal\"")
    and Str.contains(r, "\"month_occurrences\":6")
    and Str.contains(s, "BEGIN:VEVENT")
    and !Line.has_escape(s)
    and wants(update(init(0), 1, "add 2026-12-24 18:00 90 Dinner")) == "{}"
}

# Snapshot and restore round-trip; a malformed snapshot restores a fresh calendar.
expect {
    m1 = update(update(imported_sample, 1, "add 2026-12-24 18:00 90 Dinner"), 1, "ics BEGIN:VCALENDAR")
    s1 = snapshot(m1)
    back = restore(s1)
    snapshot(back) == s1
    and records(back) == records(m1)
    and view(back) == view(m1)
    and snapshot(restore("not json")) == snapshot(init(0))
}

# Alarms: a VALARM's relative TRIGGER becomes the event's alarm, and the
# export carries it back out unchanged.
expect List.map(imported_sample.events, |e| e.has_alarm) == [Bool.True, Bool.False]
expect List.map(imported_sample.events, |e| e.lead) == [5, 0]
expect {
    m1 = update(init(0), 1, "add 2026-12-10 09:00 30 Dentist")
    m2 = update(m1, 1, "alarm ev1 15")
    text = export_ics(m2.events)
    again = update(init(0), 1, "import ${text}")
    m2.last_msg == "ALARM ev1 15m before"
    and Str.contains(text, "SUMMARY:Dentist\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Dentist\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\n")
    and export_ics(again.events) == text
    and List.map(again.events, |e| e.lead) == [15]
}

# Triggers after the start, at a set time or relative to the end are left
# out, and the event still imports; the first usable VALARM wins.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART:20261201T090000Z\nBEGIN:VALARM\nTRIGGER:PT10M\nEND:VALARM\nBEGIN:VALARM\nTRIGGER;RELATED=END:-PT5M\nEND:VALARM\nBEGIN:VALARM\nTRIGGER;VALUE=DATE-TIME:20261201T080000Z\nEND:VALARM\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nDTSTART:20261201T090000Z\nBEGIN:VALARM\nTRIGGER:-P1D\nEND:VALARM\nBEGIN:VALARM\nTRIGGER:-PT5M\nEND:VALARM\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    m.last_msg == "IMPORTED added=2 replaced=0 skipped=0"
    and List.map(m.events, |e| e.has_alarm) == [Bool.False, Bool.True]
    and List.map(m.events, |e| e.lead) == [0, 1440]
}

# Alarm commands check their event and lead.
expect {
    m1 = update(init(0), 1, "add 2026-12-10 09:00 30 Dentist")
    update(m1, 1, "alarm ev9 15").last_msg == "ERROR: unknown_event ev9"
    and update(m1, 1, "alarm ev1 soon").last_msg == "ERROR: invalid_minutes"
    and update(m1, 1, "alarm ev1 40321").last_msg == "ERROR: invalid_minutes"
    and update(update(m1, 1, "alarm ev1 0"), 1, "alarm ev1 off").last_msg == "ALARM_OFF ev1"
}

unix_ms : U64, U64, U64, U64 -> U64
unix_ms = |day, hour, minute, second| ((day * minutes_per_day + hour * 60 + minute - epoch_minute) * 60 + second) * 1000

now_result : Str, U64 -> Str
now_result = |id, ms| "{\"cap\":\"result\",\"id\":\"${id}\",\"ok\":true,\"value\":{\"now\":${U64.to_str(ms)}}}"

# Scheduling: an alarm asks for the time, the time schedules the next fire,
# a fire shows the alarm and schedules the next instance.
expect {
    m1 = update(update(init(0), 1, "add 2026-12-10 09:00 30 Standup"), 1, "repeat ev1 daily count 3")
    m2 = update(m1, 1, "alarm ev1 15")
    asked = wants(m2)
    m3 = update(m2, 0, now_result("r0", unix_ms(day_number(2026, 12, 9), 12, 0, 30)))
    first = unix_ms(day_number(2026, 12, 10), 8, 45, 0)
    second = unix_ms(day_number(2026, 12, 10) + 1, 8, 45, 0)
    m4 = update(m3, 0, "{\"cap\":\"result\",\"id\":\"r1\",\"ok\":true,\"value\":{\"id\":\"alarm-1\",\"fires_at\":${U64.to_str(first)}}}")
    m5 = update(m4, 0, "{\"cap\":\"schedule\",\"event\":\"fired\",\"id\":\"alarm-1\"}")
    asked == "{\"v\":1,\"subscribe\":[],\"requests\":[{\"id\":\"r0\",\"cap\":\"time.now\"}]}"
    and wants(m3) == "{\"v\":1,\"subscribe\":[],\"requests\":[{\"id\":\"r1\",\"cap\":\"schedule.at\",\"args\":{\"id\":\"alarm-1\",\"at\":${U64.to_str(first)}}}]}"
    and wants(m4) == "{}"
    and m5.last_msg == "ALARM ev1 Standup at 2026-12-10 09:00"
    and m5.fired == 1
    and List.map(m5.scheduled, |a| a.at) == [second]
    and List.map(m5.scheduled, |a| a.sid) == ["alarm-2"]
}

# A fire already past is not scheduled again, and the last instance leaves
# nothing to schedule.
expect {
    m1 = update(update(init(0), 1, "add 2026-12-10 09:00 30 Once"), 1, "alarm ev1 15")
    m2 = update(m1, 0, now_result("r0", unix_ms(day_number(2026, 12, 10), 8, 50, 0)))
    m2.has_now and List.is_empty(m2.scheduled) and wants(m2) == "{}"
}

# Turning an alarm off asks for the time again and then cancels its fire; a
# refused schedule.at is dropped and counted.
expect {
    m1 = update(update(init(0), 1, "add 2026-12-10 09:00 30 Dentist"), 1, "alarm ev1 15")
    m2 = update(m1, 0, now_result("r0", unix_ms(day_number(2026, 12, 9), 0, 0, 0)))
    m3 = update(m2, 1, "alarm ev1 off")
    m4 = update(m3, 0, now_result("r2", unix_ms(day_number(2026, 12, 9), 0, 1, 0)))
    refused = update(m2, 0, "{\"cap\":\"result\",\"id\":\"r1\",\"ok\":false,\"error\":\"bad_args\"}")
    Str.contains(wants(m3), "\"cap\":\"time.now\"")
    and Str.contains(wants(m4), "{\"id\":\"r3\",\"cap\":\"schedule.cancel\",\"args\":{\"id\":\"alarm-1\"}}")
    and List.is_empty(m4.scheduled)
    and List.is_empty(refused.scheduled)
    and refused.refused == 1
}

# A fire for a schedule the app does not hold, or a stray result, is ignored.
expect {
    m1 = update(update(init(0), 1, "add 2026-12-10 09:00 30 Dentist"), 1, "alarm ev1 15")
    snapshot(update(m1, 0, "{\"cap\":\"schedule\",\"event\":\"fired\",\"id\":\"alarm-9\"}")) == snapshot(m1)
    and snapshot(update(m1, 0, now_result("r7", 5))) == snapshot(m1)
    and snapshot(update(m1, 0, "{not json")) == snapshot(m1)
}

# Snapshot and restore keep the pending requests and the scheduled alarms.
expect {
    m1 = update(update(init(0), 1, "add 2026-12-10 09:00 30 Dentist"), 1, "alarm ev1 15")
    m2 = update(m1, 0, now_result("r0", unix_ms(day_number(2026, 12, 9), 0, 0, 0)))
    back = restore(snapshot(m2))
    snapshot(back) == snapshot(m2)
    and wants(back) == wants(m2)
    and List.map(back.scheduled, |a| a.sid) == ["alarm-1"]
}
