import lib.RocJson
import lib.RocText
import primitives.Cohort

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
    # Score debt from hints (escalating 10/20/40), undos (5 each)
    # and restarts (5, 10, 15...). Carried across reset and a
    # loss-retry, persisted in the snapshot suffix, so no route
    # wipes penalties or replays a revealed valley for free.
    debt : U64,
    restarts : U64,
    difficulty : Str,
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
        hints: 0, debt: 0, restarts: 0,
        difficulty: "normal",
    }
}

# Valley digits 0-3 are the four mirrored maps at level 0. Digits
# 4-7 and 8-9 replay those maps at levels 1 and 2, where each winter
# night burns one extra coal; next after a win climbs the ladder,
# a loss retries, and reset keeps the current rung. Host seeds still pick map seed % 4.
level_of : Model -> U64
level_of = |m| m.valley / 4

burn_of : Model -> U64
burn_of = |m| 1 + level_of(m)

start : U64 -> Model
start = |valley| { ..init(valley % 4), valley: valley }

# Escalating hint prices: the three hints cost 10, 20, then 40.
hint_total : U64 -> U64
hint_total = |hints| if hints == 0 { 0 } else if hints == 1 { 10 } else if hints == 2 { 30 } else { 70 }

hint_price : U64 -> U64
hint_price = |hints| if hints == 0 { 10 } else if hints == 1 { 20 } else { 40 }

cap_debt : U64 -> U64
cap_debt = |debt| if debt > 999 { 999 } else { debt }

# Reset / loss-retry: same valley, hints stay bought, debt carries,
# and a restart after real progress is charged 5, 10, 15... A
# pristine valley (no shifts, hints or debt) resets for free — but
# only before a verdict: a loss-retry always counts as a restart,
# even when the fallen valley happens to be otherwise untouched.
restart : Model -> Model
restart = |m|
    if m.day == 0 and m.hints == 0 and m.debt == 0 and m.restarts == 0 and m.phase == "in_progress" {
        start(m.valley)
    } else {
        count = if m.restarts >= 99 { 99 } else { m.restarts + 1 }
        charge = if m.journal == "" { 0 } else { 5 * count }
        fresh = start(m.valley)
        {
            ..fresh, hints: m.hints, debt: cap_debt(m.debt + charge), restarts: count,
            notice: "Restart ${count.to_str()} in valley ${m.valley.to_str()}: -${charge.to_str()} restart debt, hints stay bought, debt carries.",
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
        replayed = restore("E1${m.valley.to_str()}${kept}${digit(bytes, n - 2).to_str()}${snapshot_suffix(m)}")
        if replayed.journal == kept { replayed } else { m }
    }
}

