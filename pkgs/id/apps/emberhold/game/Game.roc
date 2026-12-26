import lib.RocJson

# Emberhold. Reassign two of the three settlers freely, then order one
# shift. A shift harvests, feeds everyone, heats the fort in winter, and
# finally checks the season's defenses. Only successful orders use time.
Model : {
    valley : U64,
    cells : List(Str),
    pos : U64,
    day : U64,
    farmers : U64,
    food : U64,
    stone : U64,
    coal : U64,
    ore : U64,
    bars : U64,
    walls : U64,
    house : Bool,
    phase : Str,
    journal : Str,
    show_help : Bool,
    # Transient feedback line: replay-deterministic for journaled
    # orders, not stored in the snapshot (like show_help).
    notice : Str,
    # Hints bought this game; persisted in the snapshot suffix so
    # undo/restore cannot refund their score cost.
    hints : U64,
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

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8]

rows : List(U64)
rows = [0, 1, 2, 3, 4, 5, 6]

# Two survey bits choose the slopes of the coal and ore seams. The
# center remains accessible from both sides in all four valleys.
survey : List(Str)
survey = [
    "#+CO#C:!+",
    "C:::C:O:#",
    "+:!:C::C:",
    "#:COHOC:+",
    ":O:::::#C",
    "C:#+O!CO:",
    "#:C:C:::#",
]

at : List(Str), U64 -> Str
at = |items, index|
    match List.get(items, index) {
        Ok(value) => value
        Err(_) => "#"
    }

letter : List(U8), U64 -> Str
letter = |bytes, index|
    match List.get(bytes, index) {
        Ok(value) =>
            match Str.from_utf8([value]) {
                Ok(s) => s
                Err(_) => ""
            }

        Err(_) => ""
    }

init : U64 -> Model
init = |seed| {
    valley = seed % 4
    cells = List.fold(rows, [], |acc, y| {
        row = Str.to_utf8(at(survey, if valley >= 2 { 6 - y } else { y }))
        List.concat(acc, List.map(cols, |x| letter(row, if valley % 2 == 1 { 8 - x } else { x })))
    })
    {
        valley: valley, cells: cells, pos: 31, day: 0, farmers: 1,
        food: 10, stone: 0, coal: 0, ore: 0, bars: 0, walls: 0,
        house: Bool.False, phase: "in_progress", journal: "", show_help: Bool.False,
        notice: "Assign the crew with shift, then dig, forge, build or wait.",
        hints: 0,
    }
}

# Valley digits 0-3 are the four mirrored maps at level 0. Digits
# 4-7 and 8-9 replay those maps at levels 1 and 2, where each winter
# night burns one extra coal; next after a verdict climbs the ladder
# and reset keeps the current rung. Host seeds still pick map seed % 4.
level_of : Model -> U64
level_of = |m| m.valley / 4

burn_of : Model -> U64
burn_of = |m| 1 + level_of(m)

start : U64 -> Model
start = |valley| { ..init(valley % 4), valley: valley }

# The survey is rectangular. Never let a horizontal order wrap a row.
target : U64, Str -> U64
target = |pos, key|
    if key == "w" and pos >= 9 {
        pos - 9
    } else if key == "s" and pos < 54 {
        pos + 9
    } else if key == "a" and pos % 9 != 0 {
        pos - 1
    } else if key == "d" and pos % 9 != 8 {
        pos + 1
    } else {
        pos
    }

# Opened seams become tunnels. A second visit costs a day but earns no
# materials. Food caches and steam vents affect the whole settlement.
dig : Model, U64 -> Model
dig = |m, dest| {
    tile = at(m.cells, dest)
    if dest == m.pos or tile == "#" {
        m
    } else {
        cells = match List.set(m.cells, dest, if tile == "H" { "H" } else { "." }) {
            Ok(updated) => updated
            Err(_) => m.cells
        }
        miners = 3 - m.farmers
        food = if tile == "+" {
            m.food + 8
        } else if tile == "!" {
            if m.food >= 5 { m.food - 5 } else { 0 }
        } else {
            m.food
        }
        {
            ..m,
            pos: dest, cells: cells, food: food,
            stone: if tile == ":" { m.stone + miners } else { m.stone },
            ore: if tile == "O" { m.ore + miners } else { m.ore },
            coal: if tile == "C" { m.coal + miners } else { m.coal },
        }
    }
}

