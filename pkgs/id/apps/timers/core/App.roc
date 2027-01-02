import primitives.Primitives
import productivity_api.ProductivityApi
import lib.RocNum
import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocCap
import lib.RocText
import primitives.OptionalCap

## timers: named countdown timers and a Pomodoro cycle that keep ringing while
## the app is closed (#21554).
##
## Every running timer is one host `schedule.at` fire at the moment it ends,
## so the host wakes the app to ring it even when nobody has it open. Starting,
## pausing, resuming and skipping need the current time, so those commands
## wait in a short queue while the app asks the host for `time.now`; the
## answer applies them in order. A host without a clock can be driven with
## `now <unix ms>` instead, which is how the stdio build and the tests run.
##
## - `manual <unix ms>` starts a local clock with no host alarms. Use
##   `now` to advance it and `host` to leave it when idle.
## - `start <name> <duration>` counts down, `pause`, `resume` and `cancel`
##   take a name, and `clear` drops the timers that have rung.
## - `pomodoro [work short long every]` runs work and break phases in
##   minutes (25, 5, 15 and a long break after every 4th work phase by
##   default). Each phase rings and the next starts where it ended, so a
##   cycle keeps going while the app is closed. `skip` moves to the next
##   phase at once.
## - A fire for a timer that was paused, cancelled or changed is ignored, and
##   a timer found already past its end when the time arrives rings then. A
##   Pomodoro phase found past its end restarts the next phase from now
##   rather than ringing every phase that was missed.
## - At most 16 timers, each up to 7 days, inside the host's 30 day horizon.

Timer : {
    name : Str,
    pomo : Bool,
    phase : Str,
    round : U64,
    work : U64,
    short : U64,
    long : U64,
    every : U64,
    length : U64,
    state : Str,
    ends_at : U64,
    remaining : U64,
}

## One fire the host holds: schedule `sid`, asked for by request `req`, for
## timer `name` ending at `at` (Unix ms).
Sched : { sid : Str, req : Str, name : Str, at : U64 }

Model : {
    timers : List(Timer),
    scheduled : List(Sched),
    cap : RocCap,
    manual : Bool,
    has_now : Bool,
    now_ms : U64,
    next_sid : U64,
    awaiting : List(Str),
    rings : List(Str),
    fired : U64,
    refused : U64,
    steps : U64,
    last_msg : Str,
    refused_caps : List(Str),
}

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

max_timers : U64
max_timers = 16

max_awaiting : U64
max_awaiting = 16

max_rings : U64
max_rings = 8

max_name_bytes : U64
max_name_bytes = 24

ms_per_second : U64
ms_per_second = 1000

ms_per_minute : U64
ms_per_minute = 60000

## Seven days: well inside the host's 30 day schedule horizon.
max_duration_ms : U64
max_duration_ms = 7 * 24 * 60 * ms_per_minute

pomodoro_name : Str
pomodoro_name = "pomodoro"

init : U64 -> Model
init = |_seed| {
    timers: [],
    scheduled: [],
    cap: RocCap.empty,
    manual: Bool.False,
    has_now: Bool.False,
    now_ms: 0,
    next_sid: 1,
    awaiting: [],
    rings: [],
    fired: 0,
    refused: 0,
    steps: 0,
    last_msg: "READY timers",
    refused_caps: [],
}

## The outstanding `time.now`, `schedule.at` and `schedule.cancel` requests.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model| {
    requests = RocCap.requests(model.cap)
    if List.is_empty(requests) {
        "{}"
    } else {
        RocJson.encode_or(RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "subscribe", value: RocJson.Array([]) },
            { key: "requests", value: RocJson.Array(requests) },
        ]), "{}")
    }
}

# --- Command dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cap_res = OptionalCap.handle_cap_event(model.refused_caps, raw_ev)
    m_cap = { ..model, refused_caps: cap_res.refused_caps }
    trimmed = trim_bytes(Str.to_utf8(raw_ev))
    if RocText.byte_at(trimmed, 0) == 123 {
        handled_host = handle_host_event(m_cap, raw_ev)
        if cap_res.handled {
            req_cap = match RocJson.decode(raw_ev) {
                Ok(ev_doc) => RocCap.answered(model.cap, RocJson.get_string_or(ev_doc, "id", ""))
                Err(_) => ""
            }
            refused_all = OptionalCap.record_refusal(handled_host.refused_caps, req_cap)
            next_msg = if handled_host.last_msg == model.last_msg { cap_res.notice } else { handled_host.last_msg }
            { ..handled_host, refused_caps: refused_all, last_msg: next_msg }
        } else {
            handled_host
        }
    } else {
        cmd = Line.parse_line(raw_ev)
        if cmd.command == "" {
            model
        } else if List.any(["start", "pause", "resume", "pomodoro", "skip"], |c| c == cmd.command) {
            queue_timed(model, cmd.command, cmd.args)
        } else {
            next = match cmd.command {
                "cancel" => reschedule(handle_cancel(model, arg(cmd.args, 0)))
                "clear" => handle_clear(model)
                "now" => handle_clock(model, arg(cmd.args, 0))
                "manual" => switch_clock(model, Bool.True, cmd.args)
                "host" => switch_clock(model, Bool.False, cmd.args)
                "help" => { ..model, last_msg: help_text }
                "quit" => { ..model, last_msg: "BYE timers" }
                _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
            }
            done(next)
        }
    }
}

help_text : Str
help_text = "COMMANDS: start <name> <duration like 25m, 90s, 1h30m or minutes> | pause <name> | resume <name> | cancel <name> | clear | pomodoro [work short long every] | skip | manual <unix ms> | now <unix ms> | host | quit"

done : Model -> Model
done = |model| { ..model, steps: model.steps + 1 }

## Check timed commands before applying them at the manual clock or
## queuing them until the host supplies the time.
queue_timed : Model, Str, List(Str) -> Model
queue_timed = |model, command, args| {
    problem = check_timed(command, args)
    if problem != "" {
        done({ ..model, last_msg: "ERROR: ${problem}" })
    } else if List.len(model.awaiting) >= max_awaiting {
        done({ ..model, last_msg: "ERROR: busy" })
    } else {
        line = Str.join_with(List.prepend(args, command), " ")
        if model.manual {
            done(settle(apply_timed(model, line)))
        } else {
            done(want_now({ ..model, awaiting: List.append(model.awaiting, line), last_msg: "WAITING ${line}" }))
        }
    }
}

