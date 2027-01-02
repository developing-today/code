import Rescue
import Surf
import lib.Ui
import lib.Line
import lib.RocJson
import shared.Portions
import primitives.Cohort

App := {}.{
    State : Play

    program : {
        init : U64 -> Play,
        update : Play, U64, Str -> Play,
        view : Play -> Str,
        layout : Play, U64, U64 -> Str,
        records : Play -> Str,
        wants : Play -> Str,
        snapshot : Play -> Str,
        restore : Str -> Play,
    }
    program = {
        init: begin, update: command, view: |st| screen(st, 80, 24),
        layout: screen, records: details, wants: |_st| "{}",
        snapshot: checkpoint, restore: reopen,
    }

    stdio_program : {
        init : U64 -> Play,
        update : Play, Str -> Play,
        view : Play -> Str,
    }
    stdio_program = {
        init: begin,
        update: |st, line| command(st, 1, line),
        view: |st| match st {
            Free(v) => stdio_view(v)
            Mission(v) => Line.format_lines(Rescue.lines(v))
            Arcade(v) => Line.format_lines(Surf.lines(v))
        },
    }
}

Play : [Free(Model), Mission(Rescue.State), Arcade(Surf.State)]

begin : U64 -> Play
begin = |seed| Free(init(seed))

## Canonicalise capitalised, bracketed and button-label forms of the
## known words. Anything else passes through unchanged and is then
## rejected whole by the mode, so an unknown word can never fire a
## destructive command by accident.
word : Str -> Str
word = |text|
    if text == "rescue" or text == "Rescue" or text == "RESCUE"
        or text == "[rescue]" or text == "[Rescue]" or text == "Last Rescue" { "rescue" }
    else if text == "ocean" or text == "Ocean" or text == "OCEAN"
        or text == "[ocean]" or text == "[Ocean]" or text == "Free sail"
        or text == "free sail" or text == "Free Sail" { "ocean" }
    else if text == "surf" or text == "Surf" or text == "SURF" { "surf" }
    else if text == "sail" or text == "Sail" or text == "SAIL" { "sail" }
    else if text == "reset" or text == "Reset" or text == "RESET"
        or text == "[reset]" or text == "[Reset]" or text == "New voyage"
        or text == "new voyage" or text == "restart" or text == "Restart" { "reset" }
    else if text == "help" or text == "Help" or text == "HELP" or text == "[help]"
        or text == "usage" or text == "Usage" or text == "USAGE" { "help" }
    else if text == "go" or text == "Go" or text == "GO" or text == "[go]"
        or text == "[Go]" or text == "auto" or text == "Auto" or text == "AUTO"
        or text == "Sail to light" { "go" }
    else if text == "north" or text == "North" or text == "NORTH" or text == "up"
        or text == "Up" or text == "UP" or text == "^" or text == "[w]" { "w" }
    else if text == "east" or text == "East" or text == "EAST" or text == "right"
        or text == "Right" or text == "RIGHT" or text == ">" or text == "[d]" { "d" }
    else if text == "south" or text == "South" or text == "SOUTH" or text == "down"
        or text == "Down" or text == "DOWN" or text == "v" or text == "[s]" { "s" }
    else if text == "west" or text == "West" or text == "WEST" or text == "left"
        or text == "Left" or text == "LEFT" or text == "<" or text == "[a]" { "a" }
    else { text }

## Feedback for a rejected mode switch, in the current mode's voice.
reject : Play -> Play
reject = |m| match m {
    Free(v) => Free({ ..v, ok: Bool.False, show_help: Bool.False })
    Mission(v) => Mission(Rescue.step(v, "?"))
    Arcade(v) => Arcade(Surf.step(v, "?"))
}

command : Play, U64, Str -> Play
command = |m, pid, text| {
    fields = Str.split_on(text, " ")
    head = word(arg(fields, 0))
    whole = word(text)
    if head == "surf" and List.len(fields) == 3 {
        level = number(fields, 1)
        seed = number(fields, 2)
        if level < 3 and seed < 6 { Arcade(Surf.new(level, seed)) } else { reject(m) }
    } else if whole == "rescue" or (head == "rescue" and List.len(fields) == 1) {
        # Restarting a rescue keeps its chart; from elsewhere, chart 0.
        match m {
            Mission(v) => Mission(Rescue.step(v, "restart"))
            _ => Mission(Rescue.new(0))
        }
    } else if head == "rescue" and List.len(fields) == 2 {
        seed = number(fields, 1)
        if seed < 6 { Mission(Rescue.new(seed)) } else { reject(m) }
    } else if whole == "ocean" or (head == "ocean" and List.len(fields) == 1) { begin(0) }
    else if Cohort.is_endless_cmd(text) {
        match m {
            Free(v) => Free(v)
            _ => begin(0)
        }
    } else {
        match m {
            Free(v) => Free(update(v, pid, text))
            Mission(v) => Mission(Rescue.step(v, text))
            Arcade(v) => Arcade(Surf.step(v, text))
        }
    }
}

details : Play -> Str
details = |m| match m {
    Free(v) => Cohort.inject_endless_json(records(v), Bool.True, v.visits + 1)
    Mission(v) => Rescue.records(v)
    Arcade(v) => Surf.records(v)
}