work : Model, Str -> Model
work = |m, key|
    if key == "f" and m.ore >= 2 and m.coal >= 1 {
        { ..m, ore: m.ore - 2, coal: m.coal - 1, bars: m.bars + 1 }
    } else if key == "b" and m.stone >= 3 and m.bars >= 1 and m.walls < 3 {
        { ..m, stone: m.stone - 3, bars: m.bars - 1, walls: m.walls + 1 }
    } else if key == "h" and m.stone >= 3 and m.ore >= 1 and !m.house {
        { ..m, stone: m.stone - 3, ore: m.ore - 1, house: Bool.True }
    } else {
        dig(m, target(m.pos, key))
    }

yield_per_farmer : U64 -> U64
yield_per_farmer = |day| if day < 6 { 3 } else if day < 12 { 4 } else if day < 18 { 2 } else { 0 }

# Supply runs precede consumption, so a coal seam can save a freezing
# fort on the very same night. A full granary holds 24 spare meals.
close_day : Model, Str -> Model
close_day = |m, key| {
    day = m.day + 1
    total = m.food + m.farmers * yield_per_farmer(m.day) + (if m.house { 2 } else { 0 })
    food = if total < 3 { 0 } else if total > 27 { 24 } else { total - 3 }
    cold = day > 18
    burn = burn_of(m)
    coal = if cold and m.coal >= burn { m.coal - burn } else { m.coal }
    phase = if total < 3 {
        "starved"
    } else if cold and m.coal < burn {
        "frozen"
    } else if day == 12 and m.walls < 1 {
        "quake"
    } else if day == 18 and m.walls < 2 {
        "avalanche"
    } else if day == 24 {
        if m.walls == 3 { "survived" } else { "flood" }
    } else {
        "in_progress"
    }
    {
        ..m, day: day, food: food, coal: coal, phase: phase,
        journal: "${m.journal}${m.farmers.to_str()}${key}",
    }
}