## The syntax problem with a timed command, or `""`.
check_timed : Str, List(Str) -> Str
check_timed = |command, args| {
    name = arg(args, 0)
    if command == "start" {
        if !valid_name(name) {
            "invalid_name"
        } else if name == pomodoro_name {
            "reserved_name"
        } else {
            dur = parse_duration(arg(args, 1))
            if !dur.ok {
                "invalid_duration"
            } else if dur.ms > max_duration_ms {
                "too_long"
            } else {
                ""
            }
        }
    } else if command == "pause" or command == "resume" {
        if valid_name(name) { "" } else { "invalid_name" }
    } else if command == "pomodoro" {
        if pomodoro_settings(args).ok { "" } else { "invalid_pomodoro" }
    } else {
        ""
    }
}

## Ask the host for the time, once at a time.
want_now : Model -> Model
want_now = |model| {
    waiting = List.any(RocCap.requests(model.cap), |doc| RocCap.string_field(doc, "cap") == "time.now")
    if waiting {
        model
    } else {
        issued = RocCap.issue(model.cap, "time.now")
        { ..model, cap: RocCap.attach(issued.session, issued.id, RocCap.now_request(issued.id)) }
    }
}

## Change clock sources only between sessions. Never abandon a pending
## result, carry a deadline across clocks or reuse a request or fire id.
switch_clock : Model, Bool, List(Str) -> Model
switch_clock = |model, manual, args| {
    ms = parse_wide_or(arg(args, 0), 0)
    busy = !List.is_empty(model.timers) or !List.is_empty(model.awaiting)
        or !List.is_empty(model.scheduled) or !List.is_empty(RocCap.requests(model.cap))
    if manual and (List.len(args) != 1 or ms == 0) {
        { ..model, last_msg: "ERROR: manual <unix ms>" }
    } else if !manual and !List.is_empty(args) {
        { ..model, last_msg: "ERROR: host takes no arguments" }
    } else if manual == model.manual {
        { ..model, last_msg: if manual { "ERROR: already manual (use now <unix ms>)" } else { "ERROR: already host" } }
    } else if busy {
        { ..model, last_msg: "ERROR: clock busy (cancel or clear timers and finish pending requests)" }
    } else {
        {
            ..model,
            manual: manual,
            has_now: manual,
            now_ms: ms,
            last_msg: if manual { "MANUAL clock (use now <unix ms>, no host alarms)" } else { "HOST clock" },
        }
    }
}

## `now <unix ms>`: set the clock by hand, as a `time.now` answer would.
handle_clock : Model, Str -> Model
handle_clock = |model, text| {
    ms = parse_wide_or(text, 0)
    if ms == 0 {
        { ..model, last_msg: "ERROR: invalid_time" }
    } else if model.has_now and ms < model.now_ms {
        { ..model, last_msg: "ERROR: clock_backwards" }
    } else {
        with_time(model, ms)
    }
}

## The time is known: apply the waiting commands, ring what has ended, and
## bring the host's fires in line.
with_time : Model, U64 -> Model
with_time = |model, ms| {
    now = RocNum.max_u64(ms, model.now_ms)
    timed = { ..model, has_now: Bool.True, now_ms: now, last_msg: if List.is_empty(model.awaiting) { "TIME ${fmt_utc(now)}" } else { model.last_msg } }
    applied = List.fold(model.awaiting, { ..timed, awaiting: [] }, |acc, line| apply_timed(acc, line))
    reschedule(settle(applied))
}

## Apply one held command at `model.now_ms`.
apply_timed : Model, Str -> Model
apply_timed = |model, line| {
    cmd = Line.parse_line(line)
    name = arg(cmd.args, 0)
    match cmd.command {
        "start" => handle_start(model, name, parse_duration(arg(cmd.args, 1)).ms)
        "pause" => handle_pause(model, name)
        "resume" => handle_resume(model, name)
        "pomodoro" => handle_pomodoro(model, pomodoro_settings(cmd.args))
        "skip" => handle_skip(model)
        _ => model
    }
}

blank_timer : Timer
blank_timer = {
    name: "",
    pomo: Bool.False,
    phase: "",
    round: 0,
    work: 0,
    short: 0,
    long: 0,
    every: 0,
    length: 0,
    state: "done",
    ends_at: 0,
    remaining: 0,
}

handle_start : Model, Str, U64 -> Model
handle_start = |model, name, ms| {
    existing = List.find_first(model.timers, |t| t.name == name)
    live = match existing {
        Ok(t) => t.state != "done"
        Err(_) => Bool.False
    }
    others = List.keep_if(model.timers, |t| t.name != name)
    if live {
        { ..model, last_msg: "ERROR: timer_exists ${name}" }
    } else if List.len(others) >= max_timers {
        { ..model, last_msg: "ERROR: too_many_timers" }
    } else {
        timer = { ..blank_timer, name: name, length: ms, state: "running", ends_at: model.now_ms + ms }
        { ..model, timers: List.append(others, timer), last_msg: "STARTED ${name} ${fmt_clock(ms)} ends ${fmt_utc(timer.ends_at)}" }
    }
}

handle_pause : Model, Str -> Model
handle_pause = |model, name| match List.find_first(model.timers, |t| t.name == name) {
    Err(_) => { ..model, last_msg: "ERROR: unknown_timer ${name}" }
    Ok(t) =>
        if t.state != "running" {
            { ..model, last_msg: "ERROR: not_running ${name}" }
        } else if !t.pomo and t.ends_at <= model.now_ms {
            # Keep elapsed countdowns running for with_time's final settle.
            # Commands still apply FIFO; Pomodoro pause semantics stay intact.
            model
        } else {
            left = RocNum.sub_floor(t.ends_at, model.now_ms)
            paused = { ..t, state: "paused", remaining: left, ends_at: 0 }
            { ..model, timers: replace_timer(model.timers, paused), last_msg: "PAUSED ${name} ${fmt_clock(left)} left" }
        }
}

handle_resume : Model, Str -> Model
handle_resume = |model, name| match List.find_first(model.timers, |t| t.name == name) {
    Err(_) => { ..model, last_msg: "ERROR: unknown_timer ${name}" }
    Ok(t) =>
        if t.state != "paused" {
            { ..model, last_msg: "ERROR: not_paused ${name}" }
        } else {
            resumed = { ..t, state: "running", ends_at: model.now_ms + t.remaining, remaining: 0 }
            { ..model, timers: replace_timer(model.timers, resumed), last_msg: "RESUMED ${name} ends ${fmt_utc(resumed.ends_at)}" }
        }
}

