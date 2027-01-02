import primitives.Primitives
import productivity_api.ProductivityApi
import lib.RocNum
import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocCap
import lib.RocText
import cal.Monthly
import cal.Recurrence
import cal.PinnedZone
import primitives.OptionalCap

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
##   `BYDAY` and monthly weekday `BYSETPOS`), bounded `RDATE` and `EXDATE`. Lines are unfolded on import and folded at 75
##   octets on export; text escapes round-trip.
## - Alarms: `alarm <uid> <minutes>` sets one reminder that many minutes
##   before each instance, carried as a `VALARM` with a relative `TRIGGER`.
##   Each alarmed event keeps its next fire within the host's 30 day horizon
##   scheduled, and a fire schedules the instance after it.
## - Recurrence expansion: months without the start's day and February 29 in
##   common years are skipped and not counted, as RFC 5545 section 3.3.10
##   says, and `DTSTART` is always the first instance.
## - Month grid and agenda views.
## - Date Quest: an optional arcade challenge (`challenge`) of six
##   calendar-maths rounds with lives, tries, streaks and hints; it never
##   touches the calendar itself.
##
## Times are kept to the minute. A floating time is read as UTC. An event
## whose `DTSTART` names a `TZID` keeps its wall-clock time in that zone and
## repeats in it, so a 09:00 meeting stays at 09:00 across daylight saving.
## Zones come from a pinned table of current IANA tzdb rules (`tzdb_version`)
## with the year each rule set took effect. A zone outside the table, an
## event before its zone's rules took effect, or an `RRULE` part this slice
## does not expand is skipped on import and counted with its reason, never
## guessed. A file's own `VTIMEZONE` is not read: the pinned rules win.

CalendarException : { original : U64, start : U64, duration : U64, summary : Str, cancelled : Bool }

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
    bysetpos : List(I64),
    exdates : List(U64),
    rdates : List(U64),
    exceptions : List(CalendarException),
    has_alarm : Bool,
    lead : U64,
    tzid : Str,
}

## One alarm the host holds: schedule `sid`, asked for by request `req`, fires
## at `at` (Unix ms) for the instance of `uid` that starts at minute `start`.
Alarm : { sid : Str, req : Str, uid : Str, at : U64, start : U64 }

Occurrence : {
    original : U64,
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
    game : Str,
    seed : U64,
    quest_debt : U64,
    quest_runs : U64,
    refused_caps : List(Str),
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
    start_zone : Str,
    end_zone : Str,
    ex_raw : List({ minute : U64, zone : Str }),
    r_raw : List(Stamp),
    has_recurrence_id : Bool,
    recurrence_id : U64,
    recurrence_is_date : Bool,
    recurrence_zone : Str,
    has_sequence : Bool,
    cancelled : Bool,
    exact_utc_start : Bool,
    exact_utc_end : Bool,
    exact_date_start : Bool,
    exact_date_end : Bool,
    exact_named_start : Bool,
    exact_named_end : Bool,
}

Rule : {
    ok : Bool,
    problem : Str,
    freq : Str,
    interval : U64,
    count : U64,
    until : U64,
    byday : List(U64),
    bysetpos : List(I64),
}