checkpoint : Play -> Str
checkpoint = |m| match m {
    Free(v) => snapshot(v)
    Mission(v) => with_note(Rescue.snapshot(v), v.note)
    Arcade(v) => with_note(Surf.snapshot(v), v.note)
}

## A mission's or a run's note line rides along after the snapshot body, so
## a world host that restores the snapshot publishes the same records
## (#32066). Older snapshots without it restore as before.
with_note : Str, Str -> Str
with_note = |body, note| if note == "" { body } else { "${body}\n${note}" }

reopen : Str -> Play
reopen = |s| {
    parts = Str.split_on(s, "\n")
    body = List.first(parts) ?? s
    note = Str.join_with(List.drop_first(parts, 1), "\n")
    plain = reopen_body(body)
    kept = match plain {
        Mission(v) => Mission({ ..v, note })
        Arcade(v) => Arcade({ ..v, note })
        Free(v) => Free(v)
    }
    # A refused snapshot restores the fresh game as it is.
    if note != "" and checkpoint(kept) == s { kept } else { plain }
}

reopen_body : Str -> Play
reopen_body = |s| if Str.starts_with(s, "WR1 ") { Arcade(Surf.restore(s)) }
    else if Str.starts_with(s, "LR1 ") { Mission(Rescue.restore(s)) } else { Free(restore(s)) }

screen : Play, U64, U64 -> Str
screen = |m, w, h| match m {
    Free(v) => layout(v, w, h)
    Arcade(v) => {
        body = List.map(Surf.lines(v), |line| Ui.text(line))
        root = Ui.document([Ui.page("Wake Rush", body)])
        # Verbatim state-aware actions: only commands live in this
        # state, matching the Buttons row in Surf.lines.
        actions = if v.hull == 0 or v.clock == 0 or v.safe == 3 {
            if v.safe == 3 and v.stage < 3 and v.hull > 0 and v.clock > 0 {
                [
                    Ui.action("turbo", "turbo", "Upgrade turbo"),
                    Ui.action("armor", "armor", "Upgrade hull"),
                    Ui.action("magnet", "magnet", "Upgrade magnet"),
                    Ui.action("restart", "restart", "Restart"),
                    Ui.action("free", "ocean", "Free sail"),
                ]
            } else {
                [
                    Ui.action("again", "again", "Next lap"),
                    Ui.action("restart", "restart", "Restart"),
                    Ui.action("free", "ocean", "Free sail"),
                ]
            }
        } else {
            [
                Ui.action("dash", "dash", "Dash"),
                Ui.action("restart", "restart", "Restart"),
                Ui.action("free", "ocean", "Free sail"),
            ]
        }
        Ui.render_json(Ui.doc("Wake Rush", root, actions))
    }
    Mission(v) => {
        name = "Last Rescue"
        body = List.map(Rescue.lines(v), |line| Ui.text(line))
        root = Ui.document([Ui.page(name, body)])
        actions = if v.status == "upgrade" {
            [
                Ui.action("fuel", "tank", "Upgrade fuel"),
                Ui.action("repair", "armor", "Upgrade hull"),
                Ui.action("boost", "jets", "Upgrade jets"),
                Ui.action("restart", "rescue", "Restart rescue"),
                Ui.action("free", "ocean", "Free sail"),
            ]
        } else if v.status == "playing" {
            [
                Ui.action("north", "w", "North"),
                Ui.action("west", "a", "West"),
                Ui.action("south", "s", "South"),
                Ui.action("east", "d", "East"),
                Ui.action("wait", ".", "Wait"),
                Ui.action("leap-n", "W", "Jump north"),
                Ui.action("leap-w", "A", "Jump west"),
                Ui.action("leap-s", "S", "Jump south"),
                Ui.action("leap-e", "D", "Jump east"),
                Ui.action("restart", "rescue", "Restart rescue"),
                Ui.action("free", "ocean", "Free sail"),
            ]
        } else {
            [
                Ui.action("restart", "rescue", "Restart rescue"),
                Ui.action("free", "ocean", "Free sail"),
            ]
        }
        Ui.render_json(Ui.doc(name, root, actions))
    }
}

expect {
    race = command(command(begin(0), 1, "surf 1 2"), 1, "tick")
    Str.starts_with(checkpoint(race), "WR1 1 2 0 1 0 349 ") and details(reopen(checkpoint(race))) == details(race)
}

expect {
    run = command(command(command(begin(0), 1, "rescue 0"), 1, "a"), 1, "A")
    (List.first(Str.split_on(checkpoint(run), "\n")) ?? "") == "LR1 0 a A" and details(reopen(checkpoint(run))) == details(run)
    and Str.contains(screen(run, 80, 24), "Last Rescue")
    and checkpoint(command(run, 1, "ocean")) == snapshot(init(0))
}


wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    body = List.concat([Ui.heading(1, title)], List.map(lines(model), |line| Ui.text(line)))
    root = Ui.document([Ui.page(title, body)])
    Ui.render_json(Ui.doc(title, root, [
        Ui.action("north", "w", "North"),
        Ui.action("west", "a", "West"),
        Ui.action("south", "s", "South"),
        Ui.action("east", "d", "East"),
        Ui.action("go", "go", "Sail to light"),
        Ui.action("reset", "reset", "New voyage"),
        Ui.action("rescue", "rescue", "Last Rescue"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_lines(List.concat([title], lines(model)))

title = "Aurora Reach"

## All positions, including the three most recent ports, are bounded.
## The simulation knows nothing about clocks, relays or remote players.
Model : {
    x : U64, y : U64, h : U64, tx : U64, ty : U64,
    visits : U64, score : U64, steps : U64, par : U64, streak : U64,
    last : U64, second : U64, third : U64, aids : U64, ok : Bool, show_help : Bool,
    difficulty : Str,
}

init : U64 -> Model
init = |_seed| {
    x: 4, y: 8, h: 1, tx: 8, ty: 8,
    visits: 0, score: 0, steps: 0, par: 4, streak: 0,
    last: 0, second: 0, third: 0, aids: 0, ok: Bool.True, show_help: Bool.False,
    difficulty: "normal",
}

sector : U64, U64 -> U64
sector = |x, y| (y / 64) * 64 + x / 64

bit : U64, U64 -> U64
bit = |x, y|
    if x % 16 == 8 and y % 16 == 8 { (y % 64) / 16 * 4 + (x % 64) / 16 }
    else { 16 }

axis_distance : U64, U64 -> U64
axis_distance = |a, b| {
    forward = (4096 + b - a) % 4096
    if forward <= 2048 { forward } else { 4096 - forward }
}

distance : Model -> U64
distance = |m| axis_distance(m.x, m.tx) + axis_distance(m.y, m.ty)

## A small ring of ports. Zero is reserved for an empty slot.
port : U64, U64 -> U64
port = |x, y| sector(x, y) * 16 + bit(x, y) + 1

port_text : U64 -> Str
port_text = |p|
    if p == 0 { "-" }
    else { "${((p - 1) / 16).to_str()}.${((p - 1) % 16 + 1).to_str()}" }

## Follow a different current every eight deliveries. The first crossing
## after the tutorial runs due east. A long leg skips one lighthouse.
arrival : Model -> Model
arrival = |m| {
    # An assisted leg (any go step) forfeits the chain bonus: go is
    # a capped hint, never a free perfect-chain solver.
    chain = if m.steps > m.par or m.aids > 0 { 0 } else if m.streak < 4 { m.streak + 1 } else { 4 }
    visits = if m.visits < 1000000000 { m.visits + 1 } else { m.visits }
    prize = 100 + chain * 25 + (if visits % 8 == 0 { 100 } else { 0 })
    next_score = m.score + prize
    # Rotate the compass on each circuit, with occasional diagonal legs.
    direction = (m.visits * 3 + m.visits / 8 + m.visits / 3) % 8
    stride = if visits % 5 == 0 { 32 } else { 16 }
    dx = if direction == 7 or direction < 2 { stride }
        else if direction > 2 and direction < 6 { 4096 - stride } else { 0 }
    dy = if direction > 0 and direction < 4 { stride }
        else if direction > 4 { 4096 - stride } else { 0 }
    next = {
        ..m, tx: (m.x + dx) % 4096, ty: (m.y + dy) % 4096,
        visits: visits, steps: 0, streak: chain, aids: 0,
        score: if next_score > 300000000000 { 300000000000 } else { next_score },
        last: port(m.x, m.y), second: m.last, third: m.second,
    }
    { ..next, par: distance(next) }
}

advance : Model, U64 -> Model
advance = |m, h| {
    dx = if h == 1 { 1 } else if h == 3 { 4095 } else { 0 }
    dy = if h == 2 { 1 } else if h == 0 { 4095 } else { 0 }
    next = {
        ..m, x: (m.x + dx) % 4096, y: (m.y + dy) % 4096, h: h,
        steps: if m.steps < 1000000000 { m.steps + 1 } else { m.steps }, ok: Bool.True, show_help: Bool.False,
    }
    if distance(next) == 0 { arrival(next) } else { next }
}

## Relocation starts a fresh leg of at least 16 cells, a full normal
## crossing, so travelling next to a light cannot farm short legs.
## It never calls arrival, even when landing directly on the old goal.
relocate : Model, U64, U64 -> Model
relocate = |m, x, y| {
    target = {
        ..m, x: x, y: y, tx: (x / 16) * 16 + 8, ty: (y / 16) * 16 + 8,
        steps: 0, streak: 0, aids: 0, ok: Bool.True, show_help: Bool.False,
    }
    next = push(target)
    { ..next, par: distance(next) }
}

push : Model -> Model
push = |m| if distance(m) < 16 { push({ ..m, tx: (m.tx + 16) % 4096 }) } else { m }

arg : List(Str), U64 -> Str
arg = |words, i| List.get(words, i) ?? ""

help_text : Str
help_text = "COMMANDS: w a s d / north south east west / up down left right | go (max 4 aid steps per leg, assisted leg earns no chain bonus) | sail <x> <y> | reset | rescue [seed] | surf <level> <seed> | ocean | help (capitals and [brackets] ok)"

# One step on the shortest wrapped course to the light, longer axis
# first. Capped at 4 aid steps per leg (a hint, not a solver for a
# 16-to-64-cell leg) and any aid forfeits the chain bonus on arrival.
# The aid count is in the snapshot, so restore cannot refill it.
# A spent aid is a loud zero-change ERROR.
go : Model -> Model
go = |m| {
    ew = axis_distance(m.x, m.tx)
    ns = axis_distance(m.y, m.ty)
    if m.aids >= 4 { { ..m, ok: Bool.False, show_help: Bool.False } }
    else if ew >= ns and ew > 0 {
        advance({ ..m, aids: m.aids + 1 }, if (m.x + ew) % 4096 == m.tx { 1 } else { 3 })
    } else if ns > 0 {
        advance({ ..m, aids: m.aids + 1 }, if (m.y + ns) % 4096 == m.ty { 2 } else { 0 })
    } else { m }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, text| {
    cmd = word(text)
    if cmd == "reset" { init(0) }
    else if cmd == "help" { { ..m, ok: Bool.True, show_help: Bool.True } }
    else if cmd == "tack" { tack_maneuver(m) }
    else if cmd == "go" { go(m) }
    else if cmd == "w" or text == "W" { advance(m, 0) }
    else if cmd == "d" or text == "D" { advance(m, 1) }
    else if cmd == "s" or text == "S" { advance(m, 2) }
    else if cmd == "a" or text == "A" { advance(m, 3) }
    else if Str.count_utf8_bytes(text) > 24 { { ..m, ok: Bool.False, show_help: Bool.False } }
    else {
        words = Str.split_on(text, " ")
        x = Portions.amount(arg(words, 1), 0)
        y = Portions.amount(arg(words, 2), 0)
        if List.len(words) == 3 and word(arg(words, 0)) == "sail" and x < 4096 and y < 4096 {
            relocate(m, x, y)
        } else { { ..m, ok: Bool.False, show_help: Bool.False } }
    }
}

heading : U64 -> Str
heading = |h| if h == 0 { "N" } else if h == 1 { "E" } else if h == 2 { "S" } else { "W" }

cue : U64, U64, Str, Str -> Str
cue = |a, b, positive, negative| {
    n = axis_distance(a, b)
    if n == 0 { "" }
    else {
        dir = if (a + n) % 4096 == b { positive } else { negative }
        " ${n.to_str()} ${dir}"
    }
}

notice : Model -> Str
notice = |m|
    if m.show_help { help_text }
    else if !m.ok and m.aids >= 4 { "ERROR: go aid spent (4 per leg); sail w a s d yourself. No move made." }
    else if !m.ok { "ERROR: use w a s d, reset, help, or sail X Y with whole coordinates 0 to 4095. No move made." }
    else if m.aids > 0 { "Assisted leg: go aid used, so this delivery earns no chain bonus." }
    else if m.steps + distance(m) > m.par { "Detour! Finish this run for 100 points and start a new chain." }
    else if m.streak == 4 { "Full sail! Keep matching par for a 100 point bonus." }
    else if m.streak > 0 { "Light reached! Match par to build your chain." }
    else { "Sail to the target in as few steps as possible." }

lines : Model -> List(Str)
lines = |m| {
    ew = cue(m.x, m.tx, "east", "west")
    ns = cue(m.y, m.ty, "south", "north")
    [
        "Ship ${m.x.to_str()}, ${m.y.to_str()} ${heading(m.h)}   Sector ${sector(m.x, m.y).to_str()}",
        "Light ${m.tx.to_str()}, ${m.ty.to_str()}   Course${ew}${ns}",
        "Leg ${m.steps.to_str()} steps   Par ${m.par.to_str()}   Chain ${m.streak.to_str()}/4   Go aid ${m.aids.to_str()}/4",
        "Score ${m.score.to_str()}   Lights ${m.visits.to_str()}   Bonus in ${(8 - m.visits % 8).to_str()}",
        "Recent ports   ${port_text(m.last)}   ${port_text(m.second)}   ${port_text(m.third)}",
        notice(m),
        "GOAL: reach the light in par ${m.par.to_str()}   Distance ${distance(m).to_str()}   Grade ${if m.aids > 0 { "C (assisted)" } else if m.streak >= 4 { "S" } else if m.streak >= 2 { "A" } else if m.visits > 0 { "B" } else { "-" }}",
        "Buttons: [w] [a] [s] [d] [go] [reset] [rescue] [help]",
    ]
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_outcome = if m.visits > 0 { "completed" } else { "in_progress" }
    ar_eligible = m.aids == 0
    ar_summary = "Aurora Reach ocean score ${m.score.to_str()} (${m.visits.to_str()} lights)"
    match RocJson.encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("aurora-reach") },
        { key: "ok", value: RocJson.Bool(m.ok) },
        { key: "message", value: RocJson.String(notice(m)) },
        { key: "lines", value: RocJson.from_strings(lines(m)) },
        { key: "x", value: RocJson.Number(m.x.to_str()) },
        { key: "y", value: RocJson.Number(m.y.to_str()) },
        { key: "h", value: RocJson.Number(m.h.to_str()) },
        { key: "tx", value: RocJson.Number(m.tx.to_str()) },
        { key: "ty", value: RocJson.Number(m.ty.to_str()) },
        { key: "visits", value: RocJson.Number(m.visits.to_str()) },
        { key: "score", value: RocJson.Number(m.score.to_str()) },
        { key: "steps", value: RocJson.Number(m.steps.to_str()) },
        { key: "par", value: RocJson.Number(m.par.to_str()) },
        { key: "streak", value: RocJson.Number(m.streak.to_str()) },
        { key: "aids", value: RocJson.Number(m.aids.to_str()) },
        { key: "distance", value: RocJson.Number(distance(m).to_str()) },
        { key: "z", value: RocJson.Number(sector(m.x, m.y).to_str()) },
        { key: "bit", value: RocJson.Number(bit(m.x, m.y).to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("aurora-reach") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("sailor")]) },
                { key: "score", value: RocJson.Number(m.score.to_str()) },
                { key: "outcome", value: RocJson.String(ar_outcome) },
                { key: "leaderboard_eligible", value: RocJson.Bool(ar_eligible) },
                { key: "mode", value: RocJson.String("ocean") },
                { key: "visits", value: RocJson.Number(m.visits.to_str()) },
                { key: "steps", value: RocJson.Number(m.steps.to_str()) },
                { key: "streak", value: RocJson.Number(m.streak.to_str()) },
                { key: "aids", value: RocJson.Number(m.aids.to_str()) },
                { key: "summary", value: RocJson.String(ar_summary) },
            ]),
        },
    ])) {
        Ok(text) => text
        Err(_) => "{}"
    }
}

