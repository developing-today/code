import cal.Recurrence
import cal.PinnedZone
import cal.Monthly
import cal.DateSet
import cal.OccurrenceOverride
import cal.FixedSeries
import cal.WallSeries
import primitives.Primitives
import transclude.Transclude
import lib.RocNum
import lib.Ui
import lib.Line
import sync.OrderedLog
import lib.RocJson
import lib.RocText

## cal-shared: a multi-writer shared calendar with per-viewer free/busy.
##
## Starter Conformance Library slice 2, second app (#21552). Pure and
## deterministic: the app never reads a clock, and the same commands give the
## same calendar on every platform.
##
## - Every change is an operation in an append-only log. Each writer keeps a
##   replica of the log, and `sync` merges two replicas by set union, so any
##   order of syncs reaches the same state (a state-based CRDT).
## - Operations carry a Lamport clock and are kept in one total order:
##   clock, then writer, then the writer's sequence number.
## - An event's time and title are multi-value registers. An edit names the
##   register heads its writer had seen, so two writers who move the same
##   event without seeing each other leave two heads. The calendar shows the
##   later head and reports the conflict, never dropping either silently. The
##   next edit by anyone who has seen both heads resolves it.
## - Each writer owns the events they create and grants other people one of
##   four levels on their own calendar: `none`, `freebusy`, `details` or
##   `edit`. A viewer sees only what each owner granted them: nothing, a busy
##   block, or the event. Only the owner and people granted `edit` can move,
##   rename or delete an owner's event. Grants are read from the merged log,
##   so a revoked `edit` grant also withdraws the edits made under it.
## - `freebusy` prints the viewer's projection as an RFC 5545 `VFREEBUSY`,
##   with overlapping busy blocks merged so it does not reveal how many events
##   lie behind a block.
##
## Times are UTC at minute resolution, as in cal-personal. Fixed UTC
## series and detached time changes are native; named wall-time and alarms
## remain later profiles.
##
## - Arcade challenge (`play`/`challenge`): six escalating multiple-choice
##   rounds over grant levels, sync union, Lamport order, conflict heads,
##   free/busy merging and revocation. Prompts are fixed hypotheticals and
##   never name a live event, uid or title, so a campaign leaks nothing a
##   `freebusy`/`none` viewer could not already see. A nonzero init seed
##   rotates each round's options (seed 0 keeps the canonical order), a
##   win followed by `next` raises the level (fewer lives/tries, awards
##   scaled by level), wrong answers give no too-low/too-high oracle, and
##   undo never refunds a hint, try, life or point already spent. Junk
##   input is a loud `ERROR:` that changes nothing but `last_msg` (not
##   even `steps` or the free/busy flag). The view always carries a
##   state-aware `Buttons:` row whose labels are exactly the typed
##   commands; the HUD and `challenge` records/snapshot key appear only
##   during or after a campaign, legacy snapshots restore challenge-off,
##   and a challenge snapshot is accepted only inside the reachable
##   score/lives/tries/streak envelope for its level.

Op : {
    writer : Str,
    seq : U64,
    lamport : U64,
    uid : Str,
    kind : Str,
    start : U64,
    duration : U64,
    level : U64,
    text : Str,
    prev : List(Str),
}

Replica : { name : Str, ops : List(Op), seq : U64 }

## Challenge phase: 0 inactive, 1 playing, 2 won, 3 lost. The prev_*
## fields hold the one-step undo state (has_prev says whether it is live).
ChallengeState : {
    phase : U64,
    round_no : U64,
    score : U64,
    lives : U64,
    tries : U64,
    hints : U64,
    streak : U64,
    prev_phase : U64,
    prev_round_no : U64,
    prev_score : U64,
    prev_lives : U64,
    prev_tries : U64,
    prev_hints : U64,
    prev_streak : U64,
    has_prev : Bool,
    level : U64,
}

Model : {
    oversized : Str,
    replicas : List(Replica),
    current : Str,
    viewer : Str,
    from : U64,
    days : U64,
    show_freebusy : Bool,
    steps : U64,
    last_msg : Str,
    challenge : ChallengeState,
    seed : U64,
}

challenge_off : ChallengeState
challenge_off = {
    phase: 0,
    round_no: 0,
    score: 0,
    lives: 3,
    tries: 3,
    hints: 0,
    streak: 0,
    prev_phase: 0,
    prev_round_no: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_hints: 0,
    prev_streak: 0,
    has_prev: Bool.False,
    level: 1,
}

Register : { value : Op, heads : List(Op) }

Entry : {
    uid : Str,
    owner : Str,
    start : U64,
    duration : U64,
    interval_days : U64,
    occurrence_count : U64,
    wall_zone : Str,
    wall_version : Str,
    time_head : Str,
    recurrence_id : U64,
    title : Str,
    time_conflict : Bool,
    title_conflict : Bool,
    deleted : Bool,
}

Seen : { entry : Entry, level : U64 }

Span : { start : U64, end : U64 }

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

## Grant levels, lowest first.
level_names : List(Str)
level_names = ["none", "freebusy", "details", "edit"]

level_edit : U64
level_edit = 3

default_writer : Str
default_writer = "alice"

init : U64 -> Model
init = |seed| {
    oversized: "",
    replicas: [{ name: default_writer, ops: [], seq: 1 }],
    current: default_writer,
    viewer: default_writer,
    from: day_number(2026, 12, 1),
    days: 7,
    show_freebusy: Bool.False,
    steps: 0,
    last_msg: "READY cal-shared replica=alice",
    challenge: challenge_off,
    seed: seed,
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    if model.oversized != "" { model } else { dispatch(model, raw_ev) }
}

dispatch : Model, Str -> Model
dispatch = |model, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, cmd.args)
        "viewer" => handle_viewer(model, cmd.args)
        "add" => handle_add(model, cmd.args)
        "add-ixdtf" => handle_ixdtf(model, cmd.args, Bool.False)
        "move" => handle_move(model, cmd.args)
        "move-ixdtf" => handle_ixdtf(model, cmd.args, Bool.True)
        "repeat" => handle_repeat(model, cmd.args)
        "repeat-wall" => handle_repeat_wall(model, cmd.args)
        "cancel-instance" => handle_exception(model, cmd.args, "exception-cancel")
        "move-instance" => handle_exception(model, cmd.args, "exception-move")
        "clear-instance" => handle_exception(model, cmd.args, "exception-clear")
        "rename" => handle_rename(model, cmd.args)
        "delete" => handle_delete(model, cmd.args)
        "grant" => handle_grant(model, cmd.args)
        "sync" => handle_sync(model, cmd.args)
        "syncall" => sync_all(model)
        "range" => handle_range(model, cmd.args)
        "freebusy" => handle_freebusy(model, cmd.args)
        "conflicts" => { ..model, last_msg: conflict_report(current_ops(model), model.viewer) }
        "play" => handle_challenge_start(model, cmd.args, 0)
        "challenge" => handle_challenge_start(model, cmd.args, 0)
        "again" => handle_challenge_start(model, cmd.args, 1)
        "next" => handle_challenge_start(model, cmd.args, 1)
        "restart" => handle_challenge_start(model, cmd.args, 0)
        "answer" => handle_challenge_answer(model, cmd.args)
        "guess" => handle_challenge_answer(model, cmd.args)
        "hint" => handle_challenge_hint(model, cmd.args)
        "clue" => handle_challenge_hint(model, cmd.args)
        "undo" => handle_challenge_undo(model, cmd.args)
        "score" => handle_challenge_score(model, cmd.args)
        "help" =>
            if List.is_empty(cmd.args) {
                { ..model, last_msg: if model.challenge.phase == 0 { help_text } else { challenge_help_text } }
            } else {
                { ..model, last_msg: "ERROR: help takes no arguments" }
            }
        "quit" => handle_quit(model, cmd.args)
        "1" => handle_bare_answer(model, 1)
        "2" => handle_bare_answer(model, 2)
        "3" => handle_bare_answer(model, 3)
        "4" => handle_bare_answer(model, 4)
        _ => { ..model, last_msg: "ERROR: unknown_command ${cmd.command}" }
    }
    if cmd.command == "" {
        next
    } else if Str.starts_with(next.last_msg, "ERROR:") {
        # Junk / refused input: loud ERROR, and nothing else moves - not
        # steps, not the free/busy flag, not the campaign, not the log.
        { ..next, steps: model.steps, show_freebusy: model.show_freebusy }
    } else if cmd.command == "freebusy" {
        { ..next, steps: next.steps + 1 }
    } else {
        { ..next, show_freebusy: Bool.False, steps: next.steps + 1 }
    }
}

help_text : Str
help_text = "COMMANDS: as <writer> | viewer <name> | add <uid> <YYYY-MM-DD> <HH:MM> <minutes> <title> | move <uid> <YYYY-MM-DD> <HH:MM> <minutes> | add-ixdtf <uid> <annotated timestamp> <minutes> <title> | move-ixdtf <uid> <annotated timestamp> <minutes> | repeat <uid> daily|weekly <count> [interval] or repeat <uid> off | repeat-wall <uid> <zone> daily|weekly <count> [interval] | cancel-instance/clear-instance <uid> <original UTC date> <time> | move-instance <uid> <original date> <time> <new date> <time> <minutes> | rename <uid> <title> | delete <uid> | grant <name> none|freebusy|details|edit | sync <from> <to> | syncall | range <YYYY-MM-DD> [days] | freebusy [viewer] | conflicts | quit"

challenge_help_text : Str
challenge_help_text = "COMMANDS: as <writer> | viewer <name> | add <uid> <YYYY-MM-DD> <HH:MM> <minutes> <title> | move <uid> <YYYY-MM-DD> <HH:MM> <minutes> | add-ixdtf <uid> <annotated timestamp> <minutes> <title> | move-ixdtf <uid> <annotated timestamp> <minutes> | repeat <uid> daily|weekly <count> [interval] or repeat <uid> off | repeat-wall <uid> <zone> daily|weekly <count> [interval] | cancel-instance/clear-instance <uid> <original UTC date> <time> | move-instance <uid> <original date> <time> <new date> <time> <minutes> | rename <uid> <title> | delete <uid> | grant <name> none|freebusy|details|edit | sync <from> <to> | syncall | range <YYYY-MM-DD> [days] | freebusy [viewer] | conflicts | play/challenge/restart (level 1) | answer <n> or bare 1-4 | hint | undo (never refunds hints/tries/lives/points) | next (after a win: level up; after a loss: retry level) | score | quit (exits challenge)"

handle_as : Model, List(Str) -> Model
handle_as = |model, args| {
    name = arg(args, 0)
    if !valid_name(name) {
        { ..model, last_msg: "ERROR: invalid_name" }
    } else {
        replica = find_replica(model, name)
        {
            ..put_replica(model, replica),
            current: name,
            viewer: name,
            last_msg: "AS ${name} ops=${U64.to_str(List.len(replica.ops))}",
        }
    }
}

handle_viewer : Model, List(Str) -> Model
handle_viewer = |model, args| {
    name = arg(args, 0)
    if valid_name(name) {
        { ..model, viewer: name, last_msg: "VIEWER ${name} visible=${U64.to_str(List.len(window_view(model, name)))}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_name" }
    }
}

handle_add : Model, List(Str) -> Model
handle_add = |model, args| {
    uid = arg(args, 0)
    date = parse_dash_date(arg(args, 1))
    time = parse_hhmm(arg(args, 2))
    minutes = RocText.digits_u64_or(arg(args, 3), 12, 0)
    title = join_from(args, 4)
    ops = current_ops(model)
    if !valid_uid(uid) {
        { ..model, last_msg: "ERROR: invalid_uid" }
    } else if has_create(ops, uid) {
        { ..model, last_msg: "ERROR: uid_taken ${uid}" }
    } else if !date.ok {
        { ..model, last_msg: "ERROR: invalid_date" }
    } else if !time.ok {
        { ..model, last_msg: "ERROR: invalid_time" }
    } else if !valid_duration(minutes) {
        { ..model, last_msg: "ERROR: invalid_duration" }
    } else if title == "" {
        { ..model, last_msg: "ERROR: missing_title" }
    } else {
        start = date.value * minutes_per_day + time.value
        op = { ..blank_op, uid: uid, kind: "create", start: start, duration: minutes, text: title }
        authored = author(model, op)
        { ..authored, last_msg: "ADDED ${uid} by ${model.current} at ${fmt_minute(start)} for ${U64.to_str(minutes)}m" }
    }
}

handle_move : Model, List(Str) -> Model
handle_move = |model, args| {
    uid = arg(args, 0)
    date = parse_dash_date(arg(args, 1))
    time = parse_hhmm(arg(args, 2))
    minutes = RocText.digits_u64_or(arg(args, 3), 12, 0)
    if !date.ok {
        { ..model, last_msg: "ERROR: invalid_date" }
    } else if !time.ok {
        { ..model, last_msg: "ERROR: invalid_time" }
    } else if !valid_duration(minutes) {
        { ..model, last_msg: "ERROR: invalid_duration" }
    } else {
        start = date.value * minutes_per_day + time.value
        ops = current_ops(model)
        fields = { ..blank_op, start: start, duration: minutes }
        message = |heads| "MOVED ${uid} to ${fmt_minute(start)} for ${U64.to_str(minutes)}m superseded=${U64.to_str(heads)}"
        match find_create(ops, uid) {
            Ok(create) => {
                current_time = register(ops, create, "time").value
                if series_kind(current_time.kind) and may_edit(ops, create.writer, model.current) and !is_deleted(ops, create) {
                    series = { ..fields, kind: current_time.kind, level: current_time.level, text: current_time.text }
                    if valid_recurrence_head(series) {
                        edit_register(model, uid, current_time.kind, series, message)
                    } else {
                        { ..model, last_msg: "ERROR: invalid_series_range" }
                    }
                } else {
                    edit_register(model, uid, "time", fields, message)
                }
            }
            Err(_) => { ..model, last_msg: "ERROR: unknown_event ${uid}" }
        }
    }
}

## Shared stores UTC instants, so either occurrence of a repeated local
## minute can be represented exactly. Only the pinned current-rule subset
## is supported; the named annotation is not persisted in the UTC log.
handle_ixdtf : Model, List(Str), Bool -> Model
handle_ixdtf = |model, args, moving| match PinnedZone.parse_ixdtf_instant(arg(args, 1)) {
    Err(_) => { ..model, last_msg: "ERROR: invalid_ixdtf (use a supported pinned zone and exact minute)" }
    Ok(stamp) => {
        ordinary = List.concat([arg(args, 0), fmt_date(stamp.utc / minutes_per_day), fmt_hhmm(stamp.utc % minutes_per_day)], List.drop_first(args, 2))
        if moving { handle_move(model, ordinary) } else { handle_add(model, ordinary) }
    }
}

# Finite UTC recurrence is part of the time MVR: never combine a rule
# selected from one concurrent head with a base instant from another.
valid_series_head : Op -> Bool
valid_series_head = |op| {
    interval = RocText.digits_u64_or(op.text, 12, 0)
    if op.level < 1 or op.level > 366 or interval < 1 or interval > 366 or U64.to_str(interval) != op.text or !valid_duration(op.duration) {
        Bool.False
    } else {
        end = day_number(10000, 1, 1) * minutes_per_day
        offset = (op.level - 1) * interval * minutes_per_day
        op.start >= day_number(1, 1, 1) * minutes_per_day and op.start < end and op.duration <= end - op.start and offset <= end - op.start - op.duration
    }
}

handle_repeat : Model, List(Str) -> Model
handle_repeat = |model, args| {
    uid = arg(args, 0)
    mode = arg(args, 1)
    size = List.len(args)
    ops = current_ops(model)
    match find_create(ops, uid) {
        Err(_) => { ..model, last_msg: "ERROR: unknown_event ${uid}" }
        Ok(create) => {
            if is_deleted(ops, create) {
                { ..model, last_msg: "ERROR: deleted_event ${uid}" }
            } else if !may_edit(ops, create.writer, model.current) {
                { ..model, last_msg: "ERROR: not_permitted ${uid}" }
            } else {
                time = register(ops, create, "time").value
                if mode == "off" and size == 2 {
                    edit_register(model, uid, "time", { ..blank_op, start: time.start, duration: time.duration }, |_heads| "REPEAT_OFF ${uid}")
                } else if (mode == "daily" or mode == "weekly") and (size == 3 or size == 4) {
                    count = RocText.digits_u64_or(arg(args, 2), 12, 0)
                    interval = if size == 4 { RocText.digits_u64_or(arg(args, 3), 12, 0) } else { 1 }
                    if interval < 1 or interval > 366 {
                        { ..model, last_msg: "ERROR: invalid_series_range" }
                    } else {
                        days = if mode == "weekly" { interval * 7 } else { interval }
                        fields = { ..blank_op, kind: "series-time", start: time.start, duration: time.duration, level: count, text: U64.to_str(days) }
                        if valid_series_head(fields) {
                            edit_register(model, uid, "series-time", fields, |heads| "REPEAT ${uid} ${U64.to_str(count)} every ${U64.to_str(days)}d superseded=${U64.to_str(heads)}")
                        } else {
                            { ..model, last_msg: "ERROR: invalid_series_range" }
                        }
                    }
                } else {
                    { ..model, last_msg: "ERROR: repeat <uid> daily|weekly <count> [interval] or repeat <uid> off" }
                }
            }
        }
    }
}