# Typed, tapped and bracketed orders are the same order: trim,
# strip one pair of brackets and lowercase, so `Forge`, `[forge]`
# and `f` all forge and `W` digs like `w`.
normalize : Str -> Str
normalize = |raw| {
    trimmed = Str.trim(raw)
    bytes = Str.to_utf8(trimmed)
    n = List.len(bytes)
    inner =
        if n >= 2 and letter(bytes, 0) == "[" and letter(bytes, n - 1) == "]" {
            match Str.from_utf8(List.drop_first(List.take_first(bytes, n - 1), 1)) {
                Ok(text) => Str.trim(text)
                Err(_) => trimmed
            }
        } else {
            trimmed
        }
    lowered = List.map(Str.to_utf8(inner), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(lowered) {
        Ok(text) => text
        Err(_) => inner
    }
}

# Buttons, arrows and plain words canonicalise to the tape keys, so
# snapshots/replays stay byte-identical however the order was given.
canonical : Str -> Str
canonical = |key|
    if key == "^" or key == "north" or key == "up" { "w" }
    else if key == "<" or key == "west" or key == "left" { "a" }
    else if key == "v" or key == "south" or key == "down" { "s" }
    else if key == ">" or key == "east" or key == "right" { "d" }
    else if key == "shift" or key == "crew" { "x" }
    else if key == "forge" { "f" }
    else if key == "build" or key == "wall" { "b" }
    else if key == "hothouse" or key == "house" { "h" }
    else if key == "wait" or key == "pass" { "p" }
    else if key == "restart" or key == "rematch" { "reset" }
    else { key }

known : Str -> Bool
known = |key|
    List.contains(["w", "a", "s", "d", "x", "f", "b", "h", "p", "u", "undo", "help", "?", "hint", "next", "reset"], key)

# Undo replays the journal minus its last shift; the crew assignment
# the player had set for the undone shift is kept.
undo : Model -> Model
undo = |m| {
    bytes = Str.to_utf8(m.journal)
    n = List.len(bytes)
    if n < 2 {
        m
    } else {
        kept = match Str.from_utf8(List.take_first(bytes, n - 2)) {
            Ok(text) => text
            Err(_) => ""
        }
        suffix = if m.hints == 0 { "" } else { "!${m.hints.to_str()}" }
        replayed = restore("E1${m.valley.to_str()}${kept}${digit(bytes, n - 2).to_str()}${suffix}")
        if replayed.journal == kept { replayed } else { m }
    }
}

# Every rejection explains itself and spends no day, meal or tape.
reject : Model, Str -> Model
reject = |m, why| { ..m, notice: why, show_help: Bool.False }

blocked_why : Model, Str -> Str
blocked_why = |m, key|
    if key == "f" {
        "Forge needs 2 ore + 1 coal; you have ${m.ore.to_str()} ore and ${m.coal.to_str()} coal. No day spent."
    } else if key == "b" and m.walls >= 3 {
        "Walls already stand 3/3; nothing to build. No day spent."
    } else if key == "b" {
        "Wall needs 3 stone + 1 bar; you have ${m.stone.to_str()} stone and ${m.bars.to_str()} bars. No day spent."
    } else if key == "h" and m.house {
        "Hothouse already built; it adds 2 meals a day. No day spent."
    } else if key == "h" {
        "Hothouse needs 3 stone + 1 ore; you have ${m.stone.to_str()} stone and ${m.ore.to_str()} ore. No day spent."
    } else if target(m.pos, key) == m.pos {
        "The pass ends that way; the scout cannot step there. No day spent."
    } else {
        "Cliff blocks that step; dig around it. No day spent."
    }

# Feedback for a completed shift, derived from the order and the
# tile it opened, so replaying the journal reproduces it exactly.
done_notice : Model, Str, Model -> Str
done_notice = |before, key, after|
    if after.phase == "survived" {
        "WIN: the walls held and the crew survived all 24 days! next for a harder valley, reset to rematch."
    } else if after.phase != "in_progress" {
        "LOSE: ${after.phase} on day ${after.day.to_str()}. undo to rewind, next valley, or reset."
    } else if key == "f" {
        "Forged a bar (${after.bars.to_str()} in store). Day ${after.day.to_str()} of 24."
    } else if key == "b" {
        "Wall raised: ${after.walls.to_str()}/3 sections. Day ${after.day.to_str()} of 24."
    } else if key == "h" {
        "Hothouse built: +2 meals every day from now on."
    } else if key == "p" {
        "Waited out the day; harvest in, crew fed. ${after.food.to_str()} meals stored."
    } else {
        tile = at(before.cells, target(before.pos, key))
        miners = 3 - before.farmers
        gained =
            if tile == ":" { "+${miners.to_str()} stone" }
            else if tile == "O" { "+${miners.to_str()} ore" }
            else if tile == "C" { "+${miners.to_str()} coal" }
            else if tile == "+" { "cache: +8 meals" }
            else if tile == "!" { "steam vent: up to 5 meals spoiled" }
            else if tile == "H" { "back at the hall" }
            else { "through the tunnel" }
        "Dug ${gained}. Day ${after.day.to_str()} of 24."
    }

gate_walls : Model -> U64
gate_walls = |m| if m.day < 12 { 1 } else if m.day < 18 { 2 } else { 3 }

gate_day : Model -> U64
gate_day = |m| if m.day < 12 { 12 } else if m.day < 18 { 18 } else { 24 }

# One contextual nudge, never a route: capped at 3 per game and
# each costs 15 score, kept through undo and restore.
hint_text : Model -> Str
hint_text = |m|
    if m.walls < gate_walls(m) and m.bars == 0 and (m.ore < 2 or m.coal < 1) {
        "Hint: shift fewer farmers onto food so more miners dig ore O and coal C, then forge a bar for the day ${gate_day(m).to_str()} wall."
    } else if m.walls < gate_walls(m) and m.bars == 0 {
        "Hint: forge a bar now (2 ore + 1 coal); the day ${gate_day(m).to_str()} deadline needs ${gate_walls(m).to_str()} wall(s)."
    } else if m.walls < gate_walls(m) and m.stone < 3 {
        "Hint: dig stone seams ':' - a wall section needs 3 stone + 1 bar before day ${gate_day(m).to_str()}."
    } else if m.walls < gate_walls(m) {
        "Hint: you can afford the wall; build it before day ${gate_day(m).to_str()}."
    } else if m.day >= 12 and m.coal < burn_of(m) * 6 {
        "Hint: winter burns ${burn_of(m).to_str()} coal a night for 6 nights; stockpile coal C while autumn lasts."
    } else if !m.house and m.stone >= 3 and m.ore >= 1 {
        "Hint: the hothouse (3 stone + 1 ore) is affordable and pays 2 meals a day."
    } else if m.food <= 6 and m.farmers < 2 {
        "Hint: meals are low; shift more of the crew onto farming before ordering a day."
    } else {
        "Hint: balance the crew - farmers feed everyone, miners stock the next wall; watch the DANGER line."
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = canonical(normalize(raw_key))
    if Str.starts_with(Str.trim(raw_key), "{") or key == "" {
        # Host capability beats and empty input are protocol noise,
        # not typed orders; they stay silent.
        m
    } else if !known(key) {
        reject(m, "Unknown order. Try wasd or ^<v>, shift, forge, build, hothouse, wait, hint, undo, help, next, reset.")
    } else if key == "reset" {
        start(m.valley)
    } else if key == "help" or key == "?" {
        { ..m, show_help: !m.show_help }
    } else if key == "next" {
        # After a verdict, climb to the next valley (harder winters
        # past valley 3); mid-game next explains itself instead.
        if m.phase == "in_progress" {
            reject(m, "Next valley unlocks after a verdict; reset restarts this valley at the same level.")
        } else {
            start(if m.valley >= 9 { 9 } else { m.valley + 1 })
        }
    } else if key == "undo" or key == "u" {
        if m.journal == "" {
            reject(m, "Nothing to undo yet; no shift has been ordered.")
        } else {
            undone = undo(m)
            { ..undone, show_help: Bool.False, notice: "Undid the last shift; back to day ${undone.day.to_str()}. Hint costs stay paid." }
        }
    } else if m.phase != "in_progress" {
        reject(m, "Game over (${m.phase}). undo to rewind, next for the next valley, or reset to rematch.")
    } else if key == "hint" {
        if m.hints >= 3 {
            reject(m, "No hints left: 3 already bought this game.")
        } else {
            bought = m.hints + 1
            { ..m, hints: bought, show_help: Bool.False, notice: "${hint_text(m)} (hint ${bought.to_str()}/3, -15 score)" }
        }
    } else if key == "x" {
        { ..m, farmers: (m.farmers + 1) % 3, show_help: Bool.False }
    } else if key == "p" {
        after = close_day(m, key)
        { ..after, show_help: Bool.False, notice: done_notice(m, key, after) }
    } else {
        worked = work(m, key)
        if worked == m {
            reject(m, blocked_why(m, key))
        } else {
            after = close_day(worked, key)
            { ..after, show_help: Bool.False, notice: done_notice(m, key, after) }
        }
    }
}

season : U64 -> Str
season = |day|
    if day < 6 { "Spring" } else if day < 12 { "Summer" } else if day < 18 { "Autumn" } else { "Winter" }

# A day per point, 25 a wall, 100 for surviving, 50 per valley
# level, minus 15 a hint (saturating, never below zero).
score_of : Model -> U64
score_of = |m| {
    earned = m.day + 25 * m.walls + (if m.phase == "survived" { 100 } else { 0 }) + 50 * level_of(m)
    cost = 15 * m.hints
    if earned >= cost { earned - cost } else { 0 }
}

# Name tonight's danger before the player commits the day.
warning : Model -> Str
warning = |m|
    if m.phase != "in_progress" {
        ""
    } else {
        tonight = m.food + m.farmers * yield_per_farmer(m.day) + (if m.house { 2 } else { 0 })
        deadline = if m.day + 1 == 12 and m.walls < 1 {
            "DANGER: quake tonight, wall needed!"
        } else if m.day + 1 == 18 and m.walls < 2 {
            "DANGER: avalanche tonight, 2 walls needed!"
        } else if m.day + 1 == 24 and m.walls < 3 {
            "DANGER: flood tonight, 3 walls needed!"
        } else if tonight < 3 {
            "DANGER: crew starves tonight - more farmers!"
        } else if m.day >= 18 and m.coal < burn_of(m) {
            "DANGER: not enough coal for tonight's cold (need ${burn_of(m).to_str()})!"
        } else if m.day >= 15 and m.day < 18 and m.coal < burn_of(m) * 6 {
            "Low coal: winter needs ${(burn_of(m) * 6).to_str()} coal in store, you have ${m.coal.to_str()}"
        } else if m.day >= 18 and m.coal < burn_of(m) * (24 - m.day) {
            "Low coal: ${(24 - m.day).to_str()} winter nights left at ${burn_of(m).to_str()} coal a night"
        } else {
            ""
        }
        deadline
    }

forecast : Model -> Str
forecast = |m|
    if m.phase == "survived" {
        "You held the pass!  next valley or reset"
    } else if m.phase != "in_progress" {
        "Lost: ${m.phase}  undo, next valley, or reset"
    } else if m.day < 12 {
        "Day 12 quake: need 1 wall"
    } else if m.day < 18 {
        "Day 18 snow: need 2 walls"
    } else {
        "Day 24 flood: need 3 walls"
    }

view : Model -> Str
view = |m| {
    labels = [
        "@ scouts   H hall",
        ": stone    O ore",
        "C coal     # cliff",
        "+ 8 meals  ! steam -5",
        ". tunnel",
        "Farms +${yield_per_farmer(m.day).to_str()} per head",
        "Winter burns ${burn_of(m).to_str()} coal/night",
    ]
    board = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| {
            pos = y * 9 + x
            ch = if m.pos == pos { "@" } else { at(m.cells, pos) }
            "${s}${ch}"
        })
        "${acc}\n ${line}   ${at(labels, y)}"
    })
    miners = 3 - m.farmers
    warm = if m.house { "+2 house" } else { "" }
    title = "EMBERHOLD  Valley ${m.valley.to_str()} Lv${(level_of(m) + 1).to_str()}  ${season(m.day)}  ${m.day.to_str()}/24 days  Score ${score_of(m).to_str()}"
    goal = "GOAL: survive 24 days - walls 1 by day 12, 2 by 18, 3 by 24; feed the crew, stock coal for winter."
    pantry = "Meals ${m.food.to_str()}/24  Coal ${m.coal.to_str()}  ${warm}"
    stores = "Stone ${m.stone.to_str()}  Ore ${m.ore.to_str()}  Bars ${m.bars.to_str()}  Walls ${m.walls.to_str()}/3"
    crew = "x Shift: ${m.farmers.to_str()} farm / ${miners.to_str()} mine"
    help =
        if m.show_help {
            "Help: turn-based survival puzzle. shift (x) reassigns the crew free; every other order spends a day, then farms produce and the crew eats 3 meals. Winter nights burn coal. hint buys advice (max 3, -15 score each); undo rewinds one shift; next climbs to a harder valley after a verdict; reset rematches this valley. Labels work bare or bracketed, any case. Send ? to close."
        } else {
            "Controls: wasd/arrows dig   x shift   p wait   ? help   -3 meals/day\nf Bar: 2 ore + 1 coal\nb Wall: 3 stone + 1 bar\nh Hothouse: 3 stone + 1 ore (+2/day)"
        }
    buttons = "Buttons: [^] [<] [v] [>] [shift] [forge] [build] [hothouse] [wait] [hint] [undo] [help] [next] [reset]"
    warn = warning(m)
    warn_line = if warn == "" { "" } else { "\n${warn}" }
    "${title}\n${goal}\n${forecast(m)}${warn_line}${board}\n${pantry}\n${stores}\n${crew}\n${m.notice}\n${help}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    score = score_of(m)
    summary = "Emberhold: ${m.phase} after ${m.day.to_str()} days with ${m.walls.to_str()} walls"
    result = RocJson.Object([
        { key: "app_id", value: RocJson.String("emberhold") },
        { key: "result_kind", value: RocJson.String("completion") },
        { key: "players", value: RocJson.Array([RocJson.String("warden")]) },
        { key: "score", value: RocJson.Number(score.to_str()) },
        { key: "outcome", value: RocJson.String(m.phase) },
        { key: "summary", value: RocJson.String(summary) },
    ])
    doc = RocJson.Object([
        { key: "day", value: RocJson.Number(m.day.to_str()) },
        { key: "walls", value: RocJson.Number(m.walls.to_str()) },
        { key: "farmers", value: RocJson.Number(m.farmers.to_str()) },
        { key: "food", value: RocJson.Number(m.food.to_str()) },
        { key: "ore", value: RocJson.Number(m.ore.to_str()) },
        { key: "stone", value: RocJson.Number(m.stone.to_str()) },
        { key: "bars", value: RocJson.Number(m.bars.to_str()) },
        { key: "coal", value: RocJson.Number(m.coal.to_str()) },
        { key: "hothouse", value: RocJson.Bool(m.house) },
        { key: "valley", value: RocJson.Number(m.valley.to_str()) },
        { key: "level", value: RocJson.Number((level_of(m) + 1).to_str()) },
        { key: "hints", value: RocJson.Number(m.hints.to_str()) },
        { key: "app_result", value: result },
    ])
    match RocJson.encode(doc) {
        Ok(text) => text
        Err(_) => crash "emberhold records are bounded and use only fixed labels and numbers"
    }
}