snapshot : Model -> Str
snapshot = |m| {
    base = "AR1 ${m.x.to_str()} ${m.y.to_str()} ${m.h.to_str()} ${m.tx.to_str()} ${m.ty.to_str()} ${m.visits.to_str()} ${m.score.to_str()} ${m.steps.to_str()} ${m.par.to_str()} ${m.streak.to_str()} ${m.last.to_str()} ${m.second.to_str()} ${m.third.to_str()} ${m.aids.to_str()}"
    if m.difficulty == "normal" { base } else { "${base}|diff:${m.difficulty}" }
}

number : List(Str), U64 -> U64
number = |words, i| match U64.from_str(arg(words, i)) {
    Ok(n) => n
    Err(_) => 999999999999
}

## Reachable pars: the 4-cell tutorial, a relocated leg (16 to 31,
## or a legacy 4 to 19), a straight or diagonal arrival (16 or 32),
## and a long diagonal (64). Reachable scores: each delivery pays
## 100, plus 25 per chain step (chains run 1, 2, 3, 4, 4, ... at
## best, 0 at worst), plus 100 on every eighth delivery.
score_hi_for : Model -> U64
score_hi_for = |m| {
    chain_best = if m.visits < 4 { m.visits * (m.visits + 1) / 2 }
        else { 10 + 4 * (m.visits - 4) }
    tack_steps = if m.par >= 16 { 4 } else if m.steps < 4 { m.steps } else { 4 }
    tack_hi = (m.visits * 4 + tack_steps) * 20
    score_lo = m.visits * 100 + (m.visits / 8) * 100
    score_lo + chain_best * 25 + tack_hi
}