## `zone` is the canonical zone a date-time names, or `""` for UTC, a
## floating time or a date.
Stamp : { ok : Bool, all_day : Bool, minute : U64, problem : Str, zone : Str }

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
init = |seed| {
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
    game: "",
    seed: seed % 100000,
    quest_debt: 0,
    quest_runs: 0,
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
update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        if pid == 0 and Str.starts_with(Str.trim(raw), "{") {
            next = { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
            if next.last_msg == m.last_msg { { ..next, last_msg: cap_res.notice } } else { next }
        } else {
            { ..m, refused_caps: cap_res.refused_caps, last_msg: cap_res.notice }
        }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw_ev| {
    raw_bytes = Str.to_utf8(raw_ev)
    head = first_word_upper(raw_bytes)
    if RocText.byte_at(trim_bytes(raw_bytes), 0) == 123 {
        handle_host_event(model, raw_ev)
    } else if ch_locked(model) and (head == "IMPORT" or head == "ICS") {
        { ..model, last_msg: ch_locked_msg(model) }
    } else if head == "IMPORT" {
        body = after_first_word(raw_bytes)
        want_now(done(import_ics(model, body)))
    } else if head == "ICS" {
        want_now(done(handle_ics_line(model, RocText.text_of(ics_payload(raw_bytes)))))
    } else {
        parsed = Line.parse_line(RocText.text_of(ch_unbracket(raw_bytes)))
        cmd = { command: ch_canon(parsed.command), args: parsed.args }
        if cmd.command == "" {
            { ..model, last_msg: "ERROR: empty_command | ${ch_buttons(model)}" }
        } else if ch_intercepts(model, cmd.command) {
            handled = ch_handle(model, cmd.command, cmd.args)
            if Str.starts_with(handled.last_msg, "ERROR:") { handled } else { done(handled) }
        } else if ch_locked(model) and List.any(["add", "add-ixdtf", "allday", "repeat", "skip", "remove", "alarm", "zone", "month", "next", "prev", "agenda", "export", "import", "ics"], |c| c == cmd.command) {
            { ..model, last_msg: ch_locked_msg(model) }
        } else if ch_extra_words(cmd.command, cmd.args) {
            { ..model, last_msg: "ERROR: extra_words ${cmd.command} | ${ch_buttons(model)}" }
        } else if cmd.command == "answer" or cmd.command == "hint" {
            { ..model, last_msg: "ERROR: date_quest_not_running; type challenge to start | ${ch_buttons(model)}" }
        } else {
            next = match cmd.command {
                "" => model
                "add" => handle_add(model, cmd.args)
                "add-ixdtf" => handle_add_ixdtf(model, cmd.args)
                "allday" => handle_allday(model, cmd.args)
                "repeat" => handle_repeat(model, cmd.args)
                "skip" => handle_skip(model, cmd.args)
                "remove" => handle_remove(model, cmd.args)
                "alarm" => handle_alarm(model, cmd.args)
                "zone" => handle_zone(model, cmd.args)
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
                _ => { ..model, last_msg: "ERROR: unknown_command ${cmd.command} | ${ch_buttons(model)}" }
            }
            if cmd.command == "" or Str.starts_with(next.last_msg, "ERROR:") {
                next
            } else if cmd.command == "export" {
                { ..next, steps: next.steps + 1 }
            } else if List.any(["add", "add-ixdtf", "allday", "repeat", "skip", "remove", "alarm", "zone"], |c| c == cmd.command) {
                want_now(done(next))
            } else {
                done(next)
            }
        }
    }
}

help_text : Str
help_text = "Buttons: [challenge] [help] | COMMANDS: add <YYYY-MM-DD> <HH:MM> <minutes> <title> | add-ixdtf <timestamp> <minutes> <title> | allday <YYYY-MM-DD> <days> <title> | repeat <uid> daily|weekly|monthly|yearly [every N] [count N] [until YYYY-MM-DD] [on MO,WE] | skip <uid> <YYYY-MM-DD> | alarm <uid> <minutes>|off | zone <uid> <tzid>|utc | remove <uid> | month <YYYY-MM> | next | prev | agenda <YYYY-MM-DD> [days] | import <ics> | ics <content line> | export | quit | challenge (Date Quest game; aliases play/quest, guess/ans, clue) | answer <n> | hint (30 points or debt, max 3/run) | Buttons: [challenge] [help]"

# --- Date Quest challenge mode ---------------------------------------------
#
# An additive arcade mode over the calendar: it reads no events and writes
# none. `model.game` is "" when idle, otherwise the challenge state as
# "level,round,score,lives,streak,hinted,tries,seed,hints,run,debt,check"
# (round 7 = all six rounds survived, lives 0 = lost); legacy seven- and
# nine-field states still restore untouched and upgrade on their next move.
# Three tries per round; exhausting them costs one of three lives and
# reveals the answer, and wrong tries cut the round's gain. A hint costs
# 30 points, once per round and at most three per run; any shortfall
# becomes debt (mirrored on the model, so it survives quit/restart/restore
# and is repaid from later gains), so it is never free. Restarting via
# `challenge` advances the run nonce, so questions change instead of
# replaying revealed answers, and abandoning a progressed run adds debt.
# Questions are
# seeded (init's seed, kept in the snapshot) and escalate with the level;
# answers are computed with the calendar arithmetic above, so they are
# exact by construction. While a round is unfinished the calendar tool is
# locked (commands, grid, agenda and export) so it cannot be used as an
# oracle; it unlocks the moment the run finishes or exits.

ChState : { level : U64, round : U64, score : U64, lives : U64, streak : U64, hinted : U64, tries : U64, seed : U64, hints : U64, run : U64, debt : U64 }

ChQuestion : { text : Str, answer : U64, hint : Str }

ch_goal : Str
ch_goal = "GOAL: clear 6 calendar-maths rounds before your 3 lives run out; win raises the level, loss eases it; calendar locked mid-round."

## State-aware button rows: every label is an exact command the app
## accepts right now (no dead buttons), for the default-controls deck.
ch_buttons_state : ChState -> Str
ch_buttons_state = |s|
    if ch_finished(s) {
        "Buttons: [next] [challenge] [challenge off] [help]"
    } else {
        "Buttons: [hint] [help] [challenge off]"
    }

ch_buttons : Model -> Str
ch_buttons = |model| if ch_active(model) { ch_buttons_state(ch_decode(model.game)) } else { "Buttons: [challenge] [help]" }

ch_help : Model -> Str
ch_help = |model| "DATE QUEST: answer <n> (or a bare number; aliases guess/ans) | hint (alias clue) costs 30 (shortfall is debt repaid from gains), once per round, max 3 per run | 3 tries per round, wrong tries cut the gain, running out costs a life | next after a win starts a harder level, after a loss an easier one | challenge restarts with fresh questions (abandoning progress adds debt), challenge off or quit exits | calendar commands are locked mid-round | ${ch_buttons(model)}"

## Canonicalise a command word before dispatch (and therefore before any
## snapshot): case-insensitive, with play/quest, guess/ans, clue and
## restart folded to their canonical commands.
ch_canon : Str -> Str
ch_canon = |command| match lower_str(command) {
    "play" | "quest" | "restart" => "challenge"
    "guess" | "ans" => "answer"
    "clue" => "hint"
    other => other
}

## A bracketed button label such as `[challenge off]` drives the same
## command as typing it: when the line opens with `[`, brackets are
## dropped before parsing. Ordinary lines (event titles included) pass
## through byte-identically.
ch_unbracket : List(U8) -> List(U8)
ch_unbracket = |bytes| {
    trimmed = trim_bytes(bytes)
    if RocText.byte_at(trimmed, 0) == 91 {
        List.keep_if(trimmed, |b| b != 91 and b != 93)
    } else {
        bytes
    }
}

## Extra words after a fixed-arity calendar command are rejected, never
## silently ignored (`next junk` must not turn the month).
ch_extra_words : Str, List(Str) -> Bool
ch_extra_words = |command, args| {
    limit = match command {
        "next" | "prev" | "export" | "help" | "quit" => 0
        "month" | "remove" => 1
        "agenda" | "skip" | "alarm" | "zone" => 2
        _ => 999
    }
    List.len(args) > limit
}

ch_locked_msg : Model -> Str
ch_locked_msg = |model| "ERROR: calendar_locked_during_date_quest; finish or challenge off first | ${ch_prompt(ch_decode(model.game))}"

## Tamper-evidence for the stored state: a checksum over every field, so
## hand-editing score/round/lives in a snapshot is rejected on restore.
ch_check : ChState -> U64
ch_check = |s| (s.level * 1000003 + s.round * 100003 + s.score * 101 + s.lives * 1009 + s.streak * 10007 + s.hinted * 13 + s.tries * 17 + s.seed * 31 + 7919) % 999983

## Checksum for the current twelve-field state (the nine-field legacy
## checksum above is kept so those snapshots still validate as written).
ch_check2 : ChState -> U64
ch_check2 = |s| (ch_check(s) * 31 + s.hints * 101 + s.run * 1009 + s.debt * 37 + 17) % 999983

ch_encode : ChState -> Str
ch_encode = |s| "${U64.to_str(s.level)},${U64.to_str(s.round)},${U64.to_str(s.score)},${U64.to_str(s.lives)},${U64.to_str(s.streak)},${U64.to_str(s.hinted)},${U64.to_str(s.tries)},${U64.to_str(s.seed)},${U64.to_str(s.hints)},${U64.to_str(s.run)},${U64.to_str(s.debt)},${U64.to_str(ch_check2(s))}"

ch_num_at : List(Str), U64 -> U64
ch_num_at = |parts, idx| parse_wide_or(arg(parts, idx), 999999)

ch_valid : Str -> Bool
ch_valid = |game| {
    parts = Str.split_on(game, ",")
    fields = List.len(parts)
    if fields != 7 and fields != 9 and fields != 12 {
        Bool.False
    } else {
        state = {
            level: ch_num_at(parts, 0),
            round: ch_num_at(parts, 1),
            score: ch_num_at(parts, 2),
            lives: ch_num_at(parts, 3),
            streak: ch_num_at(parts, 4),
            hinted: ch_num_at(parts, 5),
            tries: ch_num_at(parts, 6),
            seed: if fields == 7 { 0 } else { ch_num_at(parts, 7) },
            hints: if fields == 12 { ch_num_at(parts, 8) } else { ch_num_at(parts, 5) },
            run: if fields == 12 { ch_num_at(parts, 9) } else { 0 },
            debt: if fields == 12 { ch_num_at(parts, 10) } else { 0 },
        }
        # Plausibility bounds (a checksum alone is forgeable, so reject
        # states no run can reach): score cannot beat a perfect streak
        # through the completed rounds, lives lost cannot outrun the
        # non-streak completed rounds, a spent try breaks the streak,
        # tries never store 0, hints are capped, and a finished run sits
        # at full tries with no hint spent on a live round.
        done_rounds = if state.round >= 1 { state.round - 1 } else { 0 }
        max_score = 100 * done_rounds + 35 * done_rounds * (if done_rounds >= 1 { done_rounds - 1 } else { 0 }) / 2
        plausible = state.level >= 1 and state.level <= 50 and state.round >= 1 and state.round <= 7
            and state.score <= max_score and state.lives <= 3 and state.streak <= done_rounds
            and state.hinted <= 1 and state.tries >= 1 and state.tries <= 3 and state.seed <= 99999
            and state.hints <= 3 and state.hints <= done_rounds + 1 and (state.hinted == 0 or state.hints >= 1)
            and state.run <= 100000 and state.debt <= 180
            and (state.round >= 4 or state.lives >= 4 - state.round)
            and (state.streak > done_rounds or 3 - state.lives <= done_rounds - state.streak)
            and (state.tries == 3 or state.streak == 0)
            and (!ch_finished(state) or (state.tries == 3 and state.hinted == 0))
        checksum_ok = if fields == 7 {
            Bool.True
        } else if fields == 9 {
            ch_num_at(parts, 8) == ch_check(state)
        } else {
            ch_num_at(parts, 11) == ch_check2(state)
        }
        plausible and checksum_ok
    }
}

## The decoded state, or a fresh level 1 state for anything malformed.
ch_decode : Str -> ChState
ch_decode = |game| {
    if ch_valid(game) {
        parts = Str.split_on(game, ",")
        fields = List.len(parts)
        {
            level: ch_num_at(parts, 0),
            round: ch_num_at(parts, 1),
            score: ch_num_at(parts, 2),
            lives: ch_num_at(parts, 3),
            streak: ch_num_at(parts, 4),
            hinted: ch_num_at(parts, 5),
            tries: ch_num_at(parts, 6),
            seed: if fields == 7 { 0 } else { ch_num_at(parts, 7) },
            hints: if fields == 12 { ch_num_at(parts, 8) } else { ch_num_at(parts, 5) },
            run: if fields == 12 { ch_num_at(parts, 9) } else { 0 },
            debt: if fields == 12 { ch_num_at(parts, 10) } else { 0 },
        }
    } else {
        { level: 1, round: 1, score: 0, lives: 3, streak: 0, hinted: 0, tries: 3, seed: 0, hints: 0, run: 0, debt: 0 }
    }
}

## Effective question seed: the run nonce shifts every restart's
## questions, so revealed answers do not replay verbatim.
ch_qseed : ChState -> U64
ch_qseed = |s| s.seed + s.run * 37

## Score that counts for the grade: unpaid hint/forfeit debt is deducted.
ch_net_score : ChState -> U64
ch_net_score = |s| if s.score >= s.debt { s.score - s.debt } else { 0 }

## Win escalates (cap 50); loss eases (floor 1).
ch_next_level : ChState -> U64
ch_next_level = |s|
    if s.lives == 0 {
        if s.level > 1 { s.level - 1 } else { 1 }
    } else if s.level >= 50 {
        50
    } else {
        s.level + 1
    }

ch_active : Model -> Bool
ch_active = |model| model.game != "" and ch_valid(model.game)

ch_finished : ChState -> Bool
ch_finished = |s| s.round > 6 or s.lives == 0

## A run with an unfinished round locks the calendar tool (oracle guard).
ch_locked : Model -> Bool
ch_locked = |model| ch_active(model) and !ch_finished(ch_decode(model.game))

ch_sanitized : Str -> Str
ch_sanitized = |game| if ch_valid(game) { game } else { "" }

ch_parse_num : Str -> { ok : Bool, value : U64 }
ch_parse_num = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 12 {
        { ok: Bool.False, value: 0 }
    } else {
        digits(bytes, 0, len)
    }
}

## The fixed question table. Round topics escalate: month length, weeks
## and days, weekday offset, recurrence count, a span of months, and a
## span of years.
ch_question : U64, U64, U64 -> ChQuestion
ch_question = |seed, level, round| match round {
    # `seed / 1260` terms: seeds past the small moduli cycle still vary.
    1 => {
        year = 2022 + level + seed % 7 + (seed / 1260) % 3
        {
            text: "How many days are in February ${U64.to_str(year)}?",
            answer: days_in_month(year, 2),
            hint: "February has 29 days only in a leap year: divisible by 4, except centuries not divisible by 400.",
        }
    }
    2 => {
        weeks = 4 + 3 * level + seed % 5 + (seed / 1260) % 4
        extra = 1 + (level + seed) % 6
        {
            text: "A trip lasts ${U64.to_str(weeks)} weeks and ${U64.to_str(extra)} days. How many days is that in total?",
            answer: weeks * 7 + extra,
            hint: "Multiply the weeks by 7, then add the extra days.",
        }
    }
    3 => {
        today = (level + 2 + seed) % 7
        jump = 10 + 5 * level + seed % 9 + (seed / 1260) % 5
        name = List.get(["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"], today) ?? "Monday"
        {
            text: "Weekdays are numbered Monday=0 to Sunday=6. Today is ${name} (${U64.to_str(today)}). What weekday number is ${U64.to_str(jump)} days later?",
            answer: (today + jump) % 7,
            hint: "Only the remainder of the jump divided by 7 moves the weekday.",
        }
    }
    4 => {
        every = 2 + level + seed % 3
        span = 30 + 10 * level + (seed % 4) * 5 + ((seed / 1260) % 3) * 5
        {
            text: "An event repeats every ${U64.to_str(every)} days starting on day 1. How many occurrences fall in days 1 to ${U64.to_str(span)} inclusive?",
            answer: (span - 1) / every + 1,
            hint: "Count day 1 itself, then one occurrence per full interval after it.",
        }
    }
    5 => {
        year = 2024 + level + seed % 7 + (seed / 1260) % 3
        {
            text: "How many days are in February, March and April ${U64.to_str(year)} combined?",
            answer: days_in_month(year, 2) + days_in_month(year, 3) + days_in_month(year, 4),
            hint: "March has 31 days and April 30; February depends on whether the year leaps.",
        }
    }
    _ => {
        year = 2024 + level + seed % 5
        years = 2 + level + seed % 3 + (seed / 1260) % 2
        {
            text: "How many days are there from 1 January ${U64.to_str(year)} to 1 January ${U64.to_str(year + years)}?",
            answer: day_number(year + years, 1, 1) - day_number(year, 1, 1),
            hint: "Each year adds 365 days, plus one for every 29 February in between.",
        }
    }
}

ch_grade : U64 -> Str
ch_grade = |score| {
    if score >= 1000 {
        "S"
    } else if score >= 800 {
        "A"
    } else if score >= 600 {
        "B"
    } else if score >= 400 {
        "C"
    } else if score >= 200 {
        "D"
    } else {
        "F"
    }
}

ch_hud : ChState -> Str
ch_hud = |s| {
    if ch_finished(s) {
        "DATE QUEST level=${U64.to_str(s.level)} finished SCORE=${U64.to_str(s.score)} DEBT=${U64.to_str(s.debt)} lives=${U64.to_str(s.lives)} streak=${U64.to_str(s.streak)} GRADE=${ch_grade(ch_net_score(s))} score=${U64.to_str(s.score)} grade=${ch_grade(ch_net_score(s))}"
    } else {
        "DATE QUEST level=${U64.to_str(s.level)} round=${U64.to_str(s.round)}/6 SCORE=${U64.to_str(s.score)} DEBT=${U64.to_str(s.debt)} lives=${U64.to_str(s.lives)} streak=${U64.to_str(s.streak)} tries=${U64.to_str(s.tries)} hints=${U64.to_str(s.hints)}/3"
    }
}

## The current question, or the win/lose banner once finished.
ch_prompt : ChState -> Str
ch_prompt = |s| {
    if s.lives == 0 {
        "DATE QUEST LOSE! SCORE=${U64.to_str(s.score)} DEBT=${U64.to_str(s.debt)} GRADE=${ch_grade(ch_net_score(s))} score=${U64.to_str(s.score)} grade=${ch_grade(ch_net_score(s))} | Type next for the easier level ${U64.to_str(ch_next_level(s))}, challenge to restart, or challenge off to exit. | ${ch_buttons_state(s)}"
    } else if s.round > 6 {
        "DATE QUEST WIN! SCORE=${U64.to_str(s.score)} DEBT=${U64.to_str(s.debt)} lives=${U64.to_str(s.lives)} GRADE=${ch_grade(ch_net_score(s))} score=${U64.to_str(s.score)} grade=${ch_grade(ch_net_score(s))} | Type next for the harder level ${U64.to_str(ch_next_level(s))}, challenge to restart, or challenge off to exit. | ${ch_buttons_state(s)}"
    } else {
        danger = if s.lives == 1 or s.tries == 1 { " DANGER: last try/life!" } else { "" }
        "Q${U64.to_str(s.round)}: ${ch_question(ch_qseed(s), s.level, s.round).text} (answer <n>)${danger} | ${ch_buttons_state(s)}"
    }
}

## Fresh start/restart (`challenge`): advances the run nonce whenever a
## run has been started before, and abandoning a progressed unfinished
## run adds 25 debt, so restart is neither a replay nor a free escape.
ch_start : Model, U64 -> Model
ch_start = |model, level| {
    capped = if level < 1 { 1 } else if level > 50 { 50 } else { level }
    old = ch_decode(model.game)
    abandoned = ch_active(model) and !ch_finished(old)
        and (old.round > 1 or old.tries < 3 or old.hinted == 1 or old.score > 0 or old.lives < 3)
    base_debt = if ch_active(model) and old.debt > model.quest_debt { old.debt } else { model.quest_debt }
    debt = if abandoned {
        if base_debt + 25 > 180 { 180 } else { base_debt + 25 }
    } else {
        base_debt
    }
    state = { level: capped, round: 1, score: 0, lives: 3, streak: 0, hinted: 0, tries: 3, seed: model.seed, hints: 0, run: model.quest_runs, debt: debt }
    {
        ..model,
        game: ch_encode(state),
        quest_debt: debt,
        quest_runs: if model.quest_runs >= 100000 { 100000 } else { model.quest_runs + 1 },
        last_msg: "DATE QUEST START ${ch_hud(state)} | ${ch_goal} | ${ch_prompt(state)}",
    }
}

## `next` after a finish: same run nonce (the level change already
## re-rolls the questions), level escalated on a win, eased on a loss.
ch_start_next : Model, ChState -> Model
ch_start_next = |model, old| {
    state = { level: ch_next_level(old), round: 1, score: 0, lives: 3, streak: 0, hinted: 0, tries: 3, seed: model.seed, hints: 0, run: old.run, debt: if old.debt > model.quest_debt { old.debt } else { model.quest_debt } }
    {
        ..model,
        game: ch_encode(state),
        last_msg: "DATE QUEST START ${ch_hud(state)} | ${ch_goal} | ${ch_prompt(state)}",
    }
}

ch_exit : Model -> Model
ch_exit = |model| {
    state = ch_decode(model.game)
    abandoned = !ch_finished(state)
        and (state.round > 1 or state.tries < 3 or state.hinted == 1 or state.score > 0 or state.lives < 3)
    base_debt = if state.debt > model.quest_debt { state.debt } else { model.quest_debt }
    debt = if abandoned {
        if base_debt + 25 > 180 { 180 } else { base_debt + 25 }
    } else {
        base_debt
    }
    {
        ..model,
        game: "",
        quest_debt: debt,
        last_msg: "DATE QUEST OFF SCORE=${U64.to_str(state.score)} DEBT=${U64.to_str(debt)} score=${U64.to_str(state.score)} | The calendar continues; type challenge to play again. | Buttons: [challenge] [help]",
    }
}

ch_hint : Model, ChState -> Model
ch_hint = |model, s| {
    question = ch_question(ch_qseed(s), s.level, s.round)
    if ch_finished(s) {
        { ..model, last_msg: "ERROR: date_quest_finished | ${ch_prompt(s)}" }
    } else if s.hinted == 1 {
        { ..model, last_msg: "HINT already used this round: ${question.hint} | ${ch_prompt(s)}" }
    } else if s.hints >= 3 {
        { ..model, last_msg: "ERROR: hint_cap_reached hints=3/3; no more hints this run | ${ch_prompt(s)}" }
    } else {
        paid = if s.score >= 30 { 30 } else { s.score }
        score = s.score - paid
        base_debt = if s.debt > model.quest_debt { s.debt } else { model.quest_debt }
        debt = if base_debt + (30 - paid) > 180 { 180 } else { base_debt + (30 - paid) }
        next = { ..s, score: score, hinted: 1, hints: s.hints + 1, debt: debt }
        { ..model, game: ch_encode(next), quest_debt: debt, last_msg: "HINT (-30) SCORE=${U64.to_str(score)} DEBT=${U64.to_str(debt)} hints=${U64.to_str(next.hints)}/3: ${question.hint} | ${ch_prompt(next)}" }
    }
}

ch_answer : Model, ChState, Str -> Model
ch_answer = |model, s, text| {
    parsed = ch_parse_num(text)
    question = ch_question(ch_qseed(s), s.level, s.round)
    if ch_finished(s) {
        { ..model, last_msg: "ERROR: date_quest_finished | ${ch_prompt(s)}" }
    } else if !parsed.ok {
        { ..model, last_msg: "ERROR: answer_needs_number | ${ch_prompt(s)}" }
    } else if parsed.value == question.answer {
        # Wrong tries already spent cut the gain (20 each) and a sloppy
        # correct answer does not build the streak; gains repay debt first.
        gross = 100 + 25 * (s.round - 1) + 10 * s.streak - 20 * (3 - s.tries)
        base_debt = if s.debt > model.quest_debt { s.debt } else { model.quest_debt }
        repaid = if gross >= base_debt { base_debt } else { gross }
        gain = gross - repaid
        debt = base_debt - repaid
        streak = if s.tries == 3 { s.streak + 1 } else { 0 }
        next = { ..s, round: s.round + 1, score: s.score + gain, streak: streak, hinted: 0, tries: 3, debt: debt }
        { ..model, game: ch_encode(next), quest_debt: debt, last_msg: "CORRECT +${U64.to_str(gain)} SCORE=${U64.to_str(next.score)} DEBT=${U64.to_str(debt)} score=${U64.to_str(next.score)} streak=${U64.to_str(next.streak)} | ${ch_prompt(next)}" }
    } else {
        direction = if parsed.value > question.answer { "TOO HIGH" } else { "TOO LOW" }
        tries_left = if s.tries > 0 { s.tries - 1 } else { 0 }
        if tries_left > 0 {
            next = { ..s, tries: tries_left, streak: 0 }
            danger = if tries_left == 1 or s.lives == 1 { " DANGER: last try/life!" } else { "" }
            { ..model, game: ch_encode(next), last_msg: "${direction}${danger} tries_left=${U64.to_str(tries_left)} lives=${U64.to_str(s.lives)} streak=0 | ${ch_prompt(next)}" }
        } else {
            lives = if s.lives > 0 { s.lives - 1 } else { 0 }
            next = { ..s, round: s.round + 1, lives: lives, streak: 0, hinted: 0, tries: 3 }
            danger = if lives == 1 and !ch_finished(next) { " DANGER: last life!" } else { "" }
            { ..model, game: ch_encode(next), last_msg: "${direction} OUT OF TRIES answer was ${U64.to_str(question.answer)} lives=${U64.to_str(lives)}${danger} | ${ch_prompt(next)}" }
        }
    }
}

## Challenge commands are intercepted before the calendar dispatch. When
## idle only `challenge`/`play` are claimed, so every calendar command
## (including `next`, `help` and `quit`) keeps its old meaning; while a
## run is active `quit`/`help` belong to the game, and `next` is claimed
## only once the run has finished, as the next-level button (harder
## after a win, easier after a loss).
ch_intercepts : Model, Str -> Bool
ch_intercepts = |model, command| {
    if command == "challenge" {
        Bool.True
    } else if !ch_active(model) {
        Bool.False
    } else if command == "answer" or command == "hint" or command == "quit" or command == "help" {
        Bool.True
    } else if command == "next" {
        ch_finished(ch_decode(model.game))
    } else {
        ch_parse_num(command).ok
    }
}

ch_handle : Model, Str, List(Str) -> Model
ch_handle = |model, command, args| {
    extra = { ..model, last_msg: "ERROR: extra_words ${command} | ${ch_buttons(model)}" }
    if command == "challenge" {
        option = lower_str(arg(args, 0))
        if List.is_empty(args) {
            ch_start(model, 1)
        } else if List.len(args) > 1 {
            extra
        } else if option == "off" {
            if ch_active(model) {
                ch_exit(model)
            } else {
                { ..model, last_msg: "ERROR: date_quest_not_running; type challenge to start | ${ch_buttons(model)}" }
            }
        } else if option == "help" {
            { ..model, last_msg: ch_help(model) }
        } else {
            { ..model, last_msg: "ERROR: unknown_challenge_option ${option}; use challenge, challenge off or challenge help | ${ch_buttons(model)}" }
        }
    } else {
        state = ch_decode(model.game)
        match command {
            "quit" => if List.is_empty(args) { ch_exit(model) } else { extra }
            "help" => if List.is_empty(args) { { ..model, last_msg: ch_help(model) } } else { extra }
            "hint" => if List.is_empty(args) { ch_hint(model, state) } else { extra }
            "next" => if List.is_empty(args) { ch_start_next(model, state) } else { extra }
            "answer" =>
                if List.len(args) > 1 {
                    extra
                } else {
                    ch_answer(model, state, arg(args, 0))
                }
            _ => if List.is_empty(args) { ch_answer(model, state, command) } else { extra }
        }
    }
}

## Count a step and drop the export listing from the next view.
done : Model -> Model
done = |model| { ..model, exported: Bool.False, steps: model.steps + 1 }

handle_add : Model, List(Str) -> Model
handle_add = |model, args| {
    date = parse_dash_date(arg(args, 0))
    time = parse_hhmm(arg(args, 1))
    minutes = RocText.digits_u64_or(arg(args, 2), 12, 0)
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

## Create a pinned-zone event from an exact annotated instant. CAL1–3
## store wall minutes and choose the first repeated-hour occurrence. The
## second fold cannot be stored losslessly; refuse it instead of shifting
## the event by an hour. The normal creation/host scheduling path is shared.
handle_add_ixdtf : Model, List(Str) -> Model
handle_add_ixdtf = |model, args| match parse_ixdtf_instant(arg(args, 0)) {
    Err(reason) => { ..model, last_msg: "ERROR: ixdtf_${reason}" }
    Ok(stamp) => {
        title = join_from(args, 2)
        minutes = RocText.digits_u64_or(arg(args, 1), 12, 0)
        if title == "" {
            { ..model, last_msg: "ERROR: missing_title" }
        } else if to_utc(stamp.zone, stamp.local) != stamp.utc {
            { ..model, last_msg: "ERROR: ixdtf_UNREPRESENTABLE_FOLD" }
        } else {
            add_event_zoned(model, stamp.local, minutes, Bool.False, title, stamp.zone)
        }
    }
}

handle_allday : Model, List(Str) -> Model
handle_allday = |model, args| {
    date = parse_dash_date(arg(args, 0))
    days = RocText.digits_u64_or(arg(args, 1), 12, 0)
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
add_event = |model, start, duration, all_day, title| add_event_zoned(model, start, duration, all_day, title, "")

add_event_zoned : Model, U64, U64, Bool, Str, Str -> Model
add_event_zoned = |model, start, duration, all_day, title, zone| {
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
        bysetpos: [],
        exdates: [],
        rdates: [],
        exceptions: [],
        has_alarm: Bool.False,
        lead: 0,
        tzid: zone,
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
    } else if List.any(model.events, |e| e.uid == uid and !List.is_empty(e.exceptions)) {
        { ..model, last_msg: "ERROR: recurrence_exceptions_edit_unsupported" }
    } else if freq != "DAILY" and freq != "WEEKLY" and freq != "MONTHLY" and freq != "YEARLY" {
        { ..model, last_msg: "ERROR: invalid_frequency" }
    } else {
        opts = repeat_options(List.drop_first(args, 2), { ok: Bool.True, problem: "", freq: freq, interval: 1, count: 0, until: 0, byday: [], bysetpos: [] })
        if !opts.ok {
            { ..model, last_msg: "ERROR: ${opts.problem}" }
        } else if opts.count > 0 and opts.until > 0 {
            { ..model, last_msg: "ERROR: count_and_until" }
        } else if opts.freq != "WEEKLY" and !List.is_empty(opts.byday) {
            { ..model, last_msg: "ERROR: on_needs_weekly" }
        } else {
            events = List.map(model.events, |e| {
                if e.uid == uid {
                    { ..e, freq: opts.freq, interval: opts.interval, count: opts.count, until: opts.until, byday: opts.byday, bysetpos: [] }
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
            n = RocText.digits_u64_or(value, 12, 0)
            if n == 0 { { ..acc, ok: Bool.False, problem: "invalid_every" } } else { repeat_options(rest, { ..acc, interval: n }) }
        } else if key == "count" {
            n = RocText.digits_u64_or(value, 12, 0)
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
    } else if List.any(model.events, |e| e.uid == uid and !List.is_empty(e.exceptions)) {
        { ..model, last_msg: "ERROR: recurrence_exceptions_edit_unsupported" }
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
    if List.len(bytes) != 7 or RocText.byte_at(bytes, 4) != 45 {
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
    days = if arg(args, 1) == "" { 7 } else { RocText.digits_u64_or(arg(args, 1), 12, 0) }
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
    lead = RocText.digits_u64_or(value, 12, max_lead + 1)
    if !has_event(model, uid) {
        { ..model, last_msg: "ERROR: unknown_event ${uid}" }
    } else if lower_str(value) == "off" {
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
                    reschedule({ ..after, has_now: Bool.True, now_ms: RocNum.max_u64(now, model.now_ms) })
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
        } else if cap == "schedule" and RocJson.get_string_or(event, "event", "") == "fired" {
            sid = RocJson.get_string_or(event, "id", "")
            match List.find_first(model.scheduled, |a| a.sid == sid) {
                Err(_) => model
                Ok(alarm) => {
                    rest = List.keep_if(model.scheduled, |a| a.sid != sid)
                    advanced = { ..model, scheduled: rest, has_now: Bool.True, now_ms: RocNum.max_u64(model.now_ms, alarm.at) }
                    current = alarm_occurrences(model, alarm)
                    # A host fire can race with a local cancellation or lead
                    # change before the next time.now response. Never display
                    # an obsolete reminder or count it as delivered.
                    if List.is_empty(current) {
                        done(reschedule(advanced))
                    } else {
                        fired = { ..advanced, fired: model.fired + 1, last_msg: alarm_message(alarm, current) }
                        done(reschedule(fired))
                    }
                }
            }
        } else {
            model
        }
    }
}

alarm_occurrences : Model, Alarm -> List(Occurrence)
alarm_occurrences = |model, alarm| match List.find_first(model.events, |e| e.uid == alarm.uid) {
    Err(_) => []
    Ok(e) => {
        expected = alarm.at / 60000 + epoch_minute + e.lead
        if !e.has_alarm or alarm.at % 60000 != 0 or alarm.start != expected or alarm.start >= day_number(10000, 1, 1) * minutes_per_day {
            []
        } else {
            window_occurrences([e], alarm.start, alarm.start + 1)
        }
    }
}

# One host schedule per series/start. When two original identities collide,
# list their titles in the same reminder, rather than silently dropping one.
alarm_message : Alarm, List(Occurrence) -> Str
alarm_message = |alarm, current| {
    count = List.len(current)
    summary = Str.join_with(List.map(List.take_first(current, 4), |o| o.summary), " | ")
    extra = if count > 4 { " (+${U64.to_str(count - 4)} more)" } else { "" }
    when = "${fmt_date(alarm.start / minutes_per_day)} ${fmt_hhmm(alarm.start % minutes_per_day)}"
    Line.format_line("ALARM ${alarm.uid} ${summary}${extra} at ${when}")
}

## The next fire of one alarmed event after `now_ms`, within the horizon.
next_fire : Event, U64 -> List({ uid : Str, at : U64, start : U64 })
next_fire = |e, now_ms| {
    from = now_ms / 60000 + 1 + epoch_minute + e.lead
    match List.first(window_occurrences([e], from, from + horizon_minutes)) {
        Ok(occ) => [{ uid: e.uid, at: (occ.start - e.lead - epoch_minute) * 60000, start: occ.start }]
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

# --- Time zones ------------------------------------------------------------

## The IANA tzdb release the pinned rules were checked against.
tzdb_version : Str
tzdb_version = PinnedZone.tzdb_version

## `zone <uid> <tzid>` keeps the event's wall-clock time and reads it in that
## zone from now on; `zone <uid> utc` reads it as UTC again.
handle_zone : Model, List(Str) -> Model
handle_zone = |model, args| {
    uid = arg(args, 0)
    name = arg(args, 1)
    zone = if utc_zone(name) { "" } else { canonical_zone(name) }
    match List.find_first(model.events, |e| e.uid == uid) {
        Err(_) => { ..model, last_msg: "ERROR: unknown_event ${uid}" }
        Ok(e) =>
            if !List.is_empty(e.exceptions) {
                { ..model, last_msg: "ERROR: recurrence_exceptions_edit_unsupported" }
            } else if e.all_day {
                { ..model, last_msg: "ERROR: all_day_has_no_zone" }
            } else if zone == "" and !utc_zone(name) {
                { ..model, last_msg: "ERROR: unknown_zone ${Line.format_line(name)}" }
            } else if zone != "" and civil_from_days(e.start / minutes_per_day).year < zone_since(zone) {
                { ..model, last_msg: "ERROR: before_zone_rules ${zone}" }
            } else {
                events = List.map(model.events, |x| if x.uid == uid { { ..x, tzid: zone } } else { x })
                shown = if zone == "" { "UTC" } else { zone }
                { ..model, events: events, last_msg: "ZONE ${uid} ${shown}" }
            }
    }
}

Zone : PinnedZone.Zone

zones = PinnedZone.zones
canonical_zone = PinnedZone.canonical_zone
zone_named = PinnedZone.zone_named
zone_since = PinnedZone.zone_since
nth_weekday = PinnedZone.nth_weekday
dst_bounds = PinnedZone.dst_bounds
to_utc = PinnedZone.to_utc
to_local = PinnedZone.to_local

## An RFC 9557 (IXDTF) timestamp for a wall-clock minute in a pinned zone,
## such as `2026-03-08T03:30:00-04:00[America/New_York]` (#22988). The
## minute is read as `to_utc` reads it, so a time the spring change skips is
## written at the wall time it lands on and a repeated autumn time as its
## first, daylight instance. A zone outside the pinned table is read as UTC
## and written with `Z` and no suffix.
ixdtf_text : Str, U64 -> Str
ixdtf_text = |zone, local| match zone_named(zone) {
    Err(_) => "${fmt_date(local / minutes_per_day)}T${fmt_hhmm(local % minutes_per_day)}:00Z"
    Ok(_) => {
        utc = to_utc(zone, local)
        wall = to_local(zone, utc)
        ahead = wall >= utc
        size = if ahead { wall - utc } else { utc - wall }
        "${fmt_date(wall / minutes_per_day)}T${fmt_hhmm(wall % minutes_per_day)}:00${fmt_ixdtf_offset(ahead, size)}[${zone}]"
    }
}

## `+HH:MM` or `-HH:MM`; a zero offset is `+00:00` (RFC 3339 keeps `-00:00`
## for an unknown local offset).
fmt_ixdtf_offset : Bool, U64 -> Str
fmt_ixdtf_offset = |ahead, minutes| {
    sign = if ahead { "+" } else { "-" }
    "${sign}${pad2(minutes / 60)}:${pad2(minutes % 60)}"
}

## Read `YYYY-MM-DDTHH:MM[:SS](Z|+HH:MM|-HH:MM)[Zone]` (the zone suffix may
## carry the RFC 9557 critical flag `!`) back to a wall-clock minute in a
## pinned zone. With a numeric offset the zone must have that offset at that
## instant, so a time the spring change skips, or any other mismatch, is
## refused as `INCONSISTENT` instead of silently picking a side. `Z` names
## the instant only, and the wall time comes from the zone. Seconds must be
## zero, because the calendar keeps minutes.
parse_ixdtf : Str -> Try({ zone : Str, local : U64 }, Str)
parse_ixdtf = |text| match parse_ixdtf_instant(text) {
    Ok(stamp) => Ok({ zone: stamp.zone, local: stamp.local })
    Err(reason) => Err(reason)
}

parse_ixdtf_instant : Str -> Try({ zone : Str, local : U64, utc : U64 }, Str)
parse_ixdtf_instant = PinnedZone.parse_ixdtf_instant

## `+HHMM` or `-HHMM`.
fmt_offset : Bool, U64 -> Str
fmt_offset = |ahead, minutes| {
    sign = if ahead or minutes == 0 { "+" } else { "-" }
    "${sign}${pad2(minutes / 60)}${pad2(minutes % 60)}"
}

## The zone's daylight offset as a direction and a size.
dst_offset : Zone -> { ahead : Bool, minutes : U64 }
dst_offset = |z| {
    if z.east {
        { ahead: Bool.True, minutes: z.std + z.save }
    } else if z.std >= z.save {
        { ahead: Bool.False, minutes: z.std - z.save }
    } else {
        { ahead: Bool.True, minutes: z.save - z.std }
    }
}

## The `RRULE` for one yearly transition. A transition past midnight moves
## to the next weekday and names its days of the month, which every pinned
## zone keeps inside one month.
transition_rule : U64, U64, U64, U64 -> Str
transition_rule = |mon, week, wd, time| {
    if time < minutes_per_day {
        ordinal = if week >= 5 { "-1" } else { U64.to_str(week) }
        "RRULE:FREQ=YEARLY;BYMONTH=${U64.to_str(mon)};BYDAY=${ordinal}${code_of(wd)}"
    } else {
        shift = time / minutes_per_day
        first = 7 * (week - 1) + 1 + shift
        days = List.map(List.map_with_index(List.repeat(0, 7), |_x, i| i), |i| U64.to_str(first + i))
        "RRULE:FREQ=YEARLY;BYMONTH=${U64.to_str(mon)};BYDAY=${code_of((wd + shift) % 7)};BYMONTHDAY=${Str.join_with(days, ",")}"
    }
}

## A `VTIMEZONE` for a pinned zone, written from the same rules the app reads.
vtimezone_lines : Str -> List(Str)
vtimezone_lines = |name| match zone_named(name) {
    Err(_) => []
    Ok(z) => {
        std_offset = fmt_offset(z.east, z.std)
        if z.save == 0 {
            [
                "BEGIN:VTIMEZONE",
                "TZID:${z.name}",
                "BEGIN:STANDARD",
                "DTSTART:${fmt_local_stamp(day_number(z.since, 1, 1) * minutes_per_day)}",
                "TZOFFSETFROM:${std_offset}",
                "TZOFFSETTO:${std_offset}",
                "END:STANDARD",
                "END:VTIMEZONE",
            ]
        } else {
            daylight = dst_offset(z)
            dst_text = fmt_offset(daylight.ahead, daylight.minutes)
            bounds = dst_bounds(z, z.since)
            [
                "BEGIN:VTIMEZONE",
                "TZID:${z.name}",
                "BEGIN:DAYLIGHT",
                "DTSTART:${fmt_local_stamp(bounds.start)}",
                "TZOFFSETFROM:${std_offset}",
                "TZOFFSETTO:${dst_text}",
                transition_rule(z.smon, z.sweek, z.sday, z.stime),
                "END:DAYLIGHT",
                "BEGIN:STANDARD",
                "DTSTART:${fmt_local_stamp(bounds.end)}",
                "TZOFFSETFROM:${dst_text}",
                "TZOFFSETTO:${std_offset}",
                transition_rule(z.emon, z.eweek, z.eday, z.etime),
                "END:STANDARD",
                "END:VTIMEZONE",
            ]
        }
    }
}

# --- Line-mode import ------------------------------------------------------

## `ics <line>` collects one content line at a time, so a line-mode shell can
## paste a calendar; `END:VCALENDAR` imports what was collected.
handle_ics_line : Model, Str -> Model
handle_ics_line = |model, line| {
    pending = List.append(model.pending, line)
    if upper_str(RocText.text_of(trim_bytes(Str.to_utf8(line)))) == "END:VCALENDAR" {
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
    masters = List.keep_if(drafts, |d| !d.has_recurrence_id)
    detached = List.keep_if(drafts, |d| d.has_recurrence_id)
    admitted = List.fold(masters, { tally: { model: model, added: 0, replaced: 0, skipped: 0, reasons: [] }, accepted: [] }, |acc, d| {
        next = admit_draft(acc.tally, d)
        accepted = if next.added + next.replaced > acc.tally.added + acc.tally.replaced and d.uid != "" { List.append(acc.accepted, d.uid) } else { acc.accepted }
        { tally: next, accepted: accepted }
    })
    tally = List.fold(detached, admitted.tally, |acc, d| admit_exception(acc, d, masters, detached, admitted.accepted))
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
    start_zone: "",
    end_zone: "",
    ex_raw: [],
    r_raw: [],
    has_recurrence_id: Bool.False,
    recurrence_id: 0,
    recurrence_is_date: Bool.False,
    recurrence_zone: "",
    has_sequence: Bool.False,
    cancelled: Bool.False,
    exact_utc_start: Bool.False,
    exact_utc_end: Bool.False,
    exact_date_start: Bool.False,
    exact_date_end: Bool.False,
    exact_named_start: Bool.False,
    exact_named_end: Bool.False,
}

## Split on LF and drop a trailing CR from each physical line.
split_lines : List(U8), U64, U64, List(U8), List(List(U8)) -> List(List(U8))
split_lines = |bytes, idx, len, current, acc| {
    if idx >= len {
        if List.is_empty(current) { acc } else { List.append(acc, strip_cr(current)) }
    } else {
        b = RocText.byte_at(bytes, idx)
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
    if len > 0 and RocText.byte_at(line, len - 1) == 13 { List.drop_last(line, 1) } else { line }
}

## RFC 5545 section 3.1: a line that starts with a space or a tab continues
## the line before it, without that first character.
unfold : List(List(U8)), List(List(U8)) -> List(List(U8))
unfold = |lines, acc| match List.first(lines) {
    Err(_) => acc
    Ok(line) => {
        rest = List.drop_first(lines, 1)
        first = RocText.byte_at(line, 0)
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
        { key: RocText.text_of(upper_bytes(pair.left)), value: RocText.text_of(unquote(pair.right)) }
    })
    { name: RocText.text_of(name), params: params, value: RocText.text_of(value) }
}

find_unquoted_colon : List(U8), U64, U64, Bool -> U64
find_unquoted_colon = |line, idx, len, quoted| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(line, idx)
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
    if len >= 2 and RocText.byte_at(bytes, 0) == 34 and RocText.byte_at(bytes, len - 1) == 34 {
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
                { ..draft, has_start: Bool.True, all_day: stamp.all_day, start: stamp.minute, start_zone: stamp.zone, exact_utc_start: exact_utc_stamp(prop.value) and !List.any(prop.params, |p| p.key == "TZID"), exact_date_start: stamp.all_day and exact_date_property(prop), exact_named_start: exact_named_property(prop, stamp) }
            } else {
                note_problem(draft, stamp.problem)
            }
        }
        "DTEND" => {
            stamp = parse_stamp(prop)
            if stamp.ok {
                { ..draft, has_end: Bool.True, end: stamp.minute, end_zone: stamp.zone, exact_utc_end: exact_utc_stamp(prop.value) and !List.any(prop.params, |p| p.key == "TZID"), exact_date_end: stamp.all_day and exact_date_property(prop), exact_named_end: exact_named_property(prop, stamp) }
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
        # Explicit dates are separate from RRULE COUNT/UNTIL. Reject an
        # entire event if any value is unrepresentable at minute precision.
        "RDATE" => {
            values = split_bytes(Str.to_utf8(prop.value), 44)
            kind = upper_str(param_value(prop, "VALUE"))
            if (kind != "" and kind != "DATE" and kind != "DATE-TIME") or List.len(values) + List.len(draft.r_raw) > 512 {
                note_problem(draft, "rdate")
            } else {
                List.fold(values, draft, |d, value| {
                    stamp = parse_stamp({ name: "RDATE", params: prop.params, value: RocText.text_of(value) })
                    exact_minute = stamp.all_day or (RocText.byte_at(value, 13) == 48 and RocText.byte_at(value, 14) == 48)
                    if stamp.ok and exact_minute and stamp.all_day == (kind == "DATE") and (param_value(prop, "TZID") == "" or (!stamp.all_day and List.len(value) == 15)) {
                        { ..d, r_raw: List.append(d.r_raw, stamp) }
                    } else {
                        note_problem(d, "rdate")
                    }
                })
            }
        }
        "RECURRENCE-ID" => {
            marked = { ..draft, has_recurrence_id: Bool.True }
            stamp = parse_stamp(prop)
            if draft.has_recurrence_id or List.any(prop.params, |p| p.key == "RANGE") or !stamp.ok or !(if stamp.all_day { exact_date_property(prop) } else if stamp.zone != "" { exact_named_property(prop, stamp) } else { exact_utc_stamp(prop.value) and !List.any(prop.params, |p| p.key == "TZID") }) {
                note_problem(marked, "recurrence_id")
            } else {
                { ..marked, recurrence_id: stamp.minute, recurrence_is_date: stamp.all_day, recurrence_zone: stamp.zone }
            }
        }
        "STATUS" => { ..draft, cancelled: upper_str(prop.value) == "CANCELLED" }
        "SEQUENCE" => { ..draft, has_sequence: Bool.True }
        "EXDATE" => {
            values = split_bytes(Str.to_utf8(prop.value), 44)
            List.fold(values, draft, |d, value| {
                stamp = parse_stamp({ name: "EXDATE", params: prop.params, value: RocText.text_of(value) })
                if stamp.ok {
                    { ..d, ex_raw: List.append(d.ex_raw, { minute: stamp.minute, zone: stamp.zone }) }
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
        before = RocText.byte_at(bytes, 0) == 45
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

## A date (`VALUE=DATE` or eight digits), a floating date-time, a UTC
## date-time, or a local date-time in a pinned zone. A `TZID` outside the
## pinned table is refused with its name rather than read as UTC.
parse_stamp : Property -> Stamp
parse_stamp = |prop| {
    tzid = param_value(prop, "TZID")
    bytes = Str.to_utf8(prop.value)
    len = List.len(bytes)
    date = parse_compact_date(bytes)
    if !date.ok {
        { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "bad_date", zone: "" }
    } else if len == 8 {
        { ok: Bool.True, all_day: Bool.True, minute: date.value * minutes_per_day, problem: "", zone: "" }
    } else if (len == 15 or len == 16) and RocText.byte_at(bytes, 8) == 84 {
        utc = len == 16 and RocText.byte_at(bytes, 15) == 90
        hour = digits(bytes, 9, 2)
        minute = digits(bytes, 11, 2)
        second = digits(bytes, 13, 2)
        zone = if utc or tzid == "" or utc_zone(tzid) { "" } else { canonical_zone(tzid) }
        if len == 16 and !utc {
            { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "bad_date", zone: "" }
        } else if !hour.ok or !minute.ok or !second.ok or hour.value > 23 or minute.value > 59 or second.value > 60 {
            { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "bad_time", zone: "" }
        } else if !utc and tzid != "" and !utc_zone(tzid) and zone == "" {
            { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "tzid:${Line.format_line(tzid)}", zone: "" }
        } else {
            { ok: Bool.True, all_day: Bool.False, minute: date.value * minutes_per_day + hour.value * 60 + minute.value, problem: "", zone: zone }
        }
    } else {
        { ok: Bool.False, all_day: Bool.False, minute: 0, problem: "bad_date", zone: "" }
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
    start = if RocText.byte_at(bytes, 0) == 43 { 1 } else { 0 }
    if len < start + 2 or RocText.byte_at(bytes, start) != 80 {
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
        b = RocText.byte_at(bytes, idx)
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
    } else if draft.start_zone != "" and civil_from_days(draft.start / minutes_per_day).year < zone_since(draft.start_zone) {
        "tzid_history:${draft.start_zone}"
    } else if List.any(draft.r_raw, |x| x.all_day != draft.all_day or x.zone != draft.start_zone or (x.zone != "" and (civil_from_days(x.minute / minutes_per_day).year < zone_since(x.zone) or !wall_time_exists(x.zone, x.minute)))) {
        # A different clock can lose an explicit instant in a repeated hour
        # when converted to the event clock. Refuse until exact representation
        # is available, rather than silently change the recurrence set.
        "rdate"
    } else if !rule.ok {
        rule.problem
    } else if !List.is_empty(rule.bysetpos) and (rule.freq != "MONTHLY" or List.is_empty(rule.byday)) {
        "rrule:BYSETPOS"
    } else if rule.freq != "WEEKLY" and !(rule.freq == "MONTHLY" and !List.is_empty(rule.bysetpos)) and !List.is_empty(rule.byday) {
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
        zone = draft.start_zone
        start_utc = to_utc(zone, draft.start)
        end_utc = to_utc(draft.end_zone, draft.end)
        duration = if draft.has_duration {
            draft.duration
        } else if draft.has_end and end_utc > start_utc {
            end_utc - start_utc
        } else if draft.all_day {
            minutes_per_day
        } else {
            0
        }
        fresh = fresh_uid(model.events, model.next_id)
        uid = if draft.uid == "" { fresh.uid } else { draft.uid }
        until = if rule.until == 0 {
            0
        } else if zone != "" {
            to_local(zone, rule.until)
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
            bysetpos: rule.bysetpos,
            exdates: List.fold(draft.ex_raw, draft.exdates, |acc, x| {
                insert_sorted_unique(acc, if x.zone == zone { x.minute } else { to_local(zone, to_utc(x.zone, x.minute)) })
            }),
            rdates: List.fold(draft.r_raw, [], |acc, x| insert_sorted_unique(acc, x.minute)),
            exceptions: [],
            has_alarm: draft.has_alarm,
            lead: draft.lead,
            tzid: zone,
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

# Detached-instance profiles preserve exact UTC, DATE or same named wall time.
# Pinned-zone gaps, pre-rule dates, ranges and detached alarms remain refused.
exact_utc_stamp : Str -> Bool
exact_utc_stamp = |value| {
    bytes = Str.to_utf8(value)
    List.len(bytes) == 16 and RocText.byte_at(bytes, 13) == 48 and RocText.byte_at(bytes, 14) == 48 and Str.ends_with(value, "Z")
}

exact_date_property : Property -> Bool
exact_date_property = |prop| {
    upper_str(param_value(prop, "VALUE")) == "DATE" and List.len(Str.to_utf8(prop.value)) == 8 and !List.any(prop.params, |p| p.key == "TZID")
}

exact_named_property : Property, Stamp -> Bool
exact_named_property = |prop, stamp| {
    bytes = Str.to_utf8(prop.value)
    kind = upper_str(param_value(prop, "VALUE"))
    stamp.zone != "" and !stamp.all_day and (kind == "" or kind == "DATE-TIME") and List.len(bytes) == 15 and RocText.byte_at(bytes, 13) == 48 and RocText.byte_at(bytes, 14) == 48 and named_wall_valid(stamp.zone, stamp.minute)
}

named_wall_valid : Str, U64 -> Bool
named_wall_valid = |zone, minute| civil_from_days(minute / minutes_per_day).year >= zone_since(zone) and wall_time_exists(zone, minute)

skip_exception : Tally -> Tally
skip_exception = |tally| {
    ..tally,
    skipped: tally.skipped + 1,
    reasons: if List.any(tally.reasons, |r| r == "recurrence_id") { tally.reasons } else { List.append(tally.reasons, "recurrence_id") },
}

admit_exception : Tally, Draft, List(Draft), List(Draft), List(Str) -> Tally
admit_exception = |tally, d, masters, detached, accepted| {
    duplicate = List.len(List.keep_if(detached, |other| other.uid == d.uid and other.recurrence_id == d.recurrence_id)) != 1
    same_masters = List.keep_if(masters, |m| m.uid == d.uid)
    master_count = List.len(same_masters)
    exact_master = List.all(same_masters, |m| if d.recurrence_is_date { m.exact_date_start and (!m.has_end or m.exact_date_end) } else if d.recurrence_zone != "" { m.start_zone == d.recurrence_zone and m.exact_named_start and (!m.has_end or (m.end_zone == d.recurrence_zone and m.exact_named_end)) } else { m.exact_utc_start and (!m.has_end or m.exact_utc_end) })
    group_count = List.len(List.keep_if(detached, |other| other.uid == d.uid))
    # An explicit local import may address a previously normalized master.
    # If a master was present in this file it must have passed admission;
    # never silently fall back to the older event on an invalid replacement.
    # SEQUENCE is not persisted; refuse versioned standalone updates rather
    # than pretend to resolve their publication ordering.
    standalone = master_count == 0
    master_ok = if standalone { !d.has_sequence } else { master_count == 1 and exact_master and List.any(accepted, |uid| uid == d.uid) }
    if d.uid == "" or d.problem != "" or duplicate or !master_ok or group_count > 366 or d.rrule != "" or !List.is_empty(d.ex_raw) or !List.is_empty(d.r_raw) or d.has_alarm {
        skip_exception(tally)
    } else {
        match List.find_first(tally.model.events, |e| e.uid == d.uid) {
            Err(_) => skip_exception(tally)
            Ok(master) => {
                original = d.recurrence_id
                prior = List.any(master.exceptions, |x| x.original == original)
                valid_master_clock = master.tzid == "" or named_wall_valid(master.tzid, master.start)
                allowed = valid_master_clock and master.tzid == d.recurrence_zone and master.all_day == d.recurrence_is_date and (master.freq != "" or !List.is_empty(master.rdates)) and (prior or List.len(master.exceptions) < 366) and List.any(wall_occurrences(master, original, original + 1), |m| m == original)
                start_utc = to_utc(d.start_zone, d.start)
                end_utc = to_utc(d.end_zone, d.end)
                duration = if d.has_duration { d.duration } else if d.has_end and end_utc > start_utc { end_utc - start_utc } else { master.duration }
                exact_start = if master.all_day { d.exact_date_start } else if master.tzid != "" { d.exact_named_start } else { d.exact_utc_start }
                exact_end = if master.all_day { d.exact_date_end } else if master.tzid != "" { d.exact_named_end } else { d.exact_utc_end }
                valid_move = d.has_start and exact_start and d.all_day == master.all_day and d.start_zone == master.tzid and (!d.has_end or (exact_end and d.end_zone == master.tzid and end_utc > start_utc)) and !(d.has_end and d.has_duration) and duration > 0 and (!master.all_day or duration % minutes_per_day == 0) and duration <= 18446744073709551615 - start_utc
                if !allowed or (!d.cancelled and !valid_move) {
                    skip_exception(tally)
                } else {
                    exception : CalendarException
                    exception = if d.cancelled { { original: original, start: original, duration: master.duration, summary: master.summary, cancelled: Bool.True } } else { { original: original, start: d.start, duration: duration, summary: if d.summary == "" { master.summary } else { d.summary }, cancelled: Bool.False } }
                    remaining = List.keep_if(master.exceptions, |x| x.original != original)
                    exceptions = List.sort_with(List.append(remaining, exception), |a, b| if a.original < b.original { Before } else if a.original > b.original { After } else { Same })
                    model = tally.model
                    events = List.map(model.events, |e| if e.uid == master.uid { { ..e, exceptions: exceptions } } else { e })
                    { ..tally, model: { ..model, events: events }, added: tally.added + (if prior { 0 } else { 1 }), replaced: tally.replaced + (if prior { 1 } else { 0 }) }
                }
            }
        }
    }
}

no_rule : Rule
no_rule = { ok: Bool.True, problem: "", freq: "", interval: 1, count: 0, until: 0, byday: [], bysetpos: [] }

## The `RRULE` parts this slice expands. Any other part, or a `BYDAY` entry
## with an ordinal such as `2MO`, is refused by name.
parse_rrule : List(U8) -> Rule
parse_rrule = |bytes| {
    parts = split_bytes(bytes, 59)
    rule = List.fold(parts, { ok: Bool.True, problem: "", freq: "", interval: 1, count: 0, until: 0, byday: [], bysetpos: [] }, |acc, part| {
        if !acc.ok or List.is_empty(part) {
            acc
        } else {
            pair = split_once(part, 61)
            key = RocText.text_of(upper_bytes(pair.left))
            value = upper_bytes(pair.right)
            match key {
                "FREQ" => {
                    freq = RocText.text_of(value)
                    if freq == "DAILY" or freq == "WEEKLY" or freq == "MONTHLY" or freq == "YEARLY" {
                        { ..acc, freq: freq }
                    } else {
                        { ..acc, ok: Bool.False, problem: "rrule:FREQ=${Line.format_line(freq)}" }
                    }
                }
                "INTERVAL" => {
                    n = RocText.digits_u64_or(RocText.text_of(value), 12, 0)
                    if n == 0 { { ..acc, ok: Bool.False, problem: "rrule:INTERVAL" } } else { { ..acc, interval: n } }
                }
                "COUNT" => {
                    n = RocText.digits_u64_or(RocText.text_of(value), 12, 0)
                    if n == 0 { { ..acc, ok: Bool.False, problem: "rrule:COUNT" } } else { { ..acc, count: n } }
                }
                "UNTIL" => {
                    stamp = parse_stamp({ name: "UNTIL", params: [], value: RocText.text_of(value) })
                    if stamp.ok { { ..acc, until: stamp.minute } } else { { ..acc, ok: Bool.False, problem: "rrule:UNTIL" } }
                }
                "BYDAY" => {
                    days = parse_byday(value)
                    if days.ok { { ..acc, byday: days.days } } else { { ..acc, ok: Bool.False, problem: "rrule:BYDAY" } }
                }
                "BYSETPOS" => {
                    positions = parse_bysetpos(value)
                    if positions.ok and List.is_empty(acc.bysetpos) { { ..acc, bysetpos: positions.values } }
                    else { { ..acc, ok: Bool.False, problem: "rrule:BYSETPOS" } }
                }
                "WKST" => if RocText.text_of(value) == "MO" { acc } else { { ..acc, ok: Bool.False, problem: "rrule:WKST" } }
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
        code = RocText.text_of(part)
        index = index_of_code(weekday_codes, code, 0)
        if !acc.ok or index >= 7 {
            { ok: Bool.False, days: [] }
        } else {
            { ok: Bool.True, days: insert_sorted_unique(acc.days, index) }
        }
    })
}

parse_bysetpos : List(U8) -> { ok : Bool, values : List(I64) }
parse_bysetpos = |bytes| {
    parts = split_bytes(bytes, 44)
    List.fold(parts, { ok: !List.is_empty(parts) and List.len(parts) <= 366, values: [] }, |acc, part| {
        sign = RocText.byte_at(part, 0)
        position_digits = if sign == 43 or sign == 45 { List.drop_first(part, 1) } else { part }
        magnitude = RocText.digits_u64_or(RocText.text_of(position_digits), 3, 0)
        if !acc.ok or magnitude == 0 or magnitude > 366 {
            { ok: Bool.False, values: [] }
        } else {
            pos = if sign == 45 { -U64.to_i64_wrap(magnitude) } else { U64.to_i64_wrap(magnitude) }
            values = if List.any(acc.values, |p| p == pos) { acc.values } else { List.append(acc.values, pos) }
            { ok: Bool.True, values }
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
unescape_text = |text| RocText.text_of(unescape_loop(Str.to_utf8(text), 0, []))

unescape_loop : List(U8), U64, List(U8) -> List(U8)
unescape_loop = |bytes, idx, acc| {
    if idx >= List.len(bytes) {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 92 and idx + 1 < List.len(bytes) {
            next = RocText.byte_at(bytes, idx + 1)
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
    used_zones = List.fold(events, [], |acc, e| if e.tzid == "" or List.any(acc, |z| z == e.tzid) { acc } else { List.append(acc, e.tzid) })
    timezones = List.fold(used_zones, [], |acc, z| List.concat(acc, vtimezone_lines(z)))
    body = List.fold(events, [], |acc, e| List.concat(List.concat(acc, event_lines(e)), List.fold(e.exceptions, [], |lines, x| List.concat(lines, exception_lines(e.uid, e.all_day, e.tzid, x)))))
    lines = List.concat(List.concat(List.concat(header, timezones), body), ["END:VCALENDAR"])
    Str.join_with(List.map(lines, fold_line), "")
}

event_lines : Event -> List(Str)
event_lines = |e| {
    start_line = if e.all_day {
        "DTSTART;VALUE=DATE:${fmt_ics_date(e.start / minutes_per_day)}"
    } else if e.tzid != "" {
        "DTSTART;TZID=${e.tzid}:${fmt_local_stamp(e.start)}"
    } else {
        "DTSTART:${fmt_ics_stamp(e.start)}"
    }
    duration_line = if e.all_day and e.duration % minutes_per_day == 0 {
        "DURATION:P${U64.to_str(e.duration / minutes_per_day)}D"
    } else {
        "DURATION:PT${U64.to_str(e.duration)}M"
    }
    rule_lines = if e.freq == "" { [] } else { ["RRULE:${rrule_value(e)}"] }
    rdate_lines = if List.is_empty(e.rdates) {
        []
    } else if e.all_day {
        ["RDATE;VALUE=DATE:${Str.join_with(List.map(e.rdates, |x| fmt_ics_date(x / minutes_per_day)), ",")}"]
    } else if e.tzid != "" {
        ["RDATE;TZID=${e.tzid}:${Str.join_with(List.map(e.rdates, fmt_local_stamp), ",")}"]
    } else {
        ["RDATE:${Str.join_with(List.map(e.rdates, fmt_ics_stamp), ",")}"]
    }
    exdate_lines = if List.is_empty(e.exdates) {
        []
    } else if e.all_day {
        ["EXDATE;VALUE=DATE:${Str.join_with(List.map(e.exdates, |x| fmt_ics_date(x / minutes_per_day)), ",")}"]
    } else if e.tzid != "" {
        ["EXDATE;TZID=${e.tzid}:${Str.join_with(List.map(e.exdates, fmt_local_stamp), ",")}"]
    } else {
        ["EXDATE:${Str.join_with(List.map(e.exdates, fmt_ics_stamp), ",")}"]
    }
    List.concat(
        List.concat(
            ["BEGIN:VEVENT", "UID:${escape_text(e.uid)}", "DTSTAMP:${fmt_ics_stamp(to_utc(e.tzid, e.start))}", start_line, duration_line],
            List.concat(List.concat(rule_lines, rdate_lines), exdate_lines),
        ),
        List.concat(["SUMMARY:${escape_text(e.summary)}"], List.append(alarm_lines(e), "END:VEVENT")),
    )
}

exception_lines : Str, Bool, Str, CalendarException -> List(Str)
exception_lines = |uid, all_day, zone, x| {
    identity = if all_day { "RECURRENCE-ID;VALUE=DATE:${fmt_ics_date(x.original / minutes_per_day)}" } else if zone != "" { "RECURRENCE-ID;TZID=${zone}:${fmt_local_stamp(x.original)}" } else { "RECURRENCE-ID:${fmt_ics_stamp(x.original)}" }
    base = ["BEGIN:VEVENT", "UID:${escape_text(uid)}", "DTSTAMP:${fmt_ics_stamp(to_utc(zone, x.original))}", identity]
    start_line = if all_day { "DTSTART;VALUE=DATE:${fmt_ics_date(x.start / minutes_per_day)}" } else if zone != "" { "DTSTART;TZID=${zone}:${fmt_local_stamp(x.start)}" } else { "DTSTART:${fmt_ics_stamp(x.start)}" }
    duration_line = if all_day { "DURATION:P${U64.to_str(x.duration / minutes_per_day)}D" } else { "DURATION:PT${U64.to_str(x.duration)}M" }
    body = if x.cancelled { ["STATUS:CANCELLED"] } else { [start_line, duration_line, "SUMMARY:${escape_text(x.summary)}"] }
    List.concat(List.concat(base, body), ["END:VEVENT"])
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
            List.concat(
                if List.is_empty(e.byday) { [] } else { ["BYDAY=${Str.join_with(List.map(e.byday, code_of), ",")}"] },
                if List.is_empty(e.bysetpos) { [] } else { ["BYSETPOS=${Str.join_with(List.map(e.bysetpos, I64.to_str), ",")}"] },
            ),
            if e.count > 0 {
                ["COUNT=${U64.to_str(e.count)}"]
            } else if e.until > 0 {
                if e.all_day { ["UNTIL=${fmt_ics_date(e.until / minutes_per_day)}"] } else { ["UNTIL=${fmt_ics_stamp(to_utc(e.tzid, e.until))}"] }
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
    bysetpos: rule.bysetpos,
    exdates: [],
    rdates: [],
    exceptions: [],
    has_alarm: Bool.False,
    lead: 0,
    tzid: "",
})

code_of : U64 -> Str
code_of = |index| List.get(weekday_codes, index) ?? "MO"

escape_text : Str -> Str
escape_text = |text| RocText.text_of(escape_loop(Str.to_utf8(text), 0, []))

escape_loop : List(U8), U64, List(U8) -> List(U8)
escape_loop = |bytes, idx, acc| {
    if idx >= List.len(bytes) {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        next = if b == 92 or b == 59 or b == 44 { List.concat(acc, [92, b]) } else { List.append(acc, b) }
        escape_loop(bytes, idx + 1, next)
    }
}

## Fold one content line: at most 75 octets per physical line, never inside
## a UTF-8 sequence, each continuation led by a space (RFC 5545 section 3.1).
fold_line : Str -> Str
fold_line = |line| RocText.text_of(fold_loop(Str.to_utf8(line), 0, 75, []))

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
    b = RocText.byte_at(bytes, idx)
    if idx > floor + 1 and b >= 128 and b < 192 { char_boundary(bytes, idx - 1, floor) } else { idx }
}

# --- Recurrence expansion --------------------------------------------------

## Instance starts of one event in `[from, to)` UTC, in order. A zoned event
## repeats in its own wall-clock time: its instances are expanded a day wider
## on each side in local time, then each is moved to UTC and kept if it falls
## in the window.
occurrences : Event, U64, U64 -> List(U64)
occurrences = |e, from, to| {
    if e.tzid == "" {
        wall_occurrences(e, from, to)
    } else {
        local_from = if from > minutes_per_day { from - minutes_per_day } else { 0 }
        starts = List.map(wall_occurrences(e, local_from, to + minutes_per_day), |m| to_utc(e.tzid, m))
        visible = List.keep_if(starts, |m| m >= from and m < to)
        if List.is_empty(e.rdates) {
            visible
        } else {
            # An explicit DTSTART in the spring gap can share an instant
            # with an explicit valid RDATE. Apply exclusions at the actual
            # instant too, and never present that instant twice.
            excluded = List.map(e.exdates, |m| to_utc(e.tzid, m))
            List.fold(visible, [], |acc, m| if List.any(excluded, |x| x == m) { acc } else { insert_sorted_unique(acc, m) })
        }
    }
}

## Instance starts in `[from, to)` of the event's own clock. COUNT counts
## valid instances from `DTSTART`, including ones an `EXDATE` later removes.
## Generated nonexistent wall times are ignored before counting (RFC 5545
## section 3.3.10); explicit `DTSTART` retains section 3.3.5 interpretation.
wall_occurrences : Event, U64, U64 -> List(U64)
wall_occurrences = |e, from, to| {
    k0 = first_period(e, from)
    generated = expand_loop(e, from, to, k0, k0 + 50000, 0, [])
    List.fold(e.rdates, generated, |acc, c| {
        if c >= from and c < to and !List.any(e.exdates, |x| x == c) {
            insert_sorted_unique(acc, c)
        } else {
            acc
        }
    })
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

position_month_past : Event, U64, U64 -> Bool
position_month_past = |e, k, to| {
    if e.freq != "MONTHLY" or List.is_empty(e.bysetpos) { Bool.False }
    else {
        civil = civil_from_days(e.start / minutes_per_day)
        index = civil.year * 12 + civil.month - 1 + k * e.interval
        year = index / 12
        year > 9999 or day_number(year, index % 12 + 1, 1) * minutes_per_day >= to
    }
}

weekday_value : U64 -> Recurrence.Weekday
weekday_value = |day| match day {
    0 => Recurrence.Weekday.Monday
    1 => Recurrence.Weekday.Tuesday
    2 => Recurrence.Weekday.Wednesday
    3 => Recurrence.Weekday.Thursday
    4 => Recurrence.Weekday.Friday
    5 => Recurrence.Weekday.Saturday
    _ => Recurrence.Weekday.Sunday
}

expand_loop : Event, U64, U64, U64, U64, U64, List(U64) -> List(U64)
expand_loop = |e, from, to, k, last, emitted, acc| {
    if k > last or (e.freq == "" and k > 0) or (e.count > 0 and emitted >= e.count) or position_month_past(e, k, to) {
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
        } else if c != e.start and !wall_time_exists(e.tzid, c) {
            state
        } else {
            keep = c >= from and !List.any(e.exdates, |x| x == c)
            { stop: Bool.False, emitted: state.emitted + 1, acc: if keep { List.append(state.acc, c) } else { state.acc } }
        }
    })
}

## A skipped local minute converts back after the spring gap instead of to
## itself. Overlaps round-trip through their first instance and remain valid.
wall_time_exists : Str, U64 -> Bool
wall_time_exists = |zone, local| zone == "" or to_local(zone, to_utc(zone, local)) == local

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
            if List.is_empty(e.bysetpos) {
                if civil.day <= days_in_month(year, month) { [day_number(year, month, civil.day) * minutes_per_day + tod] } else { [] }
            } else {
                selected = Monthly.weekday_positions(year, month, List.map(e.byday, weekday_value), e.bysetpos) ?? []
                dates = List.keep_if(List.map(selected, |d| day_number(d.year, d.month, d.day) * minutes_per_day + tod), |c| c >= e.start)
                if k == 0 and !List.any(dates, |d| d == e.start) { List.prepend(dates, e.start) } else { dates }
            }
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
        retained = List.fold(occurrences(e, from, to), acc, |inner, start| {
            if List.any(e.exceptions, |x| to_utc(e.tzid, x.original) == start) { inner } else { insert_occurrence(inner, { original: start, start: start, duration: e.duration, all_day: e.all_day, uid: e.uid, summary: e.summary }) }
        })
        List.fold(e.exceptions, retained, |inner, x| {
            start = to_utc(e.tzid, x.start)
            if !x.cancelled and start >= from and start < to { insert_occurrence(inner, { original: to_utc(e.tzid, x.original), start: start, duration: x.duration, all_day: e.all_day, uid: e.uid, summary: x.summary }) } else { inner }
        })
    })
}

insert_occurrence : List(Occurrence), Occurrence -> List(Occurrence)
insert_occurrence = |list, item| {
    before = List.keep_if(list, |o| o.start < item.start or (o.start == item.start and (str_lt(o.uid, item.uid) or (o.uid == item.uid and o.original <= item.original))))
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
        x = RocText.byte_at(a, idx)
        y = RocText.byte_at(b, idx)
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
    quest_state = ch_decode(model.game)
    locked = ch_locked(model)
    quest = if ch_active(model) {
        [Ui.panel("Date Quest", [
            Ui.list("unordered", [
                Ui.item_text(ch_goal),
                Ui.item_text(ch_hud(quest_state)),
                Ui.item_text(ch_prompt(quest_state)),
                Ui.item_text(ch_buttons(model)),
            ]),
        ])]
    } else {
        [Ui.item_text(ch_buttons(model))]
    }
    quest_actions = if locked {
        [
            Ui.action("hint", "hint", "hint"),
            Ui.action("challenge-help", "help", "help"),
            Ui.action("challenge-off", "challenge off", "challenge off"),
        ]
    } else if ch_active(model) {
        [
            Ui.action("next-level", "next", "next"),
            Ui.action("challenge", "challenge", "challenge"),
            Ui.action("challenge-off", "challenge off", "challenge off"),
            Ui.action("challenge-help", "help", "help"),
        ]
    } else {
        [
            Ui.action("challenge", "challenge", "challenge"),
            Ui.action("challenge-help", "help", "help"),
        ]
    }
    # Mid-round the grid and agenda are hidden: they would answer the
    # question (month lengths, weekdays, recurrence counts) for free.
    calendar_panels = if locked {
        [Ui.item_text("Calendar locked during Date Quest.")]
    } else {
        [
            Ui.table_with_caps(fmt_month(model.month), Ui.default_table_caps, grid),
            Ui.panel("Agenda from ${fmt_date(model.agenda_from)} (${U64.to_str(model.agenda_days)} days)", [
                Ui.list("unordered", agenda_items),
            ]),
        ]
    }
    root = Ui.document([
        Ui.page("Calendar", List.concat(List.concat(List.concat([
            Ui.heading(1, if locked { "Calendar locked" } else { "Calendar ${fmt_month(model.month)}" }),
            Ui.alert("info", model.last_msg),
        ], calendar_panels), quest), [
            Ui.status_bar_text(
                "cal-personal",
                "events=${U64.to_str(List.len(model.events))} month_occurrences=${U64.to_str(if locked { 0 } else { List.len(in_month) })} alarms=${U64.to_str(List.len(model.scheduled))} vp=${U64.to_str(w)}x${U64.to_str(h)}",
            ),
        ])),
    ])
    tool_actions = if locked {
        []
    } else {
        [
            Ui.action("prev", "prev", "prev"),
            Ui.action("next", "next", "next"),
            Ui.action("export", "export", "export"),
        ]
    }
    Ui.render_json(Ui.doc("Calendar", root, List.concat(tool_actions, quest_actions)))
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
    moved = if o.original == o.start { "" } else if o.all_day { " (moved from ${fmt_date(o.original / minutes_per_day)})" } else { " (moved from ${fmt_date(o.original / minutes_per_day)} ${fmt_hhmm(o.original % minutes_per_day)})" }
    "${fmt_date(day)} ${name} ${when} ${o.summary} [${o.uid}]${moved}"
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
    quest_state = ch_decode(model.game)
    locked = ch_locked(model)
    quest = if ch_active(model) {
        [ch_goal, ch_hud(quest_state), ch_prompt(quest_state), ch_buttons(model)]
    } else {
        [ch_buttons(model)]
    }
    body = if locked { quest } else { List.concat(List.prepend(agenda, header), quest) }
    lines = Line.format_lines(List.concat(body, [model.last_msg]))
    if model.exported and !locked {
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
    quest_state = ch_decode(model.game)
    quest = if ch_active(model) {
        [
            { key: "challenge_hud", value: RocJson.String(ch_hud(quest_state)) },
            { key: "challenge_goal", value: RocJson.String(ch_goal) },
            { key: "challenge_prompt", value: RocJson.String(ch_prompt(quest_state)) },
            { key: "challenge_buttons", value: RocJson.String(ch_buttons(model)) },
        ]
    } else {
        []
    }
    locked = ch_locked(model)
    RocJson.encode_or(RocJson.Object(List.concat([
        { key: "app_id", value: RocJson.String("cal-personal") },
        { key: "tzdb_version", value: RocJson.String(PinnedZone.tzdb_version) },
        { key: "tzdb_profile", value: RocJson.String("pinned-current-rule-subset") },
        { key: "buttons", value: RocJson.String(ch_buttons(model)) },
        { key: "month", value: RocJson.String(if locked { "locked" } else { fmt_month(model.month) }) },
        { key: "events", value: RocJson.Number(U64.to_str(List.len(model.events))) },
        { key: "event_uris", value: RocJson.Array(if locked { [] } else { List.map(model.events, |ev| RocJson.String(item_uri(ev.uid))) }) },
        { key: "month_occurrences", value: RocJson.Number(U64.to_str(if locked { 0 } else { List.len(occs) })) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "alarms_scheduled", value: RocJson.Number(U64.to_str(List.len(model.scheduled))) },
        { key: "alarms_fired", value: RocJson.Number(U64.to_str(model.fired)) },
        { key: "alarms_refused", value: RocJson.Number(U64.to_str(model.refused)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        { key: "ics", value: RocJson.String(if locked { "locked" } else { export_ics(model.events) }) },
    ], quest)), "{}")
}

## The events travel as their own `.ics` export, so a restore is an import.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object(List.concat([
    { key: "v", value: RocJson.String(if List.any(model.events, |e| !List.is_empty(e.exceptions)) { "CAL4" } else if List.any(model.events, |e| !List.is_empty(e.bysetpos)) { "CAL3" } else if List.any(model.events, |e| !List.is_empty(e.rdates)) { "CAL2" } else { "CAL1" }) },
    { key: "ics", value: RocJson.String(export_ics(model.events)) },
    { key: "next_id", value: RocJson.Number(U64.to_str(model.next_id)) },
    { key: "month", value: RocJson.Number(U64.to_str(model.month)) },
    { key: "agenda_from", value: RocJson.Number(U64.to_str(model.agenda_from)) },
    { key: "agenda_days", value: RocJson.Number(U64.to_str(model.agenda_days)) },
    { key: "pending", value: RocJson.from_strings(model.pending) },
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
], List.concat(
    List.concat(
        if model.game == "" { [] } else { [{ key: "game", value: RocJson.String(model.game) }] },
        if model.seed == 0 { [] } else { [{ key: "seed", value: RocJson.Number(U64.to_str(model.seed)) }] },
    ),
    List.concat(
        if model.quest_debt == 0 { [] } else { [{ key: "quest_debt", value: RocJson.Number(U64.to_str(model.quest_debt)) }] },
        if model.quest_runs == 0 { [] } else { [{ key: "quest_runs", value: RocJson.Number(U64.to_str(model.quest_runs)) }] },
    ),
))), "{}")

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
    sid = RocJson.get_string_or(doc, "sid", "")
    req = RocJson.get_string_or(doc, "req", "")
    uid = Line.format_line(RocJson.get_string_or(doc, "uid", ""))
    if Str.starts_with(sid, "alarm-") and Str.count_utf8_bytes(sid) <= 26 and Str.starts_with(req, "r") and uid != "" {
        [{ sid: sid, req: req, uid: uid, at: RocJson.get_digits_u64_or(doc, "at", 18, 0), start: RocJson.get_digits_u64_or(doc, "start", 18, 0) }]
    } else {
        []
    }
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "CAL1" and RocJson.get_string_or(obj, "v", "") != "CAL2" and RocJson.get_string_or(obj, "v", "") != "CAL3" and RocJson.get_string_or(obj, "v", "") != "CAL4" {
            init(0)
        } else {
            base = init(0)
            stored_ics = RocJson.get_string_or(obj, "ics", "")
            imported = import_ics(base, Str.to_utf8(stored_ics))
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
            month = RocJson.get_digits_u64_or(obj, "month", 18, default_month)
            days = RocJson.get_digits_u64_or(obj, "agenda_days", 18, 7)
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
            game_text = ch_sanitized(RocJson.get_string_or(obj, "game", ""))
            stored_seed = RocJson.get_digits_u64_or(obj, "seed", 18, 0) % 100000
            # CAL4 is a canonical saved document, not a permissive import.
            # A missing or unrepresentable detached event must not restore
            # as an apparently successful master-only calendar.
            if RocJson.get_string_or(obj, "v", "") == "CAL4" and (export_ics(imported.events) != stored_ics or !List.any(imported.events, |e| !List.is_empty(e.exceptions))) {
                base
            } else {
                {
                events: imported.events,
                next_id: RocNum.max_u64(RocJson.get_digits_u64_or(obj, "next_id", 18, 1), imported.next_id),
                month: if month < 12 { default_month } else { month },
                agenda_from: RocNum.max_u64(RocJson.get_digits_u64_or(obj, "agenda_from", 18, base.agenda_from), 1),
                agenda_days: if days == 0 or days > 366 { 7 } else { days },
                pending: pending,
                exported: RocJson.get_bool_or(obj, "exported", Bool.False),
                steps: RocJson.get_digits_u64_or(obj, "steps", 18, 0),
                last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY cal-personal")),
                cap: RocCap.from_pending(RocJson.get_digits_u64_or(obj, "counter", 18, 0), requests),
                has_now: RocJson.get_bool_or(obj, "has_now", Bool.False),
                now_ms: RocJson.get_digits_u64_or(obj, "now_ms", 18, 0),
                next_sid: RocNum.max_u64(RocJson.get_digits_u64_or(obj, "next_sid", 18, 1), 1),
                scheduled: scheduled,
                fired: RocJson.get_digits_u64_or(obj, "fired", 18, 0),
                refused: RocJson.get_digits_u64_or(obj, "refused", 18, 0),
                game: game_text,
                seed: if stored_seed != 0 { stored_seed } else { ch_decode(game_text).seed },
                quest_debt: {
                    stored = RocJson.get_digits_u64_or(obj, "quest_debt", 18, 0)
                    capped_debt = if stored > 180 { 180 } else { stored }
                    in_game = ch_decode(game_text).debt
                    if capped_debt >= in_game { capped_debt } else { in_game }
                },
                quest_runs: {
                    stored_runs = RocJson.get_digits_u64_or(obj, "quest_runs", 18, 0)
                    if stored_runs > 100000 { 100000 } else { stored_runs }
                },
                refused_caps: [],
                }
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

fmt_local_stamp : U64 -> Str
fmt_local_stamp = |minute| {
    tod = minute % minutes_per_day
    "${fmt_ics_date(minute / minutes_per_day)}T${pad2(tod / 60)}${pad2(tod % 60)}00"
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
    if List.len(bytes) != 10 or RocText.byte_at(bytes, 4) != 45 or RocText.byte_at(bytes, 7) != 45 {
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
    if List.len(bytes) == 5 and RocText.byte_at(bytes, 2) == 58 and hour.ok and minute.ok and hour.value < 24 and minute.value < 60 {
        { ok: Bool.True, value: hour.value * 60 + minute.value }
    } else {
        { ok: Bool.False, value: 0 }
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

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

join_from : List(Str), U64 -> Str
join_from = |args, idx| Str.join_with(List.drop_first(args, idx), " ")

first_word_upper : List(U8) -> Str
first_word_upper = |bytes| {
    trimmed = trim_bytes(bytes)
    end = find_blank(trimmed, 0, List.len(trimmed))
    RocText.text_of(upper_bytes(List.sublist(trimmed, { start: 0, len: end })))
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
    if end > floor and (RocText.byte_at(bytes, end - 1) == 10 or RocText.byte_at(bytes, end - 1) == 13) { trim_newlines(bytes, end - 1, floor) } else { end }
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
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == needle { idx } else { find_byte(bytes, needle, idx + 1, len) }

find_blank : List(U8), U64, U64 -> U64
find_blank = |bytes, idx, len|
    if idx >= len { len } else if RocText.is_space(RocText.byte_at(bytes, idx)) { idx } else { find_blank(bytes, idx + 1, len) }

## Trim spaces, tabs, CR and LF from both ends.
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
upper_str = |text| RocText.text_of(upper_bytes(Str.to_utf8(text)))

lower_str : Str -> Str
lower_str = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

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
    "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\nBEGIN:VEVENT\r\nUID:standup@example.com\r\nDTSTART:20261201T090000Z\r\nDURATION:PT15M\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH;COUNT=6\r\nEXDATE:20261208T090000Z\r\nSUMMARY:Standup\\, team A\r\nBEGIN:VALARM\r\nTRIGGER:-PT5M\r\nACTION:DISPLAY\r\nDESCRIPTION:not the event\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:rent@example.com\r\nDTSTART;VALUE=DATE:20260131\r\nRRULE:FREQ=MONTHLY\r\nSUMMARY:Rent\r\n  due\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:berlin@example.com\r\nDTSTART;TZID=Mars/Olympus_Mons:20261210T100000\r\nDTEND;TZID=Mars/Olympus_Mons:20261210T110000\r\nSUMMARY:Mars call\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"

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

# Import: a VALARM's properties stay out, a folded line unfolds, an event
# in a zone outside the pinned table is skipped with its reason, and
# escapes are read.
expect imported_sample.last_msg == "IMPORTED added=2 replaced=0 skipped=1 reasons=tzid:Mars/Olympus_Mons"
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
    twice.last_msg == "IMPORTED added=0 replaced=2 skipped=1 reasons=tzid:Mars/Olympus_Mons" and List.len(twice.events) == 2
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

# Explicit dates are independent of the rule's COUNT and are deduplicated
# against both DTSTART and generated entries; EXDATE applies to the union.
expect {
    ics = "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Calendar regression fixture//EN\nBEGIN:VEVENT\nUID:rdate-example\nDTSTAMP:20261201T000000Z\nDTSTART:20261207T090000Z\nDURATION:PT30M\nRRULE:FREQ=DAILY;COUNT=2\nSUMMARY:Appointment\nRDATE:20261207T090000Z,20261209T090000Z,\n 20261211T090000Z\nRDATE:20261208T090000Z,20261211T090000Z\nEXDATE:20261208T090000Z,20261209T090000Z\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    restored = restore(snapshot(m))
    canonical = export_ics(m.events)
    again = update(init(0), 1, "import ${canonical}")
    m.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and day_starts(m, "rdate-example", day_number(2026, 12, 1), day_number(2027, 1, 1)) == ["2026-12-07", "2026-12-11"]
    and restored.events == m.events
    and again.events == m.events
    and export_ics(again.events) == canonical
    and Str.contains(snapshot(m), "\"CAL2\"")
}

# DATE extras can precede DTSTART and are bounded by the requested window.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:all-day\nDTSTART;VALUE=DATE:20261207\nRDATE;VALUE=DATE:20261201,20261210,20261210\nEXDATE;VALUE=DATE:20261207\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    m.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and day_starts(m, "all-day", day_number(2026, 12, 1), day_number(2026, 12, 10)) == ["2026-12-01"]
    and day_starts(restore(snapshot(m)), "all-day", day_number(2026, 12, 1), day_number(2027, 1, 1)) == ["2026-12-01", "2026-12-10"]
}

# An incompatible date type or unsupported period cannot overwrite a
# previously admitted event with a partial schedule.
expect {
    plain = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:rdate-example\nDTSTART:20261207T090000Z\nDURATION:PT30M\nSUMMARY:Appointment\nEND:VEVENT\nEND:VCALENDAR"
    bad = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:rdate-example\nDTSTART:20261207T090000Z\nRDATE;VALUE=DATE:20261209,20261210\nEND:VEVENT\nBEGIN:VEVENT\nUID:period\nDTSTART:20261207T090000Z\nRDATE;VALUE=PERIOD:20261209T090000Z/PT1H\nEND:VEVENT\nEND:VCALENDAR"
    m1 = update(init(0), 1, "import ${plain}")
    m2 = update(m1, 1, "import ${bad}")
    m2.last_msg == "IMPORTED added=0 replaced=0 skipped=2 reasons=rdate"
    and m2.events == m1.events
    and Str.contains(snapshot(m1), "\"CAL1\"")
}

# Same-zone explicit dates preserve wall time across the DST change.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:zone-extra\nDTSTART;TZID=America/New_York:20260307T090000\nRRULE:FREQ=DAILY;COUNT=1\nRDATE;TZID=America/New_York:20260308T090000,20260309T090000\nEXDATE;TZID=America/New_York:20260308T090000\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    restored = restore(snapshot(m))
    e = List.first(restored.events) ?? init_event
    m.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and restored.events == m.events
    and occurrences(e, local_at(2026, 3, 7, 0, 0), local_at(2026, 3, 10, 0, 0)) == [local_at(2026, 3, 7, 14, 0), local_at(2026, 3, 9, 13, 0)]
}

# Unsupported explicit clocks and nonrepresentable seconds fail whole-event
# admission; a duplicate-filled input cannot evade the raw value cap.
expect {
    wrap = |line| "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:bad-extra\nDTSTART;TZID=America/New_York:20260307T090000\n${line}\nEND:VEVENT\nEND:VCALENDAR"
    too_many = Str.join_with(List.repeat("20260309T090000", 513), ",")
    bad = ["RDATE:20260308T130000Z", "RDATE;TZID=America/New_York:20260308T023000", "RDATE;TZID=America/New_York:20260309T090030", "RDATE;TZID=America/New_York:20260309T090000,", "RDATE;TZID=America/New_York:${too_many}"]
    List.all(bad, |line| {
        m = update(init(0), 1, "import ${wrap(line)}")
        m.last_msg == "IMPORTED added=0 replaced=0 skipped=1 reasons=rdate"
        and List.is_empty(m.events)
    })
}

# A supported RRULE/EXDATE control event still imports normally.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:standup\nDTSTART:20261201T090000Z\nDURATION:PT15M\nRRULE:FREQ=WEEKLY;COUNT=6\nEXDATE:20261208T090000Z\nSUMMARY:Standup\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    m.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and List.map(m.events, |e| e.uid) == ["standup"]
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
expect RocText.digits_u64_or("99999999999999999999", 12, 7) == 7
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

# Time zones: transitions land on the right days for each rule family.
expect fmt_date(nth_weekday(2026, 3, 2, 6)) == "2026-03-08" and fmt_date(nth_weekday(2026, 11, 1, 6)) == "2026-11-01"
expect fmt_date(nth_weekday(2026, 3, 5, 6)) == "2026-03-29" and fmt_date(nth_weekday(2026, 10, 5, 6)) == "2026-10-25"
expect fmt_date(nth_weekday(2026, 9, 1, 5)) == "2026-09-05"

local_at : U64, U64, U64, U64, U64 -> U64
local_at = |y, mo, d, h, mi| day_number(y, mo, d) * minutes_per_day + h * 60 + mi

utc_text : Str, U64 -> Str
utc_text = |zone, minute| {
    u = to_utc(zone, minute)
    "${fmt_date(u / minutes_per_day)} ${fmt_hhmm(u % minutes_per_day)}"
}

# Wall clock to UTC across standard and daylight time, west and east, north
# and south, and a half-hour zone.
expect utc_text("America/New_York", local_at(2026, 1, 15, 9, 0)) == "2026-01-15 14:00"
expect utc_text("America/New_York", local_at(2026, 7, 15, 9, 0)) == "2026-07-15 13:00"
expect utc_text("Europe/Berlin", local_at(2026, 12, 10, 10, 0)) == "2026-12-10 09:00"
expect utc_text("Europe/Berlin", local_at(2026, 6, 10, 10, 0)) == "2026-06-10 08:00"
expect utc_text("Australia/Sydney", local_at(2026, 1, 15, 9, 0)) == "2026-01-14 22:00"
expect utc_text("Australia/Sydney", local_at(2026, 7, 15, 9, 0)) == "2026-07-14 23:00"
expect utc_text("Asia/Kolkata", local_at(2026, 7, 15, 9, 0)) == "2026-07-15 03:30"
expect utc_text("America/St_Johns", local_at(2026, 7, 15, 9, 0)) == "2026-07-15 11:30"
expect utc_text("America/Santiago", local_at(2026, 12, 15, 9, 0)) == "2026-12-15 12:00"
expect utc_text("America/Santiago", local_at(2026, 7, 15, 9, 0)) == "2026-07-15 13:00"

# The skipped hour reads with the offset before the change, and the repeated
# hour reads as its first, daylight instance.
expect utc_text("America/New_York", local_at(2026, 3, 8, 2, 30)) == "2026-03-08 07:30"
expect utc_text("America/New_York", local_at(2026, 3, 8, 3, 0)) == "2026-03-08 07:00"
expect utc_text("America/New_York", local_at(2026, 11, 1, 1, 30)) == "2026-11-01 05:30"
expect utc_text("America/New_York", local_at(2026, 11, 1, 2, 0)) == "2026-11-01 07:00"
expect utc_text("Europe/London", local_at(2026, 3, 29, 1, 30)) == "2026-03-29 01:30"
expect utc_text("Europe/London", local_at(2026, 10, 25, 1, 30)) == "2026-10-25 00:30"

# RFC 9557 (IXDTF) conformance vectors (#22988).
expect ixdtf_text("America/New_York", local_at(2026, 1, 15, 9, 0)) == "2026-01-15T09:00:00-05:00[America/New_York]"
expect ixdtf_text("America/New_York", local_at(2026, 7, 15, 9, 0)) == "2026-07-15T09:00:00-04:00[America/New_York]"
expect ixdtf_text("America/New_York", local_at(2026, 3, 8, 2, 30)) == "2026-03-08T03:30:00-04:00[America/New_York]"
expect ixdtf_text("America/New_York", local_at(2026, 11, 1, 1, 30)) == "2026-11-01T01:30:00-04:00[America/New_York]"
expect ixdtf_text("Asia/Kolkata", local_at(2026, 7, 15, 9, 0)) == "2026-07-15T09:00:00+05:30[Asia/Kolkata]"
expect ixdtf_text("America/St_Johns", local_at(2026, 7, 15, 9, 0)) == "2026-07-15T09:00:00-02:30[America/St_Johns]"
expect ixdtf_text("Europe/London", local_at(2026, 1, 15, 12, 0)) == "2026-01-15T12:00:00+00:00[Europe/London]"
expect ixdtf_text("Europe/London", local_at(2026, 3, 29, 1, 30)) == "2026-03-29T02:30:00+01:00[Europe/London]"
expect ixdtf_text("Mars/Olympus_Mons", local_at(2026, 1, 15, 9, 0)) == "2026-01-15T09:00:00Z"
expect parse_ixdtf("2026-07-15T09:00:00-04:00[America/New_York]") == Ok({ zone: "America/New_York", local: local_at(2026, 7, 15, 9, 0) })
expect parse_ixdtf("2026-07-15T09:00-04:00[America/New_York]") == Ok({ zone: "America/New_York", local: local_at(2026, 7, 15, 9, 0) })
expect parse_ixdtf("2026-07-15T09:00:00-04:00[!America/New_York]") == Ok({ zone: "America/New_York", local: local_at(2026, 7, 15, 9, 0) })
expect parse_ixdtf("2026-07-15T13:00:00Z[America/New_York]") == Ok({ zone: "America/New_York", local: local_at(2026, 7, 15, 9, 0) })
expect parse_ixdtf("2026-11-01T01:30:00-05:00[America/New_York]") == Ok({ zone: "America/New_York", local: local_at(2026, 11, 1, 1, 30) })
expect parse_ixdtf("2026-07-15T09:00:00-05:00[America/New_York]") == Err("INCONSISTENT")
expect parse_ixdtf("2026-03-08T02:30:00-05:00[America/New_York]") == Err("INCONSISTENT")
expect parse_ixdtf("2026-07-15T09:00:30-04:00[America/New_York]") == Err("SECONDS")
expect parse_ixdtf("2026-07-15T09:00:00+00:00[Mars/Olympus_Mons]") == Err("ZONE")
expect parse_ixdtf("2026-02-30T09:00:00-05:00[America/New_York]") == Err("SYNTAX")
expect parse_ixdtf("2026-07-15T09:00:00-04:00") == Err("SYNTAX")
expect parse_ixdtf("2026-07-15 09:00:00-04:00[America/New_York]") == Err("SYNTAX")
expect {
    cases = [
        { zone: "America/New_York", local: local_at(2026, 3, 8, 2, 30) },
        { zone: "America/New_York", local: local_at(2026, 11, 1, 1, 30) },
        { zone: "Europe/Berlin", local: local_at(2026, 6, 10, 10, 0) },
        { zone: "Australia/Sydney", local: local_at(2026, 1, 15, 9, 0) },
        { zone: "America/Santiago", local: local_at(2026, 7, 15, 9, 0) },
        { zone: "Asia/Kolkata", local: local_at(2026, 7, 15, 9, 0) },
    ]
    List.all(cases, |c| parse_ixdtf(ixdtf_text(c.zone, c.local)) == Ok({ zone: c.zone, local: to_local(c.zone, to_utc(c.zone, c.local)) }))
}

# RFC 9557 §2 and exact storage admission: zero negative offset denotes
# the UTC instant; +00:00 asserts a wall offset. Do not lose a second fold.
expect parse_ixdtf("2026-07-15T13:00:00-00:00[!America/New_York]") == Ok({ zone: "America/New_York", local: local_at(2026, 7, 15, 9, 0) })
expect parse_ixdtf("2026-07-15T13:00:00+00:00[America/New_York]") == Err("INCONSISTENT")
expect parse_ixdtf("0000-01-01T00:00:00Z[UTC]") == Err("SYNTAX")
expect parse_ixdtf("1900-01-01T12:00:00Z[America/New_York]") == Err("HISTORY")

expect {
    initial = init(0)
    added = update(initial, 1, "add-ixdtf 2026-07-15T13:00:00-00:00[America/New_York] 30 Meeting")
    restored = restore(snapshot(added))
    match List.first(added.events) {
        Err(_) => Bool.False
        Ok(e) => e.tzid == "America/New_York"
            and e.start == local_at(2026, 7, 15, 9, 0)
            and to_utc(e.tzid, e.start) == local_at(2026, 7, 15, 13, 0)
            and e.duration == 30 and e.summary == "Meeting"
            and restored.events == added.events
            and Str.contains(export_ics(restored.events), "DTSTART;TZID=America/New_York:20260715T090000")
    }
}

expect {
    first = update(init(0), 1, "add-ixdtf 2026-11-01T01:30:00-04:00[America/New_York] 30 First fold")
    second = update(init(0), 1, "add-ixdtf 2026-11-01T01:30:00-05:00[America/New_York] 30 Second fold")
    gap = update(init(0), 1, "add-ixdtf 2026-03-08T02:30:00-05:00[America/New_York] 30 Gap")
    utc = update(init(0), 1, "add-ixdtf 2024-02-29T09:00:00+00:00[!UTC] 30 Leap")
    List.len(first.events) == 1
    and List.is_empty(second.events) and second.last_msg == "ERROR: ixdtf_UNREPRESENTABLE_FOLD"
    and List.is_empty(gap.events) and gap.last_msg == "ERROR: ixdtf_INCONSISTENT"
    and List.len(utc.events) == 1
    and Str.contains(export_ics(utc.events), "DTSTART:20240229T090000Z")
}

expect {
    locked = update(init(0), 1, "challenge")
    refused = update(locked, 1, "add-ixdtf 2026-07-15T13:00:00Z[America/New_York] 30 Bypass")
    List.is_empty(refused.events) and refused.game == locked.game
    and Str.starts_with(refused.last_msg, "ERROR: calendar_locked")
}

# RFC 5545 section 3.3.10 oracle: generated gap instances neither appear nor
# consume COUNT; the imported fixture must reach March 10 in both projections.
expect {
    ics = "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:dst-gap-count\nDTSTART;TZID=America/New_York:20260307T023000\nDURATION:PT30M\nRRULE:FREQ=DAILY;COUNT=3\nSUMMARY:Daily appointment\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    from = local_at(2026, 3, 7, 0, 0)
    to = local_at(2026, 3, 11, 0, 0)
    wanted = [local_at(2026, 3, 7, 7, 30), local_at(2026, 3, 9, 6, 30), local_at(2026, 3, 10, 6, 30)]
    e = List.first(m.events) ?? init_event
    agenda = agenda_occurrences({ ..m, agenda_from: day_number(2026, 3, 7), agenda_days: 4 })
    List.len(m.events) == 1 and occurrences(e, from, to) == wanted
    and List.map(agenda, |o| o.start) == wanted
}

# The same RFC oracle applies at the shared counting seam for every supported
# frequency, including weekly BYDAY and the southern hemisphere's spring.
expect {
    daily = { ..init_event, tzid: "America/New_York", start: local_at(2026, 3, 7, 2, 30), freq: "DAILY", count: 3 }
    weekly = { ..daily, start: local_at(2026, 3, 1, 2, 30), freq: "WEEKLY" }
    monthly = { ..daily, start: local_at(2026, 2, 8, 2, 30), freq: "MONTHLY" }
    yearly = { ..daily, start: local_at(2025, 3, 8, 2, 30), freq: "YEARLY" }
    south = { ..daily, tzid: "Australia/Sydney", start: local_at(2026, 10, 3, 2, 30) }
    from = local_at(2025, 1, 1, 0, 0)
    to = local_at(2030, 1, 1, 0, 0)
    wall_occurrences(weekly, from, to) == [weekly.start, local_at(2026, 3, 15, 2, 30), local_at(2026, 3, 22, 2, 30)]
    and wall_occurrences({ ..weekly, byday: [6] }, from, to) == wall_occurrences(weekly, from, to)
    and wall_occurrences(monthly, from, to) == [monthly.start, local_at(2026, 4, 8, 2, 30), local_at(2026, 5, 8, 2, 30)]
    and wall_occurrences(yearly, from, to) == [yearly.start, local_at(2027, 3, 8, 2, 30), local_at(2028, 3, 8, 2, 30)]
    and wall_occurrences(south, from, to) == [south.start, local_at(2026, 10, 5, 2, 30), local_at(2026, 10, 6, 2, 30)]
}

# Pinned-zone model oracle: the first minute of each spring gap is absent
# from DAILY generation, across every supported DST rule (including starts
# encoded past midnight). The valid days on either side still fill COUNT.
expect {
    List.all(List.keep_if(zones, |z| z.save > 0), |z| {
        gap = dst_bounds(z, 2026).start
        e = { ..init_event, tzid: z.name, start: gap - minutes_per_day, freq: "DAILY", count: 3 }
        wall_occurrences(e, e.start, gap + 3 * minutes_per_day) == [e.start, gap + minutes_per_day, gap + 2 * minutes_per_day]
    })
}

# Unlimited/UNTIL windows may fast-forward periods. A skipped BYDAY candidate
# must not stop consumption of the next valid weekday in that same period.
expect {
    e = { ..init_event, tzid: "America/New_York", start: local_at(2026, 1, 1, 2, 30), freq: "DAILY" }
    from = local_at(2026, 3, 8, 0, 0)
    to = local_at(2026, 3, 11, 0, 0)
    wanted = [local_at(2026, 3, 9, 2, 30), local_at(2026, 3, 10, 2, 30)]
    weekly = { ..e, tzid: "Asia/Jerusalem", start: local_at(2026, 3, 20, 2, 30), freq: "WEEKLY", byday: [4, 6], count: 4 }
    wall_occurrences(e, from, to) == wanted
    and wall_occurrences({ ..e, until: local_at(2026, 3, 9, 2, 30) }, from, to) == [local_at(2026, 3, 9, 2, 30)]
    and wall_occurrences(weekly, weekly.start, local_at(2026, 4, 10, 0, 0)) == [weekly.start, local_at(2026, 3, 22, 2, 30), local_at(2026, 3, 29, 2, 30), local_at(2026, 4, 3, 2, 30)]
}

# EXDATE removes already-counted valid starts; it does not extend COUNT. An
# explicit gap DTSTART still uses section 3.3.5, even with an RRULE. Autumn
# overlaps remain one instance, using the first (daylight) UTC interpretation.
expect {
    daily = { ..init_event, tzid: "America/New_York", start: local_at(2026, 3, 7, 2, 30), freq: "DAILY", count: 3, exdates: [local_at(2026, 3, 9, 2, 30)] }
    gap = { ..daily, start: local_at(2026, 3, 8, 2, 30), count: 2, exdates: [] }
    autumn = { ..daily, start: local_at(2026, 10, 31, 1, 30), exdates: [] }
    from = local_at(2026, 1, 1, 0, 0)
    to = local_at(2027, 1, 1, 0, 0)
    occurrences(daily, from, to) == [local_at(2026, 3, 7, 7, 30), local_at(2026, 3, 10, 6, 30)]
    and occurrences(gap, from, to) == [local_at(2026, 3, 8, 7, 30), local_at(2026, 3, 9, 6, 30)]
    and occurrences({ ..gap, freq: "", count: 0 }, from, to) == [local_at(2026, 3, 8, 7, 30)]
    and occurrences(autumn, from, to) == [local_at(2026, 10, 31, 5, 30), local_at(2026, 11, 1, 5, 30), local_at(2026, 11, 2, 6, 30)]
}

# UTC back to wall clock is the inverse outside the skipped hour.
expect {
    zones_checked = ["America/New_York", "Europe/Berlin", "Australia/Sydney", "Pacific/Auckland", "America/Santiago", "Asia/Jerusalem", "Asia/Kathmandu"]
    minutes = List.map(List.map_with_index(List.repeat(0, 120), |_x, i| i), |i| local_at(2026, 1, 1, 9, 17) + i * 4391)
    List.all(zones_checked, |z| List.all(minutes, |m| to_local(z, to_utc(z, m)) == m or to_utc(z, m) == to_utc(z, m + 60)))
}

# Import: a zoned weekly meeting keeps 10:00 Berlin time across the change
# out of summer time, a Windows zone name maps to its IANA zone, and a zone
# outside the table or an event before its zone's rules is refused by name.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Europe/Berlin\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:weekly\nDTSTART;TZID=Europe/Berlin:20261015T100000\nDTEND;TZID=Europe/Berlin:20261015T110000\nRRULE:FREQ=WEEKLY;UNTIL=20261105T090000Z\nEXDATE;TZID=Europe/Berlin:20261022T100000\nSUMMARY:Sync\nEND:VEVENT\nBEGIN:VEVENT\nUID:win\nDTSTART;TZID=Eastern Standard Time:20261210T090000\nDURATION:PT30M\nSUMMARY:Call\nEND:VEVENT\nBEGIN:VEVENT\nUID:old\nDTSTART;TZID=America/Sao_Paulo:20150101T090000\nSUMMARY:Old\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    starts = List.map(occurrences(List.first(m.events) ?? init_event, local_at(2026, 10, 1, 0, 0), local_at(2026, 12, 1, 0, 0)), |u| "${fmt_date(u / minutes_per_day)} ${fmt_hhmm(u % minutes_per_day)}")
    m.last_msg == "IMPORTED added=2 replaced=0 skipped=1 reasons=tzid_history:America/Sao_Paulo"
    and List.map(m.events, |e| e.tzid) == ["Europe/Berlin", "America/New_York"]
    and List.map(m.events, |e| e.duration) == [60, 30]
    and starts == ["2026-10-15 08:00", "2026-10-29 09:00", "2026-11-05 09:00"]
}

init_event : Event
init_event = {
    uid: "",
    summary: "",
    all_day: Bool.False,
    start: 0,
    duration: 0,
    freq: "",
    interval: 1,
    count: 0,
    until: 0,
    byday: [],
    bysetpos: [],
    exdates: [],
    rdates: [],
    exceptions: [],
    has_alarm: Bool.False,
    lead: 0,
    tzid: "",
}

# Export: a zoned event writes its TZID, a VTIMEZONE built from the pinned
# rules, its EXDATE in local time and UNTIL in UTC, and imports back the same.
expect {
    m1 = update(init(0), 1, "add 2026-10-15 10:00 60 Sync")
    m2 = update(update(m1, 1, "repeat ev1 weekly until 2026-11-05"), 1, "zone ev1 Europe/Berlin")
    m3 = update(m2, 1, "skip ev1 2026-10-22")
    text = export_ics(m3.events)
    again = update(init(0), 1, "import ${text}")
    m2.last_msg == "ZONE ev1 Europe/Berlin"
    and Str.contains(text, "BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:DAYLIGHT\r\nDTSTART:19960331T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\nDTSTART:19961027T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n")
    and Str.contains(text, "DTSTART;TZID=Europe/Berlin:20261015T100000\r\n")
    and Str.contains(text, "RRULE:FREQ=WEEKLY;UNTIL=20261105T225900Z\r\nEXDATE;TZID=Europe/Berlin:20261022T100000\r\n")
    and export_ics(again.events) == text
}

# A transition past midnight writes its days of the month, and a zone
# without daylight saving writes one STANDARD block.
expect transition_rule(9, 1, 5, 1440) == "RRULE:FREQ=YEARLY;BYMONTH=9;BYDAY=SU;BYMONTHDAY=2,3,4,5,6,7,8"
expect transition_rule(3, 4, 3, 1560) == "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=FR;BYMONTHDAY=23,24,25,26,27,28,29"
expect vtimezone_lines("Asia/Tokyo") == ["BEGIN:VTIMEZONE", "TZID:Asia/Tokyo", "BEGIN:STANDARD", "DTSTART:19700101T000000", "TZOFFSETFROM:+0900", "TZOFFSETTO:+0900", "END:STANDARD", "END:VTIMEZONE"]
expect (List.get(vtimezone_lines("America/St_Johns"), 4) ?? "") == "TZOFFSETFROM:-0330"

# The zone command checks its event and zone, and an alarm on a zoned event
# fires at the zone's wall-clock lead.
expect {
    m1 = update(init(0), 1, "add 2026-12-10 09:00 30 Call")
    update(m1, 1, "zone ev1 Mars/Base").last_msg == "ERROR: unknown_zone Mars/Base"
    and update(m1, 1, "zone ev9 UTC").last_msg == "ERROR: unknown_event ev9"
    and update(update(init(0), 1, "allday 2026-12-10 1 Off"), 1, "zone ev1 Asia/Tokyo").last_msg == "ERROR: all_day_has_no_zone"
    and update(update(m1, 1, "zone ev1 Asia/Tokyo"), 1, "zone ev1 utc").last_msg == "ZONE ev1 UTC"
}
expect {
    m1 = update(update(update(init(0), 1, "add 2026-12-10 09:00 30 Call"), 1, "zone ev1 America/New_York"), 1, "alarm ev1 10")
    m2 = update(m1, 0, now_result("r0", unix_ms(day_number(2026, 12, 9), 0, 0, 0)))
    List.map(m2.scheduled, |a| a.at) == [unix_ms(day_number(2026, 12, 10), 13, 50, 0)]
}

# Date Quest: a clean level 1 run wins with the full streak score, and
# `next` then starts the harder level 2.
ch_run : Model, List(Str) -> Model
ch_run = |model, cmds| List.fold(cmds, model, |m, c| update(m, 1, c))

expect {
    won = ch_run(init(0), ["challenge", "answer 28", "51", "answer 4", "answer 14", "answer 89", "answer 1095"])
    Str.contains(won.last_msg, "DATE QUEST WIN!")
    and Str.contains(won.last_msg, "score=1125")
    and Str.contains(won.last_msg, "grade=S")
    and ch_decode(won.game).round == 7
    and ch_decode(won.game).lives == 3
    and ch_decode(update(won, 1, "next").game).level == 2
    and ch_decode(ch_run(won, ["next", "answer 29"]).game).round == 2
}

# Date Quest: three exhausted rounds spend all three lives and lose, with
# too-high/too-low feedback and a DANGER warning on the last life.
expect {
    started = update(init(0), 1, "play")
    high = update(started, 1, "answer 99")
    low = update(high, 1, "answer 1")
    danger = ch_run(low, ["answer 28", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"])
    lost = update(danger, 1, "answer 1")
    Str.contains(started.last_msg, "DATE QUEST START")
    and Str.contains(high.last_msg, "TOO HIGH")
    and Str.contains(low.last_msg, "TOO LOW")
    and Str.contains(danger.last_msg, "DANGER")
    and Str.contains(lost.last_msg, "DATE QUEST LOSE!")
    and ch_decode(lost.game).lives == 0
    and ch_decode(update(lost, 1, "next").game).level == 1
}

# Date Quest: a hint costs 30 once per round, and asking again is free.
expect {
    scored = ch_run(init(0), ["challenge", "answer 28"])
    hinted = update(scored, 1, "hint")
    again = update(hinted, 1, "hint")
    ch_decode(scored.game).score == 100
    and Str.contains(hinted.last_msg, "HINT (-30)")
    and ch_decode(hinted.game).score == 70
    and ch_decode(hinted.game).hinted == 1
    and Str.contains(again.last_msg, "HINT already used")
    and ch_decode(again.game).score == 70
}

# Date Quest: mid-challenge snapshots round-trip, idle snapshots carry no
# game, and a legacy snapshot without one restores idle. Exiting returns
# `quit` to the calendar, and the calendar tool is locked mid-run.
expect {
    mid = ch_run(init(0), ["challenge", "answer 28"])
    restored = restore(snapshot(mid))
    legacy = restore("{\"v\":\"CAL1\",\"ics\":\"\"}")
    Str.contains(snapshot(mid), "\"game\"")
    and !Str.contains(snapshot(init(0)), "\"game\"")
    and restored.game == mid.game
    and ch_decode(restored.game).round == 2
    and ch_decode(update(restored, 1, "answer 51").game).round == 3
    and legacy.game == ""
    and update(mid, 1, "quit").game == ""
    and update(mid, 1, "challenge off").game == ""
    and update(init(0), 1, "quit").last_msg == "BYE cal-personal"
    and update(mid, 1, "next").month == mid.month
    and Str.contains(update(mid, 1, "next").last_msg, "calendar_locked")
    and update(mid, 1, "next").game == mid.game
    and Str.contains(records(mid), "challenge_hud")
    and !Str.contains(records(init(0)), "challenge_hud")
    and Str.contains(stdio_view(mid), "Buttons: [hint] [help] [challenge off]")
}

# Date Quest: the init seed varies the questions (a seeded run still wins
# end to end), travels in the snapshot, and survives a restore.
expect {
    won = ch_run(init(5), ["challenge", "answer 29", "answer 50", "answer 0", "answer 9", "answer 89", "answer 1826"])
    restored = restore(snapshot(won))
    Str.contains(won.last_msg, "DATE QUEST WIN!")
    and Str.contains(snapshot(won), "\"seed\"")
    and restored.seed == 5
    and restored.game == won.game
    and ch_decode(update(restored, 1, "next").game).seed == 5
    and !Str.contains(snapshot(init(0)), "\"seed\"")
}

# Date Quest: button labels, bracketed labels, case and aliases all drive
# the same canonical commands; the GOAL and state-aware Buttons rows show.
expect {
    started = update(init(0), 1, "[PLAY]")
    answered = update(started, 1, "ANSWER 28")
    guessed = update(answered, 1, "guess 51")
    hinted = update(guessed, 1, "[clue]")
    exited = update(hinted, 1, "[challenge off]")
    ch_decode(started.game).round == 1
    and Str.contains(stdio_view(started), "GOAL:")
    and Str.contains(stdio_view(started), "Buttons: [hint] [help] [challenge off]")
    and Str.contains(stdio_view(init(0)), "Buttons: [challenge] [help]")
    and ch_decode(answered.game).round == 2
    and ch_decode(guessed.game).round == 3
    and ch_decode(hinted.game).hinted == 1
    and exited.game == ""
    and Str.contains(update(init(0), 1, "help").last_msg, "Buttons: [challenge] [help]")
}

# Date Quest: extra words and junk options are rejected with a notice and
# change nothing; empty and idle game commands get feedback too.
expect {
    mid = ch_run(init(0), ["challenge", "answer 28"])
    update(init(0), 1, "challenge junk").game == ""
    and Str.contains(update(init(0), 1, "challenge junk").last_msg, "unknown_challenge_option")
    and update(mid, 1, "answer 51 junk").game == mid.game
    and update(mid, 1, "51 junk").game == mid.game
    and update(mid, 1, "hint junk").game == mid.game
    and update(mid, 1, "quit junk").game == mid.game
    and update(mid, 1, "challenge off junk").game == mid.game
    and Str.contains(update(mid, 1, "hint junk").last_msg, "extra_words")
    and update(init(0), 1, "next junk").month == init(0).month
    and !update(init(0), 1, "export junk").exported
    and Str.contains(update(init(0), 1, "").last_msg, "empty_command")
    and Str.contains(update(init(0), 1, "answer 1").last_msg, "date_quest_not_running")
    and Str.contains(update(init(0), 1, "hint").last_msg, "date_quest_not_running")
}

# Date Quest: the calendar tool is locked mid-round (no oracle), in the
# commands and in every view; events and month survive, and finishing or
# exiting unlocks it. A hint the score cannot pay becomes debt instead.
expect {
    setup = update(init(0), 1, "add 2026-12-10 09:00 30 Call")
    mid = update(setup, 1, "challenge")
    broke = update(mid, 1, "hint")
    ch_decode(broke.game).hinted == 1
    and ch_decode(broke.game).debt == 30
    and Str.contains(broke.last_msg, "DEBT=30")
    and Str.contains(update(mid, 1, "month 2023-02").last_msg, "calendar_locked")
    and update(mid, 1, "month 2023-02").month == mid.month
    and List.len(update(mid, 1, "add 2023-02-01 09:00 30 Sneak").events) == 1
    and Str.contains(update(mid, 1, "export").last_msg, "calendar_locked")
    and Str.contains(update(mid, 1, "import BEGIN:VCALENDAR").last_msg, "calendar_locked")
    and Str.contains(update(mid, 1, "ics BEGIN:VCALENDAR").last_msg, "calendar_locked")
    and Str.contains(update(mid, 1, "agenda 2023-02-01 28").last_msg, "calendar_locked")
    and !Str.contains(stdio_view(mid), "CAL month")
    and Str.contains(records(mid), "locked")
    and Str.contains(view(mid), "Calendar locked")
    and List.len(update(mid, 1, "challenge off").events) == 1
    and update(update(mid, 1, "challenge off"), 1, "next").month == mid.month + 1
}

# Date Quest: forged or implausible stored states are rejected, a legacy
# seven-field state restores byte-identically and upgrades on its next
# move, the level caps, and DANGER shows in the prompt on the last try.
expect {
    forged = restore("{\"v\":\"CAL1\",\"ics\":\"\",\"game\":\"1,7,1125,3,6,0,3,0,1\"}")
    inflated = restore("{\"v\":\"CAL1\",\"ics\":\"\",\"game\":\"1,7,999999,3,6,0,3\"}")
    legacy = restore("{\"v\":\"CAL1\",\"ics\":\"\",\"game\":\"1,2,100,3,1,0,3\"}")
    upgraded = update(legacy, 1, "answer 51")
    danger = ch_run(init(0), ["challenge", "answer 1", "answer 1"])
    forged.game == ""
    and inflated.game == ""
    and Str.contains(snapshot(legacy), "\"game\":\"1,2,100,3,1,0,3\"")
    and !Str.contains(snapshot(legacy), "\"seed\"")
    and ch_decode(upgraded.game).round == 3
    and ch_valid(upgraded.game)
    and ch_decode(ch_start(init(0), 999).game).level == 50
    and Str.contains(stdio_view(danger), "DANGER")
}

# Date Quest: hint debt survives restore, quit (plus the 25 abandonment
# debt) and restart; the restart re-rolls questions (run nonce), gains
# repay debt first, and hints cap at three per run.
expect {
    hinted = ch_run(init(0), ["challenge", "hint"])
    restored = restore(snapshot(hinted))
    quit = update(restored, 1, "quit")
    restarted = update(quit, 1, "challenge")
    answered = update(restarted, 1, "answer 28")
    capped = ch_run(init(0), ["challenge", "hint", "answer 28", "hint", "answer 51", "hint", "answer 4"])
    ch_decode(hinted.game).debt == 30
    and restored.quest_debt == 30
    and restored.game == hinted.game
    and Str.contains(snapshot(hinted), "\"quest_debt\":30")
    and quit.game == ""
    and quit.quest_debt == 55
    and ch_decode(restarted.game).run == 1
    and ch_decode(restarted.game).debt == 55
    and ch_decode(answered.game).score == 45
    and ch_decode(answered.game).debt == 0
    and ch_decode(update(answered, 1, "answer 51").game).tries == 2
    and ch_decode(update(answered, 1, "answer 66").game).score == 180
    and ch_decode(capped.game).hints == 3
    and update(capped, 1, "hint").game == capped.game
    and Str.contains(update(capped, 1, "hint").last_msg, "hint_cap_reached")
}

# Date Quest: a win escalates and a loss at level 2 eases back to level 1;
# wrong tries cut the gain and break the streak; junk/locked commands
# are ERRORs that change nothing but the message (steps/exported too).
expect {
    won = ch_run(init(0), ["challenge", "answer 28", "51", "answer 4", "answer 14", "answer 89", "answer 1095"])
    lost2 = ch_run(won, ["next", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"])
    sloppy = ch_run(init(0), ["challenge", "answer 1", "answer 28"])
    exported = update(init(0), 1, "export")
    mid = ch_run(init(0), ["challenge", "answer 28"])
    Str.contains(lost2.last_msg, "DATE QUEST LOSE!")
    and Str.contains(lost2.last_msg, "GRADE=")
    and ch_decode(update(lost2, 1, "next").game).level == 1
    and ch_decode(sloppy.game).score == 80
    and ch_decode(sloppy.game).streak == 0
    and update(exported, 1, "banana junk").steps == exported.steps
    and update(exported, 1, "banana junk").exported
    and update(mid, 1, "hint junk").steps == mid.steps
    and update(mid, 1, "month 2023-02").steps == mid.steps
    and update(mid, 1, "month 2023-02").game == mid.game
}

# Date Quest: implausible stored states are rejected even in legacy form
# (score past the completed rounds' maximum, stored zero tries, a streak
# surviving a spent try), seeds past the moduli cycle still vary the
# questions, records carry no raw game state, and every finished-state
# button label is accepted verbatim.
expect {
    won = ch_run(init(0), ["challenge", "answer 28", "51", "answer 4", "answer 14", "answer 89", "answer 1095"])
    mid = ch_run(init(0), ["challenge", "answer 28"])
    restore("{\"v\":\"CAL1\",\"ics\":\"\",\"game\":\"1,2,1125,3,1,0,3\"}").game == ""
    and restore("{\"v\":\"CAL1\",\"ics\":\"\",\"game\":\"1,1,0,3,0,0,0\"}").game == ""
    and restore("{\"v\":\"CAL1\",\"ics\":\"\",\"game\":\"1,3,235,3,2,0,2\"}").game == ""
    and ch_decode(ch_run(init(1260), ["challenge", "answer 29"]).game).round == 2
    and !Str.contains(records(mid), "\"game\":")
    and Str.contains(stdio_view(won), "Buttons: [next] [challenge] [challenge off] [help]")
    and ch_decode(update(won, 1, "[next]").game).level == 2
    and ch_decode(update(won, 1, "[challenge]").game).round == 1
    and update(won, 1, "[challenge off]").game == ""
    and Str.contains(update(won, 1, "[help]").last_msg, "Buttons: [next]")
    and Str.contains(won.last_msg, "SCORE=1125")
    and Str.contains(won.last_msg, "GRADE=S")
}

# Public iCalendar input: the omitted spring-forward day is not counted,
# but the two valid EXDATEs are. Folding, save/restore and canonical export
# must keep both exclusions without adding an extra day to compensate.
expect {
    ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//ID conformance//EN\r\nBEGIN:VEVENT\r\nUID:folded-spring@example.invalid\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=America/New_York:20260307T023000\r\nDURATION:PT15M\r\nRRULE:FREQ=DAILY;COUNT=5\r\nEXDATE;TZID=America/New_York:20260309T023000,\r\n 20260311T023000\r\nSUMMARY:Folded spring gap\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    first = update(init(0), 1, "import ${ics}")
    stored = restore(snapshot(first))
    canonical = export_ics(stored.events)
    again = update(init(0), 1, "import ${canonical}")
    from = local_at(2026, 3, 7, 0, 0)
    through = local_at(2026, 3, 16, 0, 0)
    expected = [local_at(2026, 3, 7, 7, 30), local_at(2026, 3, 10, 6, 30), local_at(2026, 3, 12, 6, 30)]
    first.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and export_ics(first.events) == canonical
    and export_ics(again.events) == canonical
    and Str.contains(canonical, "RRULE:FREQ=DAILY;COUNT=5\r\n")
    and Str.contains(canonical, "EXDATE;TZID=America/New_York:20260309T023000,20260311T023000\r\n")
    and List.all([first, stored, again], |model| {
        match model.events {
            [event] => occurrences(event, from, through) == expected
            _ => Bool.False
        }
    })
}

# RFC 5545 section 3.3.5 uses the first occurrence of an ambiguous local time.
# New York's repeated 01:30 is therefore 05:30Z, not the second 06:30Z.
# A local EXDATE removes that occurrence without moving the COUNT boundary.
expect {
    invite = |except| "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//ID conformance//EN\r\nBEGIN:VEVENT\r\nUID:folded-autumn@example.invalid\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=America/New_York:20261031T013000\r\nDURATION:PT15M\r\nRRULE:FREQ=DAILY;COUNT=3\r\n${except}SUMMARY:Autumn fold\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    plain = invite("")
    base = update(init(0), 1, "import ${plain}")
    exclude = "EXDATE;TZID=America/New_York:20261101T013000\r\n"
    with_exclusion = invite(exclude)
    filtered = update(init(0), 1, "import ${with_exclusion}")
    stored = restore(snapshot(filtered))
    canonical = export_ics(stored.events)
    again = update(init(0), 1, "import ${canonical}")
    from = local_at(2026, 10, 31, 0, 0)
    through = local_at(2026, 11, 5, 0, 0)
    early = local_at(2026, 10, 31, 5, 30)
    fold_first = local_at(2026, 11, 1, 5, 30)
    late = local_at(2026, 11, 2, 6, 30)
    starts = |model| match model.events {
        [event] => occurrences(event, from, through)
        _ => []
    }
    base.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and filtered.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and starts(base) == [early, fold_first, late]
    and Str.contains(canonical, exclude)
    and export_ics(again.events) == canonical
    and List.all([filtered, stored, again], |model| {
        starts(model) == [early, late]
    })
}

# --- Shared ProductivityApi & Primitives integration ------------------------

item_uri : Str -> Str
item_uri = |id| ProductivityApi.ref_uri(ProductivityApi.Domain.CalPersonal, id)

expect {
    u = item_uri("standup")
    u == "id.cal-personal/v1:event:standup"
        and Primitives.canonical_app_id("cal-personal") == "cal-personal"
        and Str.contains(records(init(0)), "\"event_uris\":")
        and (match ProductivityApi.parse_item_ref(u) { Ok(r) => r.id == "standup", Err(_) => Bool.False })
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"result\",\"id\":\"time.now\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"result\",\"id\":\"time.now\",\"ok\":true,\"value\":{}}")
    OptionalCap.is_refused(refused.refused_caps, "time.now")
        and !Str.contains(wants(refused), "time.now")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.now")
}

# RFC 5545 yearly DATE recurrence: missing Feb 29s are not valid instances,
# and EXDATE removes a valid occurrence without extending COUNT. Check the
# actual iCalendar parser, snapshot and canonical export, not only commands.
expect {
    invite = |except| "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//ID conformance//EN\r\nBEGIN:VEVENT\r\nUID:leap-day@example.invalid\r\nDTSTAMP:20240101T000000Z\r\nDTSTART;VALUE=DATE:20240229\r\nRRULE:FREQ=YEARLY;COUNT=3\r\n${except}SUMMARY:Leap day\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    plain = invite("")
    base = update(init(0), 1, "import ${plain}")
    exclude = "EXDATE;VALUE=DATE:20280229\r\n"
    with_exclusion = invite(exclude)
    filtered = update(init(0), 1, "import ${with_exclusion}")
    stored = restore(snapshot(filtered))
    canonical = export_ics(stored.events)
    again = update(init(0), 1, "import ${canonical}")
    from = day_number(2024, 1, 1)
    through = day_number(2040, 1, 1)
    starts = |model| day_starts(model, "leap-day@example.invalid", from, through)
    base.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and filtered.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and starts(base) == ["2024-02-29", "2028-02-29", "2032-02-29"]
    and Str.contains(canonical, "RRULE:FREQ=YEARLY;COUNT=3\r\n")
    and Str.contains(canonical, exclude)
    and export_ics(again.events) == canonical
    and List.all([filtered, stored, again], |model| {
        starts(model) == ["2024-02-29", "2032-02-29"]
    })
}

# Last business day: February exclusion consumes COUNT, but RDATE is independent.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:last-business\nDTSTART;VALUE=DATE:20240131\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4\nEXDATE;VALUE=DATE:20240229\nRDATE;VALUE=DATE:20240201\nSUMMARY:Last business day\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    export = export_ics(m.events)
    again = update(init(0), 1, "import ${export}")
    m.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and day_starts(m, "last-business", day_number(2024, 1, 1), day_number(2024, 6, 1)) == ["2024-01-31", "2024-02-01", "2024-03-29", "2024-04-30"]
    and Str.contains(export, "RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4")
    and Str.contains(snapshot(m), "\"CAL3\"")
    and restore(snapshot(m)).events == m.events
    and snapshot(restore(snapshot(m))) == snapshot(m)
    and export_ics(again.events) == export
}

expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:first-last\nDTSTART;VALUE=DATE:20240201\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=+1,-1,1;COUNT=4\nSUMMARY:First and last\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    day_starts(m, "first-last", day_number(2024, 2, 1), day_number(2024, 5, 1)) == ["2024-02-01", "2024-02-29", "2024-03-01", "2024-03-29"]
    and Str.contains(export_ics(m.events), "BYSETPOS=1,-1;COUNT=4")
    and restore(snapshot(m)).events == m.events
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:never\nDTSTART;VALUE=DATE:20240101\nRRULE:FREQ=MONTHLY;BYDAY=MO;BYSETPOS=366;COUNT=2\nSUMMARY:Only explicit DTSTART\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    day_starts(m, "never", day_number(2024, 1, 1), day_number(2025, 1, 1)) == ["2024-01-01"]
}
expect List.all(["FREQ=WEEKLY;BYDAY=MO;BYSETPOS=1", "FREQ=MONTHLY;BYSETPOS=-1", "FREQ=MONTHLY;BYDAY=MO;BYSETPOS=0", "FREQ=MONTHLY;BYDAY=MO;BYSETPOS=367", "FREQ=MONTHLY;BYDAY=MO;BYSETPOS=-1;BYSETPOS=1"], |rule| {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:bad\nDTSTART;VALUE=DATE:20240101\nRRULE:${rule}\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    List.is_empty(m.events) and Str.contains(m.last_msg, "rrule:BYSETPOS")
})

# Runtime rules receipt is additive, not provenance for old saved events.
expect {
    m = init(0)
    r = records(m)
    Str.contains(r, "\"tzdb_version\":\"2025b\"")
    and Str.contains(r, "\"tzdb_profile\":\"pinned-current-rule-subset\"")
    and records(restore(snapshot(m))) == r
}

# A detached UTC instance can move across the queried month; cancellation
# and an overlapping replacement preserve independent series identities.
expect {
    lines = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:series", "RECURRENCE-ID:20261201T090000Z", "DTSTART:20270101T100000Z", "DURATION:PT45M", "SUMMARY:Moved", "END:VEVENT", "BEGIN:VEVENT", "UID:series", "DTSTART:20261201T090000Z", "DURATION:PT30M", "RRULE:FREQ=DAILY;COUNT=3", "SUMMARY:Master", "END:VEVENT", "BEGIN:VEVENT", "UID:series", "RECURRENCE-ID:20261202T090000Z", "STATUS:CANCELLED", "END:VEVENT", "END:VCALENDAR"]
    m = import_ics(init(0), Str.to_utf8(Str.join_with(lines, "\r\n")))
    dec = window_occurrences(m.events, local_at(2026, 12, 1, 0, 0), local_at(2027, 1, 1, 0, 0))
    jan = window_occurrences(m.events, local_at(2027, 1, 1, 0, 0), local_at(2027, 1, 2, 0, 0))
    restored = restore(snapshot(m))
    List.len(m.events) == 1 and m.last_msg == "IMPORTED added=3 replaced=0 skipped=0"
    and List.map(dec, |o| o.start) == [local_at(2026, 12, 3, 9, 0)]
    and List.map(jan, |o| { start: o.start, duration: o.duration, summary: o.summary }) == [{ start: local_at(2027, 1, 1, 10, 0), duration: 45, summary: "Moved" }]
    and Str.contains(snapshot(m), "\"v\":\"CAL4\"")
    and restored.events == m.events and snapshot(restored) == snapshot(m)
    and Str.contains(export_ics(m.events), "RECURRENCE-ID:20261202T090000Z\r\nSTATUS:CANCELLED")
    and update(m, 1, "alarm series 10").last_msg == "ALARM series 10m before"
}

# Two different identities may occupy the same minute. An out-of-series
# and a duplicate exception must not replace the master or each other.
expect {
    lines = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:series", "DTSTART:20261201T090000Z", "DURATION:PT30M", "RRULE:FREQ=DAILY;COUNT=3", "SUMMARY:Master", "END:VEVENT", "BEGIN:VEVENT", "UID:series", "RECURRENCE-ID:20261201T090000Z", "DTSTART:20261202T090000Z", "SUMMARY:Moved", "END:VEVENT", "BEGIN:VEVENT", "UID:series", "RECURRENCE-ID:20261203T090000Z", "STATUS:CANCELLED", "END:VEVENT", "BEGIN:VEVENT", "UID:series", "RECURRENCE-ID:20261203T090000Z", "DTSTART:20261204T090000Z", "END:VEVENT", "BEGIN:VEVENT", "UID:series", "RECURRENCE-ID:20261230T090000Z", "STATUS:CANCELLED", "END:VEVENT", "END:VCALENDAR"]
    m = import_ics(init(0), Str.to_utf8(Str.join_with(lines, "\r\n")))
    got = window_occurrences(m.events, local_at(2026, 12, 1, 0, 0), local_at(2026, 12, 4, 0, 0))
    m.last_msg == "IMPORTED added=2 replaced=0 skipped=3 reasons=recurrence_id"
    and List.map(got, |o| o.original) == [local_at(2026, 12, 1, 9, 0), local_at(2026, 12, 2, 9, 0), local_at(2026, 12, 3, 9, 0)]
    and List.map(got, |o| o.start) == [local_at(2026, 12, 2, 9, 0), local_at(2026, 12, 2, 9, 0), local_at(2026, 12, 3, 9, 0)]
    and List.map(got, |o| o.summary) == ["Moved", "Master", "Master"]
    and Str.contains(agenda_line(List.first(got) ?? { original: 0, start: 0, duration: 0, all_day: Bool.False, uid: "", summary: "" }), "moved from 2026-12-01 09:00")
    and restore(snapshot(m)).events == m.events
}

# Invalid/unsupported detached inputs cannot replace or mutate the series.
expect {
    master = ["BEGIN:VEVENT", "UID:x", "DTSTART:20261201T090000Z", "DURATION:PT30M", "RRULE:FREQ=DAILY;COUNT=2", "END:VEVENT"]
    variants = [
        ["RECURRENCE-ID;RANGE=THISANDFUTURE:20261201T090000Z", "STATUS:CANCELLED"],
        ["RECURRENCE-ID;RANGE=:20261201T090000Z", "STATUS:CANCELLED"],
        ["RECURRENCE-ID;VALUE=DATE:20261201", "STATUS:CANCELLED"],
        ["RECURRENCE-ID;TZID=America/New_York:20261201T040000", "STATUS:CANCELLED"],
        ["RECURRENCE-ID:20261201T090000Z", "DTSTART:20261201T100000", "DURATION:PT30M"],
        ["RECURRENCE-ID:20261201T090000Z", "DTSTART:20261201T100000Z", "DTEND:20261201T110000Z", "DURATION:PT30M"],
        ["RECURRENCE-ID:20261201T090000Z", "DTSTART:20261201T100000Z", "BEGIN:VALARM", "ACTION:DISPLAY", "TRIGGER:PT0M", "END:VALARM"],
    ]
    List.all(variants, |props| {
        lines = List.concat(List.concat(List.concat(["BEGIN:VCALENDAR"], master), List.concat(["BEGIN:VEVENT", "UID:x"], props)), ["END:VEVENT", "END:VCALENDAR"])
        m = import_ics(init(0), Str.to_utf8(Str.join_with(lines, "\r\n")))
        List.len(m.events) == 1 and List.all(m.events, |e| List.is_empty(e.exceptions)) and m.last_msg == "IMPORTED added=1 replaced=0 skipped=1 reasons=recurrence_id"
    })
}

# A CAL4 wrapper that lost all exception lines is not a valid exception save.
expect {
    m = update(update(init(0), 1, "add 2026-12-01 09:00 30 Master"), 1, "repeat ev1 daily count 2")
    raw = RocJson.encode_or(RocJson.Object([{ key: "v", value: RocJson.String("CAL4") }, { key: "ics", value: RocJson.String(export_ics(m.events)) }]), "{}")
    snapshot(restore(raw)) == snapshot(init(0))
}

# Explicit DATE recurrence identities survive moves/cancellations and
# retain day precision in the exported detached VEVENTs.
expect {
    lines = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:dates", "RECURRENCE-ID;VALUE=DATE:20261230", "DTSTART;VALUE=DATE:20270102", "DURATION:P2D", "SUMMARY:Moved days", "END:VEVENT", "BEGIN:VEVENT", "UID:dates", "DTSTART;VALUE=DATE:20261230", "DURATION:P1D", "RRULE:FREQ=DAILY;COUNT=3", "SUMMARY:Master", "END:VEVENT", "BEGIN:VEVENT", "UID:dates", "RECURRENCE-ID;VALUE=DATE:20261231", "STATUS:CANCELLED", "END:VEVENT", "END:VCALENDAR"]
    m = import_ics(init(0), Str.to_utf8(Str.join_with(lines, "\r\n")))
    got = window_occurrences(m.events, local_at(2026, 12, 30, 0, 0), local_at(2027, 1, 4, 0, 0))
    m.last_msg == "IMPORTED added=3 replaced=0 skipped=0"
    and List.map(got, |o| o.original) == [local_at(2027, 1, 1, 0, 0), local_at(2026, 12, 30, 0, 0)]
    and List.map(got, |o| o.start) == [local_at(2027, 1, 1, 0, 0), local_at(2027, 1, 2, 0, 0)]
    and List.map(got, |o| o.duration) == [minutes_per_day, 2 * minutes_per_day]
    and List.all(got, |o| o.all_day) and snapshot(restore(snapshot(m))) == snapshot(m)
    and Str.contains(export_ics(m.events), "RECURRENCE-ID;VALUE=DATE:20261230\r\nDTSTART;VALUE=DATE:20270102\r\nDURATION:P2D")
}

expect {
    lines = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:dates", "DTSTART;VALUE=DATE:20261230", "RRULE:FREQ=DAILY;COUNT=2", "END:VEVENT", "BEGIN:VEVENT", "UID:dates", "RECURRENCE-ID:20261230T000000Z", "STATUS:CANCELLED", "END:VEVENT", "BEGIN:VEVENT", "UID:dates", "RECURRENCE-ID;VALUE=DATE:20261231", "DTSTART;VALUE=DATE:20270101", "DURATION:PT30M", "END:VEVENT", "END:VCALENDAR"]
    m = import_ics(init(0), Str.to_utf8(Str.join_with(lines, "\r\n")))
    m.last_msg == "IMPORTED added=1 replaced=0 skipped=2 reasons=recurrence_id" and List.all(m.events, |e| List.is_empty(e.exceptions))
}


# Same-zone detached local identity survives a spring offset change.
expect {
    lines = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:z", "DTSTART;TZID=America/New_York:20260307T090000", "DURATION:PT30M", "RRULE:FREQ=DAILY;COUNT=3", "SUMMARY:Master", "END:VEVENT", "BEGIN:VEVENT", "UID:z", "RECURRENCE-ID;TZID=America/New_York:20260307T090000", "DTSTART;TZID=America/New_York:20260309T100000", "DURATION:PT45M", "SUMMARY:Moved", "END:VEVENT", "BEGIN:VEVENT", "UID:z", "RECURRENCE-ID;TZID=America/New_York:20260308T090000", "STATUS:CANCELLED", "END:VEVENT", "END:VCALENDAR"]
    m = import_ics(init(0), Str.to_utf8(Str.join_with(lines, "\r\n")))
    got = window_occurrences(m.events, local_at(2026, 3, 7, 0, 0), local_at(2026, 3, 10, 0, 0))
    m.last_msg == "IMPORTED added=3 replaced=0 skipped=0"
    and List.map(got, |o| o.original) == [local_at(2026, 3, 9, 13, 0), local_at(2026, 3, 7, 14, 0)]
    and List.map(got, |o| o.start) == [local_at(2026, 3, 9, 13, 0), local_at(2026, 3, 9, 14, 0)]
    and List.map(got, |o| o.duration) == [30, 45]
    and snapshot(restore(snapshot(m))) == snapshot(m)
    and Str.contains(export_ics(m.events), "RECURRENCE-ID;TZID=America/New_York:20260307T090000")
}

expect {
    base = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:z", "DTSTART;TZID=America/New_York:20260307T023000", "RRULE:FREQ=DAILY;COUNT=3", "END:VEVENT"]
    variants = [
        ["RECURRENCE-ID;TZID=America/New_York:20260308T023000", "STATUS:CANCELLED"],
        ["RECURRENCE-ID;TZID=Europe/Berlin:20260307T023000", "STATUS:CANCELLED"],
        ["RECURRENCE-ID;VALUE=DATE;TZID=America/New_York:20260307T023000", "STATUS:CANCELLED"],
        ["RECURRENCE-ID;TZID=America/New_York:20260307T023000", "DTSTART;TZID=America/New_York:20260308T023000"],
    ]
    List.all(variants, |props| {
        lines = List.concat(List.concat(base, List.concat(["BEGIN:VEVENT", "UID:z"], props)), ["END:VEVENT", "END:VCALENDAR"])
        m = import_ics(init(0), Str.to_utf8(Str.join_with(lines, "\r\n")))
        m.last_msg == "IMPORTED added=1 replaced=0 skipped=1 reasons=recurrence_id" and List.all(m.events, |e| List.is_empty(e.exceptions))
    })
}


# At the autumn fold, the master chooses the first instance per the pinned
# rule; a named cancellation uses that identity, not the second UTC instant.
# A move spanning the clock change uses elapsed DTEND duration.
expect {
    lines = ["BEGIN:VCALENDAR", "BEGIN:VEVENT", "UID:fold", "DTSTART;TZID=America/New_York:20261031T013000", "DURATION:PT30M", "RRULE:FREQ=DAILY;COUNT=3", "END:VEVENT", "BEGIN:VEVENT", "UID:fold", "RECURRENCE-ID;TZID=America/New_York:20261101T013000", "STATUS:CANCELLED", "END:VEVENT", "BEGIN:VEVENT", "UID:fold", "RECURRENCE-ID;TZID=America/New_York:20261031T013000", "DTSTART;TZID=America/New_York:20261101T003000", "DTEND;TZID=America/New_York:20261101T023000", "END:VEVENT", "END:VCALENDAR"]
    m = import_ics(init(0), Str.to_utf8(Str.join_with(lines, "\r\n")))
    got = window_occurrences(m.events, local_at(2026, 10, 31, 0, 0), local_at(2026, 11, 3, 0, 0))
    m.last_msg == "IMPORTED added=3 replaced=0 skipped=0"
    and List.map(got, |o| o.original) == [local_at(2026, 10, 31, 5, 30), local_at(2026, 11, 2, 6, 30)]
    and List.map(got, |o| o.start) == [local_at(2026, 11, 1, 4, 30), local_at(2026, 11, 2, 6, 30)]
    and List.map(got, |o| o.duration) == [180, 30]
    and snapshot(restore(snapshot(m))) == snapshot(m)
}


# A standalone local import can address the canonical saved master without
# requiring the old file. Replacing the exact exception does not replace
# the master or unrelated occurrences.
expect {
    base = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:series\r\nDTSTART;TZID=America/New_York:20260307T090000\r\nDURATION:PT30M\r\nRRULE:FREQ=DAILY;COUNT=3\r\nSUMMARY:Master\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    move = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:series\r\nRECURRENCE-ID;TZID=America/New_York:20260307T090000\r\nDTSTART;TZID=America/New_York:20260309T100000\r\nDURATION:PT45M\r\nSUMMARY:Moved\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    cancel = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:series\r\nRECURRENCE-ID;TZID=America/New_York:20260307T090000\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    original = import_ics(init(0), Str.to_utf8(base))
    moved = import_ics(original, Str.to_utf8(move))
    cancelled = import_ics(restore(snapshot(moved)), Str.to_utf8(cancel))
    from = local_at(2026, 3, 7, 0, 0)
    to = local_at(2026, 3, 10, 0, 0)
    moved.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and List.map(window_occurrences(moved.events, from, to), |o| o.start) == [local_at(2026, 3, 8, 13, 0), local_at(2026, 3, 9, 13, 0), local_at(2026, 3, 9, 14, 0)]
    and cancelled.last_msg == "IMPORTED added=0 replaced=1 skipped=0"
    and List.map(window_occurrences(cancelled.events, from, to), |o| o.start) == [local_at(2026, 3, 8, 13, 0), local_at(2026, 3, 9, 13, 0)]
    and snapshot(restore(snapshot(cancelled))) == snapshot(cancelled)
    and List.map(cancelled.events, |e| e.summary) == ["Master"]
}

expect {
    base = import_ics(init(0), Str.to_utf8("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART:20261201T090000Z\r\nDURATION:PT30M\r\nRRULE:FREQ=DAILY;COUNT=2\r\nEND:VEVENT\r\nEND:VCALENDAR"))
    detached = ["BEGIN:VEVENT", "UID:x", "RECURRENCE-ID:20261201T090000Z", "STATUS:CANCELLED", "END:VEVENT"]
    variants = [
        List.concat(detached, detached),
        List.concat(["BEGIN:VEVENT", "UID:x", "END:VEVENT"], detached),
        ["BEGIN:VEVENT", "UID:x", "RECURRENCE-ID:20261201T090000Z", "SEQUENCE:1", "STATUS:CANCELLED", "END:VEVENT"],
        ["BEGIN:VEVENT", "UID:missing", "RECURRENCE-ID:20261201T090000Z", "STATUS:CANCELLED", "END:VEVENT"],
        ["BEGIN:VEVENT", "UID:x", "RECURRENCE-ID:20261205T090000Z", "STATUS:CANCELLED", "END:VEVENT"],
    ]
    List.all(variants, |rows| {
        m = import_ics(base, Str.to_utf8(Str.join_with(List.concat(List.concat(["BEGIN:VCALENDAR"], rows), ["END:VCALENDAR"]), "\r\n")))
        m.events == base.events and Str.contains(m.last_msg, "recurrence_id")
    })
}


# Inherited VALARM applies to actual moved, not cancelled, occurrences.
# Two original IDs at the same start coalesce into one host schedule.
expect {
    ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:series\nDTSTART:20261210T090000Z\nDURATION:PT30M\nRRULE:FREQ=DAILY;COUNT=3\nSUMMARY:Master\nBEGIN:VALARM\nTRIGGER:-PT15M\nEND:VALARM\nEND:VEVENT\nBEGIN:VEVENT\nUID:series\nRECURRENCE-ID:20261210T090000Z\nDTSTART:20261212T090000Z\nSUMMARY:Moved\nEND:VEVENT\nBEGIN:VEVENT\nUID:series\nRECURRENCE-ID:20261211T090000Z\nSTATUS:CANCELLED\nEND:VEVENT\nEND:VCALENDAR"
    m = update(init(0), 1, "import ${ics}")
    scheduled = update(m, 0, now_result("r0", unix_ms(day_number(2026, 12, 9), 12, 0, 0)))
    fired = update(scheduled, 0, "{\"cap\":\"schedule\",\"event\":\"fired\",\"id\":\"alarm-1\"}")
    m.last_msg == "IMPORTED added=3 replaced=0 skipped=0"
    and List.map(scheduled.scheduled, |a| a.at) == [unix_ms(day_number(2026, 12, 12), 8, 45, 0)]
    and snapshot(restore(snapshot(scheduled))) == snapshot(scheduled)
    and fired.last_msg == "ALARM series Moved | Master at 2026-12-12 09:00"
    and fired.fired == 1 and List.is_empty(fired.scheduled)
}

# A cancellation can arrive after schedule.at but before the next time.now
# answer. A late obsolete host fire must not present a cancelled reminder.
expect {
    m1 = update(update(update(init(0), 1, "add 2026-12-10 09:00 30 Master"), 1, "repeat ev1 daily count 3"), 1, "alarm ev1 15")
    m2 = update(m1, 0, now_result("r0", unix_ms(day_number(2026, 12, 9), 12, 0, 0)))
    cancel = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:ev1\nRECURRENCE-ID:20261210T090000Z\nSTATUS:CANCELLED\nEND:VEVENT\nEND:VCALENDAR"
    m3 = update(m2, 1, "import ${cancel}")
    stale = update(m3, 0, "{\"cap\":\"schedule\",\"event\":\"fired\",\"id\":\"alarm-1\"}")
    m3.last_msg == "IMPORTED added=1 replaced=0 skipped=0"
    and stale.fired == 0 and stale.last_msg == m3.last_msg
    and List.map(stale.scheduled, |a| a.at) == [unix_ms(day_number(2026, 12, 11), 8, 45, 0)]
    and update(stale, 1, "alarm ev1 off").last_msg == "ALARM_OFF ev1"
}
