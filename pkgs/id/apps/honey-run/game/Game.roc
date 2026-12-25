import lib.RocJson
import lib.RocText
import kit.Tape

# A chain is the ordered list of fresh blooms since the last deposit.
# Three shifts: cumulative honey targets 10/24/40, tick limits 48/44/40.
# Clearing a shift banks 2 points per unused tick as bonus, resets the
# bee and blooms, and carries honey and hearts into the next shift.
Model : {
    seed : U64,
    stage : U64,
    hearts : U64,
    bonus : U64,
    x : U64,
    y : U64,
    blooms : List(U64),
    honey : U64,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    notice : Str,
}

Game := {}.{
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
}

init : U64 -> Model
init = |seed| {
    seed: seed % 2,
    stage: 1,
    hearts: 3,
    bonus: 0,
    x: 6,
    y: 5,
    blooms: [],
    honey: 0,
    ticks: 0,
    pending: ".",
    tape: "",
    phase: "in_progress",
    notice: "Fly B to * then meet H above",
}

target : U64 -> U64
target = |stage| if stage == 2 { 24 } else if stage == 3 { 40 } else { 10 }

limit : U64 -> U64
limit = |stage| if stage == 2 { 44 } else if stage == 3 { 40 } else { 48 }

beat_ms : U64 -> U64
beat_ms = |stage| if stage == 2 { 400 } else if stage == 3 { 340 } else { 460 }

flower : U64, U64 -> Bool
flower = |x, y|
    if y == 2 { x == 1 or x == 4 or x == 6 or x == 8 or x == 10 }
    else if y == 4 { x == 2 or x == 6 or x == 8 or x == 11 }
    else { y == 5 and (x == 4 or x == 9) }

# The hive ping-pongs along row 0, x in 4..8: every 2 ticks on shifts
# 1-2, every tick on shift 3. Odd seeds mirror its travel.
hive : U64, U64, U64 -> U64
hive = |seed, stage, ticks| {
    p = if stage == 3 { ticks % 8 } else { (ticks / 2) % 8 }
    x = if p <= 4 { 4 + p } else { 12 - p }
    if seed == 0 { x } else { 12 - x }
}

# Wasps patrol rows 3 and 6 in opposite directions. From shift 2 a
# second pair joins, offset by 12 in the patrol phase, which mirrors
# each wasp's column (12 - col) on the same rows.
wasp : U64, U64, U64, U64, U64 -> Bool
wasp = |seed, stage, ticks, x, y| {
    p = (ticks + seed * 12) % 24
    col = if p <= 12 { p } else { 24 - p }
    first = (y == 3 and x == col) or (y == 6 and x == 12 - col)
    second = stage >= 2 and ((y == 3 and x == 12 - col) or (y == 6 and x == col))
    first or second
}

spent : Model, U64, U64 -> Bool
spent = |m, x, y| List.any(m.blooms, |p| p == y * 13 + x)

pollen : List(U64) -> U64
pollen = |blooms| {
    n = List.len(blooms)
    n * (n + 1) / 2
}