valid : Model -> Bool
valid = |m| {
    # Bounds first: forged counters near U64 max must be rejected,
    # not overflow the score-band arithmetic below.
    if m.x > 4095 or m.y > 4095 or m.h > 3 or m.tx > 4095 or m.ty > 4095 { Bool.False }
    else if m.visits > 1000000000 or m.steps > 1000000000 { Bool.False }
    else if m.aids > 4 or m.aids > m.steps { Bool.False }
    else if m.par != 4 and (m.par < 16 or m.par > 32) and m.par != 64 { Bool.False }
    else if m.streak > 4 or m.streak > m.visits or bit(m.tx, m.ty) == 16 { Bool.False }
    else if m.last > 65536 or m.second > 65536 or m.third > 65536 { Bool.False }
    else {
        score_lo = m.visits * 100 + (m.visits / 8) * 100
        score_hi = score_hi_for(m)
        (m.last == 0) == (m.visits == 0) and (m.second == 0) == (m.visits < 2) and (m.third == 0) == (m.visits < 3)
        and (m.visits < 2 or m.last != m.second) and (m.visits < 3 or m.second != m.third)
        and m.score >= score_lo and m.score <= score_hi
        and distance(m) > 0 and distance(m) + m.steps >= m.par and distance(m) <= m.par + m.steps
    }
}

restore : Str -> Model
restore = |text| {
    (core, diff, diff_ok) = match Str.split_last(text, "|diff:") {
        Ok(parts) => match Cohort.parse_difficulty(parts.after) {
            Ok(d) => if d != "normal" { (parts.before, d, Bool.True) } else { (parts.before, "normal", Bool.False) }
            Err(_) => (parts.before, "normal", Bool.False)
        }
        Err(_) => (text, "normal", Bool.True)
    }
    if !diff_ok or Str.count_utf8_bytes(core) > 128 or !Str.starts_with(core, "AR1 ") { init(0) }
    else {
        fields = Str.split_on(core, " ")
        m = {
            x: number(fields, 1), y: number(fields, 2), h: number(fields, 3),
            tx: number(fields, 4), ty: number(fields, 5), visits: number(fields, 6),
            score: number(fields, 7), steps: number(fields, 8), par: number(fields, 9),
            streak: number(fields, 10), last: number(fields, 11),
            second: number(fields, 12), third: number(fields, 13),
            # Legacy AR1 saves have no aid field; they load with 0.
            aids: if List.len(fields) == 15 { number(fields, 14) } else { 0 },
            ok: Bool.True, show_help: Bool.False,
            difficulty: diff,
        }
        if valid(m) and (snapshot(m) == text
            or (diff == "normal" and List.len(fields) == 14 and snapshot(m) == "${core} 0")) { m } else { init(0) }
    }
}