# E1, valley, (farmer count, action) per completed shift, current
# farmer count, plus an additive "!hints" suffix only when hints
# were bought, so pre-hint saves restore byte-identically. The base
# save fits in 52 bytes even after an arbitrary number of crew
# reassignments or rejected movement orders.
snapshot : Model -> Str
snapshot = |m| {
    suffix = if m.hints == 0 { "" } else { "!${m.hints.to_str()}" }
    "E1${m.valley.to_str()}${m.journal}${m.farmers.to_str()}${suffix}"
}

digit : List(U8), U64 -> U64
digit = |bytes, index|
    match letter(bytes, index) {
        "1" => 1
        "2" => 2
        "3" => 3
        "4" => 4
        "5" => 5
        "6" => 6
        "7" => 7
        "8" => 8
        "9" => 9
        _ => 0
    }

assign : Model, U64 -> Model
assign = |m, count|
    if m.phase == "in_progress" and count <= 2 { { ..m, farmers: count } } else { m }

# Replay, then require byte-for-byte agreement. Noncanonical digits,
# extra actions after a loss and impossible recipes all fail closed.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    total = List.len(bytes)
    has_suffix = total >= 6 and letter(bytes, total - 2) == "!"
    hints = if has_suffix { digit(bytes, total - 1) } else { 0 }
    n = if has_suffix { total - 2 } else { total }
    if n < 4 or n > 52 or n % 2 != 0 or hints > 3 or letter(bytes, 0) != "E" or letter(bytes, 1) != "1" {
        init(0)
    } else {
        begin = start(digit(bytes, 2))
        offsets = List.map_with_index(bytes, |_b, i| i)
        played = List.fold(offsets, begin, |m, i|
            if i >= 3 and i % 2 == 1 and i + 1 < n {
                update(assign(m, digit(bytes, i)), 1, letter(bytes, i + 1))
            } else {
                m
            }
        )
        result = { ..assign(played, digit(bytes, n - 1)), hints: hints }
        if snapshot(result) == text { result } else { init(0) }
    }
}