handle_cancel : Model, Str -> Model
handle_cancel = |model, name| {
    if List.any(model.timers, |t| t.name == name) {
        { ..model, timers: List.keep_if(model.timers, |t| t.name != name), last_msg: "CANCELLED ${Line.format_line(name)}" }
    } else {
        { ..model, last_msg: "ERROR: unknown_timer ${Line.format_line(name)}" }
    }
}

handle_clear : Model -> Model
handle_clear = |model| {
    rung = List.count_if(model.timers, |t| t.state == "done")
    { ..model, timers: List.keep_if(model.timers, |t| t.state != "done"), last_msg: "CLEARED ${U64.to_str(rung)}" }
}

## The Pomodoro minutes from `pomodoro [work short long every]`.
pomodoro_settings : List(Str) -> { ok : Bool, work : U64, short : U64, long : U64, every : U64 }
pomodoro_settings = |args| {
    count = List.len(args)
    pick = |idx, fallback| if idx < count { RocText.digits_u64_or(arg(args, idx), 12, 0) } else { fallback }
    work = pick(0, 25)
    short = pick(1, 5)
    long = pick(2, 15)
    every = pick(3, 4)
    ok = count <= 4 and in_range(work, 1, 240) and in_range(short, 1, 240) and in_range(long, 1, 240) and in_range(every, 1, 12)
    { ok: ok, work: work, short: short, long: long, every: every }
}

in_range : U64, U64, U64 -> Bool
in_range = |n, lo, hi| n >= lo and n <= hi

## Start (or restart) the cycle on its first work phase.
handle_pomodoro : Model, { ok : Bool, work : U64, short : U64, long : U64, every : U64 } -> Model
handle_pomodoro = |model, s| {
    others = List.keep_if(model.timers, |t| t.name != pomodoro_name)
    if List.len(others) >= max_timers {
        { ..model, last_msg: "ERROR: too_many_timers" }
    } else {
        length = s.work * ms_per_minute
        timer = {
            ..blank_timer,
            name: pomodoro_name,
            pomo: Bool.True,
            phase: "work",
            round: 1,
            work: s.work,
            short: s.short,
            long: s.long,
            every: s.every,
            length: length,
            state: "running",
            ends_at: model.now_ms + length,
        }
        { ..model, timers: List.append(others, timer), last_msg: "POMODORO work 1 ${fmt_clock(length)} ends ${fmt_utc(timer.ends_at)}" }
    }
}

## `skip`: end the current phase now without ringing.
handle_skip : Model -> Model
handle_skip = |model| match List.find_first(model.timers, |t| t.name == pomodoro_name) {
    Err(_) => { ..model, last_msg: "ERROR: no_pomodoro" }
    Ok(t) =>
        if t.state != "running" {
            { ..model, last_msg: "ERROR: not_running pomodoro" }
        } else {
            next = next_phase(t, model.now_ms)
            { ..model, timers: replace_timer(model.timers, next), last_msg: "SKIPPED to ${phase_label(next)} ends ${fmt_utc(next.ends_at)}" }
        }
}

## The phase after `t`'s, starting at `base`.
next_phase : Timer, U64 -> Timer
next_phase = |t, base| {
    if t.phase == "work" {
        is_long = t.every > 0 and t.round % t.every == 0
        phase = if is_long { "long" } else { "short" }
        length = (if is_long { t.long } else { t.short }) * ms_per_minute
        { ..t, phase: phase, length: length, ends_at: base + length }
    } else {
        length = t.work * ms_per_minute
        { ..t, phase: "work", round: t.round + 1, length: length, ends_at: base + length }
    }
}

phase_label : Timer -> Str
phase_label = |t| if t.phase == "work" { "work ${U64.to_str(t.round)}" } else if t.phase == "long" { "long break" } else { "short break" }

replace_timer : List(Timer), Timer -> List(Timer)
replace_timer = |timers, timer| List.map(timers, |t| if t.name == timer.name { timer } else { t })

# --- Ringing and the host's fires ------------------------------------------

## Ring `t`, which ended at `t.ends_at`. A plain timer is done; a Pomodoro
## phase hands over to the next, which starts at `base`.
ring : Model, Timer, U64 -> Model
ring = |model, t, base| {
    message = if t.pomo {
        next = next_phase(t, base)
        { msg: "RING pomodoro ${phase_label(t)} over, ${phase_label(next)} ends ${fmt_utc(next.ends_at)}", timer: next }
    } else {
        { msg: "RING ${t.name} ${fmt_clock(t.length)} at ${fmt_utc(t.ends_at)}", timer: { ..t, state: "done", remaining: 0 } }
    }
    {
        ..model,
        timers: replace_timer(model.timers, message.timer),
        rings: List.take_last(List.append(model.rings, message.msg), max_rings),
        fired: model.fired + 1,
        last_msg: message.msg,
    }
}

## Ring every running timer already past its end. A Pomodoro phase found
## late starts the next phase from now.
settle : Model -> Model
settle = |model| {
    due = List.keep_if(model.timers, |t| t.state == "running" and t.ends_at <= model.now_ms)
    List.fold(due, model, |acc, t| {
        base = if t.pomo and next_phase(t, t.ends_at).ends_at <= acc.now_ms { acc.now_ms } else { t.ends_at }
        ring(acc, t, base)
    })
}

## A host event: a capability result or a schedule fire.
handle_host_event : Model, Str -> Model
handle_host_event = |model, raw| match RocJson.decode(raw) {
    Err(_) => model
    Ok(event) => {
        cap = RocJson.get_string_or(event, "cap", "")
        if cap == "result" {
            id = RocJson.get_string_or(event, "id", "")
            answered = RocCap.answered(model.cap, id)
            ok = RocJson.get_bool_or(event, "ok", Bool.False)
            after = { ..model, cap: RocCap.done(model.cap, id) }
            if answered == "time.now" {
                now = match RocJson.get(event, "value") {
                    Ok(value) => RocJson.get_digits_u64_or(value, "now", 18, 0)
                    Err(_) => 0
                }
                if ok and now > 0 {
                    done(with_time(after, now))
                } else {
                    { ..after, last_msg: "ERROR: no_clock (use now <unix ms>)" }
                }
            } else if answered == "schedule.at" {
                if ok {
                    after
                } else {
                    { ..after, scheduled: List.keep_if(after.scheduled, |s| s.req != id), refused: after.refused + 1 }
                }
            } else if answered == "schedule.cancel" {
                after
            } else {
                model
            }
        } else if cap == "schedule" and RocJson.get_string_or(event, "event", "") == "fired" {
            sid = RocJson.get_string_or(event, "id", "")
            match List.find_first(model.scheduled, |s| s.sid == sid) {
                Err(_) => model
                Ok(s) => {
                    rest = { ..model, scheduled: List.keep_if(model.scheduled, |x| x.sid != sid) }
                    match List.find_first(model.timers, |t| t.name == s.name and t.state == "running" and t.ends_at == s.at) {
                        Err(_) => reschedule(rest)
                        Ok(t) => {
                            clocked = { ..rest, has_now: Bool.True, now_ms: RocNum.max_u64(rest.now_ms, s.at) }
                            done(reschedule(ring(clocked, t, t.ends_at)))
                        }
                    }
                }
            }
        } else {
            model
        }
    }
}

