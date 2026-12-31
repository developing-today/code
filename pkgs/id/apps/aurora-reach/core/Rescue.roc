import lib.RocNum
import lib.RocJson

## Last Rescue. The simulation advances only on a legal command. Forecasts,
## scoring and restores use the same transition for every host.
Rescue := {}.{
    State : Model

    new : U64 -> Model
    new = embark

    step : Model, Str -> Model
    step = play

    records : Model -> Str
    records = report

    lines : Model -> List(Str)
    lines = readout

    snapshot : Model -> Str
    snapshot = |m| m.log

    restore : Str -> Model
    restore = resume
}

## The grid is 11 by 9. Cell 99 means absent or rescued.
Model : {
    seed : U64, stage : U64, status : Str, pos : U64, h : U64, home : U64,
    turn : U64, fuel : U64, hull : U64, jumps : U64, score : U64,
    total : U64, saved : U64,
    fox : U64, rabbit : U64, bear : U64, can : U64, pearl : U64,
    rocks : List(U64), first : U64, second : U64,
    tank : U64, armor : U64, jets : U64, log : Str,
    # Transient feedback for the last command; never in the LR1 log,
    # so a rejected command leaves the checkpoint byte-identical.
    # bad marks a rejected command, shown as a loud ERROR line.
    note : Str, bad : Bool,
}

Chart : {
    home : U64, a : U64, b : U64, c : U64, can : U64, pearl : U64,
    rocks : List(U64), first : U64, second : U64,
}

coast : U64 -> Chart
coast = |stage| {
    if stage == 1 {
        {
            home: 82, a: 79, b: 23, c: 42, pearl: 9, can: 73, first: 39, second: 99,
            rocks: [3, 4, 18, 19, 26, 36, 37, 52, 56, 57, 61, 63, 70, 96, 97],
        }
    } else if stage == 2 {
        {
            home: 93, a: 78, b: 41, c: 14, pearl: 6, can: 55, first: 38, second: 63,
            rocks: [1, 9, 15, 22, 26, 28, 30, 31, 35, 39, 46, 47, 60, 61, 64, 68, 70, 71, 79, 85, 86],
        }
    } else {
        {
            home: 92, a: 75, b: 23, c: 8, pearl: 3, can: 49, first: 40, second: 57,
            rocks: [5, 6, 12, 13, 17, 20, 26, 30, 31, 35, 37, 46, 51, 54, 59, 60, 62, 66, 67, 73, 74, 80, 81, 82, 96],
        }
    }
}

mirror : U64 -> U64
mirror = |at| if at == 99 { 99 } else { (at / 11) * 11 + 10 - (at % 11) }

chart : U64, U64 -> Chart
chart = |stage, seed| {
    base = coast(stage)
    if seed % 2 == 0 { base }
    else {
        {
            home: mirror(base.home), a: mirror(base.a), b: mirror(base.b), c: mirror(base.c),
            can: mirror(base.can), pearl: mirror(base.pearl), rocks: List.map(base.rocks, mirror),
            first: mirror(base.first), second: mirror(base.second),
        }
    }
}

embark : U64 -> Model
embark = |n| {
    seed = n % 6
    launch(seed, 1, 0, 0, 0, 0, 0, "LR1 ${seed.to_str()}")
}

launch : U64, U64, U64, U64, U64, U64, U64, Str -> Model
launch = |seed, stage, tank, armor, jets, score, total, log| {
    map = chart(stage, seed)
    {
        seed: seed, stage: stage, status: "playing", pos: map.home, h: 0, home: map.home,
        turn: 0, fuel: 22 + stage + 5 * tank, hull: 3 + armor, jumps: 2 + 2 * jets,
        score: score, total: total, saved: 0,
        fox: if seed < 2 { map.a } else if seed < 4 { map.b } else { map.c },
        rabbit: if seed == 0 or seed == 5 { map.b } else if seed == 1 or seed == 3 { map.c } else { map.a },
        bear: if seed == 0 or seed == 2 { map.c } else if seed == 1 or seed == 4 { map.b } else { map.a },
        can: map.can, pearl: map.pearl, rocks: map.rocks, first: map.first, second: map.second,
        tank: tank, armor: armor, jets: jets, log: log, note: "", bad: Bool.False,
    }
}

