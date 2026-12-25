# Ten-pin bowling for four rotating seats. Each roll touches one
# scorecard. First and second bonuses belong to earlier frames.
import lib.RocText
import kit.Tape

Card : { total : U64, first : U64, second : U64, marks : Str }
Shot : { aim : U64, power : U64, spin : U64 }
Model : {
    seed : U64, humans : U64, difficulty : U64, seat : U64,
    frame : U64, ball : U64, fresh : Bool, pins : List(U64), cards : List(Card),
    shot : Shot, turns : List(U64), outcome : Str, notice : Str,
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

seats : List(U64)
seats = [1, 2, 3, 4]

empty_card : Card
empty_card = { total: 0, first: 0, second: 0, marks: "" }

default_shot : Shot
default_shot = { aim: 6, power: 2, spin: 0 }

# Pin columns from back row to front. The repeated columns are
# aligned pins at different depths, with separate pin numbers.
columns : List(U64)
columns = [0, 4, 8, 12, 2, 6, 10, 4, 8, 6]

rack : List(U64)
rack = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]

column : U64 -> U64
column = |i| match List.get(columns, i) {
    Ok(x) => x
    Err(_) => 6
}

init : U64 -> Model
init = |seed| {
    seed: seed % 100, humans: 1, difficulty: 2, seat: 1,
    frame: 1, ball: 1, fresh: Bool.True, pins: rack, cards: List.repeat(empty_card, 4),
    shot: default_shot, turns: [], outcome: "in_progress", notice: "Find the pocket beside the headpin.",
}

playing : Model -> Bool
playing = |m| m.outcome == "in_progress"

cpu : Model -> Bool
cpu = |m| playing(m) and m.seat > m.humans

card : Model, U64 -> Card
card = |m, seat| match List.get(m.cards, seat - 1) {
    Ok(found) => found
    Err(_) => empty_card
}

winner : Model -> Str
winner = |m| {
    best = List.fold(m.cards, 0, |n, c| if c.total > n { c.total } else { n })
    leaders = List.keep_if(seats, |i| card(m, i).total == best)
    match List.first(leaders) {
        Ok(i) => if List.len(leaders) == 1 { "p${i.to_str()}" } else { "draw" }
        Err(_) => "draw"
    }
}

# Every roll counts once for its own frame. An outstanding strike
# adds a second copy of the next two rolls, a spare just the next.
# Fill balls in the tenth are already part of that frame.
post : Card, U64, Bool, Bool, U64, Bool -> Card
post = |c, n, clear, fresh, frame, end_frame| {
    strike = fresh and n == 10
    mark = if strike { "X" } else if clear { "/" } else if n == 0 { "-" } else { n.to_str() }
    space = if end_frame and frame < 10 { " " } else { "" }
    {
        total: c.total + n * (1 + c.first),
        first: c.second + (if frame < 10 and clear { 1 } else { 0 }),
        second: if frame < 10 and strike { 1 } else { 0 },
        marks: "${c.marks}${mark}${space}",
    }
}

# In the tenth a first strike grants two more balls. After that
# strike, a non-strike leaves the remaining pins for the third.
done : U64, U64, Bool, Bool -> Bool
done = |frame, ball, fresh, clear|
    if frame < 10 { ball == 2 or clear }
    else if ball == 1 { Bool.False }
    else if ball == 2 { !fresh and !clear }
    else { Bool.True }

# Lane drift is 0..2 encoding one left, neutral, or one right.
# Flight is computed in a padded lane where 4..16 are playable.
drift : Model -> U64
drift = |m| (m.seed + m.frame + m.seat + m.ball + 1) % 3

impact : Model, Shot -> U64
impact = |m, shot| {
    centre = shot.aim + 3 + drift(m)
    bend = 4 - shot.power
    if shot.spin == 1 { centre + bend }
    else if shot.spin == 2 { centre - bend }
    else { centre }
}

remaining : Model, Shot -> List(U64)
remaining = |m, shot| {
    x = impact(m, shot)
    pocket = (x == 9 and shot.spin == 1) or (x == 11 and shot.spin == 2)
    if x < 4 or x > 16 { m.pins }
    else if List.len(m.pins) == 10 and shot.power == 3 and pocket { [] }
    else {
        radius = if shot.power == 1 { 1 } else if shot.power == 2 { 3 } else { 4 }
        List.keep_if(m.pins, |i| {
            p = column(i) + 4
            p + radius < x or p > x + radius
        })
    }
}