tick : Model -> Model
tick = |m| {
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") {
        m
    } else {
        ticks = m.ticks + 1
        key = m.pending
        x = if key == "a" and m.x > 0 { m.x - 1 } else if key == "d" and m.x < 12 { m.x + 1 } else { m.x }
        y = if key == "w" and m.y > 0 { m.y - 1 } else if key == "s" and m.y < 6 { m.y + 1 } else { m.y }
        landed = (m.x != x or m.y != y) and flower(x, y)
        sting = wasp(m.seed, m.stage, ticks, x, y)
        repeat_bloom = landed and spent(m, x, y)
        unload = y == 0 and x == hive(m.seed, m.stage, ticks) and List.len(m.blooms) > 0
        blooms =
            if sting or repeat_bloom or unload { [] }
            else if landed { List.append(m.blooms, y * 13 + x) }
            else { m.blooms }
        honey = if unload { m.honey + pollen(m.blooms) } else { m.honey }
        hearts = if sting and m.hearts > 0 { m.hearts - 1 } else { m.hearts }
        # Only a deposit clears a shift, so an overshooting chain cannot
        # cascade through later targets without banking again.
        cleared = unload and honey >= target(m.stage)
        bonus =
            if cleared and ticks <= limit(m.stage) { m.bonus + 2 * (limit(m.stage) - ticks) }
            else { m.bonus }
        advance = cleared and m.stage < 3
        phase =
            if sting and hearts == 0 { "stung" }
            else if cleared and m.stage == 3 { "harvested" }
            else if ticks == limit(m.stage) and !cleared { "dusk" }
            else { "in_progress" }
        notice =
            if phase == "harvested" { "Harvest complete! Reset to fly again" }
            else if advance { "Shift ${m.stage.to_str()} cleared! Bonus banked, fly on" }
            else if phase == "stung" { "Stung out! Reset to fly again" }
            else if phase == "dusk" { "Dusk fell. Reset for another run" }
            else if sting { "Wasp sting! Lost pollen and a heart" }
            else if repeat_bloom { "Spent bloom! Chain broken" }
            else if unload { "Honey banked! Flowers refreshed" }
            else if pollen(blooms) + honey >= target(m.stage) { "Enough pollen! Catch H above" }
            else { "* fresh   - spent   ! wasp" }
        {
            ..m,
            x: if advance { 6 } else { x },
            y: if advance { 5 } else { y },
            stage: if advance { m.stage + 1 } else { m.stage },
            hearts: hearts,
            bonus: bonus,
            ticks: if advance { 0 } else { ticks },
            blooms: if advance { [] } else { blooms },
            honey: honey,
            phase: phase,
            notice: notice,
            pending: ".",
            tape: "${m.tape}${m.pending}",
        }
    }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "w" or key == "s" or key == "x"

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    home = y == 0 and x == hive(m.seed, m.stage, m.ticks)
    if m.x == x and m.y == y { if home { "@" } else { "B" } }
    else if home { "H" }
    else if y == 0 and x >= 4 and x <= 8 { "=" }
    else if wasp(m.seed, m.stage, m.ticks, x, y) { "!" }
    else if flower(x, y) { if spent(m, x, y) { "-" } else { "*" } }
    else { "." }
}

score : Model -> U64
score = |m| m.honey * 10 + m.bonus

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 7), |_z, y| {
        cells = List.map_with_index(List.repeat("", 13), |_v, x| tile(m, x, y))
        line = Str.join_with(cells, " ")
        "| ${line} |"
    })
    grid = Str.join_with(rows, "\n")
    left = if m.ticks <= limit(m.stage) { limit(m.stage) - m.ticks } else { 0 }
    load = pollen(m.blooms)
    chain = List.len(m.blooms)
    "HONEY RUN  Shift ${m.stage.to_str()}/3  Honey ${m.honey.to_str()}/${target(m.stage).to_str()}  ${score(m).to_str()} pts\n${grid}\nChain ${chain.to_str()}  Pollen ${load.to_str()}  Dusk ${left.to_str()}  Hearts ${m.hearts.to_str()}\n${m.notice}\nWASD fly  X hover  Next ${m.pending}"
}

records : Model -> Str
records = |m| {
    points = score(m).to_str()
    honey = m.honey.to_str()
    stage = m.stage.to_str()
    "{\"honey\":${honey},\"stage\":${stage},\"hearts\":${m.hearts.to_str()},\"ticks\":${m.ticks.to_str()},\"score\":${points},\"app_result\":{\"app_id\":\"honey-run\",\"result_kind\":\"completion\",\"players\":[\"bee\"],\"outcome\":\"${m.phase}\",\"score\":${points},\"summary\":\"shift ${stage}, ${honey} honey, ${m.phase}\"}}"
}

queue : Model, Str -> Model
queue = |m, key|
    if m.phase == "in_progress" and command(key) { { ..m, pending: key } } else { m }