# Rule oracles: hand-counted balances, legal order boundaries and a
# full route through each seasonal gate. Each character is one key.
play : Model, Str -> Model
play = |begin, keys| {
    bytes = Str.to_utf8(keys)
    List.fold(List.map_with_index(bytes, |_b, i| letter(bytes, i)), begin, |m, k| update(m, 1, k))
}

expect {
    rejected = play(init(0), "fbhqxxx")
    rejected.day == 0 and rejected.farmers == 1 and Str.contains(rejected.notice, "Unknown order")
}
expect update(init(0), 0, "{\"cap\":\"time.tick\"}") == init(0)
expect target(9, "a") == 9 and target(17, "d") == 17 and target(0, "w") == 0 and target(62, "s") == 62
expect {
    camp = play(init(0), "dad")
    camp.day == 3 and camp.ore == 2 and camp.food == 10
}
expect {
    farm = play(init(0), "dwaah")
    farm.house and farm.food == 12 and farm.ore == 1 and farm.stone == 1 and update(farm, 1, "h").day == farm.day and Str.contains(update(farm, 1, "h").notice, "already built")
}
expect {
    hungry = play(init(0), "xxpppp")
    hungry.phase == "starved" and hungry.day == 4 and play(hungry, "xd").day == 4 and Str.contains(play(hungry, "xd").notice, "Game over")
}
expect play(init(0), "pppppppppppp").phase == "quake"
expect play(init(0), "wwaa").food == 10
expect play(init(0), "waa").food == 5
expect {
    camp = play(init(0), "aaa")
    update(camp, 1, "a").day == camp.day and Str.contains(update(camp, 1, "a").notice, "Cliff blocks")
}

