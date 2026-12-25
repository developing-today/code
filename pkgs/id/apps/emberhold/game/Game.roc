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
    }
}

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
    coal = if cold and m.coal > 0 { m.coal - 1 } else { m.coal }
    phase = if total < 3 {
        "starved"
    } else if cold and m.coal == 0 {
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
    else if key == "hothouse" { "h" }
    else if key == "wait" or key == "pass" { "p" }
    else { key }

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
        replayed = restore("E1${m.valley.to_str()}${kept}${digit(bytes, n - 2).to_str()}")
        if replayed.journal == kept { replayed } else { m }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = canonical(raw_key)
    if key == "reset" {
        init(m.valley)
    } else if key == "help" or key == "?" {
        { ..m, show_help: !m.show_help }
    } else if key == "next" {
        # After a verdict, sail to the next valley instead of replaying
        # the same seed; mid-game next is a no-op.
        if m.phase == "in_progress" { m } else { init(m.valley + 1) }
    } else if key == "undo" or key == "u" {
        { ..undo(m), show_help: Bool.False }
    } else if m.phase != "in_progress" {
        m
    } else if key == "x" {
        { ..m, farmers: (m.farmers + 1) % 3, show_help: Bool.False }
    } else if key == "p" {
        { ..close_day(m, key), show_help: Bool.False }
    } else {
        next = work(m, key)
        if next == m { m } else { { ..close_day(next, key), show_help: Bool.False } }
    }
}

season : U64 -> Str
season = |day|
    if day < 6 { "Spring" } else if day < 12 { "Summer" } else if day < 18 { "Autumn" } else { "Winter" }

score_of : Model -> U64
score_of = |m| m.day + 25 * m.walls + (if m.phase == "survived" { 100 } else { 0 })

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
        } else if m.day >= 18 and m.coal == 0 {
            "DANGER: no coal for tonight's cold!"
        } else if m.day >= 15 and m.coal <= 24 - m.day {
            "Low coal: winter needs ${ (24 - m.day).to_str() } more nights"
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
        "Winter burns 1 coal",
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
    title = "EMBERHOLD  ${season(m.day)}  ${m.day.to_str()}/24 days  Score ${score_of(m).to_str()}"
    pantry = "Meals ${m.food.to_str()}/24  Coal ${m.coal.to_str()}  ${warm}"
    stores = "Stone ${m.stone.to_str()}  Ore ${m.ore.to_str()}  Bars ${m.bars.to_str()}  Walls ${m.walls.to_str()}/3"
    crew = "x Shift: ${m.farmers.to_str()} farm / ${miners.to_str()} mine"
    help =
        if m.show_help {
            "Help: turn-based survival puzzle. Only orders advance a day (p waits). Send ? to close."
        } else {
            "Controls: wasd/arrows dig   x shift   p wait   ? help   -3 meals/day\nf Bar: 2 ore + 1 coal\nb Wall: 3 stone + 1 bar\nh Hothouse: 3 stone + 1 ore (+2/day)"
        }
    buttons = "[^] [<] [v] [>] [shift] [forge] [build] [hothouse] [wait] [undo] [help] [next] [reset]"
    warn = warning(m)
    warn_line = if warn == "" { "" } else { "\n${warn}" }
    "${title}\n${forecast(m)}${warn_line}${board}\n${pantry}\n${stores}\n${crew}\n${help}\n${buttons}"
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
        { key: "app_result", value: result },
    ])
    match RocJson.encode(doc) {
        Ok(text) => text
        Err(_) => crash "emberhold records are bounded and use only fixed labels and numbers"
    }
}

# E1, valley, (farmer count, action) per completed shift, current
# farmer count. The complete save fits in 52 bytes even after an
# arbitrary number of crew reassignments or rejected movement orders.
snapshot : Model -> Str
snapshot = |m| "E1${m.valley.to_str()}${m.journal}${m.farmers.to_str()}"

digit : List(U8), U64 -> U64
digit = |bytes, index|
    match letter(bytes, index) {
        "1" => 1
        "2" => 2
        "3" => 3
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
    n = List.len(bytes)
    if n < 4 or n > 52 or n % 2 != 0 {
        init(0)
    } else {
        start = init(digit(bytes, 2))
        offsets = List.map_with_index(bytes, |_b, i| i)
        played = List.fold(offsets, start, |m, i|
            if i >= 3 and i % 2 == 1 and i + 1 < n {
                update(assign(m, digit(bytes, i)), 1, letter(bytes, i + 1))
            } else {
                m
            }
        )
        result = assign(played, digit(bytes, n - 1))
        if snapshot(result) == text { result } else { init(0) }
    }
}

# Rule oracles: hand-counted balances, legal order boundaries and a
# full route through each seasonal gate. Each character is one key.
play : Model, Str -> Model
play = |start, keys| {
    bytes = Str.to_utf8(keys)
    List.fold(List.map_with_index(bytes, |_b, i| letter(bytes, i)), start, |m, k| update(m, 1, k))
}

expect play(init(0), "fbhqxxx") == init(0)
expect update(init(0), 0, "{\"cap\":\"time.tick\"}") == init(0)
expect target(9, "a") == 9 and target(17, "d") == 17 and target(0, "w") == 0 and target(62, "s") == 62
expect {
    camp = play(init(0), "dad")
    camp.day == 3 and camp.ore == 2 and camp.food == 10
}
expect {
    farm = play(init(0), "dwaah")
    farm.house and farm.food == 12 and farm.ore == 1 and farm.stone == 1 and update(farm, 1, "h") == farm
}
expect {
    hungry = play(init(0), "xxpppp")
    hungry.phase == "starved" and hungry.day == 4 and play(hungry, "xd") == hungry
}
expect play(init(0), "pppppppppppp").phase == "quake"
expect play(init(0), "wwaa").food == 10
expect play(init(0), "waa").food == 5
expect {
    camp = play(init(0), "aaa")
    update(camp, 1, "a") == camp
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
expect update(init(0), 1, "undo") == init(0)
expect update(init(0), 1, "next") == init(0)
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