# Human and computer throws pass through the very same lane.
# Hard aims at an inward pocket most often and sweeps the spare.
computer : Model -> Shot
computer = |m| {
    r = (m.seed * 13 + m.frame * 7 + m.seat * 11 + m.ball * 3) % 31
    pocket = if m.difficulty == 3 { r % 4 != 0 } else { r % 5 == 0 }
    if m.difficulty == 1 or (m.difficulty == 2 and r % 6 == 1) {
        { aim: r % 13, power: 1 + r % 3, spin: (r / 3) % 3 }
    } else if List.len(m.pins) == 10 and pocket {
        right = r % 2 == 0
        aim = if right { 5 - drift(m) } else { 9 - drift(m) }
        { aim: aim, power: 3, spin: if right { 1 } else { 2 } }
    } else {
        first = match List.first(m.pins) {
            Ok(i) => column(i)
            Err(_) => 6
        }
        aim = if List.len(m.pins) == 10 { if r % 2 == 0 { 4 } else { 8 } }
            else if first < 6 { 2 } else { 10 }
        { aim: aim + 1 - drift(m), power: 3, spin: 0 }
    }
}

encode : Shot -> U64
encode = |s| s.aim + 13 * (s.power - 1) + 39 * s.spin

decode : U64 -> Shot
decode = |n| { aim: n % 13, power: 1 + (n / 13) % 3, spin: n / 39 }

roll : Model, U64 -> Model
roll = |m, code|
    if !playing(m) or code > 116 or (cpu(m) and code != encode(computer(m))) { m }
    else {
        shot = decode(code)
        pins = remaining(m, shot)
        n = List.len(m.pins) - List.len(pins)
        clear = List.is_empty(pins)
        end_frame = done(m.frame, m.ball, m.fresh, clear)
        result = post(card(m, m.seat), n, clear, m.fresh, m.frame, end_frame)
        cards = match List.set(m.cards, m.seat - 1, result) {
            Ok(updated) => updated
            Err(_) => m.cards
        }
        last = end_frame and m.frame == 10 and m.seat == 4
        next = end_frame and !last
        fresh = next or clear
        note = if clear and m.fresh { "Strike!" } else if clear { "Spare!" }
            else if n == 0 { "Miss" } else { "${n.to_str()} pins" }
        moved = {
            ..m, cards: cards, turns: List.append(m.turns, code),
            shot: default_shot, fresh: fresh, pins: if fresh { rack } else { pins },
            seat: if next { m.seat % 4 + 1 } else { m.seat },
            frame: if next and m.seat == 4 { m.frame + 1 } else { m.frame },
            ball: if next { 1 } else if last { m.ball } else { m.ball + 1 },
            notice: "P${m.seat.to_str()}  ${note}",
        }
        if last { { ..moved, outcome: winner(moved) } } else { moved }
    }

# Buttons, arrows, words and capitals all canonicalise to the
# single-letter keys, so the turn tape stays canonical.
canon : Str -> Str
canon = |key|
    if key == "<" or key == "left" or key == "A" { "a" }
    else if key == ">" or key == "right" or key == "D" { "d" }
    else if key == "^" or key == "up" or key == "power" or key == "W" { "w" }
    else if key == "down" or key == "spin" or key == "S" { "s" }
    else if key == "roll" or key == "enter" or key == "space" or key == "X" { "x" }
    else if key == "auto" or key == "B" { "b" }
    else if key == "cpu" or key == "C" { "c" }
    else if key == "humans" or key == "U" { "u" }
    else if key == "skill" or key == "V" { "v" }
    else { key }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    s = m.shot
    key = canon(raw)
    if pid == 0 { m }
    else if key == "reset" { { ..init(m.seed), humans: m.humans, difficulty: m.difficulty } }
    else if key == "next" or key == "rematch" {
        if playing(m) { m } else { { ..init(m.seed + 1), humans: m.humans, difficulty: m.difficulty } }
    }
    else if !playing(m) { m }
    else if key == "u" and List.is_empty(m.turns) { { ..m, humans: m.humans % 4 + 1 } }
    else if key == "v" and List.is_empty(m.turns) { { ..m, difficulty: m.difficulty % 3 + 1 } }
    else if cpu(m) { if key == "c" { roll(m, encode(computer(m))) } else { m } }
    else if key == "b" { roll(m, encode(computer(m))) }
    else if key == "x" { roll(m, encode(s)) }
    else if key == "a" and s.aim > 0 { { ..m, shot: { ..s, aim: s.aim - 1 } } }
    else if key == "d" and s.aim < 12 { { ..m, shot: { ..s, aim: s.aim + 1 } } }
    else if key == "w" { { ..m, shot: { ..s, power: 1 + s.power % 3 } } }
    else if key == "s" { { ..m, shot: { ..s, spin: (s.spin + 1) % 3 } } }
    else { m }
}

# Two characters represent a throw from 00 to B6. The header carries
# the setup and uncommitted shot. At most 4 * 21 rolls can be made.
pair : U64 -> Str
pair = |n|
    if n >= 110 { "B${(n - 110).to_str()}" }
    else if n >= 100 { "A${(n - 100).to_str()}" }
    else if n < 10 { "0${n.to_str()}" }
    else { n.to_str() }