summer = play(init(0), "xxdddxxfbwxaaaxxsxaa")
autumn = play(summer, "xxfbfbaw")
thaw = play(autumn, "awdwpp")
expect summer.day == 12 and summer.walls == 1 and summer.coal == 9 and summer.food == 0
expect play(summer, "xxpppppp").phase == "avalanche"
expect autumn.day == 18 and autumn.walls == 3 and autumn.coal == 7 and autumn.food == 6
expect close_day({ ..autumn, coal: 0 }, "p").phase == "frozen"
expect play({ ..autumn, walls: 2 }, "awdwpp").phase == "flood"
expect thaw.phase == "survived" and thaw.day == 24 and thaw.food == 4 and thaw.coal == 2
expect Str.contains(records(thaw), "\"score\":199")
expect update(thaw, 1, "reset") == init(0)

# Persistence oracle: exact state equality for reachable checkpoints,
# including an uncommitted worker assignment, and continuation parity.
expect List.all([0, 1, 2, 3], |seed| {
    camp = play(init(seed), "dwaax")
    restore(snapshot(camp)) == camp
})
expect restore(snapshot(thaw)) == thaw and List.len(Str.to_utf8(snapshot(thaw))) == 52
expect play(restore(snapshot(summer)), "xxfbfbawawdwpp") == thaw
expect restore("E111b1") == init(0) and restore("E113") == init(0) and restore("E214") == init(0)
expect restore("E111p") == init(0) and restore("bad") == init(0)