water : Model, U64 -> Bool
water = |m, at| at < 99 and List.all(m.rocks, |rock| rock != at)

## Bound each axis separately so the boat cannot wrap around a corner.
landing : U64, U64, U64 -> U64
landing = |at, heading, span| {
    if heading == 0 { if at >= span * 11 { at - span * 11 } else { 99 } }
    else if heading == 1 { if at % 11 + span < 11 { at + span } else { 99 } }
    else if heading == 2 { if at + span * 11 < 99 { at + span * 11 } else { 99 } }
    else { if at % 11 >= span { at - span } else { 99 } }
}

## A kraken targets the current position. Its forecast never changes
## between preview and commit, even if the sailor jumps two cells.
hunt : Model, U64, Bool -> U64
hunt = |m, at, moving| {
    if !moving or at == 99 { at }
    else {
        x = at % 11
        y = at / 11
        tx = m.pos % 11
        ty = m.pos / 11
        east_west = if x < tx { at + 1 } else if x > tx { at - 1 } else { 99 }
        north_south = if y < ty { at + 11 } else if y > ty { at - 11 } else { 99 }
        horizontal = RocNum.abs_diff(x, tx) >= RocNum.abs_diff(y, ty)
        major = if horizontal { east_west } else { north_south }
        minor = if horizontal { north_south } else { east_west }
        if major != m.home and water(m, major) { major }
        else if minor != m.home and water(m, minor) { minor }
        else { at }
    }
}

first_move : Model -> U64
first_move = |m| hunt(m, m.first, m.turn % 2 == 1)

second_move : Model -> U64
second_move = |m| hunt(m, m.second, m.turn % 2 == 0 or m.stage == 3)

collision : U64, U64, U64, U64 -> Bool
collision = |start, end, before, after| end == after or (start == after and end == before)

## Resolve pickup, damage, and then the return bonus. Reaching home
## on the last unit of fuel counts, as does picking up fuel on that turn.
sail : Model, Str, U64, U64, Bool -> Model
sail = |m, cmd, at, heading, leap| {
    if !water(m, at) or (leap and m.jumps == 0) { m }
    else {
        k1 = first_move(m)
        k2 = second_move(m)
        hit = !leap and at != m.home and (collision(m.pos, at, m.first, k1) or collision(m.pos, at, m.second, k2))
        fuel = m.fuel - 1 + (if at == m.can { 6 } else if at == m.rabbit { 4 } else { 0 })
        hull = m.hull + (if at == m.bear { 1 } else { 0 }) - (if hit { 1 } else { 0 })
        jumps = m.jumps - (if leap { 1 } else { 0 }) + (if at == m.fox { 2 } else { 0 })
        boarded = if at == m.fox or at == m.rabbit or at == m.bear { 1 } else { 0 }
        saved = m.saved + boarded
        docked = at == m.home and saved >= 2
        bonus = if docked { 500 + 10 * fuel + (if saved == 3 { 200 } else { 0 }) } else { 0 }
        score = m.score + 150 * boarded + (if at == m.pearl { 300 } else { 0 }) + bonus
        status = if docked { if m.stage == 3 { "won" } else { "upgrade" } }
            else if hull == 0 or fuel == 0 { "lost" } else { "playing" }
        note = if status == "won" { "Docked! The whole crew is home." }
            else if status == "upgrade" { "Docked! Pick tank, armor or jets." }
            else if status == "lost" and hull == 0 { "A kraken broke the hull." }
            else if status == "lost" { "The tank ran dry." }
            else if boarded == 1 { "Aboard! ${saved.to_str()} of 3 rescued this bay." }
            else if at == m.pearl { "Pearl! +300 points." }
            else if at == m.can { "Fuel can! +6 fuel." }
            else if hit { "Kraken hit! Hull ${hull.to_str()} left." }
            else { "" }
        {
            ..m, pos: at, h: heading, turn: m.turn + 1, fuel: fuel, hull: hull,
            jumps: jumps, first: k1, second: k2, status: status,
            score: score, total: m.total + boarded, saved: saved,
            note: note, bad: Bool.False,
            fox: if at == m.fox { 99 } else { m.fox },
            rabbit: if at == m.rabbit { 99 } else { m.rabbit },
            bear: if at == m.bear { 99 } else { m.bear },
            pearl: if at == m.pearl { 99 } else { m.pearl },
            can: if at == m.can { 99 } else { m.can },
            log: Str.concat(m.log, " ${cmd}"),
        }
    }
}