clock : Str -> Bool
clock = |key|
    match RocJson.decode(key) {
        Ok(doc) => match RocJson.get(doc, "cap") {
            Ok(cap) => match RocJson.as_string(cap) {
                Ok(name) => name == "time.tick"
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" or List.len(Str.to_utf8(key)) > 512 { m }
    else if command(key) { queue(m, key) }
    else if key == "tick" or key == "time.tick" or clock(key) { tick(m) }
    else { m }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") { "{}" }
    else { "{\"v\":1,\"subscribe\":[\"time.tick:${beat_ms(m.stage).to_str()}\"],\"requests\":[]}" }

# Canonical replay has a version tag, course digit, queued key and
# one byte per completed beat across all three shifts (at most
# 48 + 44 + 40 = 132 beats). No externally supplied score or timer.
# Legacy single-shift tapes replay under the three-shift rules: the
# old harvest route now clears shift 1 and continues into shift 2.
snapshot : Model -> Str
snapshot = |m| "H1${m.seed.to_str()}${m.pending}${m.tape}"

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| tick(queue(m, key)))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 4 or List.len(bytes) > 140 {
        init(0)
    } else {
        seed = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 1 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        played = play(init(seed), RocText.text_of(List.drop_first(bytes, 4)))
        m = queue(played, RocText.text_of(List.sublist(bytes, { start: 3, len: 1 })))
        if snapshot(m) == text { m } else { init(0) }
    }
}

# The old single-shift finish route now clears shift 1 in 12 ticks:
# bonus 2 * (48 - 12) = 72, score 10 * 10 + 72 = 172, into shift 2.
finish : Model
finish = play(init(0), "wddwwaaww...")

# BFS-found campaign route (per-shift shortest from the carried state):
# shift 1 in 10 ticks, shift 2 in 13, shift 3 in 14.
shift3 : Model
shift3 = play(init(0), "wddwwaawwdwddsdwwwaaaww")

win : Model
win = play(init(0), "wddwwaawwdwddsdwwwaaawwwddsdwwwaaawwx")

expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect update(init(1), 1, "?") == init(1)
expect update(queue(init(0), "s"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "s")
expect update(play(init(1), "s."), 1, "reset") == init(1)
expect {
    pending = queue(play(init(1), "s."), "a")
    restore(snapshot(pending)) == pending
}
expect finish.phase == "in_progress" and finish.stage == 2 and finish.ticks == 0 and finish.honey == 10 and finish.bonus == 72 and score(finish) == 172 and finish.hearts == 3 and finish.x == 6 and finish.y == 5 and finish.blooms == []
expect shift3.phase == "in_progress" and shift3.stage == 3 and shift3.ticks == 0 and shift3.honey == 25 and shift3.bonus == 138 and shift3.hearts == 3
expect win.phase == "harvested" and win.stage == 3 and win.ticks == 14 and win.honey == 40 and win.bonus == 190 and score(win) == 590 and win.hearts == 3
expect update(win, 1, "a") == win and tick(win) == win and wants(win) == "{}"
expect restore(snapshot(win)) == win and restore(snapshot(finish)) == finish and restore("${snapshot(win)}.") == init(0)
expect restore("H10.s?") == init(0) and restore("H12.s") == init(0) and restore("H20.s") == init(0)
expect play(init(0), "wddaa").blooms == []
expect pollen(play(init(0), "wxx").blooms) == 1
expect pollen(play(init(0), "wddwwaa").blooms) == 10
expect play(init(0), "ww....").hearts == 2 and play(init(0), "ww....").blooms == [] and play(init(0), "ww....").phase == "in_progress"
expect {
    stung = List.fold(List.repeat("", 24), play(init(0), "ww...."), |m, _z| tick(m))
    stung.phase == "stung" and stung.hearts == 0 and stung.stage == 1
}
expect {
    dusk = List.fold(List.repeat("", 47), play(init(0), "x"), |m, _z| tick(m))
    dusk.phase == "dusk" and dusk.stage == 1 and dusk.hearts == 3
}
expect wants(queue(init(0), "x")) == "{\"v\":1,\"subscribe\":[\"time.tick:460\"],\"requests\":[]}" and wants(queue(finish, "x")) == "{\"v\":1,\"subscribe\":[\"time.tick:400\"],\"requests\":[]}" and wants(queue(shift3, "x")) == "{\"v\":1,\"subscribe\":[\"time.tick:340\"],\"requests\":[]}"
expect Str.contains(view(finish), "HONEY RUN  Shift 2/3  Honey 10/24  172 pts") and Str.contains(view(finish), "Hearts 3") and Str.contains(view(finish), "Shift 1 cleared!") and Str.contains(records(win), "\"stage\":3") and Str.contains(records(win), "\"hearts\":3") and Str.contains(records(win), "shift 3, 40 honey, harvested")