# Lane RY oracles: aliases canonicalise, undo rewinds one shift,
# next only after a verdict, warnings name tonight's danger.
expect update(init(0), 1, "east") == play(init(0), "d")
expect play(init(0), ">") == play(init(0), "d")
expect {
    camp = play(init(0), "dd")
    undone = update(camp, 1, "undo")
    undone.day == 1 and undone.journal == "1d" and update(undone, 1, "undo").day == 0
}
expect update(init(0), 1, "undo").day == 0 and Str.contains(update(init(0), 1, "undo").notice, "Nothing to undo")
expect update(init(0), 1, "next").day == 0 and Str.contains(update(init(0), 1, "next").notice, "unlocks after a verdict")
expect update(thaw, 1, "next") == init(1)
expect Str.contains(view(init(0)), "[forge]") and Str.contains(view(init(0)), "Score 0")
expect Str.contains(view({ ..init(0), day: 11, walls: 0 }), "DANGER: quake tonight")
expect Str.contains(view({ ..init(0), food: 0, farmers: 0 }), "starves tonight")
expect restore(snapshot(update(update(init(0), 1, "east"), 1, "shift"))) == play(init(0), "dx")

# Oracle: help toggles without mutating settlement state, keeps p bound to wait,
# clears on next action, and exposes Controls: legend and [help] button.
expect {
    helped = update(init(0), 1, "help")
    closed = update(helped, 1, "?")
    waited = update(helped, 1, "p")
    helped.show_help
        and helped.day == 0
        and closed == init(0)
        and !waited.show_help
        and waited.day == 1
        and Str.contains(view(helped), "Help: turn-based survival puzzle")
        and Str.contains(view(init(0)), "Controls: wasd/arrows dig")
        and Str.contains(view(init(0)), "[help]")
}