## Canonicalise capitalised words, bracketed buttons and button
## labels. Single capitals W A S D keep their jump meaning; a
## capitalised word like West is a step. Unknown words pass through
## unchanged and are rejected whole, never decomposed into letters.
canon : Str -> Str
canon = |text|
    if text == "north" or text == "North" or text == "NORTH" or text == "up"
        or text == "Up" or text == "UP" or text == "^" or text == "[w]" { "w" }
    else if text == "east" or text == "East" or text == "EAST" or text == "right"
        or text == "Right" or text == "RIGHT" or text == ">" or text == "[d]" { "d" }
    else if text == "south" or text == "South" or text == "SOUTH" or text == "down"
        or text == "Down" or text == "DOWN" or text == "v" or text == "[s]" { "s" }
    else if text == "west" or text == "West" or text == "WEST" or text == "left"
        or text == "Left" or text == "LEFT" or text == "<" or text == "[a]" { "a" }
    else if text == "jump north" or text == "Jump north" or text == "Jump North"
        or text == "leap north" or text == "[W]" { "W" }
    else if text == "jump east" or text == "Jump east" or text == "Jump East"
        or text == "leap east" or text == "[D]" { "D" }
    else if text == "jump south" or text == "Jump south" or text == "Jump South"
        or text == "leap south" or text == "[S]" { "S" }
    else if text == "jump west" or text == "Jump west" or text == "Jump West"
        or text == "leap west" or text == "[A]" { "A" }
    else if text == "wait" or text == "Wait" or text == "WAIT" or text == "[.]" { "." }
    else if text == "Tank" or text == "TANK" or text == "[tank]"
        or text == "Upgrade fuel" or text == "upgrade fuel" { "tank" }
    else if text == "Armor" or text == "ARMOR" or text == "[armor]"
        or text == "Upgrade hull" or text == "upgrade hull" { "armor" }
    else if text == "Jets" or text == "JETS" or text == "[jets]"
        or text == "Upgrade jets" or text == "upgrade jets" { "jets" }
    else if text == "Restart" or text == "RESTART" or text == "[rescue]"
        or text == "[restart]" or text == "Restart rescue" { "restart" }
    else if text == "help" or text == "Help" or text == "HELP"
        or text == "[help]" { "help" }
    else { text }

play : Model, Str -> Model
play = |m, raw| {
    cmd = canon(raw)
    if cmd == "restart" or cmd == "rescue" { embark(m.seed) }
    else if cmd == "help" {
        { ..m, bad: Bool.False, note: "Commands: w a s d, jump W A S D, wait ., tank/armor/jets at upgrade, rescue restarts, ocean is Free Sail." }
    }
    else if m.status == "upgrade" {
        if cmd == "tank" or cmd == "armor" or cmd == "jets" {
            next = launch(
                m.seed, m.stage + 1,
                m.tank + (if cmd == "tank" { 1 } else { 0 }),
                m.armor + (if cmd == "armor" { 1 } else { 0 }),
                m.jets + (if cmd == "jets" { 1 } else { 0 }),
                m.score, m.total, Str.concat(m.log, " ${cmd}"),
            )
            { ..next, note: "Bay ${next.stage.to_str()} of 3. Rescue two, then dock at H." }
        } else { { ..m, bad: Bool.True, note: "Choose an upgrade first: tank, armor or jets." } }
    } else if m.status != "playing" {
        { ..m, bad: Bool.True, note: "Voyage over. rescue restarts this chart; ocean is Free Sail." }
    } else if cmd == "." { sail(m, cmd, m.pos, m.h, Bool.False) }
    else {
        heading = if cmd == "w" or cmd == "W" { 0 } else if cmd == "d" or cmd == "D" { 1 }
            else if cmd == "s" or cmd == "S" { 2 } else if cmd == "a" or cmd == "A" { 3 } else { 4 }
        leap = cmd == "W" or cmd == "D" or cmd == "S" or cmd == "A"
        at = landing(m.pos, heading, if leap { 2 } else { 1 })
        if heading == 4 {
            { ..m, bad: Bool.True, note: "Unknown command. Sail w a s d, jump W A S D, wait ." }
        } else if leap and m.jumps == 0 {
            { ..m, bad: Bool.True, note: "No jump charges left. Rescue the fox for +2." }
        } else if !water(m, at) {
            { ..m, bad: Bool.True, note: "Blocked by island or edge; no fuel spent." }
        } else { sail(m, cmd, at, heading, leap) }
    }
}