## Distance oracle. The closest way from 4095 to zero crosses the seam.
expect sector(4095, 4095) == 4095 and bit(4088, 4088) == 15 and bit(4095, 4095) == 16
expect port(8, 8) == 1 and port(4088, 4088) == 65536 and port_text(65536) == "4095.16"
expect axis_distance(0, 4095) == 1 and axis_distance(4095, 0) == 1
expect cue(4094, 1, "east", "west") == " 3 east" and cue(1, 4094, "east", "west") == " 3 west"
expect {
    edge = update(init(0), 1, "sail 0 0")
    corner = update(update(edge, 1, "a"), 1, "w")
    corner.x == 4095 and corner.y == 4095 and corner.h == 0
    and update(update(corner, 1, "s"), 1, "d").x == 0
    and restore(snapshot(corner)) == corner
}

## Four eastward steps, one perfect delivery, then a second.
expect {
    first = List.fold(List.repeat("d", 4), init(0), |m, key| update(m, 1, key))
    next = List.fold(List.repeat("d", 16), first, |m, key| update(m, 1, key))
    first.visits == 1 and first.score == 125 and first.tx == 24 and first.ty == 8
    and next.visits == 2 and next.score == 275 and next.streak == 2 and next.par == 32
    and next.last == 2 and next.second == 1 and restore(snapshot(next)) == next
    and Str.contains(records(first), "aurora-reach") and Str.contains(records(first), "125")
    and Str.contains(view(first), "16 east") and Str.contains(stdio_view(first), "Score 125")
    and layout(first, 360, 800) == view(first) and wants(first) == "{}"
}
expect {
    m = List.fold(["w", "s", "d", "d", "d", "d"], init(0), |acc, key| update(acc, 1, key))
    moved = update(m, 1, "sail 72 72")
    m.streak == 0 and m.score == 100 and moved.score == 100 and moved.visits == 1
    and moved.tx == 88 and moved.ty == 72 and moved.par == 16 and restore(snapshot(moved)) == moved
    and update(moved, 1, "reset") == init(0)
}
expect {
    m = update(init(0), 1, "sail 8 8")
    m.visits == 0 and m.score == 0 and m.tx == 24 and m.ty == 8
}
expect {
    m = relocate(init(0), 4088, 4088)
    next = List.fold(List.repeat("d", 16), m, |acc, key| update(acc, 1, key))
    m.tx == 8 and m.par == 16 and next.x == 8 and next.score == 125 and next.last == 64525
}

## Malformed commands leave the last good save alone.
expect List.all(["sail -1 1", "sail 0 4096", "sail 1.5 2", "sail", "sail 1", "sail 1 2 3", "no", "sail 99999999999999999999999999 0"], |bad| {
    m = update(init(0), 1, bad)
    !m.ok and snapshot(m) == snapshot(init(0))
})
expect List.all(["", "AR1", "AR1 -1", "AR1 1 1 2 7 8 0 0 4 4 0 0 0 0", "AR1 8 7 4 8 8 0 0 3 4 0 0 0 0", "AR1 4096 2 1 8 8 0 0 3 4 0 0 0 0", "AR1 4 8 1 8 8 1 1000 0 4 0 1 0 0", "AR1 4 8 1 8 8 0 0 0 4 0 0 0 0 extra"], |bad| restore(bad) == init(0))

## Interactive help/usage enumerate real commands without corrupting state, and reset returns init(0).
expect {
    moved = update(update(init(0), 1, "d"), 1, "w")
    helped = update(moved, 1, "help")
    used = update(moved, 1, "usage")
    cleared = update(helped, 1, "d")
    bad = update(helped, 1, "unknown-cmd")
    helped.ok
    and used.ok
    and Str.starts_with(notice(helped), "COMMANDS:")
    and Str.contains(notice(helped), "sail <x> <y>")
    and Str.contains(notice(helped), "reset")
    and Str.contains(stdio_view(helped), "COMMANDS:")
    and notice(used) == notice(helped)
    and snapshot(helped) == snapshot(moved)
    and !cleared.show_help
    and !bad.ok
    and !bad.show_help
    and Str.contains(notice(bad), "ERROR: use w a s d")
    and update(helped, 1, "reset") == init(0)
    and Str.contains(view(init(0)), "\"help\"")
}

# Arcade pass: word/arrow aliases canonicalise and go sails the course.
expect {
    start = init(0)
    delivered = List.fold(List.repeat("go", 4), start, |m, k| update(m, 1, k))
    update(start, 1, "east") == update(start, 1, "d")
    and update(start, 1, "W") == update(start, 1, "w")
    and update(start, 1, ">") == update(start, 1, "d")
    and delivered.visits == 1 and delivered.score == 100 and delivered.streak == 0
    and Str.contains(stdio_view(start), "Buttons: [w]")
    and Str.contains(stdio_view(start), "GOAL: reach the light")
    and restore(snapshot(delivered)) == delivered
}