# Named recurrence is one time-register head, with explicit pinned rule
# identity. The existing UTC start remains the first occurrence's identity.
series_kind : Str -> Bool
series_kind = |kind| kind == "series-time" or kind == "wall-series-time"

wall_parts : Str -> { interval : U64, zone : Str, version : Str }
wall_parts = |text| {
    parts = Str.split_on(text, "|")
    { interval: RocText.digits_u64_or(List.get(parts, 0) ?? "", 12, 0),
        zone: List.get(parts, 1) ?? "", version: List.get(parts, 2) ?? "" }
}

canonical_wall_zone : Str -> Str
canonical_wall_zone = |zone| if zone == "UTC" or zone == "Etc/UTC" { "UTC" } else { PinnedZone.canonical_zone(zone) }

wall_base : Op, Str -> Try(List(OccurrenceOverride.Occurrence), [Invalid])
wall_base = |op, summary| {
    p = wall_parts(op.text)
    end = day_number(10000, 1, 1) * minutes_per_day
    # Reject unsupported epochs before converting UTC to local.
    since = if p.zone == "UTC" { 1 } else { PinnedZone.zone_since(p.zone) }
    if p.zone == "" or canonical_wall_zone(p.zone) != p.zone or p.version != PinnedZone.tzdb_version or
        op.text != "${U64.to_str(p.interval)}|${p.zone}|${p.version}" or
        op.start < day_number(RocNum.max_u64(since, 1), 1, 1) * minutes_per_day or op.start >= end or !valid_duration(op.duration) {
        Err(Invalid)
    } else {
        local = PinnedZone.to_local(p.zone, op.start)
        if PinnedZone.to_utc(p.zone, local) != op.start {
            Err(Invalid)
        } else match WallSeries.occurrences({ local_start: local, zone: p.zone, tzdb_version: p.version, interval_days: p.interval, count: op.level, duration: op.duration, summary: summary }) {
            Err(_) => Err(Invalid)
            Ok(rows) => Ok(rows)
        }
    }
}

valid_recurrence_head : Op -> Bool
valid_recurrence_head = |op| if op.kind == "wall-series-time" {
    match wall_base(op, "") { Ok(_) => Bool.True, Err(_) => Bool.False }
} else { valid_series_head(op) }

handle_repeat_wall : Model, List(Str) -> Model
handle_repeat_wall = |model, args| {
    uid = arg(args, 0)
    zone = canonical_wall_zone(arg(args, 1))
    mode = arg(args, 2)
    size = List.len(args)
    count = RocText.digits_u64_or(arg(args, 3), 12, 0)
    interval = if size == 5 { RocText.digits_u64_or(arg(args, 4), 12, 0) } else { 1 }
    ops = current_ops(model)
    if (size != 4 and size != 5) or zone == "" or (mode != "daily" and mode != "weekly") or interval < 1 or interval > 366 {
        { ..model, last_msg: "ERROR: invalid_wall_series" }
    } else match find_create(ops, uid) {
        Err(_) => { ..model, last_msg: "ERROR: unknown_event ${uid}" }
        Ok(create) => {
            if is_deleted(ops, create) {
                { ..model, last_msg: "ERROR: deleted_event ${uid}" }
            } else if !may_edit(ops, create.writer, model.current) {
                { ..model, last_msg: "ERROR: not_permitted ${uid}" }
            } else {
                time = register(ops, create, "time").value
                days = if mode == "weekly" { interval * 7 } else { interval }
                fields = { ..blank_op, kind: "wall-series-time", start: time.start, duration: time.duration, level: count, text: "${U64.to_str(days)}|${zone}|${PinnedZone.tzdb_version}" }
                if valid_recurrence_head(fields) {
                    edit_register(model, uid, "wall-series-time", fields, |heads| "REPEAT_WALL ${uid} ${zone} ${U64.to_str(count)} superseded=${U64.to_str(heads)}")
                } else { { ..model, last_msg: "ERROR: invalid_wall_series" } }
            }
        }
    }
}

exception_kind : Str -> Bool
exception_kind = |kind| kind == "exception-cancel" or kind == "exception-move" or kind == "exception-clear"

valid_exception_ref : Str -> Bool
valid_exception_ref = |text| {
    pieces = Str.split_on(text, "#")
    writer = List.get(pieces, 0) ?? ""
    seq_text = List.get(pieces, 1) ?? ""
    seq = RocText.digits_u64_or(seq_text, 12, 0)
    List.len(pieces) == 2 and valid_name(writer) and seq >= 1 and seq_text == U64.to_str(seq)
}

valid_exception_head : Op -> Bool
valid_exception_head = |op| {
    end = day_number(10000, 1, 1) * minutes_per_day
    minimum = day_number(1, 1, 1) * minutes_per_day
    valid_exception_ref(op.text) and List.all(op.prev, valid_exception_ref)
        and op.level >= minimum and op.level < end
        and (if op.kind == "exception-move" {
            op.start >= minimum and op.start < end and valid_duration(op.duration) and op.duration <= end - op.start
        } else { op.start == 0 and op.duration == 0 })
}

original_in_head : Op, U64 -> Bool
original_in_head = |head, original| {
    interval = RocText.digits_u64_or(head.text, 12, 0)
    if head.kind == "wall-series-time" {
        match wall_base(head, "") { Ok(rows) => List.any(rows, |r| r.recurrence_id == original), Err(_) => Bool.False }
    } else if head.kind != "series-time" or !valid_series_head(head) or original < head.start or interval == 0 {
        Bool.False
    } else {
        step = interval * minutes_per_day
        delta = original - head.start
        delta % step == 0 and delta / step < head.level
    }
}

exception_heads : List(Op), Str, Str, Str, U64 -> List(Op)
exception_heads = |ops, owner, uid, head, original| {
    candidates = List.keep_if(ops, |op| exception_kind(op.kind) and op.uid == uid and op.text == head and op.level == original and may_edit(ops, owner, op.writer))
    superseded = List.fold(candidates, [], |acc, op| List.concat(acc, op.prev))
    List.keep_if(candidates, |op| !List.any(superseded, |id| id == op_id(op)))
}

handle_exception : Model, List(Str), Str -> Model
handle_exception = |model, args, kind| {
    uid = arg(args, 0)
    date = parse_dash_date(arg(args, 1))
    time = parse_hhmm(arg(args, 2))
    moving = kind == "exception-move"
    new_date = parse_dash_date(arg(args, 3))
    new_time = parse_hhmm(arg(args, 4))
    new_minutes = RocText.digits_u64_or(arg(args, 5), 12, 0)
    ops = current_ops(model)
    if List.len(args) != (if moving { 6 } else { 3 }) or !date.ok or !time.ok or (moving and (!new_date.ok or !new_time.ok or !valid_duration(new_minutes))) {
        { ..model, last_msg: "ERROR: invalid_instance_arguments" }
    } else match find_create(ops, uid) {
        Err(_) => { ..model, last_msg: "ERROR: unknown_event ${uid}" }
        Ok(create) => {
            head = register(ops, create, "time").value
            original = date.value * minutes_per_day + time.value
            if is_deleted(ops, create) {
                { ..model, last_msg: "ERROR: deleted_event ${uid}" }
            } else if !may_edit(ops, create.writer, model.current) {
                { ..model, last_msg: "ERROR: not_permitted ${uid}" }
            } else if !original_in_head(head, original) {
                { ..model, last_msg: "ERROR: unknown_original_instance" }
            } else {
                target = op_id(head)
                heads = exception_heads(ops, create.writer, uid, target, original)
                fields = { ..blank_op, kind: kind, uid: uid, text: target, level: original,
                    start: if moving { new_date.value * minutes_per_day + new_time.value } else { 0 },
                    duration: if moving { new_minutes } else { 0 }, prev: List.map(heads, op_id) }
                if !valid_exception_head(fields) {
                    { ..model, last_msg: "ERROR: invalid_instance_range" }
                } else {
                    authored = author(model, fields)
                    { ..authored, last_msg: "INSTANCE ${uid} ${fmt_minute(original)} ${kind} superseded=${U64.to_str(List.len(heads))}" }
                }
            }
        }
    }
}

handle_rename : Model, List(Str) -> Model
handle_rename = |model, args| {
    uid = arg(args, 0)
    title = join_from(args, 1)
    if title == "" {
        { ..model, last_msg: "ERROR: missing_title" }
    } else {
        edit_register(model, uid, "title", { ..blank_op, text: title }, |heads| "RENAMED ${uid} superseded=${U64.to_str(heads)}")
    }
}

handle_delete : Model, List(Str) -> Model
handle_delete = |model, args| {
    uid = arg(args, 0)
    edit_register(model, uid, "delete", blank_op, |_heads| "DELETED ${uid}")
}

## Author an edit to an existing event. The new operation supersedes every
## head of the register its writer can see.
edit_register : Model, Str, Str, Op, (U64 -> Str) -> Model
edit_register = |model, uid, kind, fields, message| {
    ops = current_ops(model)
    match find_create(ops, uid) {
        Err(_) => { ..model, last_msg: "ERROR: unknown_event ${uid}" }
        Ok(create) =>
            if is_deleted(ops, create) {
                { ..model, last_msg: "ERROR: deleted_event ${uid}" }
            } else if !may_edit(ops, create.writer, model.current) {
                { ..model, last_msg: "ERROR: not_permitted ${uid}" }
            } else {
                heads = if kind == "delete" { [] } else { register(ops, create, if series_kind(kind) { "time" } else { kind }).heads }
                op = { ..fields, uid: uid, kind: kind, prev: List.map(heads, op_id) }
                authored = author(model, op)
                { ..authored, last_msg: message(List.len(heads)) }
            }
    }
}

handle_grant : Model, List(Str) -> Model
handle_grant = |model, args| {
    who = arg(args, 0)
    word = arg(args, 1)
    level = index_of(level_names, word, 0)
    if !valid_name(who) {
        { ..model, last_msg: "ERROR: invalid_name" }
    } else if who == model.current {
        { ..model, last_msg: "ERROR: self_grant" }
    } else if level >= List.len(level_names) {
        { ..model, last_msg: "ERROR: invalid_level" }
    } else {
        authored = author(model, { ..blank_op, kind: "grant", level: level, text: who })
        { ..authored, last_msg: "GRANTED ${who} ${word} by ${model.current}" }
    }
}

handle_sync : Model, List(Str) -> Model
handle_sync = |model, args| {
    from_name = arg(args, 0)
    to_name = arg(args, 1)
    if !has_replica(model, from_name) {
        { ..model, last_msg: "ERROR: unknown_replica ${from_name}" }
    } else if !has_replica(model, to_name) {
        { ..model, last_msg: "ERROR: unknown_replica ${to_name}" }
    } else {
        source = find_replica(model, from_name)
        target = find_replica(model, to_name)
        merged = OrderedLog.merge(target.ops, source.ops, op_id, op_lt)
        added = List.len(merged) - List.len(target.ops)
        {
            ..put_replica(model, with_log(target.name, target.seq, merged)),
            last_msg: "SYNCED ${from_name} -> ${to_name} new=${U64.to_str(added)} ops=${U64.to_str(List.len(merged))}",
        }
    }
}

sync_all : Model -> Model
sync_all = |model| {
    everything = OrderedLog.merge_all(List.map(model.replicas, |r| r.ops), op_id, op_lt)
    highest = OrderedLog.high_water(everything, |op| op.writer, |op| op.seq)
    {
        ..model,
        replicas: List.map(model.replicas, |r| {
            own = Dict.get(highest, r.name) ?? 0
            { ..r, ops: everything, seq: RocNum.max_u64(r.seq, own + 1) }
        }),
        last_msg: "SYNCED all replicas=${U64.to_str(List.len(model.replicas))} ops=${U64.to_str(List.len(everything))}",
    }
}

handle_range : Model, List(Str) -> Model
handle_range = |model, args| {
    date = parse_dash_date(arg(args, 0))
    days = RocText.digits_u64_or(arg(args, 1), 12, 7)
    if !date.ok {
        { ..model, last_msg: "ERROR: invalid_date" }
    } else if days == 0 or days > 62 {
        { ..model, last_msg: "ERROR: invalid_days" }
    } else {
        next = { ..model, from: date.value, days: days }
        { ..next, last_msg: "RANGE ${fmt_date(date.value)} days=${U64.to_str(days)} visible=${U64.to_str(List.len(window_view(next, next.viewer)))}" }
    }
}

handle_freebusy : Model, List(Str) -> Model
handle_freebusy = |model, args| {
    name = arg(args, 0)
    if name != "" and !valid_name(name) {
        { ..model, last_msg: "ERROR: invalid_name" }
    } else {
        viewer = if name == "" { model.viewer } else { name }
        next = { ..model, viewer: viewer, show_freebusy: Bool.True }
        { ..next, last_msg: "FREEBUSY viewer=${viewer} intervals=${U64.to_str(List.len(busy_spans(next, viewer)))}" }
    }
}

# --- Arcade Challenge -------------------------------------------------------
# Six deterministic multiple-choice rounds over this app's own rules: grant
# levels, sync union, Lamport order, conflict heads, free/busy merging and
# revocation. Prompts are fixed hypotheticals about invented replicas, so
# live replicas, grants and viewers never move the answers, and no prompt,
# option, hint or banner ever names a live event, uid or title: a campaign
# run by a freebusy/none viewer therefore leaks nothing the projection
# would not show. Lives/tries shrink as the level rises, staged hints
# shave 15 points each off the round award, a miss costs 10 points and the
# streak, one-step undo that never refunds spent hints/tries/lives/
# points, next levels up after a win (fewer lives/tries, awards scaled
# by level, cap 5) and retries the level after a loss, play/restart
# returns to level 1, quit exits to the legacy surface. A nonzero seed
# rotates the options so memorised positions do not transfer. Legacy
# calendar commands keep working (still grant-filtered) during a
# campaign and never touch this state; starting/restarting a campaign
# likewise never touches replicas, viewer or range.

## State-aware button commands: every label is exactly a typed command,
## and dead buttons (play/next mid-round, hint with none left, undo with
## nothing to undo, answers after the campaign) are simply absent.
challenge_button_commands : Model -> List(Str)
challenge_button_commands = |model| {
    ch = model.challenge
    if ch.phase == 1 {
        hint_btn = if ch.hints < 3 { ["hint"] } else { [] }
        undo_btn = if ch.has_prev { ["undo"] } else { [] }
        List.concat(List.concat(["1", "2", "3", "4"], hint_btn), List.concat(undo_btn, ["score", "quit", "help"]))
    } else if ch.phase == 2 or ch.phase == 3 {
        ["next", "restart", "score", "quit", "help"]
    } else {
        ["play", "syncall", "freebusy", "conflicts", "help", "quit"]
    }
}

challenge_buttons : Model -> Str
challenge_buttons = |model| "Buttons: ${Str.join_with(challenge_button_commands(model), " | ")}"

challenge_goal : Str
challenge_goal = "Goal: clear 6 shared-calendar rounds - grants, sync union, Lamport order, conflict heads, free/busy merging, revocation. Win, then next raises the level."

## Escalation by level (1-5): fewer lives, then fewer tries, awards and
## penalties scaled by the level in settle_challenge_answer.
challenge_lives_for : U64 -> U64
challenge_lives_for = |level| if level >= 4 { 1 } else if level >= 2 { 2 } else { 3 }

challenge_tries_for : U64 -> U64
challenge_tries_for = |level| if level >= 3 { 2 } else { 3 }

## Best score reachable after clearing `completed` rounds at `level`:
## sum over rounds of (50 + 50*round + 10*streak) = 40n + 30n(n+1).
challenge_max_score : U64, U64 -> U64
challenge_max_score = |level, completed| (40 * completed + 30 * completed * (completed + 1)) * level

## A nonzero seed rotates each round's options; seed 0 is canonical.
challenge_rotation : U64, U64, U64 -> U64
challenge_rotation = |seed, level, round_no|
    if seed == 0 { 0 } else { (seed % 4 + round_no + level) % 4 }

challenge_options_for : U64, U64, U64 -> List(Str)
challenge_options_for = |seed, level, round_no| {
    opts = challenge_options(round_no)
    rot = challenge_rotation(seed, level, round_no)
    List.concat(List.drop_first(opts, rot), List.take_first(opts, rot))
}

challenge_correct_for : U64, U64, U64 -> U64
challenge_correct_for = |seed, level, round_no| {
    base = challenge_correct(round_no)
    if base == 0 {
        0
    } else {
        (base - 1 + 4 - challenge_rotation(seed, level, round_no)) % 4 + 1
    }
}

challenge_question : U64 -> Str
challenge_question = |round_no|
    if round_no == 1 {
        "Alice grants Bob the freebusy level on her calendar. What does Bob see of an event Alice owns?"
    } else if round_no == 2 {
        "Replica A holds ops a1 and a2; replica B holds a2 and b1. After sync both ways, how many ops does each replica hold?"
    } else if round_no == 3 {
        "Ops alice#7 and bob#2 carry the same Lamport clock. Which comes first in the total order?"
    } else if round_no == 4 {
        "Alice and Bob move the same event without seeing each other's move, then sync. What does the time register hold?"
    } else if round_no == 5 {
        "A freebusy viewer is shown busy 09:00-10:00 and 09:30-11:00. What does the VFREEBUSY contain?"
    } else if round_no == 6 {
        "Alice grants Bob edit, Bob moves an event Alice owns, then Alice grants Bob details and everyone syncs. What happens to Bob's move?"
    } else {
        ""
    }