# Lane XA oracles: button labels verbatim, any case, bracketed or
# bare; every rejection explains itself and spends no day.
expect update(init(0), 1, " [East] ") == play(init(0), "d")
expect play(init(0), "D") == play(init(0), "d")
expect update(init(0), 1, "[shift]").farmers == 2
expect update(init(0), 1, "[wait]").day == 1
expect Str.contains(update(init(0), 1, "FORGE").notice, "Forge needs 2 ore")
expect Str.contains(update(init(0), 1, "[build]").notice, "Wall needs 3 stone")
expect Str.contains(update(init(0), 1, "Hothouse").notice, "Hothouse needs 3 stone")
expect {
    lost = update(init(0), 1, "jump")
    lost.day == 0 and Str.contains(lost.notice, "Unknown order")
}
expect Str.contains(view(init(0)), "GOAL: survive 24 days")
expect Str.contains(view(init(0)), "Buttons: [^] [<] [v] [>] [shift] [forge] [build] [hothouse] [wait] [hint] [undo] [help] [next] [reset]")

# Win and lose both reach a verdict notice; orders after it reject.
expect thaw.phase == "survived" and Str.contains(thaw.notice, "WIN:")
expect Str.contains(play(init(0), "xxpppp").notice, "LOSE: starved")

# Hints: capped at 3, -15 score each, never refunded by undo or
# restore; the suffix is additive and old saves still restore.
expect {
    hinted = update(summer, 1, "hint")
    hinted.hints == 1 and score_of(hinted) == 22 and Str.contains(hinted.notice, "Hint:")
        and restore(snapshot(hinted)).hints == 1
        and snapshot(restore(snapshot(hinted))) == snapshot(hinted)
}
expect {
    maxed = play(init(0), "d")
    bought = update(update(update(maxed, 1, "hint"), 1, "[HINT]"), 1, "hint")
    bought.hints == 3 and Str.contains(update(bought, 1, "hint").notice, "No hints left")
        and update(bought, 1, "undo").hints == 3
}
expect restore("E101d1") == play(init(0), "d")
expect restore("E101d1!9") == init(0) and restore("E101d1!0") == init(0)
expect restore(snapshot(update(play(init(0), "d"), 1, "hint"))) == { ..play(init(0), "d"), hints: 1 }

# Escalation: next climbs past valley 3 into harder winters, reset
# preserves the rung, and the ladder caps at valley 9.
expect update({ ..start(3), phase: "survived" }, 1, "next") == start(4)
expect level_of(start(4)) == 1 and burn_of(start(4)) == 2 and burn_of(start(8)) == 3
expect update(start(5), 1, "reset") == start(5)
expect update({ ..start(9), phase: "flood" }, 1, "[Next]") == start(9)
expect restore(snapshot(start(6))) == start(6)