## The longest possible run uses three full tanks, every pickup, and
## two tank upgrades (23 + 29 + 35 + 30 = 117 actions). A canonical
## replay thus fits 250 bytes. Reject malformed logs, blocked moves, trailing
## inputs, and invalid seeds by round-tripping the complete log.
resume : Str -> Model
resume = |text| {
    if Str.count_utf8_bytes(text) > 256 or !Str.starts_with(text, "LR1 ") { embark(0) }
    else {
        fields = Str.split_on(text, " ")
        seed = match U64.from_str(List.get(fields, 1) ?? "") {
            Ok(n) => n
            Err(_) => 6
        }
        restored = List.fold(List.drop_first(fields, 2), embark(seed), play)
        if seed < 6 and restored.log == text { restored } else { embark(0) }
    }
}

pair : U64, U64 -> List(U64)
pair = |a, b| if b == 99 { [a] } else { [a, b] }

numbers : List(U64) -> RocJson
numbers = |cells| RocJson.Array(List.map(cells, |n| RocJson.Number(n.to_str())))

report : Model -> Str
report = |m| {
    ar_outcome = if m.status == "won" { "won" } else if m.status == "lost" { "lost" } else { "in_progress" }
    ar_summary = "Aurora Reach rescue stage ${m.stage.to_str()}/3 score ${m.score.to_str()} (${m.status})"
    match RocJson.encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("aurora-reach") },
        { key: "mode", value: RocJson.String("rescue") },
        { key: "status", value: RocJson.String(m.status) },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "stage", value: RocJson.Number(m.stage.to_str()) },
        { key: "pos", value: RocJson.Number(m.pos.to_str()) },
        { key: "h", value: RocJson.Number(m.h.to_str()) },
        { key: "home", value: RocJson.Number(m.home.to_str()) },
        { key: "turn", value: RocJson.Number(m.turn.to_str()) },
        { key: "fuel", value: RocJson.Number(m.fuel.to_str()) },
        { key: "hull", value: RocJson.Number(m.hull.to_str()) },
        { key: "jumps", value: RocJson.Number(m.jumps.to_str()) },
        { key: "score", value: RocJson.Number(m.score.to_str()) },
        { key: "total", value: RocJson.Number(m.total.to_str()) },
        { key: "saved", value: RocJson.Number(m.saved.to_str()) },
        { key: "fox", value: RocJson.Number(m.fox.to_str()) },
        { key: "rabbit", value: RocJson.Number(m.rabbit.to_str()) },
        { key: "bear", value: RocJson.Number(m.bear.to_str()) },
        { key: "can", value: RocJson.Number(m.can.to_str()) },
        { key: "pearl", value: RocJson.Number(m.pearl.to_str()) },
        { key: "tank", value: RocJson.Number(m.tank.to_str()) },
        { key: "armor", value: RocJson.Number(m.armor.to_str()) },
        { key: "jets", value: RocJson.Number(m.jets.to_str()) },
        { key: "rocks", value: numbers(m.rocks) },
        { key: "enemies", value: numbers(pair(m.first, m.second)) },
        { key: "next", value: numbers(pair(first_move(m), second_move(m))) },
        { key: "note", value: RocJson.String(m.note) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("aurora-reach") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("sailor")]) },
                { key: "score", value: RocJson.Number(m.score.to_str()) },
                { key: "outcome", value: RocJson.String(ar_outcome) },
                { key: "leaderboard_eligible", value: RocJson.Bool(Bool.True) },
                { key: "mode", value: RocJson.String("rescue") },
                { key: "stage", value: RocJson.Number(m.stage.to_str()) },
                { key: "turns", value: RocJson.Number(m.turn.to_str()) },
                { key: "saved", value: RocJson.Number(m.total.to_str()) },
                { key: "summary", value: RocJson.String(ar_summary) },
            ]),
        },
    ])) {
        Ok(text) => text
        Err(_) => "{}"
    }
}