digit : List(U8), U64 -> U64
digit = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b == 65 { 10 } else if b == 66 { 11 }
        else if b >= 48 and b <= 57 {
            match U64.from_str(RocText.text_of([b])) {
                Ok(n) => n
                Err(_) => 99
            }
        } else { 99 }
    Err(_) => 99
}

number : List(U8), U64 -> U64
number = |bytes, i| digit(bytes, i) * 10 + digit(bytes, i + 1)

snapshot : Model -> Str
snapshot = |m| {
    head = "L1${pair(m.seed)}${pair(m.humans)}${pair(m.difficulty)}${pair(encode(m.shot))}"
    List.fold(m.turns, head, |s, code| "${s}${pair(code)}")
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    if size < 10 or size > 178 or size % 2 != 0 {
        init(0)
    } else {
        humans = number(bytes, 4)
        difficulty = number(bytes, 6)
        pending = number(bytes, 8)
        if humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 or pending > 116 {
            init(0)
        } else {
            base = init(number(bytes, 2))
            start = { ..base, humans: humans, difficulty: difficulty }
            codes = List.map_with_index(List.repeat("", (size - 10) / 2), |_v, i| number(bytes, 10 + 2 * i))
            replay = List.fold(codes, start, roll)
            candidate = if playing(replay) and !cpu(replay) { { ..replay, shot: decode(pending) } } else { replay }
            if snapshot(candidate) == text { candidate } else { init(0) }
        }
    }
}

records : Model -> Str
records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, i| "${s}\"p${i.to_str()}\":${card(m, i).total.to_str()},")
    score = card(m, 1).total.to_str()
    result = "{\"app_id\":\"lantern-lanes\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${m.outcome}\",\"summary\":\"Lantern Lanes / ${m.outcome} / P1 ${score}\"}"
    "{${points}\"score\":${score},\"turns\":${List.len(m.turns).to_str()},\"frame\":${m.frame.to_str()},\"ball\":${m.ball.to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"app_result\":${result}}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

# Rows 0..3 hold the rack. Rows 4..8 preview the full released
# trajectory, including the drift and the selected hook.
tile : Model, U64, U64 -> Str
tile = |m, row, x|
    if row < 4 {
        margin = 2 * row
        if x < margin or x + margin > 12 or (x - margin) % 4 != 0 {
            " "
        } else {
            start = if row == 0 { 0 } else if row == 1 { 4 } else if row == 2 { 7 } else { 9 }
            pin = start + (x - margin) / 4
            if List.any(m.pins, |i| i == pin) { "O" } else { "." }
        }
    } else {
        target = impact(m, m.shot)
        spot = ((m.shot.aim + 4) * (row - 4) + target * (8 - row) + 2) / 4
        if row == 8 and x == m.shot.aim { "@" }
        else if (spot < 4 and x == 0) or (spot > 16 and x == 12) { "!" }
        else if spot == x + 4 { "+" }
        else { " " }
    }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_v, row| {
        cells = List.map_with_index(List.repeat("", 13), |_z, x| tile(m, row, x))
        line = Str.join_with(cells, "")
        "|${line}|"
    })
    board = Str.join_with(rows, "\n")
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    setup = "${m.humans.to_str()} human + ${(4 - m.humans).to_str()} CPU  ${level}"
    spin = if m.shot.spin == 1 { "Right" } else if m.shot.spin == 2 { "Left" } else { "Straight" }
    who = if playing(m) { "P${m.seat.to_str()}" } else if m.outcome == "draw" { "Draw" } else { "${m.outcome} wins" }
    scores = List.fold(seats, "", |s, i| "${s}P${i.to_str()} ${card(m, i).total.to_str()}  ")
    cards = List.fold(seats, "", |s, i| "${s}\nP${i.to_str()}  ${card(m, i).marks}")
    hint =
        if !playing(m) { "[next] rematch, new lane  [reset] same lane" }
        else if cpu(m) { "[cpu] computer roll" }
        else if List.is_empty(m.turns) { "[humans] [skill] before play\n[<] [>] [power] [spin] [roll] [auto]" }
        else { "[<] [>] [power] [spin] [roll] [auto]" }
    leader = if playing(m) and List.any(m.cards, |c| c.total > 0) { "  Leader: ${winner(m)}" } else { "" }
    controls = if playing(m) { "\nBall ${m.ball.to_str()}  Power ${m.shot.power.to_str()}  Spin ${spin}" } else { "" }
    "LANTERN LANES  ${who}  ${m.frame.to_str()}/10\n${board}\n${scores}${leader}\n${setup}${controls}\n${m.notice}\n${hint}${cards}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, k| update(state, 1, k))