challenge_options : U64 -> List(Str)
challenge_options = |round_no|
    if round_no == 1 {
        ["Nothing at all", "A busy block, with no title or uid", "The title, uid and owner", "The event, and he can move it"]
    } else if round_no == 2 {
        ["2", "4", "3", "1"]
    } else if round_no == 3 {
        ["alice#7, because writer name breaks the tie", "bob#2, because its sequence is lower", "Whichever arrived by sync last", "Whichever has the later wall-clock time"]
    } else if round_no == 4 {
        ["One head; the earlier move is silently dropped", "Two copies of the event", "No heads; the event is deleted", "Two heads; the later in log order shows and detail viewers see a conflict"]
    } else if round_no == 5 {
        ["Two overlapping FREEBUSY intervals", "Only the longer interval", "One merged interval, 09:00-11:00", "Both intervals with their titles"]
    } else if round_no == 6 {
        ["It stays; grants only affect future edits", "It is withdrawn; grants are read from the merged log", "The event is deleted", "Bob becomes the owner"]
    } else {
        []
    }

challenge_correct : U64 -> U64
challenge_correct = |round_no|
    if round_no == 1 {
        2
    } else if round_no == 2 {
        3
    } else if round_no == 3 {
        1
    } else if round_no == 4 {
        4
    } else if round_no == 5 {
        3
    } else if round_no == 6 {
        2
    } else {
        0
    }

challenge_hint_text : U64, U64 -> Str
challenge_hint_text = |round_no, which|
    if which == 1 {
        if round_no == 1 {
            "Grant levels run none, freebusy, details, edit - this is the second rung."
        } else if round_no == 2 {
            "Sync merges by set union, so shared ops are not duplicated."
        } else if round_no == 3 {
            "The total order is clock, then writer, then sequence."
        } else if round_no == 4 {
            "An edit supersedes only the heads its writer had seen."
        } else if round_no == 5 {
            "Overlapping and touching busy blocks are merged before printing."
        } else if round_no == 6 {
            "Permission is not stamped on the edit; it is re-read from the log."
        } else {
            ""
        }
    } else if which == 2 {
        if round_no == 1 {
            "Only details and edit reveal a title; freebusy reveals timing alone."
        } else if round_no == 2 {
            "List the union: a1, a2 and b1."
        } else if round_no == 3 {
            "The clocks tie, so the sequence numbers are never reached."
        } else if round_no == 4 {
            "Neither move names the other, so neither supersedes the other."
        } else if round_no == 5 {
            "Merging also hides how many events lie behind a block."
        } else if round_no == 6 {
            "The newest grant for Bob is details, below the edit level."
        } else {
            ""
        }
    } else {
        if round_no == 1 {
            "Bob gets timing without identity: a busy block."
        } else if round_no == 2 {
            "The shared op a2 counts once, so the union has three ops."
        } else if round_no == 3 {
            "Compare writer names before sequence numbers."
        } else if round_no == 4 {
            "Both moves survive as heads until an edit that saw both resolves them."
        } else if round_no == 5 {
            "The union of the two blocks runs from 09:00 to 11:00."
        } else if round_no == 6 {
            "An edit counts only while its writer still holds edit on the owner's calendar."
        } else {
            ""
        }
    }

challenge_grade : U64 -> Str
challenge_grade = |score|
    if score >= 1400 {
        "S"
    } else if score >= 1100 {
        "A"
    } else if score >= 800 {
        "B"
    } else if score >= 500 {
        "C"
    } else if score >= 200 {
        "D"
    } else {
        "F"
    }

challenge_phase_name : U64 -> Str
challenge_phase_name = |phase|
    if phase == 1 {
        "playing"
    } else if phase == 2 {
        "won"
    } else if phase == 3 {
        "lost"
    } else {
        "inactive"
    }

challenge_hud : Model -> Str
challenge_hud = |model| {
    ch = model.challenge
    "CHALLENGE ${challenge_phase_name(ch.phase)} Round ${U64.to_str(ch.round_no)}/6 Level=${U64.to_str(ch.level)} Score=${U64.to_str(ch.score)} Lives=${U64.to_str(ch.lives)} Tries=${U64.to_str(ch.tries)} Streak=${U64.to_str(ch.streak)} Hints=${U64.to_str(ch.hints)}/3 ${challenge_goal}"
}

challenge_danger_line : ChallengeState -> Str
challenge_danger_line = |ch|
    if ch.phase == 1 and ch.tries == 1 and ch.lives == 1 {
        "DANGER: last try and last life - a miss ends the campaign."
    } else if ch.phase == 1 and ch.tries == 1 {
        "DANGER: last try on this round - a miss costs a life."
    } else if ch.phase == 1 and ch.lives == 1 {
        "DANGER: last life - running out of tries ends the campaign."
    } else {
        ""
    }

challenge_danger : ChallengeState -> Str
challenge_danger = |ch| {
    line = challenge_danger_line(ch)
    if line == "" { "" } else { " ${line}" }
}

challenge_prompt_lines : Model -> List(Str)
challenge_prompt_lines = |model| {
    ch = model.challenge
    if ch.phase == 1 {
        opts = challenge_options_for(model.seed, ch.level, ch.round_no)
        opt_lines = List.map_with_index(opts, |opt, idx| "${U64.to_str(idx + 1)}) ${opt}")
        head = [
            challenge_hud(model),
            "Round ${U64.to_str(ch.round_no)}/6: ${challenge_question(ch.round_no)}",
        ]
        danger = challenge_danger_line(ch)
        with_opts = List.concat(head, opt_lines)
        if danger == "" {
            with_opts
        } else {
            List.append(with_opts, danger)
        }
    } else if ch.phase == 2 {
        [
            challenge_hud(model),
            "YOU WIN! Cleared 6/6 rounds at level ${U64.to_str(ch.level)}. Final score=${U64.to_str(ch.score)} grade=${challenge_grade(ch.score / ch.level)}. Type next for level ${U64.to_str(RocNum.min_u64(ch.level + 1, 5))}, restart for level 1, or quit to exit.",
        ]
    } else if ch.phase == 3 {
        [
            challenge_hud(model),
            "GAME OVER on round ${U64.to_str(ch.round_no)}/6 at level ${U64.to_str(ch.level)}. Final score=${U64.to_str(ch.score)} grade=${challenge_grade(ch.score / ch.level)}. Type next to retry this level, restart for level 1, or quit to exit.",
        ]
    } else {
        []
    }
}

challenge_save_prev : ChallengeState -> ChallengeState
challenge_save_prev = |ch| {
    ..ch,
    prev_phase: ch.phase,
    prev_round_no: ch.round_no,
    prev_score: ch.score,
    prev_lives: ch.lives,
    prev_tries: ch.tries,
    prev_hints: ch.hints,
    prev_streak: ch.streak,
    has_prev: Bool.True,
}

## mode 0 = play/challenge/restart (fresh level 1); mode 1 = next/again
## (level up after a win, retry the level after a loss, start at level 1
## when inactive). Mid-round both are refused: no reset farming, and the
## calendar setup (replicas/viewer/range) is never touched either way.
handle_challenge_start : Model, List(Str), U64 -> Model
handle_challenge_start = |model, args, mode| {
    ch = model.challenge
    if !List.is_empty(args) {
        { ..model, last_msg: "ERROR: play/next/restart take no arguments" }
    } else if ch.phase == 1 {
        {
            ..model,
            last_msg: "ERROR: finish round ${U64.to_str(ch.round_no)}/6 first: answer <n>, hint, undo, or quit. Next levels up after a win and retries after a loss.",
        }
    } else {
        level =
            if mode == 1 and ch.phase == 2 {
                RocNum.min_u64(ch.level + 1, 5)
            } else if mode == 1 and ch.phase == 3 {
                ch.level
            } else {
                1
            }
        started = {
            ..challenge_off,
            phase: 1,
            round_no: 1,
            level: level,
            lives: challenge_lives_for(level),
            tries: challenge_tries_for(level),
        }
        {
            ..model,
            challenge: started,
            last_msg: "CHALLENGE Round 1/6 Level=${U64.to_str(level)} Score=0 Lives=${U64.to_str(started.lives)} Tries=${U64.to_str(started.tries)} Streak=0 ${challenge_goal} ${challenge_question(1)} Answer with answer <n> or bare 1-4.",
        }
    }
}

handle_challenge_score : Model, List(Str) -> Model
handle_challenge_score = |model, args| {
    if !List.is_empty(args) {
        { ..model, last_msg: "ERROR: score takes no arguments" }
    } else if model.challenge.phase == 0 {
        { ..model, last_msg: "ERROR: no challenge running. Type play to start the 6-round challenge." }
    } else {
        { ..model, last_msg: challenge_hud(model) }
    }
}

handle_challenge_hint : Model, List(Str) -> Model
handle_challenge_hint = |model, args| {
    ch = model.challenge
    if !List.is_empty(args) {
        { ..model, last_msg: "ERROR: hint takes no arguments" }
    } else if ch.phase != 1 {
        { ..model, last_msg: "ERROR: type play first; hints belong to a running round." }
    } else if ch.hints >= 3 {
        { ..model, last_msg: "ERROR: No hints left on this round." }
    } else {
        hints = ch.hints + 1
        next_ch = { ..challenge_save_prev(ch), hints: hints }
        {
            ..model,
            challenge: next_ch,
            last_msg: "HINT ${U64.to_str(hints)}/3 (-${U64.to_str(15 * ch.level)} off this round award): ${challenge_hint_text(ch.round_no, hints)}",
        }
    }
}

## One-step undo of position only: it rewinds round/phase/streak/score
## gains, but never refunds what was spent to learn something - hints
## stay bought (max), tries and lives stay spent (min), points lost to a
## miss stay lost (min score), and a won/lost campaign cannot be undone
## back to life. Probing with undo therefore costs exactly as much as
## probing without it.
handle_challenge_undo : Model, List(Str) -> Model
handle_challenge_undo = |model, args| {
    ch = model.challenge
    if !List.is_empty(args) {
        { ..model, last_msg: "ERROR: undo takes no arguments" }
    } else if ch.phase != 1 {
        { ..model, last_msg: "ERROR: nothing to undo outside a running round." }
    } else if !ch.has_prev {
        { ..model, last_msg: "ERROR: nothing to undo." }
    } else {
        restored = {
            ..ch,
            phase: ch.prev_phase,
            round_no: ch.prev_round_no,
            score: RocNum.min_u64(ch.score, ch.prev_score),
            lives: RocNum.min_u64(ch.lives, ch.prev_lives),
            tries: RocNum.min_u64(ch.tries, ch.prev_tries),
            hints: RocNum.max_u64(ch.hints, ch.prev_hints),
            streak: RocNum.min_u64(ch.streak, ch.prev_streak),
            has_prev: Bool.False,
        }
        {
            ..model,
            challenge: restored,
            last_msg: "UNDO Round ${U64.to_str(restored.round_no)}/6 Score=${U64.to_str(restored.score)} Lives=${U64.to_str(restored.lives)} Tries=${U64.to_str(restored.tries)} Hints=${U64.to_str(restored.hints)}/3 (spent hints/tries/lives/points are not refunded)",
        }
    }
}

handle_challenge_answer : Model, List(Str) -> Model
handle_challenge_answer = |model, args| {
    if model.challenge.phase != 1 {
        { ..model, last_msg: "ERROR: type play to start a round, then answer <n> or bare 1-4." }
    } else if List.len(args) != 1 {
        { ..model, last_msg: "ERROR: answer takes exactly one argument, 1-4. That try was not used." }
    } else {
        pick = RocText.digits_u64_or(arg(args, 0), 12, 999)
        if pick < 1 or pick > 4 {
            { ..model, last_msg: "ERROR: answer 1-4 (answer <n> or bare 1-4). That try was not used." }
        } else {
            settle_challenge_answer(model, pick)
        }
    }
}

## Bare 1-4 answers only while playing; while inactive (or after the
## campaign) it keeps the legacy unknown-command reply byte-identical.
handle_bare_answer : Model, U64 -> Model
handle_bare_answer = |model, pick| {
    if model.challenge.phase == 1 {
        settle_challenge_answer(model, pick)
    } else {
        { ..model, last_msg: "ERROR: unknown_command ${U64.to_str(pick)}" }
    }
}

## Legacy quit is byte-identical while inactive; during/after a campaign
## quit leaves the challenge and restores the legacy surface.
handle_quit : Model, List(Str) -> Model
handle_quit = |model, args| {
    if !List.is_empty(args) {
        { ..model, last_msg: "ERROR: quit takes no arguments" }
    } else if model.challenge.phase == 0 {
        { ..model, last_msg: "BYE cal-shared" }
    } else {
        {
            ..model,
            challenge: challenge_off,
            last_msg: "CHALLENGE_QUIT round=${U64.to_str(model.challenge.round_no)}/6 score=${U64.to_str(model.challenge.score)} Type play to start again.",
        }
    }
}

settle_challenge_answer : Model, U64 -> Model
settle_challenge_answer = |model, pick| {
    ch = challenge_save_prev(model.challenge)
    correct = challenge_correct_for(model.seed, ch.level, ch.round_no)
    if pick == correct {
        award = (50 + 50 * ch.round_no + 10 * ch.streak - 15 * ch.hints) * ch.level
        score = ch.score + award
        if ch.round_no >= 6 {
            next_ch = { ..ch, phase: 2, score: score, streak: ch.streak + 1 }
            {
                ..model,
                challenge: next_ch,
                last_msg: "RIGHT! +${U64.to_str(award)} points. YOU WIN! Final score=${U64.to_str(score)} grade=${challenge_grade(score / ch.level)}. Type next for level ${U64.to_str(RocNum.min_u64(ch.level + 1, 5))}, restart for level 1, or quit to exit.",
            }
        } else {
            next_round = ch.round_no + 1
            next_ch = {
                ..ch,
                round_no: next_round,
                score: score,
                tries: challenge_tries_for(ch.level),
                hints: 0,
                streak: ch.streak + 1,
            }
            {
                ..model,
                challenge: next_ch,
                last_msg: "RIGHT! +${U64.to_str(award)} points. Round ${U64.to_str(next_round)}/6 is harder: ${challenge_question(next_round)}",
            }
        }
    } else {
        # No too-low/too-high oracle: a miss says only that it missed, so
        # elimination costs a try per option exactly as priced.
        penalty = 10 * ch.level
        score = if ch.score >= penalty { ch.score - penalty } else { 0 }
        tries = ch.tries - 1
        if tries > 0 {
            next_ch = { ..ch, score: score, tries: tries, streak: 0 }
            {
                ..model,
                challenge: next_ch,
                last_msg: "WRONG: option ${U64.to_str(pick)} is not correct. -${U64.to_str(penalty)} points. Tries left=${U64.to_str(tries)} Lives=${U64.to_str(ch.lives)} Score=${U64.to_str(score)}.${challenge_danger(next_ch)}",
            }
        } else if ch.lives > 1 {
            lives = ch.lives - 1
            next_ch = {
                ..ch,
                score: score,
                tries: challenge_tries_for(ch.level),
                hints: 0,
                streak: 0,
                lives: lives,
            }
            {
                ..model,
                challenge: next_ch,
                last_msg: "WRONG: option ${U64.to_str(pick)} is not correct. Out of tries - that costs a life. Lives left=${U64.to_str(lives)} Score=${U64.to_str(score)}. Retry round ${U64.to_str(ch.round_no)}/6: ${challenge_question(ch.round_no)}${challenge_danger(next_ch)}",
            }
        } else {
            next_ch = {
                ..ch,
                phase: 3,
                score: score,
                tries: 0,
                streak: 0,
                lives: 0,
            }
            {
                ..model,
                challenge: next_ch,
                last_msg: "WRONG: option ${U64.to_str(pick)} is not correct. Out of tries and out of lives. GAME OVER Final score=${U64.to_str(score)} grade=${challenge_grade(score / ch.level)}. Type next to retry this level, restart for level 1, or quit to exit.",
            }
        }
    }
}

# --- Replicas and the operation log ----------------------------------------

blank_op : Op
blank_op = { writer: "", seq: 0, lamport: 0, uid: "", kind: "", start: 0, duration: 0, level: 0, text: "", prev: [] }

op_id : Op -> Str
op_id = |op| "${op.writer}#${U64.to_str(op.seq)}"

## The total order every replica keeps: Lamport clock, writer, sequence.
op_lt : Op, Op -> Bool
op_lt = |a, b| {
    if a.lamport != b.lamport {
        a.lamport < b.lamport
    } else if a.writer != b.writer {
        str_lt(a.writer, b.writer)
    } else {
        a.seq < b.seq
    }
}

## A peer can return operations authored before we restored an older
## snapshot. Advance the writer past those IDs before accepting new edits.
with_log : Str, U64, List(Op) -> Replica
with_log = |name, next, ops| {
    own = List.fold(ops, 0, |acc, o| if o.writer == name { RocNum.max_u64(acc, o.seq) } else { acc })
    { name, ops, seq: RocNum.max_u64(next, own + 1) }
}

has_replica : Model, Str -> Bool
has_replica = |model, name| List.any(model.replicas, |r| r.name == name)