# Second pass: capitalised/bracketed/label commands canonicalise,
# rescue restart keeps its chart, unknown words never reset.
expect {
    chart = command(command(begin(0), 1, "rescue 3"), 1, "a")
    moved = update(init(0), 1, "d")
    bad = update(moved, 1, "reset!")
    checkpoint(command(begin(0), 1, "Rescue")) == "LR1 0"
    and checkpoint(command(begin(0), 1, "Last Rescue")) == "LR1 0"
    and checkpoint(command(chart, 1, "rescue")) == "LR1 3"
    and checkpoint(command(chart, 1, "[ocean]")) == snapshot(init(0))
    and checkpoint(command(chart, 1, "Free sail")) == snapshot(init(0))
    and update(init(0), 1, "North") == update(init(0), 1, "w")
    and update(init(0), 1, "[go]") == update(init(0), 1, "go")
    and update(init(0), 1, "Sail 72 72") == update(init(0), 1, "sail 72 72")
    and update(moved, 1, "RESET") == init(0)
    and !bad.ok and snapshot(bad) == snapshot(moved)
    and (match command(begin(0), 1, "surf 9 0") {
        Free(v) => !v.ok
        _ => Bool.False
    })
}

# Travelling beside a light starts a full leg, and forged scores
# outside the reachable prize band are rejected.
expect {
    near = update(init(0), 1, "sail 4 8")
    east = update(init(0), 1, "sail 16 8")
    near.tx == 24 and near.ty == 8 and near.par == 20
    and east.tx == 40 and east.par == 24
    and restore(snapshot(near)) == near and restore(snapshot(east)) == east
    and restore("AR1 4 8 1 8 8 8 2400 0 4 4 3 2 1") == init(0)
    and restore("AR1 4 8 1 8 8 8 800 0 4 4 3 2 1") == init(0)
    and restore("AR1 4 8 1 8 8 8 1550 0 4 4 3 2 1").score == 1550
}

# Go aid is capped per leg, forfeits the chain, survives restore,
# and a spent aid is a loud zero-change ERROR. Legacy AR1 (no aid
# field) still loads; forged huge counters are rejected, not overflow.
expect {
    start = init(0)
    aided = List.fold(List.repeat("go", 4), start, |m, k| update(m, 1, k))
    leg = List.fold(List.repeat("go", 4), aided, |m, k| update(m, 1, k))
    spent = update(leg, 1, "go")
    done = List.fold(List.repeat("d", 12), leg, |m, k| update(m, 1, k))
    manual = List.fold(List.repeat("d", 4), start, |m, k| update(m, 1, k))
    aided.score == 100 and aided.streak == 0 and manual.score == 125
    and leg.aids == 4 and leg.steps == 4 and !spent.ok
    and snapshot(spent) == snapshot(leg)
    and Str.contains(notice(spent), "ERROR: go aid spent")
    and restore(snapshot(leg)) == leg
    and done.visits == 2 and done.score == 200 and done.aids == 0
    and restore("AR1 4 8 1 8 8 0 0 0 4 0 0 0 0") == start
    and restore("AR1 4 8 1 8 8 18446744073709551615 0 0 4 0 0 0 0 0") == start
    and restore("AR1 4 8 1 8 8 0 0 0 4 0 0 0 0 5") == start
    and restore("AR1 4 8 1 8 8 0 0 0 8 0 0 0 0 0") == start
}