# Scoring oracle: a double followed by a 7 and 2 is 27 + 19 + 9.
expect {
    a = post(empty_card, 10, Bool.True, Bool.True, 1, Bool.True)
    b = post(a, 10, Bool.True, Bool.True, 2, Bool.True)
    c = post(b, 7, Bool.False, Bool.True, 3, Bool.False)
    d = post(c, 2, Bool.False, Bool.False, 3, Bool.True)
    a.total == 10 and b.total == 30 and c.total == 51 and d.total == 55 and d.marks == "X X 72 "
}

# After a gutter ball the entire rack is still there but clearing
# it is a spare. An open tenth ends even if the first roll missed.
expect {
    a = post(empty_card, 0, Bool.False, Bool.True, 9, Bool.False)
    b = post(a, 10, Bool.True, Bool.False, 9, Bool.True)
    c = post(b, 9, Bool.False, Bool.True, 10, Bool.False)
    b.marks == "-/ " and c.total == 28
    and done(10, 2, Bool.False, Bool.False) and !done(10, 2, Bool.True, Bool.False)
    and !done(10, 2, Bool.False, Bool.True) and done(10, 3, Bool.True, Bool.True)
}

expect {
    start = init(0)
    strike = play(start, "aawsx")
    spare = play(start, "aawxdddx")
    strike.seat == 2 and cpu(strike) and card(strike, 1).marks == "X "
    and card(spare, 1).marks == "8/ " and card(spare, 1).total == 10
    and List.len(play(start, "x").pins) == 4 and play(start, "x").ball == 2
    and play(strike, "buvx") == strike and List.len(play(strike, "c").turns) == 2
    and play(start, "c?") == start and update(start, 0, "x") == start
    and Str.contains(records(strike), "\"cpu\":true") and Str.contains(records(spare), "\"p1\":10")
}

expect {
    start = init(0)
    side = play(start, "aaaaaaaaawss")
    pending = play(start, "uuuvddwws")
    side.shot.aim == 0 and tile(side, 4, 0) == "!" and remaining(side, side.shot) == rack
    and tile(start, 0, 4) == "O" and tile(start, 8, 6) == "@"
    and tile(play(start, "x"), 3, 6) == "."
    and play(start, "uuuuvvvwwwsss") == start and restore(snapshot(pending)) == pending
    and layout(start, 50, 30) == view(start) and Str.contains(wants(start), "subscribe")
}

# Full-match oracle: four players, each throwing twelve strikes.
expect {
    hot = play(init(0), "uuu")
    final = List.fold(List.repeat("", 48), hot, |m, _z| {
        shot = { aim: 5 - drift(m), power: 3, spin: 1 }
        roll(m, encode(shot))
    })
    final.outcome == "draw" and card(final, 1).total == 300 and card(final, 4).total == 300
    and final.frame == 10 and final.ball == 3 and List.len(final.turns) == 48
    and restore(snapshot(final)) == final and play(final, "cxb") == final
    and update(final, 1, "reset").humans == 4 and update(final, 1, "reset").seed == 0
    and update(final, 1, "next").seed == 1 and update(final, 1, "next").humans == 4
    and playing(update(final, 1, "next")) and update(init(0), 1, "next") == init(0)
    and restore("${snapshot(final)}00") == init(0)
}

# At each difficulty the computer and auto-roll must complete a game
# within 21 deliveries per seat, including fill balls in frame ten.
expect {
    List.all([1, 2, 3], |d| {
        base = init(9)
        start = { ..base, difficulty: d }
        final = List.fold(List.repeat("", 84), start, |m, _v| update(m, 1, if cpu(m) { "c" } else { "b" }))
        !playing(final) and !cpu(final) and restore(snapshot(final)) == final
        and List.all(final.cards, |c| c.total <= 300 and c.first == 0 and c.second == 0)
    })
}

expect {
    base = init(0)
    human = snapshot(play(base, "aawsx"))
    restore("bad") == base and restore("L101000219") == base and restore("L101010419") == base
    and restore("L1010102B7") == base and restore("L1010102190") == base
    and restore("${human}00") == base
    and pair(109) == "A9" and pair(116) == "B6" and encode(decode(116)) == 116
}

# Buttons/arrows/words drive the same shot as the letter keys.
expect {
    start = init(0)
    update(start, 1, "left") == play(start, "a") and update(start, 1, "<") == play(start, "a")
    and update(start, 1, "power") == play(start, "w") and update(start, 1, "spin") == play(start, "s")
    and update(start, 1, "roll") == play(start, "x") and update(start, 1, "X") == play(start, "x")
    and Str.contains(view(start), "[roll]") and Str.contains(view(play(start, "aawsx")), "Leader: p1")
    and update(play(start, "uu"), 1, "reset").humans == 3
}