find_replica : Model, Str -> Replica
find_replica = |model, name| match List.find_first(model.replicas, |r| r.name == name) {
    Ok(r) => r
    Err(_) => { name: name, ops: [], seq: 1 }
}

put_replica : Model, Replica -> Model
put_replica = |model, replica| {
    if has_replica(model, replica.name) {
        { ..model, replicas: List.map(model.replicas, |r| if r.name == replica.name { replica } else { r }) }
    } else {
        { ..model, replicas: List.append(model.replicas, replica) }
    }
}

current_ops : Model -> List(Op)
current_ops = |model| find_replica(model, model.current).ops

## Stamp an operation as the current writer's next one and append it to that
## writer's replica.
author : Model, Op -> Model
author = |model, fields| {
    replica = find_replica(model, model.current)
    clock = match List.last(replica.ops) {
        Ok(last) => last.lamport + 1
        Err(_) => 1
    }
    op = { ..fields, writer: replica.name, seq: replica.seq, lamport: clock }
    put_replica(model, { ..replica, ops: List.append(replica.ops, op), seq: replica.seq + 1 })
}

# --- Projection -------------------------------------------------------------

## The first `create` for a uid in log order owns it; later creates of the
## same uid by other writers are ignored.
find_create : List(Op), Str -> Try(Op, [NotFound])
find_create = |ops, uid| match List.find_first(ops, |o| o.kind == "create" and o.uid == uid) {
    Ok(op) => Ok(op)
    Err(_) => Err(NotFound)
}

has_create : List(Op), Str -> Bool
has_create = |ops, uid| List.any(ops, |o| o.kind == "create" and o.uid == uid)

## The newest grant an owner wrote for a viewer; the owner always has `edit`.
grant_level : List(Op), Str, Str -> U64
grant_level = |ops, owner, viewer| {
    if owner == viewer {
        level_edit
    } else {
        List.fold(ops, 0, |acc, o| if o.kind == "grant" and o.writer == owner and o.text == viewer { o.level } else { acc })
    }
}

may_edit : List(Op), Str, Str -> Bool
may_edit = |ops, owner, writer| grant_level(ops, owner, writer) >= level_edit

## Heads of one register of an event: the create and every permitted edit of
## that kind that no other candidate supersedes. The last head in log order
## is the value shown.
register : List(Op), Op, Str -> Register
register = |ops, create, kind| {
    edits = List.keep_if(ops, |o| o.uid == create.uid and (o.kind == kind or (kind == "time" and series_kind(o.kind))) and may_edit(ops, create.writer, o.writer))
    candidates = List.prepend(edits, create)
    superseded = List.fold(candidates, [], |acc, o| List.concat(acc, o.prev))
    heads = List.keep_if(candidates, |o| !(List.any(superseded, |id| id == op_id(o))))
    live = if List.is_empty(heads) { [create] } else { heads }
    { value: List.last(live) ?? create, heads: live }
}

is_deleted : List(Op), Op -> Bool
is_deleted = |ops, create| List.any(ops, |o| o.uid == create.uid and o.kind == "delete" and may_edit(ops, create.writer, o.writer))

creates : List(Op) -> List(Op)
creates = |ops| List.fold(ops, [], |acc, o| {
    if o.kind == "create" and !(List.any(acc, |c| c.uid == o.uid)) { List.append(acc, o) } else { acc }
})

entry_of : List(Op), Op -> Entry
entry_of = |ops, create| {
    time = register(ops, create, "time")
    title = register(ops, create, "title")
    {
        uid: create.uid,
        owner: create.writer,
        start: time.value.start,
        duration: time.value.duration,
        interval_days: if series_kind(time.value.kind) { (wall_parts(time.value.text)).interval } else { 0 },
        occurrence_count: if series_kind(time.value.kind) { time.value.level } else { 1 },
        wall_zone: if time.value.kind == "wall-series-time" { (wall_parts(time.value.text)).zone } else { "" },
        wall_version: if time.value.kind == "wall-series-time" { (wall_parts(time.value.text)).version } else { "" },
        time_head: op_id(time.value),
        recurrence_id: time.value.start,
        title: title.value.text,
        time_conflict: List.len(time.heads) > 1,
        title_conflict: List.len(title.heads) > 1,
        deleted: is_deleted(ops, create),
    }
}

## Every event, sorted by start and then uid.
entries : List(Op) -> List(Entry)
entries = |ops| List.fold(creates(ops), [], |acc, c| insert_entry(acc, entry_of(ops, c)))

insert_entry : List(Entry), Entry -> List(Entry)
insert_entry = |list, item| {
    before = List.keep_if(list, |e| e.start < item.start or (e.start == item.start and (str_lt(e.uid, item.uid) or (e.uid == item.uid and e.recurrence_id <= item.recurrence_id))))
    List.concat(List.append(before, item), List.drop_first(list, List.len(before)))
}

series_rule : Entry -> FixedSeries.Rule
series_rule = |e| { start: e.start, duration: e.duration, interval_days: e.interval_days, count: e.occurrence_count, summary: e.title }

entry_base : Entry -> List(OccurrenceOverride.Occurrence)
entry_base = |e| if e.wall_zone == "" {
    FixedSeries.occurrences(series_rule(e)) ?? []
} else {
    WallSeries.occurrences({ local_start: PinnedZone.to_local(e.wall_zone, e.start), zone: e.wall_zone, tzdb_version: e.wall_version, interval_days: e.interval_days, count: e.occurrence_count, duration: e.duration, summary: e.title }) ?? []
}

exception_changes : List(Op), Entry -> List(OccurrenceOverride.Change)
exception_changes = |ops, e| {
    base = entry_base(e)
    List.fold(base, [], |acc, occurrence| {
        match List.last(exception_heads(ops, e.owner, e.uid, e.time_head, occurrence.recurrence_id)) {
            Err(_) => acc
            Ok(op) => if op.kind == "exception-cancel" {
                List.append(acc, { recurrence_id: occurrence.recurrence_id, action: Cancel })
            } else if op.kind == "exception-move" {
                List.append(acc, { recurrence_id: occurrence.recurrence_id, action: Replace({ start: op.start, duration: op.duration, summary: e.title }) })
            } else { acc }
        }
    })
}

## What one viewer may see of the live events overlapping the window.
visible : List(Op), Str, U64, U64 -> List(Seen)
visible = |ops, viewer, from, to| {
    permitted = List.keep_if(entries(ops), |e| !e.deleted and grant_level(ops, e.owner, viewer) >= 1)
    live = List.fold(permitted, [], |acc, e| {
        if e.interval_days == 0 {
            if e.start < to and e.start + RocNum.max_u64(e.duration, 1) > from { insert_entry(acc, e) } else { acc }
        } else {
            occs = if e.wall_zone == "" {
                FixedSeries.window_with_changes(series_rule(e), exception_changes(ops, e), from, to) ?? []
            } else {
                match OccurrenceOverride.apply(entry_base(e), exception_changes(ops, e)) {
                    Err(_) => []
                    Ok(adjusted) => List.keep_if(adjusted, |o| o.start < to and o.start + o.duration > from)
                }
            }
            List.fold(occs, acc, |rows, occ| insert_entry(rows, { ..e, start: occ.start, duration: occ.duration, recurrence_id: occ.recurrence_id }))
        }
    })
    List.map(live, |e| { entry: e, level: grant_level(ops, e.owner, viewer) })
}

window_view : Model, Str -> List(Seen)
window_view = |model, viewer| visible(current_ops(model), viewer, model.from * minutes_per_day, (model.from + model.days) * minutes_per_day)

## Busy time, clipped to the window, with overlapping and touching blocks
## merged.
busy_spans : Model, Str -> List(Span)
busy_spans = |model, viewer| {
    from = model.from * minutes_per_day
    to = (model.from + model.days) * minutes_per_day
    spans = List.map(window_view(model, viewer), |s| {
        start = RocNum.max_u64(s.entry.start, from)
        end = RocNum.min_u64(s.entry.start + s.entry.duration, to)
        { start: start, end: RocNum.max_u64(end, start) }
    })
    List.fold(List.keep_if(spans, |s| s.end > s.start), [], |acc, s| {
        match List.last(acc) {
            Ok(prev) =>
                if s.start <= prev.end {
                    List.append(List.drop_last(acc, 1), { start: prev.start, end: RocNum.max_u64(prev.end, s.end) })
                } else {
                    List.append(acc, s)
                }
            Err(_) => [s]
        }
    })
}

freebusy_ics : Model, Str -> Str
freebusy_ics = |model, viewer| {
    from = model.from * minutes_per_day
    to = (model.from + model.days) * minutes_per_day
    busy = List.map(busy_spans(model, viewer), |s| "FREEBUSY:${fmt_ics_stamp(s.start)}/${fmt_ics_stamp(s.end)}")
    head = [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//developing-today//id cal-shared//EN",
        "METHOD:PUBLISH",
        "BEGIN:VFREEBUSY",
        "UID:freebusy-${viewer}-${fmt_ics_date(model.from)}@cal-shared",
        "DTSTAMP:${fmt_ics_stamp(from)}",
        "DTSTART:${fmt_ics_stamp(from)}",
        "DTEND:${fmt_ics_stamp(to)}",
    ]
    lines = List.concat(List.concat(head, busy), ["END:VFREEBUSY", "END:VCALENDAR"])
    Str.concat(Str.join_with(lines, "\r\n"), "\r\n")
}

# Count distinct original occurrence identities, not the number of operations.
# Dormant keys retain their former master head, so identities on distinct
# historical heads never collapse. The same current grant filter drives both
# the detailed counts and existing conflict labels.
ExceptionCounts : { conflicting : U64, dormant : U64, has_history : Bool }

entry_exception_counts : List(Op), Entry -> ExceptionCounts
entry_exception_counts = |ops, e| {
    base = entry_base(e)
    changes = List.keep_if(ops, |o| exception_kind(o.kind) and o.uid == e.uid and may_edit(ops, e.owner, o.writer))
    crowded = List.len(List.keep_if(base, |o| List.len(exception_heads(ops, e.owner, e.uid, e.time_head, o.recurrence_id)) > 1))
    orphans = List.fold(changes, [], |acc, o| {
        key = { head: o.text, original: o.level }
        if (o.text != e.time_head or !List.any(base, |b| b.recurrence_id == o.level)) and !List.any(acc, |k| k == key) {
            List.append(acc, key)
        } else { acc }
    })
    { conflicting: crowded, dormant: List.len(orphans), has_history: !List.is_empty(changes) }
}

viewer_exception_counts : List(Op), Str -> ExceptionCounts
viewer_exception_counts = |ops, viewer| {
    readable = List.keep_if(entries(ops), |e| !e.deleted and grant_level(ops, e.owner, viewer) >= 2)
    List.fold(readable, { conflicting: 0, dormant: 0, has_history: Bool.False }, |acc, e| {
        one = entry_exception_counts(ops, e)
        { conflicting: acc.conflicting + one.conflicting, dormant: acc.dormant + one.dormant, has_history: acc.has_history or one.has_history }
    })
}

exception_count_lines : Model -> List(Str)
exception_count_lines = |model| {
    counts = viewer_exception_counts(current_ops(model), model.viewer)
    if counts.has_history {
        ["Detached instances: conflicts=${U64.to_str(counts.conflicting)} dormant=${U64.to_str(counts.dormant)}"]
    } else { [] }
}

conflict_report : List(Op), Str -> Str
conflict_report = |ops, viewer| {
    readable = List.keep_if(entries(ops), |e| !e.deleted and grant_level(ops, e.owner, viewer) >= 2)
    found = List.fold(readable, [], |acc, e| {
        time = if e.time_conflict { ["${e.uid}:time"] } else { [] }
        title = if e.title_conflict { ["${e.uid}:title"] } else { [] }
        counts = entry_exception_counts(ops, e)
        exception = if counts.conflicting > 0 { ["${e.uid}:instance"] } else { [] }
        orphan = if counts.dormant > 0 { ["${e.uid}:dormant-instance"] } else { [] }
        List.concat(acc, List.concat(List.concat(time, title), List.concat(exception, orphan)))
    })
    if List.is_empty(found) { "CONFLICTS none" } else { "CONFLICTS ${Str.join_with(found, ",")}" }
}

## One line per event, the same on every replica that holds the same log.
digest : List(Op) -> Str
digest = |ops| Str.join_with(List.map(entries(ops), |e| {
    t = if e.time_conflict { "T" } else { "-" }
    n = if e.title_conflict { "N" } else { "-" }
    d = if e.deleted { "D" } else { "-" }
    flags = "${t}${n}${d}"
    base = "${e.uid}|${e.owner}|${fmt_minute(e.start)}|${U64.to_str(e.duration)}|${e.title}|${flags}"
    series = if e.interval_days == 0 { base } else { "${base}|series:${U64.to_str(e.interval_days)}:${U64.to_str(e.occurrence_count)}" }
    changes = List.keep_if(ops, |o| o.uid == e.uid and exception_kind(o.kind) and may_edit(ops, e.owner, o.writer))
    if List.is_empty(changes) { series } else { "${series}|exceptions:${Str.join_with(List.map(changes, op_line), ";")}" }
}), "\n")

# --- Views -----------------------------------------------------------------