# Every rejection is a loud ERROR, explains itself, and spends
# no day, meal, tape or score (only the notice line changes).
reject : Model, Str -> Model
reject = |m, why| { ..m, notice: "ERROR: ${why}", show_help: Bool.False }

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
        "WIN: the walls held and the crew survived all 24 days! Grade ${grade_of(after)}, score ${score_of(after).to_str()}. next for a harder valley, reset to rematch (restart debt applies)."
    } else if after.phase != "in_progress" {
        "LOSE: ${after.phase} on day ${after.day.to_str()}. Grade ${grade_of(after)}, score ${score_of(after).to_str()}. undo (-5 debt) to rewind, next retries this valley, or reset."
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

# One contextual nudge, never a route: capped at 3 per valley
# attempt-chain and priced 10/20/40 score debt, kept through
# undo, reset, loss-retry and restore.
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
id_cohort_base_update = |m, _pid, raw_key| {
    key = canonical(normalize(raw_key))
    if Str.starts_with(Str.trim(raw_key), "{") {
        # Host capability beats are protocol noise, not typed
        # orders; they stay silent. Empty typed input is junk.
        m
    } else if key == "" or Str.contains(key, " ") {
        reject(m, "Unknown order: send exactly one order, no extra words. Try wasd or ^<v>, shift, forge, build, hothouse, wait, hint, undo, help, next, reset.")
    } else if !known(key) {
        reject(m, "Unknown order. Try wasd or ^<v>, shift, forge, build, hothouse, wait, hint, undo, help, next, reset.")
    } else if key == "reset" {
        restart(m)
    } else if key == "help" or key == "?" {
        { ..m, show_help: !m.show_help }
    } else if key == "next" {
        # Only a win climbs to the next valley (harder winters
        # past valley 3) with a clean slate. A loss retries this
        # valley with hints/debt carried: losing can never farm
        # levels or their score bonus. Mid-game next rejects.
        if m.phase == "in_progress" {
            reject(m, "Next valley unlocks after a verdict; reset restarts this valley at the same level.")
        } else if m.phase == "survived" {
            start(if m.valley >= 9 { 9 } else { m.valley + 1 })
        } else {
            restart(m)
        }
    } else if key == "undo" or key == "u" {
        if m.journal == "" {
            reject(m, "Nothing to undo yet; no shift has been ordered.")
        } else {
            undone = undo(m)
            # Undo is a paid rewind, not a free oracle: 5 debt a
            # shift, so trial-and-error scouting costs score.
            { ..undone, debt: cap_debt(m.debt + 5), show_help: Bool.False, notice: "Undid the last shift (-5 debt); back to day ${undone.day.to_str()}. Hint costs stay paid." }
        }
    } else if m.phase != "in_progress" {
        reject(m, "Game over (${m.phase}). undo to rewind, next for the next valley, or reset to rematch.")
    } else if key == "hint" {
        if m.hints >= 3 {
            reject(m, "No hints left: 3 already bought this game.")
        } else {
            bought = m.hints + 1
            price = hint_price(m.hints)
            { ..m, hints: bought, debt: cap_debt(m.debt + price), show_help: Bool.False, notice: "${hint_text(m)} (hint ${bought.to_str()}/3, -${price.to_str()} score debt)" }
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

# A day per point, 25 a wall, and 100 + 50 per valley level for
# surviving (the level bonus is paid on the win, never banked by
# merely arriving), minus all debt (saturating, never below 0).
score_of : Model -> U64
score_of = |m| {
    earned = m.day + 25 * m.walls + (if m.phase == "survived" { 100 + 50 * level_of(m) } else { 0 })
    if earned >= m.debt { earned - m.debt } else { 0 }
}

# S-F grade against the clean-win par for this level. A loss is
# capped at E (a late loss) and usually F; no grade mid-game.
grade_of : Model -> Str
grade_of = |m|
    if m.phase == "survived" {
        par = 199 + 50 * level_of(m)
        score = score_of(m)
        if score + 4 >= par { "S" } else if score + 25 >= par { "A" } else if score + 55 >= par { "B" } else if score + 95 >= par { "C" } else { "D" }
    } else if m.phase == "in_progress" {
        "-"
    } else if m.day >= 18 {
        "E"
    } else {
        "F"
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
            "DANGER: low coal - winter needs ${(burn_of(m) * 6).to_str()} coal in store, you have ${m.coal.to_str()}"
        } else if m.day >= 18 and m.coal < burn_of(m) * (24 - m.day) {
            "DANGER: low coal - ${(24 - m.day).to_str()} winter nights left at ${burn_of(m).to_str()} coal a night"
        } else {
            "DANGER: none tonight; keep the next wall deadline in sight."
        }
        deadline
    }

forecast : Model -> Str
forecast = |m|
    if m.phase == "survived" {
        "You held the pass!  next valley or reset"
    } else if m.phase != "in_progress" {
        "Lost: ${m.phase}  undo (-5 debt), next retries this valley, or reset"
    } else if m.day < 12 {
        "Day 12 quake: need 1 wall"
    } else if m.day < 18 {
        "Day 18 snow: need 2 walls"
    } else {
        "Day 24 flood: need 3 walls"
    }

# State-aware buttons: every label shown is a verbatim command
# the parser accepts AND that can succeed right now. Blocked
# steps, unaffordable recipes, spent hints, an empty undo stack,
# mid-game next and all play orders after a verdict are hidden.
can_step : Model, Str -> Bool
can_step = |m, key| {
    dest = target(m.pos, key)
    dest != m.pos and at(m.cells, dest) != "#"
}

buttons_of : Model -> Str
buttons_of = |m|
    if m.phase != "in_progress" {
        "Buttons: [undo] [next] [reset]"
    } else {
        north = if can_step(m, "w") { " [^]" } else { "" }
        west = if can_step(m, "a") { " [<]" } else { "" }
        south = if can_step(m, "s") { " [v]" } else { "" }
        east = if can_step(m, "d") { " [>]" } else { "" }
        forge = if m.ore >= 2 and m.coal >= 1 { " [forge]" } else { "" }
        build = if m.stone >= 3 and m.bars >= 1 and m.walls < 3 { " [build]" } else { "" }
        house_btn = if m.stone >= 3 and m.ore >= 1 and !m.house { " [hothouse]" } else { "" }
        hint_btn = if m.hints < 3 { " [hint]" } else { "" }
        undo_btn = if m.journal != "" { " [undo]" } else { "" }
        reset_btn = if m.journal != "" or m.hints > 0 { " [reset]" } else { "" }
        "Buttons:${north}${west}${south}${east} [shift]${forge}${build}${house_btn} [wait]${hint_btn}${undo_btn} [help]${reset_btn}"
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
    title = "EMBERHOLD  Valley ${m.valley.to_str()} Lv${(level_of(m) + 1).to_str()}  ${season(m.day)}  ${m.day.to_str()}/24 days  Score ${score_of(m).to_str()}  Grade ${grade_of(m)}  Debt ${m.debt.to_str()}"
    goal = "GOAL: survive 24 days - walls 1 by day 12, 2 by 18, 3 by 24; feed the crew, stock coal for winter."
    pantry = "Meals ${m.food.to_str()}/24  Coal ${m.coal.to_str()}  ${warm}"
    stores = "Stone ${m.stone.to_str()}  Ore ${m.ore.to_str()}  Bars ${m.bars.to_str()}  Walls ${m.walls.to_str()}/3"
    crew = "x Shift: ${m.farmers.to_str()} farm / ${miners.to_str()} mine"
    help =
        if m.show_help {
            "Help: turn-based survival puzzle. shift (x) reassigns the crew free; every other order spends a day, then farms produce and the crew eats 3 meals. Winter nights burn coal. hint buys advice (max 3, debt 10/20/40); undo rewinds one shift (-5 debt); a win lets next climb to a harder valley, a loss makes next retry this one; reset rematches this valley and restarts are charged debt that carries. Labels work bare or bracketed, any case. Send ? to close."
        } else {
            "Controls: wasd/arrows dig   x shift   p wait   ? help   -3 meals/day\nf Bar: 2 ore + 1 coal\nb Wall: 3 stone + 1 bar\nh Hothouse: 3 stone + 1 ore (+2/day)"
        }
    buttons = buttons_of(m)
    warn = warning(m)
    warn_line = if m.phase == "in_progress" { "\n${warn}" } else { "" }
    "${title}\n${goal}\n${forecast(m)}${warn_line}${board}\n${pantry}\n${stores}\n${crew}\n${m.notice}\n${help}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |id_ce_rem, id_ce_needle, id_ce_diff, id_ce_acc|
    match Str.split_first(id_ce_rem, id_ce_needle) {
        Err(_) => "${id_ce_acc}${id_ce_rem}"
        Ok(id_ce_parts) => {
            id_ce_after = Str.trim_start(id_ce_parts.after)
            id_ce_bytes = Str.to_utf8(id_ce_after)
            id_ce_parsed = id_scan_u64_digits(id_ce_bytes, 0, 0)
            if id_ce_parsed.digits == 0 {
                id_scale_json_u64_all(id_ce_parts.after, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}")
            } else {
                id_ce_scaled = Cohort.difficulty_score_bonus(id_ce_parsed.value, id_ce_diff)
                id_ce_rest = match Str.from_utf8(List.drop_first(id_ce_bytes, id_ce_parsed.digits)) {
                    Ok(id_ce_s) => id_ce_s
                    Err(_) => ""
                }
                id_scale_json_u64_all(id_ce_rest, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}${U64.to_str(id_ce_scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                id_ce_digit = (b - 48).to_u64()
                id_ce_next = if acc > 1844674407370955160 { acc } else { acc * 10 + id_ce_digit }
                id_scan_u64_digits(bytes, idx + 1, id_ce_next)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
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
        { key: "debt", value: RocJson.Number(m.debt.to_str()) },
        { key: "restarts", value: RocJson.Number(m.restarts.to_str()) },
        { key: "grade", value: RocJson.String(grade_of(m)) },
        { key: "app_result", value: result },
    ])
    match RocJson.encode(doc) {
        Ok(text) => text
        Err(_) => crash "emberhold records are bounded and use only fixed labels and numbers"
    }
}

# E1, valley, (farmer count, action) per completed shift, current
# farmer count, plus a suffix only when penalties exist. The
# legacy "!hints" suffix (debt exactly the hint prices, no
# restarts) still restores and re-encodes byte-identically; any
# extra debt/restarts use the extended fixed-width
# "!h" + 3-digit debt + 2-digit restarts form. The base save
# fits in 52 bytes even after arbitrary crew reassignments.
pad3 : U64 -> Str
pad3 = |n| if n < 10 { "00${n.to_str()}" } else if n < 100 { "0${n.to_str()}" } else { n.to_str() }

snapshot_suffix : Model -> Str
snapshot_suffix = |m|
    if m.debt == hint_total(m.hints) and m.restarts == 0 {
        if m.hints == 0 { "" } else { "!${m.hints.to_str()}" }
    } else {
        "!${m.hints.to_str()}${pad3(m.debt)}${RocText.zero_pad(m.restarts, 2)}"
    }

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |id_ce_raw, id_ce_difficulty| {
    id_ce_d = Cohort.normalize_difficulty(id_ce_difficulty)
    if id_ce_d == "normal" {
        id_ce_raw
    } else {
        id_ce_trimmed = Str.trim(id_ce_raw)
        if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
            if Str.contains(id_ce_trimmed, "\"difficulty\":") {
                id_ce_raw
            } else {
                id_ce_prefix = Str.drop_suffix(id_ce_trimmed, "}")
                id_ce_sep = if Str.trim(id_ce_prefix) == "{" { "" } else { "," }
                "${id_ce_prefix}${id_ce_sep}\"difficulty\":\"${id_ce_d}\"}"
            }
        } else if Str.contains(id_ce_raw, "|diff=") {
            id_ce_raw
        } else {
            "${id_ce_raw}|diff=${id_ce_d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(id_ce_parts.after)
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, ",\"difficulty\":\"") {
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Ok(id_ce_rest) => if id_ce_rest.after == "}" { "${id_ce_parts.before}}" } else { id_ce_raw }
                    Err(_) => id_ce_raw
                }
            Err(_) =>
                match Str.split_last(id_ce_trimmed, "{\"difficulty\":\"") {
                    Ok(id_ce_parts) =>
                        if id_ce_parts.before == "" {
                            match Str.split_first(id_ce_parts.after, "\"") {
                                Ok(id_ce_rest) => if id_ce_rest.after == "}" { "{}" } else { id_ce_raw }
                                Err(_) => id_ce_raw
                            }
                        } else {
                            id_ce_raw
                        }
                    Err(_) => id_ce_raw
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => id_ce_raw
            Ok(id_ce_parts) => id_ce_parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| "E1${m.valley.to_str()}${m.journal}${m.farmers.to_str()}${snapshot_suffix(m)}"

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

# Replay, then require byte-for-byte agreement. Noncanonical
# digits, extra actions after a loss, impossible recipes and
# underpaid hint debt (debt below the hint prices) fail closed.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    total = List.len(bytes)
    offsets = List.map_with_index(bytes, |_b, i| i)
    bang = List.fold(offsets, total, |found, i|
        if found == total and letter(bytes, i) == "!" { i } else { found }
    )
    n = bang
    suffix_len = total - n
    hints = if suffix_len >= 2 { digit(bytes, n + 1) } else { 0 }
    debt = if suffix_len == 0 { 0 } else if suffix_len == 2 { hint_total(hints) } else if suffix_len == 7 { 100 * digit(bytes, n + 2) + 10 * digit(bytes, n + 3) + digit(bytes, n + 4) } else { 0 }
    restarts = if suffix_len == 7 { 10 * digit(bytes, n + 5) + digit(bytes, n + 6) } else { 0 }
    suffix_ok = suffix_len == 0 or (suffix_len == 2 and hints >= 1 and hints <= 3) or (suffix_len == 7 and hints <= 3 and debt >= hint_total(hints))
    if n < 4 or n > 52 or n % 2 != 0 or !suffix_ok or letter(bytes, 0) != "E" or letter(bytes, 1) != "1" {
        init(0)
    } else {
        begin = start(digit(bytes, 2))
        played = List.fold(offsets, begin, |m, i|
            if i >= 3 and i % 2 == 1 and i + 1 < n {
                update(assign(m, digit(bytes, i)), 1, letter(bytes, i + 1))
            } else {
                m
            }
        )
        result = { ..assign(played, digit(bytes, n - 1)), hints: hints, debt: debt, restarts: restarts }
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
expect update(thaw, 1, "reset").day == 0 and update(thaw, 1, "reset").restarts == 1 and update(thaw, 1, "reset").debt == 5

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
expect !Str.contains(view(init(0)), "[forge]") and Str.contains(view(init(0)), "Score 0")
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
expect Str.contains(view(init(0)), "Buttons: [^] [<] [v] [>] [shift] [wait] [hint] [help]")

# Win and lose both reach a verdict notice; orders after it reject.
expect thaw.phase == "survived" and Str.contains(thaw.notice, "WIN:")
expect Str.contains(play(init(0), "xxpppp").notice, "LOSE: starved")

# Hints: capped at 3, escalating 10/20/40 debt, never refunded
# by undo or restore; the suffix is additive, old saves restore.
expect {
    hinted = update(summer, 1, "hint")
    hinted.hints == 1 and hinted.debt == 10 and score_of(hinted) == 27 and Str.contains(hinted.notice, "Hint:")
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
expect restore(snapshot(update(play(init(0), "d"), 1, "hint"))) == { ..play(init(0), "d"), hints: 1, debt: 10 }

# Escalation: next climbs past valley 3 into harder winters, reset
# preserves the rung, and the ladder caps at valley 9.
expect update({ ..start(3), phase: "survived" }, 1, "next") == start(4)
expect level_of(start(4)) == 1 and burn_of(start(4)) == 2 and burn_of(start(8)) == 3
expect update(start(5), 1, "reset") == start(5)
expect update({ ..start(9), phase: "flood" }, 1, "[Next]").valley == 9 and update({ ..start(9), phase: "flood" }, 1, "[Next]").restarts == 1
expect restore(snapshot(start(6))) == start(6)

# Lane IW oracles: state-aware verbatim buttons, escalating debt
# that survives reset/loss-retry/undo/restore, loss never climbs
# or banks level score, grades, and junk as loud zero-change ERROR.
expect {
    stocked = { ..init(0), ore: 2, coal: 1, stone: 3, bars: 1 }
    Str.contains(view(stocked), "[forge] [build] [hothouse] [wait]")
        and !Str.contains(view(init(0)), "[next]")
        and !Str.contains(view(init(0)), "[undo]")
        and !Str.contains(view({ ..init(0), hints: 3 }), "[hint]")
        and Str.contains(view(thaw), "Buttons: [undo] [next] [reset]")
        and !Str.contains(view(thaw), "[forge]")
        and Str.contains(view(play(init(0), "d")), "[undo]")
}
expect {
    priced = update(update(update(init(0), 1, "hint"), 1, "hint"), 1, "hint")
    priced.debt == 70 and Str.contains(update(priced, 1, "hint").notice, "ERROR:")
        and update(update(priced, 1, "reset"), 1, "hint").hints == 3
        and Str.contains(update(update(priced, 1, "reset"), 1, "hint").notice, "No hints left")
}
expect {
    hinted = update(play(init(0), "d"), 1, "hint")
    rematch = update(hinted, 1, "reset")
    rematch.day == 0 and rematch.hints == 1 and rematch.debt == 15 and rematch.restarts == 1
        and update(rematch, 1, "hint").debt == 35
        and restore(snapshot(rematch)).debt == 15 and restore(snapshot(rematch)).restarts == 1
        and snapshot(restore(snapshot(rematch))) == snapshot(rematch)
}
expect {
    lost = play(init(0), "xxpppp")
    retry = update(lost, 1, "next")
    lost.phase == "starved" and retry.valley == 0 and retry.day == 0
        and retry.restarts == 1 and retry.debt == 5 and score_of(retry) == 0
        and score_of(start(9)) == 0 and grade_of(lost) == "F"
}
expect {
    camp = play(init(0), "dd")
    undone = update(camp, 1, "undo")
    undone.debt == 5 and update(undone, 1, "undo").debt == 10
        and restore(snapshot(undone)).debt == 5 and snapshot(restore(snapshot(undone))) == snapshot(undone)
        and grade_of(thaw) == "S" and Str.contains(records(thaw), "\"grade\":\"S\"")
        and grade_of(play(summer, "xxpppppp")) == "E"
}
expect List.all(["east now", "forge forge", "xyz", "w2", "", "  ", "[east] extra"], |junk| {
    after = update(init(0), 1, junk)
    after.day == 0 and after.journal == "" and after.pos == 31 and after.food == 10
        and score_of(after) == 0 and Str.contains(after.notice, "ERROR:")
})
expect {
    won = play(init(0), "xxdddxxfbwxaaaxxsxaaxxfbfbawawdwpp")
    quaked = play(init(0), "pppppppppppp")
    won.phase == "survived" and won.day == 24 and grade_of(won) == "S"
        and quaked.phase == "quake" and grade_of(quaked) == "F"
        and Str.contains(view(init(0)), "DANGER: none tonight")
}
expect restore("E101d1!1").hints == 1 and restore("E101d1!1").debt == 10 and snapshot(restore("E101d1!1")) == "E101d1!1"
expect restore("E101d1!100000") == init(0) and restore("E101d1!101501") == { ..play(init(0), "d"), hints: 1, debt: 15, restarts: 1 }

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

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    id_ce_sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(id_ce_sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(id_ce_sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(id_ce_sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