## Bring the host's fires in line with the running timers: cancel the ones no
## longer wanted, ask for the new ones, and leave the right ones alone.
reschedule : Model -> Model
reschedule = |model| if model.manual { model } else { schedule_running(model) }

schedule_running : Model -> Model
schedule_running = |model| {
    desired = List.map(List.keep_if(model.timers, |t| t.state == "running"), |t| { name: t.name, at: t.ends_at })
    same = |s, d| s.name == d.name and s.at == d.at
    keep = List.keep_if(model.scheduled, |s| List.any(desired, |d| same(s, d)))
    stale = List.keep_if(model.scheduled, |s| !List.any(desired, |d| same(s, d)))
    fresh = List.keep_if(desired, |d| !List.any(model.scheduled, |s| same(s, d)))
    cancelled = List.fold(stale, model.cap, |session, s| {
        issued = RocCap.issue(session, "schedule.cancel")
        RocCap.attach(issued.session, issued.id, RocCap.schedule_cancel_request(issued.id, s.sid))
    })
    List.fold(fresh, { ..model, cap: cancelled, scheduled: keep }, |acc, d| {
        sid = "timer-${U64.to_str(acc.next_sid)}"
        issued = RocCap.issue(acc.cap, "schedule.at")
        {
            ..acc,
            cap: RocCap.attach(issued.session, issued.id, RocCap.schedule_at_request(issued.id, sid, d.at)),
            next_sid: acc.next_sid + 1,
            scheduled: List.append(acc.scheduled, { sid: sid, req: issued.id, name: d.name, at: d.at }),
        }
    })
}

# --- Views -----------------------------------------------------------------

## Milliseconds left on `t` at the last known time.
left_ms : Model, Timer -> U64
left_ms = |model, t| {
    if t.state == "running" {
        RocNum.sub_floor(t.ends_at, model.now_ms)
    } else if t.state == "paused" {
        t.remaining
    } else {
        0
    }
}

timer_label : Timer -> Str
timer_label = |t| if t.pomo { "pomodoro (${phase_label(t)})" } else { t.name }

timer_line : Model, Timer -> Str
timer_line = |model, t| {
    ends = if t.state == "running" { " ends ${fmt_utc(t.ends_at)}" } else { "" }
    "${timer_label(t)} ${t.state} ${fmt_clock(left_ms(model, t))} of ${fmt_clock(t.length)}${ends}"
}