tile : Model, U64 -> Str
tile = |m, at| {
    if at == m.pos { "@" } else if at == m.home { "H" }
    else if !water(m, at) { "#" } else if at == m.first or at == m.second { "K" }
    else if at == m.fox { "F" } else if at == m.rabbit { "R" } else if at == m.bear { "B" }
    else if at == m.can { "+" } else if at == m.pearl { "*" }
    else if at == first_move(m) or at == second_move(m) { "!" } else { "." }
}

readout : Model -> List(Str)
readout = |m| {
    grid = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8], |row| {
        cells = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], |col| tile(m, row * 11 + col))
        Str.join_with(cells, " ")
    })
    goal = if m.status == "won" { "Rescue complete! You brought the crew home." }
        else if m.status == "lost" { if m.hull == 0 { "The hull broke." } else { "Out of fuel." } }
        else if m.status == "upgrade" { "Upgrade for the next crossing with tank, armor or jets." }
        else if m.saved >= 2 { "Return to the lighthouse H or risk a third rescue." }
        else { "Rescue at least two animals, then sail home to H." }
    danger = if m.note != "" and m.bad { "ERROR: ${m.note} No move made." }
        else if m.note != "" { "Note: ${m.note}" }
        else if m.status == "playing" and m.fuel <= 3 {
            "DANGER: fuel low. Dock with two aboard, or grab + or R."
        } else if m.status == "playing" and m.hull == 1 {
            "DANGER: hull critical. One kraken hit sinks you; B repairs."
        } else if m.status == "playing" and m.saved >= 2 {
            "GOAL: dock at H now, or risk a third rescue for +200."
        } else if m.status == "playing" {
            "GOAL: rescue two, then dock at H. ! is the next kraken strike."
        } else { "GOAL: rescue restarts this chart; ocean is Free Sail." }
    buttons = if m.status == "upgrade" {
            "Buttons: [tank] [armor] [jets] [rescue] [ocean]"
        } else if m.status == "playing" {
            "Buttons: [w] [a] [s] [d] [.] [W] [A] [S] [D] [rescue] [ocean]"
        } else { "Buttons: [rescue] [ocean]" }
    head = [
        "Last Rescue   Stage ${m.stage.to_str()}/3   Turn ${m.turn.to_str()}",
        "Fuel ${m.fuel.to_str()}   Hull ${m.hull.to_str()}   Jumps ${m.jumps.to_str()}",
        "Aboard ${m.saved.to_str()}/3   Total ${m.total.to_str()}   Score ${m.score.to_str()}   Grade ${if m.total >= 9 { "S" } else if m.total >= 7 { "A" } else if m.total >= 4 { "B" } else if m.total >= 2 { "C" } else { "-" }}",
        goal,
        danger,
    ]
    List.concat(List.concat(head, grid), [
        "@ boat   H home   # island   K kraken   ! next strike",
        "F fox +2 jumps   B bear +1 hull   R rabbit +4 fuel",
        "+ fuel can +6   * pearl +300   Blocked moves cost nothing",
        "Sail w a s d   Jump W A S D   Wait .",
        buttons,
    ])
}