# Genuine endless ocean voyage: each lighthouse leg advances visits & score in-loop without hard-resetting state.
expect {
    p0 = begin(0)
    p1 = List.fold(List.repeat("d", 4), p0, |st, k| command(st, 1, k))
    p2 = List.fold(List.repeat("d", 16), p1, |st, k| command(st, 1, k))
    Str.contains(details(p0), "\"endless_mode\":true")
    and Str.contains(details(p1), "\"endless_wave\":2")
    and Str.contains(details(p2), "\"endless_wave\":3")
    and reopen(checkpoint(p2)) == p2
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

## R4.18 Sailboat Physics: prevailing wind, tacking efficiency, wind-shadow penalty, and tack maneuver.

wind_dir : Model -> U64
wind_dir = |m| (m.visits + sector(m.x, m.y)) % 4

## Sailing dead into the wind stalls (50%), beam/broad reach tacks cleanly (100%), downwind runs fast (125%).
tack_efficiency : U64, U64 -> U64
tack_efficiency = |heading_dir, wind|
    if (heading_dir + 2) % 4 == wind {
        50
    } else if heading_dir == wind {
        125
    } else {
        100
    }

## Wind-shadow penalty: an upwind rival within 3 cells steals wind (-30% speed).
wind_shadow_penalty : Model, U64, U64 -> U64
wind_shadow_penalty = |m, rival_x, rival_y| {
    w = wind_dir(m)
    in_shadow =
        if w == 0 { rival_x == m.x and axis_distance(m.y, rival_y) > 0 and axis_distance(m.y, rival_y) <= 3 }
        else if w == 2 { rival_x == m.x and axis_distance(rival_y, m.y) > 0 and axis_distance(rival_y, m.y) <= 3 }
        else if w == 1 { rival_y == m.y and axis_distance(rival_x, m.x) > 0 and axis_distance(rival_x, m.x) <= 3 }
        else { rival_y == m.y and axis_distance(m.x, rival_x) > 0 and axis_distance(m.x, rival_x) <= 3 }
    if in_shadow { 30 } else { 0 }
}

## Execute a sailboat tack: swing heading onto a beam reach across the prevailing wind,
## apply tack_efficiency and wind_shadow_penalty to sailing headway bonus, and advance.
tack_maneuver : Model -> Model
tack_maneuver = |m| {
    w = wind_dir(m)
    next_h =
        if (m.h + 2) % 4 == w or m.h == w {
            (w + 1) % 4
        } else {
            (m.h + 2) % 4
        }
    eff = tack_efficiency(next_h, w)
    shadow = wind_shadow_penalty(m, m.tx, m.ty)
    net_eff = if eff > shadow { eff - shadow } else { 0 }
    raw_bonus = if m.steps >= 4 { 0 } else if net_eff >= 120 { 15 } else if net_eff >= 90 { 10 } else if net_eff >= 60 { 5 } else { 0 }
    bonus = Cohort.difficulty_score_bonus(raw_bonus, m.difficulty)
    moved = advance(m, next_h)
    cap = score_hi_for(moved)
    raw_next = moved.score + bonus
    capped_score = if raw_next > cap { if moved.score > cap { moved.score } else { cap } } else { raw_next }
    final_score = if capped_score > 300000000000 { 300000000000 } else { capped_score }
    { ..moved, score: final_score }
}

expect {
    # R4.18 Sailboat tacking and wind-shadow verification in live update().
    m0 = init(0)
    w = wind_dir(m0)
    into_wind = (w + 2) % 4
    beam_reach = (w + 1) % 4
    tacked_clear = update({ ..m0, h: into_wind }, 1, "tack")
    tacked_shadow = update({ ..m0, h: into_wind, tx: m0.x, ty: (m0.y + 2) % 4096 }, 1, "tack")
    tacked_hard = update(update({ ..m0, h: into_wind }, 1, "difficulty hard"), 1, "tack")
    tack_efficiency(into_wind, w) == 50
        and tack_efficiency(beam_reach, w) == 100
        and tack_efficiency(w, w) == 125
        and wind_shadow_penalty(m0, m0.x, (m0.y + 2) % 4096) == 30
        and wind_shadow_penalty(m0, (m0.x + 20) % 4096, (m0.y + 20) % 4096) == 0
        and tacked_clear.h == beam_reach
        and tacked_clear.steps == m0.steps + 1
        and tacked_clear.score > tacked_shadow.score
        and tacked_hard.score > tacked_clear.score
}

# Regression (P4-I3): difficulty persists additively across snapshot/restore while normal stays byte-identical.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    r_hard = restore(snapshot(m_hard))
    r_bad = restore("${snapshot(m_norm)}|diff:bogus")
    !Str.contains(snapshot(m_norm), "|diff:")
        and r_hard.difficulty == "hard"
        and r_bad.difficulty == "normal"
}

# Regression (P4-I4): tacked voyages at visits == 0 round-trip cleanly across normal, easy, hard, and insane.
expect {
    t_norm = update(init(0), 1, "tack")
    t_easy = update(update(init(0), 1, "difficulty easy"), 1, "tack")
    t_hard = update(update(init(0), 1, "difficulty hard"), 1, "tack")
    t_insane = update(update(init(0), 1, "difficulty insane"), 1, "tack")
    t_multi = List.fold(List.repeat("tack", 5), update(init(0), 1, "difficulty hard"), |m, ev| update(m, 1, ev))
    t_norm.visits == 0
        and t_norm.score > 0
        and t_hard.score > t_norm.score
        and t_norm.score > t_easy.score
        and restore(snapshot(t_norm)) == t_norm
        and restore(snapshot(t_easy)) == t_easy
        and restore(snapshot(t_hard)) == t_hard
        and restore(snapshot(t_insane)) == t_insane
        and restore(snapshot(t_multi)) == t_multi
}

# Regression (P4-I5): tack + sail relocations round-trip cleanly and cannot farm unbounded tack score.
expect {
    m2 = update(update(init(0), 1, "tack"), 2, "sail 72 72")
    farmed = List.fold(List.repeat(0, 10), init(0), |acc, _| update(update(acc, 1, "tack"), 2, "sail 72 72"))
    farmed_insane = List.fold(List.repeat(0, 10), update(init(0), 1, "difficulty insane"), |acc, _| update(update(acc, 1, "tack"), 2, "sail 72 72"))
    m2.visits == 0
        and m2.steps == 0
        and m2.score == 10
        and restore(snapshot(m2)) == m2
        and farmed.visits == 0
        and farmed.score <= 80
        and restore(snapshot(farmed)) == farmed
        and farmed_insane.visits == 0
        and farmed_insane.score == 80
        and restore(snapshot(farmed_insane)) == farmed_insane
        and restore("AR1 4 8 1 8 8 0 10 0 4 0 0 0 0 0") == init(0)
}

expect {
    ar_init_rec = records(init(0))
    ar_done_rec = records(List.fold(List.repeat("d", 4), init(0), |m, k| update(m, 1, k)))
    ar_aid_rec = records(update(init(0), 1, "go"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"aurora-reach\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"score\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_done_rec, "\"outcome\":\"completed\"")
    and Str.contains(ar_done_rec, "\"score\":125")
    and Str.contains(ar_aid_rec, "\"leaderboard_eligible\":false")
}