seen_line : Seen -> Str
seen_line = |s| {
    e = s.entry
    day = e.start / minutes_per_day
    name = List.get(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"], weekday(day)) ?? ""
    when = "${fmt_date(day)} ${name} ${fmt_hhmm(e.start % minutes_per_day)}-${fmt_hhmm((e.start + e.duration) % minutes_per_day)}"
    if s.level >= 2 {
        "${when} ${e.title} [${e.uid}] owner=${e.owner}${series_note(e)}${conflict_note(e)}"
    } else {
        "${when} busy (${e.owner})"
    }
}

series_note : Entry -> Str
series_note = |e| {
    if e.interval_days == 0 { "" }
    else {
        zone = if e.wall_zone == "" { "" } else { " ${e.wall_zone}@${e.wall_version}" }
        note = " (repeat ${U64.to_str(e.occurrence_count)} every ${U64.to_str(e.interval_days)}d${zone})"
        if e.recurrence_id == e.start { note } else { "${note} (moved from ${fmt_minute(e.recurrence_id)})" }
    }
}

conflict_note : Entry -> Str
conflict_note = |e| {
    if e.time_conflict and e.title_conflict {
        " conflict=time,title"
    } else if e.time_conflict {
        " conflict=time"
    } else if e.title_conflict {
        " conflict=title"
    } else {
        ""
    }
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    seen = window_view(model, model.viewer)
    header = Ui.row(List.map(["When", "What", "Owner"], Ui.header_cell))
    rows = List.map(seen, |s| {
        e = s.entry
        what = if s.level >= 2 { "${e.title}${series_note(e)}${conflict_note(e)}" } else { "busy" }
        Ui.row([
            Ui.data_cell("${fmt_date(e.start / minutes_per_day)} ${fmt_hhmm(e.start % minutes_per_day)} ${U64.to_str(e.duration)}m"),
            Ui.data_cell(what),
            Ui.data_cell(e.owner),
        ])
    })
    replicas = List.map(model.replicas, |r| {
        mark = if r.name == model.current { " (you)" } else { "" }
        Ui.item_text("${r.name}${mark} ops=${U64.to_str(List.len(r.ops))}")
    })
    challenge_nodes = if model.challenge.phase == 0 {
        []
    } else {
        [Ui.panel("Challenge", List.map(challenge_prompt_lines(model), |line| Ui.text(line)))]
    }
    root = Ui.document([
        Ui.page(
            "Shared calendar",
            List.concat(
                [
                    Ui.heading(1, "Shared calendar as seen by ${model.viewer}"),
                    Ui.alert("info", model.last_msg),
                    Ui.table_with_caps("From ${fmt_date(model.from)} (${U64.to_str(model.days)} days)", Ui.default_table_caps, List.prepend(rows, header)),
                    Ui.panel("Replicas", [Ui.list("unordered", replicas)]),
                ],
                List.concat(List.concat(List.map(exception_count_lines(model), |line| Ui.text(line)), challenge_nodes), [
                    Ui.text(challenge_buttons(model)),
                    Ui.status_bar_text(
                        "cal-shared",
                        "replica=${model.current} viewer=${model.viewer} visible=${U64.to_str(List.len(seen))} vp=${U64.to_str(w)}x${U64.to_str(h)}",
                    ),
                ]),
            ),
        ),
    ])
    # Deck/text-box/terminal actions mirror the Buttons row exactly:
    # id, command and label are all the typed command, state-aware.
    actions = List.map(challenge_button_commands(model), |cmd| Ui.action("cmd_${cmd}", cmd, cmd))
    Ui.render_json(Ui.doc("Shared calendar", root, actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    seen = window_view(model, model.viewer)
    header = "SHARED replica=${model.current} viewer=${model.viewer} from=${fmt_date(model.from)} days=${U64.to_str(model.days)} ops=${U64.to_str(List.len(current_ops(model)))} visible=${U64.to_str(List.len(seen))}"
    lines = List.map(List.take_first(seen, 40), |s| "  ${seen_line(s)}")
    extra = if model.show_freebusy {
        List.keep_if(Str.split_on(freebusy_ics(model, model.viewer), "\r\n"), |line| line != "")
    } else {
        []
    }
    base_lines = List.concat(List.concat(List.concat(List.prepend(lines, header), [model.last_msg]), exception_count_lines(model)), extra)
    with_challenge = if model.challenge.phase == 0 {
        base_lines
    } else {
        List.concat(base_lines, challenge_prompt_lines(model))
    }
    Line.format_lines(List.append(with_challenge, challenge_buttons(model)))
}

# --- Records, snapshot, restore --------------------------------------------

encode_challenge_json : Model -> RocJson
encode_challenge_json = |model| {
    ch = model.challenge
    RocJson.Object([
        { key: "status", value: RocJson.String(challenge_phase_name(ch.phase)) },
        { key: "goal", value: RocJson.String(challenge_goal) },
        { key: "round", value: RocJson.Number(U64.to_str(ch.round_no)) },
        { key: "level", value: RocJson.Number(U64.to_str(ch.level)) },
        { key: "rounds", value: RocJson.Number("6") },
        { key: "score", value: RocJson.Number(U64.to_str(ch.score)) },
        { key: "lives", value: RocJson.Number(U64.to_str(ch.lives)) },
        { key: "tries", value: RocJson.Number(U64.to_str(ch.tries)) },
        { key: "streak", value: RocJson.Number(U64.to_str(ch.streak)) },
        { key: "hints", value: RocJson.Number(U64.to_str(ch.hints)) },
        {
            key: "grade",
            value: RocJson.String(if ch.phase == 2 or ch.phase == 3 { challenge_grade(ch.score / ch.level) } else { "" }),
        },
        { key: "buttons", value: RocJson.String(challenge_buttons(model)) },
    ])
}

records : Model -> Str
records = |model| {
    ops = current_ops(model)
    fields = [
        { key: "app_id", value: RocJson.String("cal-shared") },
        { key: "tzdb_version", value: RocJson.String(PinnedZone.tzdb_version) },
        { key: "tzdb_profile", value: RocJson.String("pinned-current-rule-subset") },
        { key: "replica", value: RocJson.String(model.current) },
        { key: "viewer", value: RocJson.String(model.viewer) },
        { key: "replicas", value: RocJson.Number(U64.to_str(List.len(model.replicas))) },
        { key: "ops", value: RocJson.Number(U64.to_str(List.len(ops))) },
        { key: "visible", value: RocJson.Number(U64.to_str(List.len(window_view(model, model.viewer)))) },
        { key: "conflicts", value: RocJson.String(conflict_report(ops, model.viewer)) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        { key: "freebusy", value: RocJson.String(freebusy_ics(model, model.viewer)) },
        { key: "transclude_refs", value: RocJson.Array(List.map(cal_shared_transclude_refs(model), |s| RocJson.String(s))) },
        { key: "buttons", value: RocJson.String(challenge_buttons(model)) },
    ]
    counts = viewer_exception_counts(ops, model.viewer)
    detailed_fields = if counts.has_history {
        List.concat(fields, [
            { key: "instance_conflicts", value: RocJson.Number(U64.to_str(counts.conflicting)) },
            { key: "dormant_instances", value: RocJson.Number(U64.to_str(counts.dormant)) },
        ])
    } else { fields }
    all_fields = if model.challenge.phase == 0 {
        detailed_fields
    } else {
        List.append(detailed_fields, { key: "challenge", value: encode_challenge_json(model) })
    }
    RocJson.encode_or(RocJson.Object(all_fields), "{}")
}

## An operation as one tab-separated line; the title is last because it may
## hold any text but a tab.
op_line : Op -> Str
op_line = |op| Str.join_with([
    op.writer,
    U64.to_str(op.seq),
    U64.to_str(op.lamport),
    op.uid,
    op.kind,
    U64.to_str(op.start),
    U64.to_str(op.duration),
    U64.to_str(op.level),
    Str.join_with(op.prev, ","),
    op.text,
], "\t")

known_op_kind : Str -> Bool
known_op_kind = |kind| exception_kind(kind) or List.any(["create", "time", "title", "delete", "grant", "series-time", "wall-series-time"], |k| k == kind)

# An otherwise complete record with an unfamiliar operation may come
# from a newer client. Never drop it from a saved append-only log.
unknown_op_line : Str -> Bool
unknown_op_line = |line| {
    parts = List.map(split_bytes(Str.to_utf8(line), 9), RocText.text_of)
    part = |idx| List.get(parts, idx) ?? ""
    kind = part(4)
    List.len(parts) >= 10 and valid_name(part(0))
        and RocText.digits_u64_or(part(1), 12, 0) >= 1
        and RocText.digits_u64_or(part(2), 12, 0) >= 1
        and kind != "" and !known_op_kind(kind)
}

has_unknown_ops : RocJson -> Bool
has_unknown_ops = |obj| List.any(json_array_or(obj, "replicas"), |r|
    List.any(json_array_or(r, "ops"), |v| match RocJson.as_string(v) {
        Ok(line) => unknown_op_line(line)
        Err(_) => Bool.False
    }))

parse_op_line : Str -> Try(Op, [Invalid])
parse_op_line = |line| {
    parts = List.map(split_bytes(Str.to_utf8(line), 9), RocText.text_of)
    part = |idx| List.get(parts, idx) ?? ""
    number = |idx| RocText.digits_u64_or(part(idx), 12, 0)
    prev_text = part(8)
    op = {
        writer: part(0),
        seq: number(1),
        lamport: number(2),
        uid: part(3),
        kind: part(4),
        start: number(5),
        duration: number(6),
        level: number(7),
        prev: if prev_text == "" { [] } else { Str.split_on(prev_text, ",") },
        text: Str.join_with(List.drop_first(parts, 9), "\t"),
    }
    known = known_op_kind(op.kind)
    if List.len(parts) >= 10 and valid_name(op.writer) and op.seq >= 1 and op.lamport >= 1 and known and (!series_kind(op.kind) or (valid_uid(op.uid) and valid_recurrence_head(op) and part(1) == U64.to_str(op.seq) and part(2) == U64.to_str(op.lamport) and part(5) == U64.to_str(op.start) and part(6) == U64.to_str(op.duration) and part(7) == U64.to_str(op.level))) and (!exception_kind(op.kind) or (valid_uid(op.uid) and valid_exception_head(op) and part(1) == U64.to_str(op.seq) and part(2) == U64.to_str(op.lamport) and part(5) == U64.to_str(op.start) and part(6) == U64.to_str(op.duration) and part(7) == U64.to_str(op.level))) {
        Ok(op)
    } else {
        Err(Invalid)
    }
}

# Ordinary UI messages keep their default JSON byte limits. A restored
# history over the local input budget stays intact and read-only.
snapshot_bytes : U64
snapshot_bytes = 1048576

snapshot : Model -> Str
snapshot = |model| {
    if model.oversized != "" { model.oversized } else { save_model(model) }
}

save_model : Model -> Str
save_model = |model| {
    has_wall = List.any(model.replicas, |r| List.any(r.ops, |op| op.kind == "wall-series-time"))
    has_series = List.any(model.replicas, |r| List.any(r.ops, |op| op.kind == "series-time"))
    has_exceptions = List.any(model.replicas, |r| List.any(r.ops, |op| exception_kind(op.kind)))
    fields = [
        { key: "v", value: RocJson.String(if has_wall { "CALS4" } else if has_exceptions { "CALS3" } else if has_series { "CALS2" } else { "CALS1" }) },
        { key: "current", value: RocJson.String(model.current) },
        { key: "viewer", value: RocJson.String(model.viewer) },
        { key: "from", value: RocJson.Number(U64.to_str(model.from)) },
        { key: "days", value: RocJson.Number(U64.to_str(model.days)) },
        { key: "show_freebusy", value: RocJson.Bool(model.show_freebusy) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        {
            key: "replicas",
            value: RocJson.Array(List.map(model.replicas, |r| RocJson.Object([
                { key: "name", value: RocJson.String(r.name) },
                { key: "seq", value: RocJson.Number(U64.to_str(r.seq)) },
                { key: "ops", value: RocJson.Array(List.map(r.ops, |op| RocJson.String(op_line(op)))) },
            ]))),
        },
    ]
    with_seed = if model.seed == 0 {
        fields
    } else {
        List.append(fields, { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) })
    }
    all_fields = if model.challenge.phase == 0 {
        with_seed
    } else {
        List.append(with_seed, { key: "challenge", value: encode_challenge_state_json(model) })
    }
    encode_snapshot(RocJson.Object(all_fields))
}

encode_challenge_state_json : Model -> RocJson
encode_challenge_state_json = |model| {
    ch = model.challenge
    RocJson.Object([
        { key: "phase", value: RocJson.Number(U64.to_str(ch.phase)) },
        { key: "round_no", value: RocJson.Number(U64.to_str(ch.round_no)) },
        { key: "score", value: RocJson.Number(U64.to_str(ch.score)) },
        { key: "lives", value: RocJson.Number(U64.to_str(ch.lives)) },
        { key: "tries", value: RocJson.Number(U64.to_str(ch.tries)) },
        { key: "hints", value: RocJson.Number(U64.to_str(ch.hints)) },
        { key: "streak", value: RocJson.Number(U64.to_str(ch.streak)) },
        { key: "prev_phase", value: RocJson.Number(U64.to_str(ch.prev_phase)) },
        { key: "prev_round_no", value: RocJson.Number(U64.to_str(ch.prev_round_no)) },
        { key: "prev_score", value: RocJson.Number(U64.to_str(ch.prev_score)) },
        { key: "prev_lives", value: RocJson.Number(U64.to_str(ch.prev_lives)) },
        { key: "prev_tries", value: RocJson.Number(U64.to_str(ch.prev_tries)) },
        { key: "prev_hints", value: RocJson.Number(U64.to_str(ch.prev_hints)) },
        { key: "prev_streak", value: RocJson.Number(U64.to_str(ch.prev_streak)) },
        { key: "has_prev", value: RocJson.Bool(ch.has_prev) },
        { key: "level", value: RocJson.Number(U64.to_str(ch.level)) },
    ])
}

## Legacy snapshots carry no challenge key and restore challenge-off;
## pre-level challenge snapshots default to level 1. A present challenge
## object is accepted only inside the reachable envelope for its level
## (score no more than clearing the completed rounds could have banked,
## lives/tries within the level caps, streak no longer than the rounds
## cleared, terminal phases in their only reachable shapes, and a live
## undo state that is itself a reachable playing state); anything else
## restores off rather than inventing a campaign. (A snapshot has no
## secret, so a state inside the envelope is indistinguishable from a
## played one - the envelope is what stops invented scores/lives.)
decode_challenge : RocJson -> ChallengeState
decode_challenge = |obj| match RocJson.get(obj, "challenge") {
    Err(_) => challenge_off
    Ok(c) => {
        phase = RocJson.get_u64_or(c, "phase", 0)
        round_no = RocJson.get_u64_or(c, "round_no", 0)
        score = RocJson.get_u64_or(c, "score", 0)
        lives = RocJson.get_u64_or(c, "lives", 99)
        tries = RocJson.get_u64_or(c, "tries", 99)
        hints = RocJson.get_u64_or(c, "hints", 99)
        streak = RocJson.get_u64_or(c, "streak", 99)
        prev_phase = RocJson.get_u64_or(c, "prev_phase", 99)
        prev_round_no = RocJson.get_u64_or(c, "prev_round_no", 99)
        prev_score = RocJson.get_u64_or(c, "prev_score", 999999)
        prev_lives = RocJson.get_u64_or(c, "prev_lives", 99)
        prev_tries = RocJson.get_u64_or(c, "prev_tries", 99)
        prev_hints = RocJson.get_u64_or(c, "prev_hints", 99)
        prev_streak = RocJson.get_u64_or(c, "prev_streak", 99)
        has_prev = RocJson.get_bool_or(c, "has_prev", Bool.False)
        level = RocJson.get_u64_or(c, "level", 1)
        completed = if phase == 2 { 6 } else if round_no >= 1 and round_no <= 6 { round_no - 1 } else { 0 }
        prev_completed = if prev_round_no >= 1 and prev_round_no <= 6 { prev_round_no - 1 } else { 0 }
        valid = (
            phase >= 1 and phase <= 3
                and round_no >= 1 and round_no <= 6
                and level >= 1 and level <= 5
                and score <= challenge_max_score(level, completed)
                and lives <= challenge_lives_for(level)
                and tries <= challenge_tries_for(level)
                and hints <= 3
                and (phase != 1 or (lives >= 1 and tries >= 1 and streak <= completed))
                and (phase != 2 or (round_no == 6 and lives >= 1 and tries >= 1 and streak >= 1 and streak <= 6))
                and (phase != 3 or (lives == 0 and tries == 0 and streak == 0))
                and (!has_prev or (
                    prev_phase == 1
                        and prev_round_no >= 1 and prev_round_no <= 6
                        and prev_score <= challenge_max_score(level, prev_completed)
                        and prev_lives >= 1 and prev_lives <= challenge_lives_for(level)
                        and prev_tries >= 1 and prev_tries <= challenge_tries_for(level)
                        and prev_hints <= 3 and prev_streak <= prev_completed
                ))
        )
        if valid {
            {
                phase: phase,
                round_no: round_no,
                score: score,
                lives: lives,
                tries: tries,
                hints: hints,
                streak: streak,
                prev_phase: prev_phase,
                prev_round_no: prev_round_no,
                prev_score: prev_score,
                prev_lives: prev_lives,
                prev_tries: prev_tries,
                prev_hints: prev_hints,
                prev_streak: prev_streak,
                has_prev: has_prev,
                level: level,
            }
        } else {
            challenge_off
        }
    }
}

restore : Str -> Model
restore = |raw| {
    if List.len(Str.to_utf8(raw)) > snapshot_bytes {
        { ..init(0), oversized: raw, last_msg: "ERROR: snapshot exceeds 1 MiB, original retained read-only" }
    } else {
        restore_model(raw)
    }
}

typed_lines : RocJson, (Str -> Bool) -> List(Str)
typed_lines = |obj, predicate| List.fold(json_array_or(obj, "replicas"), [], |acc, r| {
    lines = List.map(json_array_or(r, "ops"), |v| match RocJson.as_string(v) { Ok(line) => line, Err(_) => "" })
    typed = List.keep_if(lines, |line| {
        parts = List.map(split_bytes(Str.to_utf8(line), 9), RocText.text_of)
        predicate(List.get(parts, 4) ?? "")
    })
    List.concat(acc, typed)
})

restore_model : Str -> Model
restore_model = |raw| match RocJson.decode_bounded(raw, snapshot_bytes) {
    Err(_) => init(0)
    Ok(obj) => {
        version = RocJson.get_string_or(obj, "v", "")
        wall = typed_lines(obj, |kind| kind == "wall-series-time")
        series = typed_lines(obj, |kind| kind == "series-time")
        exceptions = typed_lines(obj, exception_kind)
        if version != "CALS1" and version != "CALS2" and version != "CALS3" and version != "CALS4" {
            if Str.starts_with(version, "CALS") {
                { ..init(0), oversized: raw, last_msg: "ERROR: unsupported shared calendar version, original retained read-only" }
            } else {
                init(0)
            }
        } else if has_unknown_ops(obj) or (version == "CALS1" and !List.is_empty(series)) or (version != "CALS3" and version != "CALS4" and !List.is_empty(exceptions)) or (version != "CALS4" and !List.is_empty(wall)) or (version == "CALS4" and List.is_empty(wall)) or (version == "CALS3" and List.is_empty(exceptions)) or List.any(List.concat(List.concat(series, wall), exceptions), |line| match parse_op_line(line) { Err(_) => Bool.True, Ok(_) => Bool.False }) {
            { ..init(0), oversized: raw, last_msg: "ERROR: unsupported shared calendar operation, original retained read-only" }
        } else {
            base = init(0)
            replicas = List.keep_if(List.map(json_array_or(obj, "replicas"), restore_replica), |r| valid_name(r.name))
            current = RocJson.get_string_or(obj, "current", "")
            viewer = RocJson.get_string_or(obj, "viewer", "")
            days = RocJson.get_u64_or(obj, "days", 7)
            if List.is_empty(replicas) or !(List.any(replicas, |r| r.name == current)) {
                base
            } else {
                {
                    oversized: "",
                    replicas: replicas,
                    current: current,
                    viewer: if valid_name(viewer) { viewer } else { current },
                    from: RocNum.max_u64(RocJson.get_u64_or(obj, "from", base.from), 1),
                    days: if days == 0 or days > 62 { 7 } else { days },
                    show_freebusy: RocJson.get_bool_or(obj, "show_freebusy", Bool.False),
                    steps: RocJson.get_u64_or(obj, "steps", 0),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY cal-shared")),
                    challenge: decode_challenge(obj),
                    seed: RocJson.get_number_u64_or(obj, "seed", 0),
                }
            }
        }
    }
}

restore_replica : RocJson -> Replica
restore_replica = |item| {
    name = RocJson.get_string_or(item, "name", "")
    lines = List.map(json_array_or(item, "ops"), |v| match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => ""
    })
    ops = OrderedLog.normalize(List.keep_oks(lines, parse_op_line), op_id, op_lt)
    with_log(name, RocJson.get_u64_or(item, "seq", 1), ops)
}

# --- Formatting and parsing helpers ----------------------------------------

valid_name : Str -> Bool
valid_name = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    len >= 1 and len <= 32 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95)
}

## A uid is 1 to 64 printable ASCII bytes with no `#`, which op ids use.
valid_uid : Str -> Bool
valid_uid = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    len >= 1 and len <= 64 and List.all(bytes, |b| b > 32 and b < 127 and b != 35)
}