clock_text : Model -> Str
clock_text = |model| if model.manual { "manual ${fmt_utc(model.now_ms)}" } else if model.has_now { fmt_utc(model.now_ms) } else { "unknown" }

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    header = Ui.row(List.map(["Timer", "State", "Left", "Ends (UTC)"], Ui.header_cell))
    rows = List.map(model.timers, |t| {
        ends = if t.state == "running" { fmt_utc(t.ends_at) } else { "" }
        Ui.row([Ui.data_cell(timer_label(t)), Ui.data_cell(t.state), Ui.data_cell(fmt_clock(left_ms(model, t))), Ui.data_cell(ends)])
    })
    meters = List.map(List.keep_if(model.timers, |t| t.state != "done"), |t| {
        elapsed = RocNum.sub_floor(t.length, left_ms(model, t)) / ms_per_second
        Ui.meter(timer_label(t), elapsed.to_i64_wrap(), (t.length / ms_per_second).to_i64_wrap(), "s")
    })
    rings = List.fold(model.rings, [], |acc, r| List.prepend(acc, Ui.item_text(r)))
    root = Ui.document([
        Ui.page("Timers", [
            Ui.heading(1, "Timers"),
            Ui.alert("info", model.last_msg),
            Ui.table_with_caps("Timers ${U64.to_str(List.len(model.timers))} as of ${clock_text(model)}", Ui.default_table_caps, List.prepend(rows, header)),
            Ui.panel("Progress", meters),
            Ui.panel("Rang", [Ui.list("unordered", rings)]),
            Ui.status_bar_text(
                "timers",
                "now=${clock_text(model)} waiting=${U64.to_str(List.len(model.awaiting))} fires=${U64.to_str(List.len(model.scheduled))} vp=${U64.to_str(w)}x${U64.to_str(h)}",
            ),
        ]),
    ])
    Ui.render_json(Ui.doc("Timers", root, [
        Ui.action("pomodoro", "pomodoro", "Start a Pomodoro"),
        Ui.action("skip", "skip", "Skip to the next phase"),
        Ui.action("clear", "clear", "Clear rung timers"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = "TIMERS n=${U64.to_str(List.len(model.timers))} now=${clock_text(model)} waiting=${U64.to_str(List.len(model.awaiting))}"
    lines = List.map(model.timers, |t| "  ${timer_line(model, t)}")
    Line.format_lines(List.concat(List.prepend(lines, header), [model.last_msg]))
}

# --- Records, snapshot, restore --------------------------------------------

records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("timers") },
    { key: "timers", value: RocJson.Array(List.map(model.timers, timer_json)) },
    { key: "running", value: num(List.count_if(model.timers, |t| t.state == "running")) },
    { key: "waiting", value: num(List.len(model.awaiting)) },
    { key: "fires_scheduled", value: num(List.len(model.scheduled)) },
    { key: "rang", value: num(model.fired) },
    { key: "refused", value: num(model.refused) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

timer_json : Timer -> RocJson
timer_json = |t| RocJson.Object([
    { key: "name", value: RocJson.String(t.name) },
    { key: "uri", value: RocJson.String(item_uri(t.name)) },
    { key: "pomo", value: RocJson.Bool(t.pomo) },
    { key: "phase", value: RocJson.String(t.phase) },
    { key: "round", value: num(t.round) },
    { key: "work", value: num(t.work) },
    { key: "short", value: num(t.short) },
    { key: "long", value: num(t.long) },
    { key: "every", value: num(t.every) },
    { key: "length", value: num(t.length) },
    { key: "state", value: RocJson.String(t.state) },
    { key: "ends_at", value: num(t.ends_at) },
    { key: "remaining", value: num(t.remaining) },
])

## A timer from a snapshot, kept only when it is one the app could have made.
timer_from_json : RocJson -> List(Timer)
timer_from_json = |doc| {
    name = RocJson.get_string_or(doc, "name", "")
    pomo = RocJson.get_bool_or(doc, "pomo", Bool.False)
    state = RocJson.get_string_or(doc, "state", "")
    phase = RocJson.get_string_or(doc, "phase", "")
    length = RocJson.get_digits_u64_or(doc, "length", 18, 0)
    settings = {
        ok: Bool.True,
        work: RocJson.get_digits_u64_or(doc, "work", 18, 0),
        short: RocJson.get_digits_u64_or(doc, "short", 18, 0),
        long: RocJson.get_digits_u64_or(doc, "long", 18, 0),
        every: RocJson.get_digits_u64_or(doc, "every", 18, 0),
    }
    good_name = if pomo { name == pomodoro_name } else { valid_name(name) and name != pomodoro_name }
    good_pomo = !pomo or (List.any(["work", "short", "long"], |p| p == phase) and in_range(settings.work, 1, 240) and in_range(settings.short, 1, 240) and in_range(settings.long, 1, 240) and in_range(settings.every, 1, 12))
    good_state = List.any(["running", "paused", "done"], |s| s == state)
    if good_name and good_pomo and good_state and length <= max_duration_ms {
        [
            {
                name: name,
                pomo: pomo,
                phase: if pomo { phase } else { "" },
                round: if pomo { RocNum.max_u64(RocJson.get_digits_u64_or(doc, "round", 18, 1), 1) } else { 0 },
                work: if pomo { settings.work } else { 0 },
                short: if pomo { settings.short } else { 0 },
                long: if pomo { settings.long } else { 0 },
                every: if pomo { settings.every } else { 0 },
                length: length,
                state: state,
                # A completed timer retains its deadline for a lossless snapshot.
                ends_at: if state == "paused" { 0 } else { RocJson.get_digits_u64_or(doc, "ends_at", 18, 0) },
                remaining: if state == "paused" { RocNum.min_u64(RocJson.get_digits_u64_or(doc, "remaining", 18, 0), length) } else { 0 },
            },
        ]
    } else {
        []
    }
}

sched_json : Sched -> RocJson
sched_json = |s| RocJson.Object([
    { key: "sid", value: RocJson.String(s.sid) },
    { key: "req", value: RocJson.String(s.req) },
    { key: "name", value: RocJson.String(s.name) },
    { key: "at", value: num(s.at) },
])

sched_from_json : RocJson -> List(Sched)
sched_from_json = |doc| {
    sid = RocJson.get_string_or(doc, "sid", "")
    req = RocJson.get_string_or(doc, "req", "")
    name = RocJson.get_string_or(doc, "name", "")
    if Str.starts_with(sid, "timer-") and Str.count_utf8_bytes(sid) <= 26 and Str.starts_with(req, "r") and valid_name(name) {
        [{ sid: sid, req: req, name: name, at: RocJson.get_digits_u64_or(doc, "at", 18, 0) }]
    } else {
        []
    }
}

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String(if model.manual { "TMR1-manual" } else { "TMR1" }) },
    { key: "timers", value: RocJson.Array(List.map(model.timers, timer_json)) },
    { key: "scheduled", value: RocJson.Array(List.map(model.scheduled, sched_json)) },
    { key: "counter", value: num(RocCap.counter(model.cap)) },
    { key: "requests", value: RocJson.Array(RocCap.requests(model.cap)) },
    { key: "has_now", value: RocJson.Bool(model.has_now) },
    { key: "now_ms", value: num(model.now_ms) },
    { key: "next_sid", value: num(model.next_sid) },
    { key: "awaiting", value: RocJson.from_strings(model.awaiting) },
    { key: "rings", value: RocJson.from_strings(model.rings) },
    { key: "fired", value: num(model.fired) },
    { key: "refused", value: num(model.refused) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

json_strings : RocJson, Str -> List(Str)
json_strings = |obj, key| List.fold(RocJson.get_array_or(obj, key, []), [], |acc, item| match RocJson.as_string(item) {
    Ok(s) => List.append(acc, Line.format_line(s))
    Err(_) => acc
})

## Each name once: a snapshot that repeats one keeps the first.
unique_timers : List(Timer) -> List(Timer)
unique_timers = |timers| List.fold(timers, [], |acc, t| if List.any(acc, |x| x.name == t.name) { acc } else { List.append(acc, t) })

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) => {
        version = RocJson.get_string_or(obj, "v", "")
        manual = version == "TMR1-manual"
        ms = RocJson.get_digits_u64_or(obj, "now_ms", 18, 0)
        if (version != "TMR1" and !manual) or (manual and ms == 0) {
            init(0)
        } else {
            timers = List.take_first(unique_timers(List.fold(RocJson.get_array_or(obj, "timers", []), [], |acc, item| List.concat(acc, timer_from_json(item)))), max_timers)
            scheduled = List.take_first(List.fold(RocJson.get_array_or(obj, "scheduled", []), [], |acc, item| List.concat(acc, sched_from_json(item))), max_timers * 2)
            awaiting = List.take_first(List.keep_if(json_strings(obj, "awaiting"), |line| check_timed(Line.parse_line(line).command, Line.parse_line(line).args) == "" and List.any(["start", "pause", "resume", "pomodoro", "skip"], |c| c == Line.parse_line(line).command)), max_awaiting)
            {
                timers: timers,
                # A manual save cannot introduce host work, even if edited.
                scheduled: if manual { [] } else { scheduled },
                cap: RocCap.from_pending(RocJson.get_digits_u64_or(obj, "counter", 18, 0), if manual { [] } else { RocJson.get_array_or(obj, "requests", []) }),
                manual: manual,
                has_now: manual or RocJson.get_bool_or(obj, "has_now", Bool.False),
                now_ms: ms,
                next_sid: RocNum.max_u64(RocJson.get_digits_u64_or(obj, "next_sid", 18, 1), 1),
                awaiting: if manual { [] } else { awaiting },
                rings: List.take_last(json_strings(obj, "rings"), max_rings),
                fired: RocJson.get_digits_u64_or(obj, "fired", 18, 0),
                refused: RocJson.get_digits_u64_or(obj, "refused", 18, 0),
                steps: RocJson.get_digits_u64_or(obj, "steps", 18, 0),
                last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY timers")),
                refused_caps: [],
            }
        }
    }
}

# --- Parsing and formatting helpers ----------------------------------------

## A timer name: 1 to 24 letters, digits, `-` or `_`.
valid_name : Str -> Bool
valid_name = |name| {
    bytes = Str.to_utf8(name)
    len = List.len(bytes)
    len >= 1 and len <= max_name_bytes and List.all(bytes, |b| (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or b == 45 or b == 95)
}

## A duration such as `25m`, `90s`, `1h30m` or `45` (minutes), in ms.
parse_duration : Str -> { ok : Bool, ms : U64 }
parse_duration = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 16 {
        { ok: Bool.False, ms: 0 }
    } else if List.all(bytes, |b| b >= 48 and b <= 57) {
        minutes = RocText.digits_u64_or(text, 12, 0)
        { ok: minutes > 0 and len <= 6, ms: minutes * ms_per_minute }
    } else {
        start = { ok: Bool.True, ms: 0, cur: 0, digits: 0, last: 4 }
        end = List.fold(bytes, start, |acc, b| {
            if !acc.ok {
                acc
            } else if b >= 48 and b <= 57 {
                if acc.digits >= 6 { { ..acc, ok: Bool.False } } else { { ..acc, cur: acc.cur * 10 + (b - 48).to_u64(), digits: acc.digits + 1 } }
            } else {
                rank = if b == 104 { 3 } else if b == 109 { 2 } else if b == 115 { 1 } else { 0 }
                unit = if rank == 3 { 60 * ms_per_minute } else if rank == 2 { ms_per_minute } else { ms_per_second }
                if rank == 0 or acc.digits == 0 or rank >= acc.last {
                    { ..acc, ok: Bool.False }
                } else {
                    { ..acc, ms: acc.ms + acc.cur * unit, cur: 0, digits: 0, last: rank }
                }
            }
        })
        { ok: end.ok and end.digits == 0 and end.ms > 0, ms: end.ms }
    }
}

## `m:ss`, or `h:mm:ss` from an hour up; partial seconds round up.
fmt_clock : U64 -> Str
fmt_clock = |ms| {
    secs = (ms + ms_per_second - 1) / ms_per_second
    h = secs / 3600
    m = (secs % 3600) / 60
    s = secs % 60
    if h > 0 { "${U64.to_str(h)}:${pad2(m)}:${pad2(s)}" } else { "${U64.to_str(m)}:${pad2(s)}" }
}

## The UTC time of day of a Unix ms instant.
fmt_utc : U64 -> Str
fmt_utc = |ms| {
    secs = (ms / ms_per_second) % 86400
    "${pad2(secs / 3600)}:${pad2((secs % 3600) / 60)}:${pad2(secs % 60)}"
}

pad2 : U64 -> Str
pad2 = |n| if n < 10 { "0${U64.to_str(n)}" } else { U64.to_str(n) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

trim_bytes : List(U8) -> List(U8)
trim_bytes = |bytes| {
    len = List.len(bytes)
    start = trim_start(bytes, 0, len)
    end = trim_end(bytes, len, start)
    List.sublist(bytes, { start: start, len: end - start })
}

trim_start : List(U8), U64, U64 -> U64
trim_start = |bytes, idx, len| if idx < len and RocText.is_space(RocText.byte_at(bytes, idx)) { trim_start(bytes, idx + 1, len) } else { idx }

trim_end : List(U8), U64, U64 -> U64
trim_end = |bytes, end, floor| if end > floor and RocText.is_space(RocText.byte_at(bytes, end - 1)) { trim_end(bytes, end - 1, floor) } else { end }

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

## Like `parse_u64_or`, for Unix milliseconds: up to 18 digits.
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

## 2026-12-09 12:00:00 UTC.
noon : U64
noon = 1796817600000

now_result : Str, U64 -> Str
now_result = |id, ms| "{\"cap\":\"result\",\"id\":\"${id}\",\"ok\":true,\"value\":{\"now\":${U64.to_str(ms)}}}"

fire : Str -> Str
fire = |sid| "{\"cap\":\"schedule\",\"event\":\"fired\",\"id\":\"${sid}\"}"

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

# Durations: units in falling order, bare minutes, and the bad shapes.
expect parse_duration("25m") == { ok: Bool.True, ms: 25 * ms_per_minute }
expect parse_duration("1h30m") == { ok: Bool.True, ms: 90 * ms_per_minute }
expect parse_duration("90s") == { ok: Bool.True, ms: 90000 }
expect parse_duration("45") == { ok: Bool.True, ms: 45 * ms_per_minute }
expect !parse_duration("30m1h").ok and !parse_duration("5x").ok and !parse_duration("m").ok and !parse_duration("0").ok and !parse_duration("10m5").ok
expect fmt_clock(90000) == "1:30" and fmt_clock(3723000) == "1:02:03" and fmt_clock(1) == "0:01" and fmt_utc(noon) == "12:00:00"

# A start waits for the time, then schedules one fire at its end; the fire
# rings it, and a second fire for the same schedule is ignored.
expect {
    m1 = update(init(0), 1, "start tea 4m")
    m2 = update(m1, 0, now_result("r0", noon))
    ends = noon + 4 * ms_per_minute
    m3 = update(m2, 0, "{\"cap\":\"result\",\"id\":\"r1\",\"ok\":true,\"value\":{\"id\":\"timer-1\",\"fires_at\":${U64.to_str(ends)}}}")
    m4 = update(m3, 0, fire("timer-1"))
    m1.last_msg == "WAITING start tea 4m"
    and wants(m1) == "{\"v\":1,\"subscribe\":[],\"requests\":[{\"id\":\"r0\",\"cap\":\"time.now\"}]}"
    and m2.last_msg == "STARTED tea 4:00 ends 12:04:00"
    and wants(m2) == "{\"v\":1,\"subscribe\":[],\"requests\":[{\"id\":\"r1\",\"cap\":\"schedule.at\",\"args\":{\"id\":\"timer-1\",\"at\":${U64.to_str(ends)}}}]}"
    and wants(m3) == "{}"
    and m4.last_msg == "RING tea 4:00 at 12:04:00"
    and List.map(m4.timers, |t| t.state) == ["done"]
    and m4.fired == 1
    and snapshot(restore(snapshot(m4))) == snapshot(m4)
    and List.is_empty(m4.scheduled)
    and snapshot(update(m4, 0, fire("timer-1"))) == snapshot(m4)
}

# Pause cancels the fire and keeps what is left; resume schedules a new one
# from the new time.
expect {
    m1 = run(init(0), ["start eggs 10m", "now ${U64.to_str(noon)}", "pause eggs", "now ${U64.to_str(noon + 4 * ms_per_minute)}"])
    paused = List.first(m1.timers) ?? blank_timer
    m2 = run(m1, ["resume eggs", "now ${U64.to_str(noon + 60 * ms_per_minute)}"])
    resumed = List.first(m2.timers) ?? blank_timer
    m1.last_msg == "PAUSED eggs 6:00 left"
    and paused.remaining == 6 * ms_per_minute
    and List.is_empty(m1.scheduled)
    and Str.contains(wants(m1), "\"cap\":\"schedule.cancel\",\"args\":{\"id\":\"timer-1\"}")
    and resumed.ends_at == noon + 66 * ms_per_minute
    and List.map(m2.scheduled, |s| s.sid) == ["timer-2"]
}

# Oracle: the overdue-ring contract applies at and after the deadline, even
# when a pause clock answer beats the old scheduled fire. That stale fire
# must not ring a second time.
expect {
    List.all([60000, 90000], |elapsed| {
        m = run(init(0), ["start tea 1m", "now ${U64.to_str(noon)}", "pause tea", "now ${U64.to_str(noon + elapsed)}"])
        t = List.first(m.timers) ?? blank_timer
        stale = update(m, 0, fire("timer-1"))
        t.state == "done"
        and m.fired == 1
        and List.len(m.rings) == 1
        and m.last_msg == "RING tea 1:00 at 12:01:00"
        and List.is_empty(m.scheduled)
        and snapshot(stale) == snapshot(m)
    })
}

# Oracle: real time.now answers obey the same exactly-once deadline rule.
expect {
    List.all([60000, 90000], |elapsed| {
        waiting = update(init(0), 1, "start tea 1m")
        started = update(waiting, 0, now_result("r0", noon))
        pausing = update(started, 1, "pause tea")
        m = update(pausing, 0, now_result("r2", noon + elapsed))
        t = List.first(m.timers) ?? blank_timer
        t.state == "done"
        and m.fired == 1
        and List.len(m.rings) == 1
        and List.is_empty(m.scheduled)
        and List.is_empty(m.awaiting)
        and snapshot(update(m, 0, fire("timer-1"))) == snapshot(m)
    })
}

# Oracle: commands still apply FIFO before settlement. Before expiry, a
# queued pause/resume keeps the original deadline. A duplicate start cannot
# replace a running, overdue countdown before it rings.
expect {
    started = run(init(0), ["start tea 1m", "now ${U64.to_str(noon)}"])
    early = run(started, ["pause tea", "resume tea", "now ${U64.to_str(noon + 30000)}"])
    late = run(started, ["pause tea", "start tea 2m", "now ${U64.to_str(noon + 90000)}"])
    e = List.first(early.timers) ?? blank_timer
    t = List.first(late.timers) ?? blank_timer
    e.state == "running" and e.ends_at == noon + 60000
    and early.fired == 0
    and List.len(early.scheduled) == 1
    and t.state == "done" and t.length == 60000
    and late.fired == 1
}

# Time-dependent commands wait in order; the time applies them all, and a
# timer already past its end rings when the time arrives.
expect {
    m1 = run(init(0), ["start a 1m", "start b 2m", "now ${U64.to_str(noon)}", "now ${U64.to_str(noon + 90000)}"])
    states = List.map(m1.timers, |t| "${t.name}=${t.state}")
    states == ["a=done", "b=running"] and m1.fired == 1 and m1.last_msg == "RING a 1:00 at 12:01:00"
}

# Errors: bad words are refused at once, state problems when the time comes.
expect run(init(0), ["start pomodoro 5m"]).last_msg == "ERROR: reserved_name"
expect run(init(0), ["start x 200h"]).last_msg == "ERROR: too_long"
expect run(init(0), ["start x 8d"]).last_msg == "ERROR: invalid_duration"
expect run(init(0), ["start bad! 5m"]).last_msg == "ERROR: invalid_name"
expect List.is_empty(run(init(0), ["start bad! 5m"]).awaiting)
expect run(init(0), ["start t 5m", "now ${U64.to_str(noon)}", "start t 2m", "now ${U64.to_str(noon + 1000)}"]).last_msg == "ERROR: timer_exists t"
expect run(init(0), ["pause ghost", "now ${U64.to_str(noon)}"]).last_msg == "ERROR: unknown_timer ghost"
expect run(init(0), ["now ${U64.to_str(noon)}", "now 5"]).last_msg == "ERROR: clock_backwards"

# Pomodoro: work, short break, work, and a long break after the second work
# phase with `every 2`, each phase starting where the last one ended.
expect {
    m1 = run(init(0), ["pomodoro 25 5 15 2", "now ${U64.to_str(noon)}"])
    m2 = update(m1, 0, fire("timer-1"))
    m3 = update(m2, 0, fire("timer-2"))
    m4 = update(m3, 0, fire("timer-3"))
    t = List.first(m4.timers) ?? blank_timer
    m1.last_msg == "POMODORO work 1 25:00 ends 12:25:00"
    and m2.last_msg == "RING pomodoro work 1 over, short break ends 12:30:00"
    and m3.last_msg == "RING pomodoro short break over, work 2 ends 12:55:00"
    and m4.last_msg == "RING pomodoro work 2 over, long break ends 13:10:00"
    and t.phase == "long"
    and List.map(m4.scheduled, |s| s.at) == [noon + 70 * ms_per_minute]
    and m4.fired == 3
}

# A phase found long past its end rings once and the next phase starts now;
# skip moves on without ringing.
expect {
    late = run(init(0), ["pomodoro", "now ${U64.to_str(noon)}", "now ${U64.to_str(noon + 120 * ms_per_minute)}"])
    t = List.first(late.timers) ?? blank_timer
    skipped = run(init(0), ["pomodoro", "now ${U64.to_str(noon)}", "skip", "now ${U64.to_str(noon + 60000)}"])
    s = List.first(skipped.timers) ?? blank_timer
    late.fired == 1
    and t.phase == "short"
    and t.ends_at == noon + 125 * ms_per_minute
    and s.phase == "short"
    and s.ends_at == noon + 6 * ms_per_minute
    and skipped.fired == 0
}

# A refused fire is dropped and counted; cancel and clear remove timers.
expect {
    m1 = run(init(0), ["start a 1m", "start b 5m", "now ${U64.to_str(noon)}"])
    refused = update(m1, 0, "{\"cap\":\"result\",\"id\":\"r1\",\"ok\":false,\"error\":\"bad_args\"}")
    m2 = run(m1, ["cancel b", "now ${U64.to_str(noon + 70000)}", "clear"])
    List.len(refused.scheduled) == 1
    and refused.refused == 1
    and List.is_empty(m2.timers)
    and m2.last_msg == "CLEARED 1"
}

# Snapshot and restore keep timers, fires, pending requests and the queue;
# junk is refused.
expect {
    m1 = run(init(0), ["start tea 4m", "pomodoro", "now ${U64.to_str(noon)}", "pause tea", "start later 1h"])
    back = restore(snapshot(m1))
    snapshot(back) == snapshot(m1)
    and wants(back) == wants(m1)
    and List.len(back.awaiting) == 2
    and snapshot(restore("{\"v\":\"TMR1\",\"timers\":[{\"name\":\"<x>\",\"state\":\"running\",\"length\":1}]}")) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
}

# The release demo's exact inputs must apply immediately and stay offline
# at every step. The manual instant is 07:06:40 UTC.
expect {
    clock = run(init(13), ["manual 1766560000000"])
    tea = update(clock, 1, "start tea 4m")
    both = update(tea, 1, "pomodoro 25 5 15 4")
    paused = update(both, 1, "pause tea")
    back = restore(snapshot(paused))
    advanced = update(back, 1, "now 1766561500000")
    List.all([clock, tea, both, paused, back, advanced], |m| m.manual and wants(m) == "{}" and List.is_empty(m.awaiting) and List.is_empty(m.scheduled))
    and tea.last_msg == "STARTED tea 4:00 ends 07:10:40"
    and both.last_msg == "POMODORO work 1 25:00 ends 07:31:40"
    and paused.last_msg == "PAUSED tea 4:00 left"
    and Str.contains(view(paused), "manual 07:06:40")
    and Str.contains(stdio_view(back), "tea paused 4:00 of 4:00")
    and Str.contains(stdio_view(back), "pomodoro (work 1) running 25:00 of 25:00 ends 07:31:40")
    and snapshot(back) == snapshot(paused)
    and advanced.last_msg == "RING pomodoro work 1 over, short break ends 07:36:40"
}

# Neither direction can abandon live work. Changing clocks while idle clears
# the synthetic time, so the first new alarm uses the host's actual answer.
expect {
    waiting = run(init(0), ["start tea 4m"])
    denied = update(waiting, 1, "manual 99")
    running = run(init(0), ["manual 9999999999999", "start tea 4m", "host"])
    idle = run(running, ["cancel tea", "host"])
    live = update(idle, 1, "start tea 4m")
    !denied.manual and wants(denied) == wants(waiting) and denied.awaiting == waiting.awaiting
    and running.manual and Str.starts_with(running.last_msg, "ERROR: clock busy")
    and !idle.manual and !idle.has_now and idle.now_ms == 0
    and wants(live) == wants(waiting)
    and wants(update(live, 0, now_result("r0", noon))) == wants(update(waiting, 0, now_result("r0", noon)))
}

# A cancellation can leave an empty timer list while the host is still
# answering. Both replies must arrive before the clock can change.
expect {
    pending = run(init(0), ["start tea 4m", now_result("r0", noon), "cancel tea"])
    denied = update(pending, 1, "manual 10")
    ready = run(denied, ["{\"cap\":\"result\",\"id\":\"r1\",\"ok\":true}", "{\"cap\":\"result\",\"id\":\"r2\",\"ok\":true}", "manual 10"])
    next = run(restore(snapshot(ready)), ["host", "start tea 4m"])
    List.is_empty(pending.timers) and List.is_empty(pending.scheduled)
    and !denied.manual and wants(denied) == wants(pending)
    and ready.manual and wants(ready) == "{}"
    and RocCap.answered(next.cap, "r3") == "time.now"
}

# Malformed commands cannot enter manual mode, rewind it or leave it.
expect {
    invalid = ["manual", "manual 0", "manual -1", "manual 1 extra", "manual 9999999999999999999"]
    clock = run(init(0), ["manual 10", "manual 9", "host extra"])
    List.all(invalid, |line| !update(init(0), 1, line).manual)
    and clock.manual and clock.now_ms == 10
    and update(clock, 1, "now 9").last_msg == "ERROR: clock_backwards"
}

# An edited manual save cannot smuggle in requests, scheduled fires or
# commands waiting on a host response.
expect {
    back = restore("{\"v\":\"TMR1-manual\",\"now_ms\":10,\"awaiting\":[\"start tea 4m\"],\"requests\":[{\"id\":\"r0\",\"cap\":\"time.now\"}],\"scheduled\":[{\"sid\":\"timer-1\",\"req\":\"r1\",\"name\":\"tea\",\"at\":20}]}")
    back.manual and wants(back) == "{}"
    and List.is_empty(back.awaiting) and List.is_empty(back.scheduled)
    and snapshot(run(back, [now_result("r0", noon), fire("timer-1")])) == snapshot(back)
}

# Views render without a known time and with one.
expect {
    m1 = run(init(0), ["start tea 4m", "now ${U64.to_str(noon + 1000)}"])
    Str.contains(stdio_view(m1), "tea running 4:00 of 4:00 ends 12:04:01")
    and Str.contains(stdio_view(init(0)), "now=unknown")
    and Str.contains(view(m1), "Timers")
    and Str.contains(records(m1), "\"running\":1")
}

# --- Shared ProductivityApi & Primitives integration ------------------------

item_uri : Str -> Str
item_uri = |id| ProductivityApi.ref_uri(ProductivityApi.Domain.Timers, id)

expect {
    u = item_uri("pomodoro")
    m1 = update(update(init(0), 1, "start tea 4m"), 0, now_result("r0", noon))
    u == "id.timers/v1:timer:pomodoro"
        and Primitives.canonical_app_id("timers") == "timers"
        and Str.contains(records(m1), "\"uri\":\"id.timers/v1:timer:tea\"")
        and (match ProductivityApi.parse_item_ref(u) { Ok(r) => r.id == "pomodoro", Err(_) => Bool.False })
}

# Oracle: OptionalCap refusal suppresses refused capability requests in wants and degrades cleanly.
expect {
    m0 = update(init(0), 1, "start tea 60")
    refused = update(m0, 0, "{\"cap\":\"result\",\"id\":\"r0\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_again = update(refused, 1, "start coffee 30")
    Str.contains(wants(m0), "time.now")
        and OptionalCap.is_refused(refused.refused_caps, "time.now")
        and wants(m_again) == "{}"
}