## A westward step and a jump take us from cell 82 to the fox.
expect {
    start = embark(0)
    first = play(start, "a")
    fox = play(first, "A")
    first.pos == 81 and first.fuel == 22 and first.first == 39
    and fox.pos == 79 and fox.saved == 1 and fox.score == 150 and fox.fox == 99
    and fox.jumps == 3 and fox.h == 3 and fox.fuel == 21
    and resume(fox.log) == fox and fox.log == "LR1 0 a A"
}
expect {
    start = embark(0)
    blocked = play(start, "S")
    unknown = play(start, "bad")
    blocked.log == start.log and blocked.fuel == start.fuel
    and Str.contains(blocked.note, "Blocked")
    and play(start, "tank").log == start.log
    and unknown.log == start.log and Str.contains(unknown.note, "Unknown")
    and resume("LR1 0 S") == start
    and resume("LR1 2 w invalid") == start and resume("LR1 6") == start
    and Str.contains(report(start), "playing") and List.len(readout(start)) == 19
}
expect {
    start = embark(0)
    near = { ..start, pos: 81, saved: 2, total: 2, fuel: 1 }
    dock = play(near, "d")
    next = play(dock, "tank")
    dock.status == "upgrade" and dock.score == 500 and dock.fuel == 0
    and play(dock, ".").log == dock.log
    and Str.contains(play(dock, ".").note, "upgrade")
    and play(dock, "Upgrade fuel") == next
    and next.stage == 2 and next.fuel == 29
    and next.saved == 0 and next.total == 2 and next.tank == 1
    and play({ ..near, stage: 3 }, "d").status == "won"
}
expect {
    start = embark(0)
    last = play({ ..start, fuel: 1 }, ".")
    hit = play({ ..start, first: 81, hull: 1 }, "a")
    jump = play({ ..start, first: 80, hull: 1 }, "A")
    last.status == "lost" and hit.status == "lost"
    and play(hit, "a").log == hit.log
    and Str.contains(play(hit, "a").note, "Voyage over")
    and jump.hull == 1 and jump.pos == 80
    and collision(81, 80, 80, 81) and !collision(81, 80, 80, 79)
}
expect List.all([0, 1, 2, 3, 4, 5], |i| {
    m = embark(i)
    water(m, m.fox) and water(m, m.rabbit) and water(m, m.bear)
    and resume(m.log) == m and mirror(mirror(m.fox)) == m.fox
})

# Capitalised words step, jump labels leap, restart keeps the chart,
# and an unknown word never restarts or spends fuel.
expect {
    start = embark(0)
    fox = play(play(start, "West"), "Jump west")
    chart3 = play(embark(3), "a")
    low = { ..start, fuel: 2 }
    play(start, "West") == play(start, "a")
    and play(start, "[a]") == play(start, "a")
    and fox.pos == 79 and fox.log == "LR1 0 a A" and resume(fox.log) == fox
    and play(chart3, "restart") == embark(3)
    and play(start, "rescuex").log == start.log
    and play(start, "rescuex").fuel == start.fuel
    and List.any(readout(low), |line| Str.contains(line, "DANGER: fuel low"))
    and List.any(readout(start), |line| Str.contains(line, "Buttons: [w]"))
}

# Rejected commands are loud ERRORs with a byte-identical log; help
# is free and also leaves the log alone, so an LR1 replay carrying
# either is still rejected on restore.
expect {
    start = embark(0)
    bad = play(start, "rescuex")
    helped = play(start, "help")
    bad.bad and bad.log == start.log and bad.fuel == start.fuel
    and List.any(readout(bad), |line| Str.contains(line, "ERROR: Unknown command"))
    and !helped.bad and helped.log == start.log
    and Str.contains(helped.note, "Commands:")
    and resume("LR1 0 help") == start
    and List.any(readout({ ..start, total: 9 }), |line| Str.contains(line, "Grade S"))
}

expect {
    ar_rec = report(embark(0))
    ar_won = report({ ..embark(0), status: "won", score: 900 })
    Str.contains(ar_rec, "\"app_result\"")
    and Str.contains(ar_rec, "\"app_id\":\"aurora-reach\"")
    and Str.contains(ar_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_won, "\"outcome\":\"won\"")
    and Str.contains(ar_won, "\"score\":900")
}