## One minute up to two weeks.
valid_duration : U64 -> Bool
valid_duration = |minutes| minutes >= 1 and minutes <= 14 * minutes_per_day

index_of : List(Str), Str, U64 -> U64
index_of = |items, item, idx| match List.get(items, idx) {
    Ok(x) => if x == item { idx } else { index_of(items, item, idx + 1) }
    Err(_) => idx
}

pad2 : U64 -> Str
pad2 = |n| if n < 10 { "0${U64.to_str(n)}" } else { U64.to_str(n) }

pad4 : U64 -> Str
pad4 = |n| if n < 10 { "000${U64.to_str(n)}" } else if n < 100 { "00${U64.to_str(n)}" } else if n < 1000 { "0${U64.to_str(n)}" } else { U64.to_str(n) }

fmt_date : U64 -> Str
fmt_date = |day| {
    c = civil_from_days(day)
    "${pad4(c.year)}-${pad2(c.month)}-${pad2(c.day)}"
}

fmt_minute : U64 -> Str
fmt_minute = |minute| "${fmt_date(minute / minutes_per_day)} ${fmt_hhmm(minute % minutes_per_day)}"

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

## `YYYY-MM-DD` as a day number.
parse_dash_date : Str -> { ok : Bool, value : U64 }
parse_dash_date = |text| {
    bytes = Str.to_utf8(text)
    y = digits(bytes, 0, 4)
    m = digits(bytes, 5, 2)
    d = digits(bytes, 8, 2)
    shaped = List.len(bytes) == 10 and RocText.byte_at(bytes, 4) == 45 and RocText.byte_at(bytes, 7) == 45
    if shaped and y.ok and m.ok and d.ok and y.value >= 1 and m.value >= 1 and m.value <= 12 and d.value >= 1 and d.value <= days_in_month(y.value, m.value) {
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

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

join_from : List(Str), U64 -> Str
join_from = |args, idx| Str.join_with(List.drop_first(args, idx), " ")

split_bytes : List(U8), U8 -> List(List(U8))
split_bytes = |bytes, sep| {
    parts = List.fold(bytes, { done: [], current: [] }, |acc, b| {
        if b == sep { { done: List.append(acc.done, acc.current), current: [] } } else { { ..acc, current: List.append(acc.current, b) } }
    })
    List.append(parts.done, parts.current)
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

# A model has fixed shallow nesting and validated numeric fields. Refuse
# to return a replacement document if those invariants ever change.
encode_snapshot : RocJson -> Str
encode_snapshot = |val| match RocJson.encode_document(val) {
    Ok(s) => s
    Err(_) => crash "Unable to encode replica snapshot"
}

json_array_or : RocJson, Str -> List(RocJson)
json_array_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

## Days since 0000-03-01, after H. Hinnant's `days_from_civil`.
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

days_in_month : U64, U64 -> U64
days_in_month = |year, month| match month {
    2 => if year % 4 == 0 and (year % 100 != 0 or year % 400 == 0) { 29 } else { 28 }
    4 | 6 | 9 | 11 => 30
    _ => 31
}

# --- Tests -----------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |acc, line| update(acc, 1, line))

replica_digest : Model, Str -> Str
replica_digest = |model, name| digest(find_replica(model, name).ops)

## Alice owns a standup and lets Bob edit it; both move it without seeing
## each other's move.
concurrent : Model
concurrent = run(init(0), [
    "add ev1 2026-12-01 09:00 60 Standup",
    "grant bob edit",
    "as bob",
    "sync alice bob",
    "move ev1 2026-12-01 10:00 60",
    "as alice",
    "move ev1 2026-12-01 11:00 60",
])

# Concurrent moves keep both heads; the later head in log order is shown,
# and the conflict is reported on every replica once synced.
expect {
    m = run(concurrent, ["syncall", "conflicts"])
    m.last_msg == "CONFLICTS ev1:time"
    and replica_digest(m, "alice") == "ev1|alice|2026-12-01 10:00|60|Standup|T--"
    and replica_digest(m, "bob") == replica_digest(m, "alice")
}

# Conflict identifiers require detail access, including in structured records.
expect {
    m = run(concurrent, ["syncall", "grant carol details", "viewer carol", "conflicts"])
    busy = run(m, ["grant carol freebusy", "conflicts"])
    denied = run(m, ["grant carol none", "conflicts"])
    m.last_msg == "CONFLICTS ev1:time"
    and Str.contains(records(m), "ev1:time")
    and busy.last_msg == "CONFLICTS none"
    and !Str.contains(records(busy), "ev1")
    and denied.last_msg == "CONFLICTS none"
    and !Str.contains(records(denied), "ev1")
}

# An edit by a writer who has seen both heads resolves the conflict.
expect {
    m = run(concurrent, ["syncall", "move ev1 2026-12-01 12:00 30", "conflicts"])
    m.last_msg == "CONFLICTS none"
    and replica_digest(m, "alice") == "ev1|alice|2026-12-01 12:00|30|Standup|---"
}

# Merge order does not matter: syncing one way first, the other way first, or
# all at once reaches the same calendar.
expect {
    a = run(concurrent, ["sync alice bob", "sync bob alice"])
    b = run(concurrent, ["sync bob alice", "sync alice bob"])
    c = run(concurrent, ["syncall"])
    replica_digest(a, "alice") == replica_digest(b, "bob")
    and replica_digest(b, "alice") == replica_digest(c, "bob")
    and replica_digest(a, "bob") == replica_digest(c, "alice")
    and run(a, ["sync bob alice"]).last_msg == "SYNCED bob -> alice new=0 ops=4"
}

# Concurrent renames conflict separately from moves.
expect {
    m = run(init(0), [
        "add ev1 2026-12-02 15:00 45 Review",
        "grant bob edit",
        "as bob",
        "sync alice bob",
        "rename ev1 Design review",
        "as alice",
        "rename ev1 Code review",
        "syncall",
        "conflicts",
    ])
    m.last_msg == "CONFLICTS ev1:title"
    and replica_digest(m, "alice") == "ev1|alice|2026-12-02 15:00|45|Design review|-N-"
}

# Without an edit grant a writer cannot change someone else's event, and a
# revoked grant withdraws the edits made under it.
expect {
    refused = run(concurrent, ["syncall", "as carol", "sync alice carol", "move ev1 2026-12-03 09:00 60"])
    revoked = run(concurrent, ["grant bob details", "syncall", "conflicts"])
    refused.last_msg == "ERROR: not_permitted ev1"
    and revoked.last_msg == "CONFLICTS none"
    and replica_digest(revoked, "bob") == "ev1|alice|2026-12-01 11:00|60|Standup|---"
}

# Per-viewer projection: details, a busy block, or nothing, as each owner
# granted; free/busy merges overlapping blocks.
granted : Model
granted = run(init(0), [
    "add ev1 2026-12-01 09:00 60 Dentist",
    "add ev2 2026-12-01 09:30 90 Planning",
    "add ev3 2026-12-03 14:00 30 One to one",
    "grant bob freebusy",
    "grant dave details",
])

expect {
    dave = List.map(window_view({ ..granted, viewer: "dave" }, "dave"), seen_line)
    bob = List.map(window_view(granted, "bob"), seen_line)
    eve = window_view(granted, "eve")
    fb = run(granted, ["freebusy bob"])
    dave == ["2026-12-01 Tue 09:00-10:00 Dentist [ev1] owner=alice", "2026-12-01 Tue 09:30-11:00 Planning [ev2] owner=alice", "2026-12-03 Thu 14:00-14:30 One to one [ev3] owner=alice"]
    and bob == ["2026-12-01 Tue 09:00-10:00 busy (alice)", "2026-12-01 Tue 09:30-11:00 busy (alice)", "2026-12-03 Thu 14:00-14:30 busy (alice)"]
    and List.is_empty(eve)
    and fb.last_msg == "FREEBUSY viewer=bob intervals=2"
    and Str.contains(freebusy_ics(fb, "bob"), "FREEBUSY:20261201T090000Z/20261201T110000Z\r\nFREEBUSY:20261203T140000Z/20261203T143000Z\r\nEND:VFREEBUSY")
    and Str.contains(freebusy_ics(fb, "eve"), "DTEND:20261208T000000Z\r\nEND:VFREEBUSY")
}

# #22898: shared calendar consumes materialized civil recurrence dates.
# The shared runtime itself uses UTC events rather than parsing RRULE/ICS.
# The independent golden is Jan 31, Feb 1 (RDATE), Mar 29; the generated
# leap-day Feb 29 and its explicit duplicate are both removed by EXDATE.
recurrence_projection_dates : List(Recurrence.Date)
recurrence_projection_dates = {
    workdays = [Recurrence.Weekday.Monday, Recurrence.Weekday.Tuesday, Recurrence.Weekday.Wednesday, Recurrence.Weekday.Thursday, Recurrence.Weekday.Friday]
    generated = List.fold([1.U64, 2, 3], [], |dates, month|
        List.concat(dates, Monthly.weekday_positions(2024, month, workdays, [-1]) ?? []))
    leap : Recurrence.Date
    leap = { year: 2024, month: 2, day: 29 }
    added : Recurrence.Date
    added = { year: 2024, month: 2, day: 1 }
    DateSet.compose(generated, [added, leap, added], [leap]) ?? []
}

expect {
    dates = recurrence_projection_dates
    List.map(dates, |d| d.year * 10000 + d.month * 100 + d.day) == [20240131, 20240201, 20240329]
}

expect {
    commands = List.map_with_index(recurrence_projection_dates, |date, index|
        "add recurring-${U64.to_str(index)} ${pad4(date.year)}-${pad2(date.month)}-${pad2(date.day)} 09:00 30 Private appointment")
    seeded = run(init(0), commands)
    projected = run(seeded, ["grant bob freebusy", "grant carol details", "as bob", "sync alice bob", "as alice", "syncall", "range 2024-01-31 62", "freebusy bob"])
    busy = freebusy_ics(projected, "bob")
    detailed = List.map(window_view(projected, "carol"), seen_line)
    expected = "FREEBUSY:20240131T090000Z/20240131T093000Z\r\nFREEBUSY:20240201T090000Z/20240201T093000Z\r\nFREEBUSY:20240329T090000Z/20240329T093000Z\r\nEND:VFREEBUSY"
    projected.last_msg == "FREEBUSY viewer=bob intervals=3"
    and Str.contains(busy, expected)
    and !Str.contains(busy, "20240229T")
    and !Str.contains(busy, "Private appointment")
    and !Str.contains(busy, "recurring-")
    and List.len(detailed) == 3
    and List.all(detailed, |line| Str.contains(line, "Private appointment"))
    and List.is_empty(window_view(projected, "eve"))
    and replica_digest(projected, "alice") == replica_digest(projected, "bob")
    and freebusy_ics(restore(snapshot(projected)), "bob") == busy
}

# RFC-style golden projection: a January instance moved onto an explicit
# February occurrence keeps its original identity; the March DST offset
# is different. The real shared event log accepts materialized UTC values.
expect {
    base = List.map(recurrence_projection_dates, |date| {
        offset = if date.month < 3 { "-05:00" } else { "-04:00" }
        stamp = PinnedZone.parse_ixdtf_instant("${pad4(date.year)}-${pad2(date.month)}-${pad2(date.day)}T09:00:00${offset}[America/New_York]") ?? { zone: "", local: 0, utc: 0 }
        { recurrence_id: stamp.utc, start: stamp.utc, duration: 30, summary: "Original" }
    })
    jan = day_number(2024, 1, 31) * minutes_per_day + 14 * 60
    feb = day_number(2024, 2, 1) * minutes_per_day + 14 * 60
    mar = day_number(2024, 3, 29) * minutes_per_day + 13 * 60
    match OccurrenceOverride.apply(base, [{ recurrence_id: jan, action: Replace({ start: feb, duration: 45, summary: "Moved" }) }]) {
        Err(_) => Bool.False
        Ok(occurrences) => {
            commands = List.map(occurrences, |o| "add series-${U64.to_str(o.recurrence_id)} ${fmt_minute(o.start)} ${U64.to_str(o.duration)} ${o.summary}")
            model = run(init(0), List.concat(commands, ["grant bob freebusy", "grant carol details", "as bob", "sync alice bob", "as alice", "syncall", "range 2024-01-31 62", "freebusy bob"]))
            busy = freebusy_ics(model, "bob")
            seen_entries = window_view(model, "carol")
            expected = "FREEBUSY:20240201T140000Z/20240201T144500Z\r\nFREEBUSY:20240329T130000Z/20240329T133000Z\r\nEND:VFREEBUSY"
            List.map(occurrences, |o| o.recurrence_id) == [jan, feb, mar]
            and List.len(seen_entries) == 3
            and List.any(seen_entries, |v| v.entry.uid == "series-${U64.to_str(jan)}" and v.entry.start == feb and v.entry.title == "Moved")
            and List.any(seen_entries, |v| v.entry.uid == "series-${U64.to_str(feb)}" and v.entry.start == feb and v.entry.title == "Original")
            and Str.contains(busy, expected)
            and !Str.contains(busy, "series-")
            and !Str.contains(busy, "Moved")
            and List.is_empty(window_view(model, "eve"))
            and replica_digest(model, "alice") == replica_digest(model, "bob")
            and freebusy_ics(restore(snapshot(model)), "bob") == busy
        }
    }
}

# Two owners on one shared log: each viewer sees what each owner granted.
expect {
    m = run(granted, [
        "as bob",
        "add b1 2026-12-02 08:00 30 Gym",
        "grant alice details",
        "syncall",
        "viewer alice",
    ])
    m.last_msg == "VIEWER alice visible=4"
    and List.map(window_view(m, "dave"), |s| s.entry.uid) == ["ev1", "ev2", "ev3"]
    and List.map(window_view(m, "bob"), |s| "${s.entry.uid}:${U64.to_str(s.level)}") == ["ev1:1", "ev2:1", "b1:3", "ev3:1"]
}

# Deletes hide an event everywhere; errors are named.
expect {
    m = run(granted, ["delete ev2", "freebusy bob"])
    m.last_msg == "FREEBUSY viewer=bob intervals=2"
    and Str.contains(freebusy_ics(m, "bob"), "FREEBUSY:20261201T090000Z/20261201T100000Z")
    and update(m, 1, "move ev2 2026-12-01 09:00 30").last_msg == "ERROR: deleted_event ev2"
    and update(m, 1, "move ev9 2026-12-01 09:00 30").last_msg == "ERROR: unknown_event ev9"
    and update(m, 1, "add ev1 2026-12-01 09:00 30 Again").last_msg == "ERROR: uid_taken ev1"
    and update(m, 1, "add x#1 2026-12-01 09:00 30 Bad").last_msg == "ERROR: invalid_uid"
    and update(m, 1, "add ev7 2026-02-30 09:00 30 Bad").last_msg == "ERROR: invalid_date"
    and update(m, 1, "grant alice edit").last_msg == "ERROR: self_grant"
    and update(m, 1, "grant bob admin").last_msg == "ERROR: invalid_level"
    and update(m, 1, "as Bob").last_msg == "ERROR: invalid_name"
    and update(m, 1, "sync alice zed").last_msg == "ERROR: unknown_replica zed"
}

# #22988: an annotated UTC instant produces precisely the same operation
# and snapshot as the legacy date/time command. No calendar zone is inferred.
expect {
    regular = run(init(0), ["add leap 2024-02-29 09:00 30 Leap day"])
    List.all(["Z[UTC]", "+00:00[UTC]", "-00:00[!UTC]", "Z[Etc/UTC]", "+00:00[!Etc/UTC]"], |suffix| {
        annotated = run(init(0), ["add-ixdtf leap 2024-02-29T09:00:00${suffix} 30 Leap day"])
        snapshot(annotated) == snapshot(regular)
    })
}

expect {
    a = run(init(0), ["add-ixdtf leap 2024-02-29T09:00:00Z[UTC] 30 Leap day", "grant bob edit", "as bob", "sync alice bob", "move-ixdtf leap 2024-03-01T10:00:00+00:00[!UTC] 45", "syncall", "range 2024-02-29 2", "freebusy bob"])
    b = run(init(0), ["add leap 2024-02-29 09:00 30 Leap day", "grant bob edit", "as bob", "sync alice bob", "move leap 2024-03-01 10:00 45", "syncall", "range 2024-02-29 2", "freebusy bob"])
    snapshot(a) == snapshot(b)
    and Str.contains(freebusy_ics(a, "bob"), "FREEBUSY:20240301T100000Z/20240301T104500Z")
    and !Str.contains(freebusy_ics(a, "bob"), "FREEBUSY:20240229")
    and snapshot(restore(snapshot(a))) == snapshot(a)
}

expect {
    bad = ["2023-02-29T09:00:00Z[UTC]", "0000-01-01T09:00:00Z[UTC]", "2024-02-29T24:00:00Z[UTC]", "2024-02-29T09:00:01Z[UTC]", "2024-02-29T09:00:00+01:00[UTC]", "1900-02-28T09:00:00Z[!America/New_York]", "2026-03-08T02:30:00-05:00[America/New_York]", "2024-02-29T09:00:00Z[!Unknown/Zone]", "2024-02-29T09:00:00Z[UTC][!x=y]", "2024-02-29T09:00:00Z"]
    original = init(0)
    List.all(bad, |stamp| {
        refused = run(original, ["add-ixdtf nope ${stamp} 30 Bad"])
        Str.starts_with(refused.last_msg, "ERROR: invalid_ixdtf")
        and snapshot({ ..refused, last_msg: original.last_msg }) == snapshot(original)
    })
}

expect {
    base = run(init(0), ["add leap 2024-02-29 09:00 30 Leap day", "grant bob freebusy", "as bob", "sync alice bob"])
    refused = run(base, ["move-ixdtf leap 2024-03-01T10:00:00Z[UTC] 45"])
    refused.last_msg == "ERROR: not_permitted leap"
    and snapshot({ ..refused, last_msg: base.last_msg }) == snapshot(base)
}

# Range moves the window and the free/busy period with it.
expect {
    m = run(granted, ["range 2026-12-03 1", "freebusy bob"])
    run(granted, ["range 2026-12-03 1"]).last_msg == "RANGE 2026-12-03 days=1 visible=1"
    and Str.contains(freebusy_ics(m, "bob"), "FREEBUSY:20261203T140000Z/20261203T143000Z\r\nEND:VFREEBUSY")
    and update(granted, 1, "range 2026-12-03 0").last_msg == "ERROR: invalid_days"
}

# Views: semantic JSON, records, and stdio without escapes.
expect {
    v = view(granted)
    r = records(granted)
    s = stdio_view(run(granted, ["freebusy bob"]))
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(r, "\"app_id\":\"cal-shared\"")
    and Str.contains(r, "\"ops\":5")
    and Str.contains(s, "BEGIN:VFREEBUSY")
    and Str.contains(s, "busy (alice)")
    and !Line.has_escape(s)
    and wants(granted) == "{}"
}

# Snapshot and restore round-trip every replica; a malformed snapshot
# restores a fresh calendar.
expect {
    m = run(concurrent, ["sync alice bob", "as carol"])
    s1 = snapshot(m)
    back = restore(s1)
    snapshot(back) == s1
    and records(back) == records(m)
    and replica_digest(back, "bob") == replica_digest(m, "bob")
    and snapshot(restore("not json")) == snapshot(init(0))
    and update(back, 1, "as bob").last_msg == "AS bob ops=4"
}

# A freshly restored writer recovers its old edits from a peer, then
# appends under a fresh ID. Neither sync path may acknowledge a lost edit.
expect {
    saved = update(init(0), 1, "add first 2026-12-01 10:00 30 Task first")
    peer = { name: "bob", seq: 1.U64, ops: current_ops(saved) }
    stale = restore(snapshot(put_replica(init(0), peer)))
    List.all(["sync bob alice", "syncall"], |cmd| {
        caught_up = update(stale, 1, cmd)
        edited = update(caught_up, 1, "add second 2026-12-01 10:00 30 Task second")
        find_replica(caught_up, "alice").seq == 2
        and List.map(current_ops(edited), op_id) == ["alice#1", "alice#2"]
        and snapshot(restore(snapshot(edited))) == snapshot(edited)
    })
}

# Challenge win to completion: exact options (answer <n> and bare 1-4)
# clear all 6 rounds for a perfect 1500 / grade S, HUD and the verbatim
# state-aware Buttons row appear in the semantic view and stdio, records
# carry the challenge, and next levels up. The campaign never touches
# the operation log.
expect {
    m1 = update(init(0), 1, "play")
    won = run(m1, ["answer 2", "3", "answer 1", "4", "answer 3", "2"])
    m1.challenge.phase == 1
    and Str.contains(view(m1), "Buttons: 1 | 2 | 3 | 4 | hint | score | quit | help")
    and Str.contains(view(m1), "CHALLENGE playing Round 1/6")
    and Str.contains(stdio_view(m1), "Buttons: 1 | 2 | 3 | 4 | hint | score | quit | help")
    and Str.contains(stdio_view(won), "Buttons: next | restart | score | quit | help")
    and Str.contains(records(m1), "\"challenge\":{\"status\":\"playing\"")
    and won.challenge.phase == 2
    and won.challenge.score == 1500
    and won.challenge.streak == 6
    and challenge_grade(won.challenge.score) == "S"
    and Str.contains(won.last_msg, "YOU WIN!")
    and Str.contains(records(won), "\"grade\":\"S\"")
    and Str.contains(stdio_view(won), "YOU WIN!")
    and List.is_empty(current_ops(won))
    and update(won, 1, "next").challenge.phase == 1
    and update(won, 1, "next").challenge.round_no == 1
    and update(won, 1, "next").challenge.score == 0
    and update(won, 1, "next").challenge.level == 2
    and update(won, 1, "next").challenge.lives == 2
    and update(won, 1, "restart").challenge.level == 1
    and update(won, 1, "restart").challenge.lives == 3
}

# Challenge lose to completion: wrong options cost tries, then lives;
# DANGER shows on the last try and on the last try of the last life;
# game-over banner and grade F, then next retries the level with 3 lives.
expect {
    m1 = update(init(0), 1, "challenge")
    m3 = run(m1, ["answer 1", "answer 1"])
    m4 = update(m3, 1, "answer 1")
    m7 = run(m4, ["answer 1", "answer 1", "answer 1"])
    m9 = run(m7, ["answer 1", "answer 1"])
    lost = update(m9, 1, "answer 1")
    m3.challenge.tries == 1
    and Str.contains(view(m3), "DANGER: last try on this round")
    and Str.contains(m3.last_msg, "DANGER: last try")
    and m4.challenge.lives == 2
    and m4.challenge.tries == 3
    and m7.challenge.lives == 1
    and m9.challenge.tries == 1
    and Str.contains(view(m9), "DANGER: last try and last life")
    and lost.challenge.phase == 3
    and lost.challenge.lives == 0
    and Str.contains(lost.last_msg, "GAME OVER")
    and Str.contains(lost.last_msg, "grade=F")
    and Str.contains(stdio_view(lost), "GAME OVER")
    and update(lost, 1, "next").challenge.phase == 1
    and update(lost, 1, "next").challenge.lives == 3
    and update(lost, 1, "next").challenge.level == 1
    and challenge_grade(0) == "F"
    and challenge_grade(200) == "D"
}

# Hint cost and cap, one-step undo (hints stay bought), snapshot
# round-trip mid-campaign
# (including undo state), quit back to the legacy surface, and legacy
# snapshots (no challenge key) restoring challenge-off with the legacy
# help, quit and bare-digit replies byte-identical.
expect {
    m1 = update(init(0), 1, "play")
    hinted = update(m1, 1, "hint")
    capped = run(m1, ["hint", "hint", "hint", "hint"])
    undone = update(hinted, 1, "undo")
    hinted_win_round = update(hinted, 1, "answer 2")
    m2 = update(m1, 1, "answer 2")
    rt = restore(snapshot(m2))
    quit_m = update(m2, 1, "quit")
    legacy = restore("{\"v\":\"CALS1\",\"current\":\"alice\",\"viewer\":\"alice\",\"from\":740000,\"days\":7,\"show_freebusy\":false,\"steps\":0,\"last_msg\":\"READY\",\"replicas\":[{\"name\":\"alice\",\"seq\":1,\"ops\":[]}]}")
    hinted.challenge.hints == 1
    and Str.contains(hinted.last_msg, "-15 off this round award")
    and hinted_win_round.challenge.score == 85
    and capped.challenge.hints == 3
    and Str.contains(capped.last_msg, "No hints left")
    and undone.challenge.hints == 1
    and m2.challenge.round_no == 2
    and m2.challenge.score == 100
    and snapshot(rt) == snapshot(m2)
    and records(rt) == records(m2)
    and view(rt) == view(m2)
    and stdio_view(rt) == stdio_view(m2)
    and update(rt, 1, "undo").challenge.round_no == 1
    and quit_m.challenge.phase == 0
    and !Str.contains(snapshot(quit_m), "\"challenge\"")
    and !Str.contains(records(quit_m), "\"challenge\"")
    and Str.contains(view(quit_m), "Buttons: play | syncall | freebusy | conflicts | help | quit")
    and Str.contains(stdio_view(quit_m), "Buttons: play | syncall | freebusy | conflicts | help | quit")
    and legacy.challenge.phase == 0
    and legacy.current == "alice"
    and !Str.contains(snapshot(init(0)), "\"challenge\"")
    and !Str.contains(records(init(0)), "\"challenge\"")
    and Str.contains(view(init(0)), "Buttons: play | syncall | freebusy | conflicts | help | quit")
    and !Str.contains(snapshot(init(0)), "\"seed\"")
    and !Str.contains(stdio_view(init(0)), "CHALLENGE")
    and update(init(0), 1, "help").last_msg == help_text
    and update(init(0), 1, "quit").last_msg == "BYE cal-shared"
    and update(init(0), 1, "2").last_msg == "ERROR: unknown_command 2"
}

# Challenge privacy: a freebusy viewer mid-campaign sees no title or uid
# in any challenge surface, an invalid answer keeps the try, and legacy
# commands still work (grant-filtered) without disturbing the campaign.
expect {
    m1 = run(granted, ["viewer bob", "play"])
    m2 = update(m1, 1, "answer 9")
    m3 = update(m2, 1, "syncall")
    m1.challenge.phase == 1
    and !Str.contains(view(m1), "Dentist")
    and !Str.contains(view(m1), "ev1")
    and !Str.contains(records(m1), "Dentist")
    and !Str.contains(records(m1), "ev1")
    and !Str.contains(stdio_view(m1), "Dentist")
    and !Str.contains(stdio_view(m1), "ev1")
    and !Str.contains(m1.last_msg, "Dentist")
    and m2.challenge.tries == 3
    and Str.contains(m2.last_msg, "try was not used")
    and m3.challenge.phase == 1
    and m3.challenge.round_no == 1
    and Str.contains(m3.last_msg, "SYNCED all")
    and replica_digest(m3, "alice") == replica_digest(granted, "alice")
}

# No oracle, no undo refund: a miss never says too low/high, undoing a
# hint/wrong answer keeps the hint bought, the try spent and the points
# lost, a won campaign cannot be undone back to life, and junk input is
# a loud ERROR that moves nothing but last_msg (steps and the free/busy
# flag included).
expect {
    m1 = update(init(0), 1, "play")
    wrong = update(m1, 1, "answer 1")
    probed = run(wrong, ["undo", "answer 1"])
    hinted = run(m1, ["hint", "undo"])
    m2 = update(m1, 1, "answer 2")
    missed2 = update(m2, 1, "answer 1")
    undone2 = update(missed2, 1, "undo")
    recovered = update(undone2, 1, "answer 3")
    won = run(m1, ["answer 2", "3", "answer 1", "4", "answer 3", "2"])
    fb = run(granted, ["freebusy bob"])
    junk = update(fb, 1, "frobnicate x")
    junk2 = run(m1, ["answer 2 junk", "hint junk", "next", "play"])
    Str.contains(wrong.last_msg, "is not correct")
    and !Str.contains(wrong.last_msg, "too low")
    and !Str.contains(wrong.last_msg, "too high")
    and wrong.challenge.tries == 2
    and update(wrong, 1, "undo").challenge.tries == 2
    and probed.challenge.tries == 1
    and hinted.challenge.hints == 1
    and update(hinted, 1, "hint").challenge.hints == 2
    and missed2.challenge.score == 90
    and undone2.challenge.round_no == 2
    and undone2.challenge.score == 90
    and undone2.challenge.tries == 2
    and recovered.challenge.score == 240
    and Str.starts_with(update(won, 1, "undo").last_msg, "ERROR:")
    and update(won, 1, "undo").challenge.phase == 2
    and Str.starts_with(junk.last_msg, "ERROR:")
    and junk.steps == fb.steps
    and junk.show_freebusy == fb.show_freebusy
    and junk.challenge.phase == 0
    and replica_digest(junk, "alice") == replica_digest(fb, "alice")
    and junk2.challenge.round_no == 1
    and junk2.challenge.tries == 3
    and junk2.challenge.hints == 0
    and junk2.steps == m1.steps
    and Str.starts_with(junk2.last_msg, "ERROR:")
}

# Escalating next and a live seed: winning level 1 then next starts
# level 2 (2 lives, doubled awards, grade scaled), winning that then
# next starts level 3 (2 tries); a nonzero seed rotates the options so
# the canonical answer position is wrong, and the seed round-trips in
# the snapshot while seed 0 stays byte-legacy. Restarting preserves
# the calendar setup (replicas, viewer) exactly.
expect {
    answers = ["answer 2", "3", "answer 1", "4", "answer 3", "2"]
    setup = run(granted, ["viewer bob", "play"])
    won1 = run(setup, answers)
    level2 = update(won1, 1, "next")
    won2 = run(level2, answers)
    level3 = update(won2, 1, "next")
    seeded = run(init(1), ["play"])
    seeded_right = update(seeded, 1, "answer 3")
    seeded_wrong = update(seeded, 1, "answer 2")
    won1.challenge.level == 1
    and won1.challenge.score == 1500
    and level2.challenge.level == 2
    and level2.challenge.lives == 2
    and level2.challenge.tries == 3
    and level2.viewer == "bob"
    and replica_digest(level2, "alice") == replica_digest(granted, "alice")
    and won2.challenge.score == 3000
    and Str.contains(won2.last_msg, "grade=S")
    and level3.challenge.level == 3
    and level3.challenge.lives == 2
    and level3.challenge.tries == 2
    and challenge_correct_for(1, 1, 1) == 3
    and challenge_correct_for(0, 1, 1) == 2
    and seeded_right.challenge.round_no == 2
    and seeded_right.challenge.score == 100
    and seeded_wrong.challenge.round_no == 1
    and seeded_wrong.challenge.tries == 2
    and Str.contains(snapshot(init(1)), "\"seed\":1")
    and restore(snapshot(init(1))).seed == 1
    and snapshot(restore(snapshot(seeded_right))) == snapshot(seeded_right)
}

# Forged challenge snapshots outside the reachable envelope restore
# challenge-off (invented score, invented lives for the level, a live
# undo state that could not have been reached); a snapshot at the exact
# reachable ceiling for its level is accepted.
expect {
    base = "\"v\":\"CALS1\",\"current\":\"alice\",\"viewer\":\"alice\",\"from\":740000,\"days\":7,\"show_freebusy\":false,\"steps\":0,\"last_msg\":\"READY\",\"replicas\":[{\"name\":\"alice\",\"seq\":1,\"ops\":[]}]"
    forged_score = restore("{${base},\"challenge\":{\"phase\":2,\"round_no\":6,\"score\":99999,\"lives\":3,\"tries\":3,\"hints\":0,\"streak\":6,\"has_prev\":false,\"level\":1}}")
    forged_lives = restore("{${base},\"challenge\":{\"phase\":1,\"round_no\":1,\"score\":0,\"lives\":3,\"tries\":3,\"hints\":0,\"streak\":0,\"has_prev\":false,\"level\":4}}")
    forged_prev = restore("{${base},\"challenge\":{\"phase\":1,\"round_no\":2,\"score\":100,\"lives\":3,\"tries\":3,\"hints\":0,\"streak\":1,\"prev_phase\":1,\"prev_round_no\":1,\"prev_score\":999,\"prev_lives\":3,\"prev_tries\":3,\"prev_hints\":0,\"prev_streak\":0,\"has_prev\":true,\"level\":1}}")
    ceiling = restore("{${base},\"challenge\":{\"phase\":2,\"round_no\":6,\"score\":3000,\"lives\":2,\"tries\":3,\"hints\":0,\"streak\":6,\"has_prev\":false,\"level\":2}}")
    forged_score.challenge.phase == 0
    and forged_lives.challenge.phase == 0
    and forged_prev.challenge.phase == 0
    and ceiling.challenge.phase == 2
    and ceiling.challenge.level == 2
    and ceiling.challenge.score == 3000
}

# The browser supplies epoch milliseconds, beyond the twelve-digit reader.
expect restore(snapshot(init(1766560007919))).seed == 1766560007919

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("cal-shared", "event", id)

expect {
    u = canonical_item_uri("e-1")
    u == "id.cal-shared/v1:event:e-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

cal_shared_transclude_refs : Model -> List(Str)
cal_shared_transclude_refs = |model|
    List.fold(window_view(model, model.viewer), [], |acc, seen| {
        match Transclude.parse_directives(seen.entry.title) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect Str.contains(records(init(0)), "\"transclude_refs\":")

## Named zones are converted to the same UTC operation log, including
## both repeated-hour instants, while preserving edit authorization.
expect {
    a = run(init(0), ["add-ixdtf first 2026-11-01T01:30:00-04:00[America/New_York] 30 First", "add-ixdtf second 2026-11-01T01:30:00-05:00[America/New_York] 30 Second", "grant bob edit", "as bob", "sync alice bob", "move-ixdtf second 2026-11-02T09:15:00+05:45[Asia/Kathmandu] 45", "syncall"])
    b = run(init(0), ["add first 2026-11-01 05:30 30 First", "add second 2026-11-01 06:30 30 Second", "grant bob edit", "as bob", "sync alice bob", "move second 2026-11-02 03:30 45", "syncall"])
    snapshot(a) == snapshot(b) and snapshot(restore(snapshot(a))) == snapshot(a)
}

# Runtime rules receipt is additive, not provenance for old saved events.
expect {
    m = init(0)
    r = records(m)
    Str.contains(r, "\"tzdb_version\":\"2025b\"")
    and Str.contains(r, "\"tzdb_profile\":\"pinned-current-rule-subset\"")
    and records(restore(snapshot(m))) == r
}


# Forward-incompatible saves are opaque, not empty mutable calendars.
expect {
    future = "{\"v\":\"CALS5\",\"replicas\":[],\"future\":\"PRIVATE FUTURE CONTENT\"}"
    restored = restore(future)
    snapshot(restored) == future
    and snapshot(update(restored, 1, "add ev1 2026-12-01 09:00 30 New")) == future
    and restored.last_msg == "ERROR: unsupported shared calendar version, original retained read-only"
    and !Str.contains(view(restored), "PRIVATE FUTURE CONTENT")
    and !Str.contains(records(restored), "PRIVATE FUTURE CONTENT")
    and !Str.contains(stdio_view(restored), "PRIVATE FUTURE CONTENT")
    and wants(restored) == "{}"
}

expect {
    original = run(init(0), ["add ev1 2026-12-01 09:00 30 PRIVATE TITLE"])
    future = author(original, { ..blank_op, uid: "ev1", kind: "future-repeat", text: "PRIVATE FUTURE OP" })
    raw = snapshot(future)
    restored = restore(raw)
    snapshot(restored) == raw
    and snapshot(update(restored, 1, "delete ev1")) == raw
    and restored.last_msg == "ERROR: unsupported shared calendar operation, original retained read-only"
    and !Str.contains(view(restored), "PRIVATE TITLE")
    and !Str.contains(records(restored), "PRIVATE FUTURE OP")
    and !Str.contains(stdio_view(restored), "PRIVATE TITLE")
    and snapshot(restore(snapshot(original))) == snapshot(original)
}


# One atomic time/series head, not independent creates.
expect {
    legacy = run(init(0), ["add series 2026-12-10 09:00 30 Master", "range 2026-12-09 7"])
    m = update(legacy, 1, "repeat series daily 3")
    start = day_number(2026, 12, 10) * minutes_per_day + 9 * 60
    off = update(m, 1, "repeat series off")
    List.len(creates(current_ops(m))) == 1
    and List.map(window_view(m, "alice"), |seen| seen.entry.start) == [start, start + minutes_per_day, start + 2 * minutes_per_day]
    and Str.contains(snapshot(legacy), "\"v\":\"CALS1\"")
    and Str.contains(snapshot(m), "\"v\":\"CALS2\"")
    and snapshot(restore(snapshot(m))) == snapshot(m)
    and records(restore(snapshot(m))) == records(m)
    and List.len(window_view(off, "alice")) == 1
    and Str.contains(snapshot(off), "\"v\":\"CALS2\"")
    and snapshot(update(m, 1, "repeat series daily 367")) == snapshot({ ..m, last_msg: "ERROR: invalid_series_range" })
}

# Concurrent whole-series move and rule edit share the time MVR. The
# winner is a complete valid head and resolution supersedes both.
expect {
    base = run(init(0), ["add series 2026-12-10 09:00 30 Master", "repeat series daily 3", "grant bob edit", "as bob", "sync alice bob"])
    bob = update(base, 1, "move series 2026-12-11 10:00 45")
    both = run(bob, ["as alice", "repeat series weekly 2", "syncall", "range 2026-12-09 20"])
    resolved = update(both, 1, "repeat series daily 2")
    conflict_report(current_ops(both), "alice") == "CONFLICTS series:time"
    and conflict_report(current_ops(both), "bob") == "CONFLICTS series:time"
    and conflict_report(current_ops(both), "carol") == "CONFLICTS none"
    and replica_digest(both, "alice") == replica_digest(both, "bob")
    and List.len(window_view(both, "alice")) == 3
    and List.all(window_view(both, "alice"), |seen| seen.entry.duration == 45)
    and conflict_report(current_ops(resolved), "alice") == "CONFLICTS none"
    and List.len(window_view(resolved, "alice")) == 2
    and snapshot(restore(snapshot(resolved))) == snapshot(resolved)
}

# Free/busy uses full overlapping instances clipped to the viewport,
# without exposing the series title or UID to a viewer with busy access.
expect {
    m = run(init(0), ["add private-series 2026-12-09 23:30 120 Private Title", "repeat private-series daily 2", "grant bob freebusy", "range 2026-12-10 1", "viewer bob"])
    text = freebusy_ics(m, "bob")
    spans = busy_spans(m, "bob")
    List.len(spans) == 2
    and Str.contains(text, "FREEBUSY:20261210T000000Z/20261210T013000Z")
    and Str.contains(text, "FREEBUSY:20261210T233000Z/20261211T000000Z")
    and !Str.contains(view(m), "Private Title")
    and !Str.contains(records(m), "private-series")
    and !Str.contains(stdio_view(m), "Private Title")
    and List.is_empty(window_view(m, "carol"))
}

# A future malformed or unmarked series opcode cannot silently vanish.
expect {
    m = run(init(0), ["add series 2026-12-10 09:00 30 Master"])
    bad = author(m, { ..blank_op, kind: "series-time", uid: "series", start: 100, duration: 30, level: 367, text: "1" })
    raw = snapshot(bad)
    restored = restore(raw)
    snapshot(restored) == raw
    and restored.last_msg == "ERROR: unsupported shared calendar operation, original retained read-only"
    and snapshot(update(restored, 1, "delete series")) == raw
}


expect {
    base = run(init(0), ["add series 2026-12-10 09:00 30 Master", "repeat series daily 3", "grant bob edit", "as bob", "sync alice bob", "move series 2026-12-11 10:00 45", "syncall", "as alice", "grant bob none", "syncall", "range 2026-12-09 7"])
    start = day_number(2026, 12, 10) * minutes_per_day + 9 * 60
    and_starts = List.map(window_view(base, "alice"), |seen| seen.entry.start)
    refused = run(base, ["as bob", "repeat series weekly 2"])
    and_starts == [start, start + minutes_per_day, start + 2 * minutes_per_day]
    and List.all(window_view(base, "alice"), |seen| seen.entry.duration == 30)
    and List.is_empty(window_view(base, "bob"))
    and refused.last_msg == "ERROR: not_permitted series"
}

expect {
    last = run(init(0), ["add last 9999-12-31 23:00 30 Last"])
    invalid = update(last, 1, "repeat last daily 2")
    series = run(init(0), ["add series 2026-12-10 09:00 30 Master", "repeat series daily 2"])
    invalid_move = update(series, 1, "move series 9999-12-31 23:00 30")
    invalid.last_msg == "ERROR: invalid_series_range"
    and replica_digest(invalid, "alice") == replica_digest(last, "alice")
    and invalid_move.last_msg == "ERROR: invalid_series_range"
    and replica_digest(invalid_move, "alice") == replica_digest(series, "alice")
}

# Detached edits retain original recurrence IDs even when actual starts
# collide. Clearing an override restores the original, not a new create.
expect {
    base = run(init(0), ["add series 2026-12-10 09:00 30 Master", "repeat series daily 3", "range 2026-12-09 7"])
    moved = run(base, ["cancel-instance series 2026-12-10 09:00", "move-instance series 2026-12-11 09:00 2026-12-12 09:00 45"])
    first = day_number(2026, 12, 10) * minutes_per_day + 9 * 60
    ids = List.map(window_view(moved, "alice"), |seen| seen.entry.recurrence_id)
    restored = restore(snapshot(moved))
    clear = update(restored, 1, "clear-instance series 2026-12-10 09:00")
    ids == [first + minutes_per_day, first + 2 * minutes_per_day]
    and List.map(window_view(moved, "alice"), |seen| seen.entry.start) == [first + 2 * minutes_per_day, first + 2 * minutes_per_day]
    and List.map(window_view(moved, "alice"), |seen| seen.entry.duration) == [45,30]
    and List.len(window_view(clear, "alice")) == 3
    and List.len(creates(current_ops(clear))) == 1
    and Str.contains(snapshot(base), "\"v\":\"CALS2\"")
    and Str.contains(snapshot(moved), "\"v\":\"CALS3\"")
    and snapshot(restored) == snapshot(moved)
    and records(restored) == records(moved)
    and update(moved, 1, "cancel-instance series 2026-12-11 09:15").last_msg == "ERROR: unknown_original_instance"
}

# Both writers can change the same original on the same time head;
# clearing after sync supersedes both. Master move does not rebase.
expect {
    base = run(init(0), ["add series 2026-12-10 09:00 30 Master", "repeat series daily 3", "grant bob edit","as bob","sync alice bob"])
    bob = update(base, 1, "move-instance series 2026-12-10 09:00 2026-12-14 10:00 45")
    both = run(bob, ["as alice","cancel-instance series 2026-12-10 09:00","syncall","range 2026-12-09 14"])
    cleared = update(both, 1, "clear-instance series 2026-12-10 09:00")
    moved = update(both, 1, "move series 2026-12-20 09:00 30")
    window = update(moved, 1, "range 2026-12-20 7")
    conflict_report(current_ops(both), "alice") == "CONFLICTS series:instance"
    and conflict_report(current_ops(both), "bob") == "CONFLICTS series:instance"
    and conflict_report(current_ops(both), "carol") == "CONFLICTS none"
    and conflict_report(current_ops(cleared), "alice") == "CONFLICTS none"
    and List.len(window_view(cleared, "alice")) == 3
    and conflict_report(current_ops(window), "alice") == "CONFLICTS series:dormant-instance"
    and List.len(window_view(window, "alice")) == 3
    and replica_digest(both, "alice") == replica_digest(both, "bob")
}

expect {
    base = run(init(0), ["add private-series 2026-12-10 09:00 30 Private Title", "repeat private-series daily 2", "grant bob edit", "as bob", "sync alice bob", "cancel-instance private-series 2026-12-10 09:00", "syncall","as alice","grant bob freebusy","syncall","range 2026-12-10 2","viewer bob"])
    List.len(window_view(base, "bob")) == 2
    and !Str.contains(view(base), "Private Title")
    and !Str.contains(records(base), "private-series")
    and conflict_report(current_ops(base), "bob") == "CONFLICTS none"
    and update(run(base, ["as bob"]), 1, "cancel-instance private-series 2026-12-10 09:00").last_msg == "ERROR: not_permitted private-series"
}

# A detached operation without the schema marker or with a malformed
# target reference must preserve the exact input as read-only.
expect {
    base = run(init(0), ["add series 2026-12-10 09:00 30 Master", "repeat series daily 2", "cancel-instance series 2026-12-10 09:00"])
    raw = snapshot(base)
    unmarked = Str.join_with(Str.split_on(raw, "\"CALS3\""), "\"CALS2\"")
    frozen = restore(unmarked)
    broken = author(base, { ..blank_op, kind: "exception-cancel", uid: "series", text: "not-a-head", level: day_number(2026, 12, 10) * minutes_per_day + 9 * 60 })
    malformed = snapshot(broken)
    retained = restore(malformed)
    snapshot(frozen) == unmarked
    and frozen.last_msg == "ERROR: unsupported shared calendar operation, original retained read-only"
    and snapshot(update(frozen, 1, "delete series")) == unmarked
    and snapshot(retained) == malformed
    and retained.last_msg == "ERROR: unsupported shared calendar operation, original retained read-only"
    and snapshot(update(retained, 1, "delete series")) == malformed
}


# Count distinct original identities across current and dormant head groups;
# freebusy viewers see neither counts nor the existence of detached history.
expect {
    base = run(init(0), ["add series 2026-12-10 09:00 30 Master", "repeat series daily 3", "grant bob edit", "grant carol freebusy", "as bob", "sync alice bob"])
    bob = update(base, 1, "move-instance series 2026-12-10 09:00 2026-12-14 10:00 45")
    both = run(bob, ["as alice", "cancel-instance series 2026-12-10 09:00", "cancel-instance series 2026-12-11 09:00", "syncall"])
    moved = update(both, 1, "move series 2026-12-20 09:00 30")
    busy = update(moved, 1, "viewer carol")
    cleared = update(both, 1, "clear-instance series 2026-12-10 09:00")
    viewer_exception_counts(current_ops(both), "alice") == { conflicting: 1, dormant: 0, has_history: Bool.True }
    and viewer_exception_counts(current_ops(both), "bob") == { conflicting: 1, dormant: 0, has_history: Bool.True }
    and viewer_exception_counts(current_ops(cleared), "alice") == { conflicting: 0, dormant: 0, has_history: Bool.True }
    and viewer_exception_counts(current_ops(moved), "alice") == { conflicting: 0, dormant: 2, has_history: Bool.True }
    and Str.contains(records(moved), "\"dormant_instances\":2")
    and Str.contains(view(moved), "Detached instances: conflicts=0 dormant=2")
    and Str.contains(stdio_view(moved), "Detached instances: conflicts=0 dormant=2")
    and !Str.contains(records(busy), "dormant_instances")
    and !Str.contains(records(busy), "instance_conflicts")
    and !Str.contains(view(busy), "Detached instances:")
    and !Str.contains(stdio_view(busy), "Detached instances:")
    and !Str.contains(records(base), "dormant_instances")
}


# Native named-wall time head retains UTC original IDs and pinned rules.
expect {
    base = run(init(0), ["add wall 2026-03-07 07:30 30 Appointment", "repeat-wall wall America/New_York daily 3", "range 2026-03-07 7"])
    cold = restore(snapshot(base))
    rows = window_view(cold, "alice")
    expected = [day_number(2026,3,7) * 1440 + 450, day_number(2026,3,9) * 1440 + 390, day_number(2026,3,10) * 1440 + 390]
    moved = update(cold, 1, "move-instance wall 2026-03-09 06:30 2026-03-08 12:00 45")
    off = update(moved, 1, "repeat wall off")
    Str.contains(snapshot(base), "\"v\":\"CALS4\"") and snapshot(cold) == snapshot(base)
        and List.map(rows, |r| r.entry.recurrence_id) == expected
        and Str.contains(view(base), "America/New_York")
        and List.len(window_view(moved, "alice")) == 3
        and List.any(window_view(moved, "alice"), |r| r.entry.recurrence_id == (List.get(expected, 1) ?? 0) and r.entry.start == day_number(2026,3,8) * 1440 + 720)
        and List.len(window_view(off, "alice")) == 1
        and Str.contains(snapshot(off), "\"v\":\"CALS4\"")
}

expect {
    base = run(init(0), ["add fold 2026-11-01 06:30 30 SecondFold", "range 2026-11-01 3"])
    rejected = update(base, 1, "repeat-wall fold America/New_York daily 2")
    badzone = update(base, 1, "repeat-wall fold Not/AZone daily 2")
    List.len(current_ops(rejected)) == List.len(current_ops(base))
        and rejected.last_msg == "ERROR: invalid_wall_series" and badzone.last_msg == "ERROR: invalid_wall_series"
}


# A named rule is atomic with its time head under concurrent edits.
# Revocation withdraws the other writer's head and freebusy viewers
# never see the zone, title, conflict or dormant exception counts.
expect {
    base = run(init(0), ["add wall 2026-03-07 07:30 30 Private Wall", "repeat-wall wall America/New_York daily 3", "grant bob edit", "grant carol freebusy", "as bob", "sync alice bob"])
    bob = update(base, 1, "move wall 2026-03-09 06:30 45")
    both = run(bob, ["as alice", "repeat-wall wall America/Chicago daily 2", "syncall", "range 2026-03-07 7"])
    e = List.get(entries(current_ops(both)), 0)
    busy = update(both, 1, "viewer carol")
    revoked = run(both, ["grant bob none", "syncall"])
    refused = run(revoked, ["as bob", "repeat-wall wall America/New_York daily 3"])
    match e {
        Err(_) => Bool.False
        Ok(entry) =>
            entry.time_conflict
            and (if entry.wall_zone == "America/Chicago" { entry.occurrence_count == 2 and entry.duration == 30 }
                else { entry.wall_zone == "America/New_York" and entry.occurrence_count == 3 and entry.duration == 45 })
            and !Str.contains(view(busy), "Private Wall")
            and !Str.contains(view(busy), "America/")
            and !Str.contains(view(busy), "conflict=time")
            and !Str.contains(records(busy), "dormant_instances")
            and List.all(entries(current_ops(revoked)), |r| r.wall_zone == "America/Chicago" and !r.time_conflict)
            and refused.last_msg == "ERROR: not_permitted wall"
    }
}

expect {
    base = run(init(0), ["add wall 2026-03-07 07:30 30 Appointment", "repeat-wall wall America/New_York daily 3"])
    snap = snapshot(base)
    unmarked = Str.join_with(Str.split_on(snap, "\"CALS4\""), "\"CALS3\"")
    unknown_pin = Str.join_with(Str.split_on(snap, "|2025b"), "|2031a")
    unknown_zone = Str.join_with(Str.split_on(snap, "|America/New_York|"), "|Unknown/Zone|")
    empty_wall = "{\"v\":\"CALS4\",\"replicas\":[],\"future\":\"PRIVATE FUTURE CONTENT\"}"
    List.all([unmarked, unknown_pin, unknown_zone, empty_wall], |raw| {
        recovered = restore(raw)
        snapshot(recovered) == raw
            and recovered.last_msg == "ERROR: unsupported shared calendar operation, original retained read-only"
            and snapshot(update(recovered, 1, "delete wall")) == raw
            and !Str.contains(view(recovered), "PRIVATE FUTURE CONTENT")
    })
}
