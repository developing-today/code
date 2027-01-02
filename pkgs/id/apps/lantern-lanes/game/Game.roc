# Ten-pin bowling for four rotating seats. Each roll touches one
# scorecard. First and second bonuses belong to earlier frames.
import lib.RocText
import kit.Tape
import primitives.Cohort

Card : { total : U64, first : U64, second : U64, marks : Str }
Shot : { aim : U64, power : U64, spin : U64 }
Model : {
    seed : U64, humans : U64, difficulty : U64, seat : U64,
    frame : U64, ball : U64, fresh : Bool, pins : List(U64), cards : List(Card),
    shot : Shot, turns : List(U64), outcome : Str, notice : Str, assists : U64,
    series : U64, carry_score : U64, endless : Bool,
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
    shot: default_shot, turns: [], outcome: "in_progress", notice: "Find the pocket beside the headpin.", assists: 0,
    series: 1, carry_score: 0, endless: Bool.False,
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

leader_total : Model -> U64
leader_total = |m| List.fold(m.cards, 0, |n, c| if c.total > n { c.total } else { n })

leader_seat : Model -> U64
leader_seat = |m| match List.first(List.keep_if(seats, |i| card(m, i).total == leader_total(m))) {
    Ok(i) => i
    Err(_) => 0
}

leader_count : Model -> U64
leader_count = |m| List.len(List.keep_if(seats, |i| card(m, i).total == leader_total(m)))

# Grade is judged on the best human seat, so a CPU rout still
# grades the human card. Marks are shown in the goal line.
best_human : Model -> U64
best_human = |m| List.fold(seats, 0, |n, i| if i <= m.humans and card(m, i).total > n { card(m, i).total } else { n })

# Human [hint]/[auto] assists: at most 3 per match, each costs
# 5 grade points off the best human total (raw card untouched).
effective_human : Model -> U64
effective_human = |m| {
    best = best_human(m)
    cost = 5 * m.assists
    if cost >= best { 0 } else { best - cost }
}

grade_of : U64 -> Str
grade_of = |total|
    if total >= 240 { "S" }
    else if total >= 180 { "A" }
    else if total >= 140 { "B" }
    else if total >= 100 { "C" }
    else if total >= 60 { "D" }
    else { "E" }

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
        detail = if clear { "" } else { " - ${List.len(pins).to_str()} standing" }
        finale = if last { " Match over." } else { "" }
        moved = {
            ..m, cards: cards, turns: List.append(m.turns, code),
            # Keep the thrown line as the next starting aim instead
            # of resetting it; snapshot stores it as the pending shot.
            shot: shot, fresh: fresh, pins: if fresh { rack } else { pins },
            seat: if next { m.seat % 4 + 1 } else { m.seat },
            frame: if next and m.seat == 4 { m.frame + 1 } else { m.frame },
            ball: if next { 1 } else if last { m.ball } else { m.ball + 1 },
            notice: "P${m.seat.to_str()}  ${note}${detail}${finale}",
        }
        if last {
            if m.endless {
                next_series = m.series + 1
                next_diff = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
                banked = m.carry_score + best_human(moved)
                {
                    ..init(m.seed + 1),
                    humans: m.humans,
                    difficulty: next_diff,
                    series: next_series,
                    carry_score: banked,
                    endless: Bool.True,
                    notice: "Series ${m.series.to_str()} complete! Endless Series ${next_series.to_str()} (Skill ${next_diff.to_str()}) - ${banked.to_str()} pts banked!",
                }
            } else {
                { ..moved, outcome: winner(moved) }
            }
        } else { moved }
    }

# Buttons, arrows, words and capitals all canonicalise to the
# single-letter keys, so the turn tape stays canonical. Matching is
# whole-word only: an unknown word never decomposes into key presses.
lower : Str -> Str
lower = |key| RocText.text_of(List.map(Str.to_utf8(key), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

canon : Str -> Str
canon = |raw| {
    key = lower(raw)
    if key == "<" or key == "left" or key == "arrowleft" or key == "a" { "a" }
    else if key == ">" or key == "right" or key == "arrowright" or key == "d" { "d" }
    else if key == "^" or key == "up" or key == "arrowup" or key == "power" or key == "w" { "w" }
    else if key == "down" or key == "arrowdown" or key == "spin" or key == "s" { "s" }
    else if key == "roll" or key == "bowl" or key == "throw" or key == "enter" or key == "space" or key == " " or key == "x" { "x" }
    else if key == "auto" or key == "b" { "b" }
    else if key == "cpu" or key == "c" { "c" }
    else if key == "humans" or key == "players" or key == "u" { "u" }
    else if key == "skill" or key == "difficulty" or key == "v" { "v" }
    else if key == "reset" or key == "restart" or key == "r" { "reset" }
    else if key == "next" or key == "rematch" or key == "again" or key == "n" { "next" }
    else if key == "hint" or key == "help" or key == "h" or key == "?" { "hint" }
    else if key == "endless" or key == "e" { "endless" }
    else { key }
}

spin_name : U64 -> Str
spin_name = |spin| if spin == 1 { "Right" } else if spin == 2 { "Left" } else { "Straight" }

# The exact line a paid hint recommends: right pocket on a full
# rack (impact 9), otherwise a full-power sweep of the side the
# first standing pin is on. Auto bowls the computer line instead.
suggested : Model -> Shot
suggested = |m|
    if List.len(m.pins) == 10 { { aim: 5 - drift(m), power: 3, spin: 1 } }
    else {
        first = match List.first(m.pins) {
            Ok(i) => column(i)
            Err(_) => 6
        }
        base = if first < 6 { 2 } else { 10 }
        { aim: base + 1 - drift(m), power: 3, spin: 0 }
    }

hint_text : Model -> Str
hint_text = |m|
    if !playing(m) {
        "Hint: [next] rematch on a new lane at skill+1 (capped Hard, humans kept), [reset] same lane/setup; chase grade S at 240. (free)"
    } else if cpu(m) {
        "Hint: CPU seat - [cpu] or [auto] rolls it free; watch its line to read the drift. (free)"
    } else {
        shot = suggested(m)
        gutter = if impact(m, m.shot) < 4 or impact(m, m.shot) > 16 { "that line gutters (!) - " } else { "" }
        kind = if List.len(m.pins) == 10 { "strike pocket" } else { "spare sweep (a split may still leave pins)" }
        "Hint: ${gutter}try Aim ${shot.aim.to_str()} Power 3 Spin ${spin_name(shot.spin)} for the ${kind}. (assist ${(m.assists + 1).to_str()}/3, -5 grade points)"
    }

danger_text : Model -> Str
danger_text = |m|
    if !playing(m) { "DANGER: none - match decided; [next] escalates skill, [reset] replays this lane" }
    else if !cpu(m) and (impact(m, m.shot) < 4 or impact(m, m.shot) > 16) {
        "DANGER: gutter line - move aim or change hook before [roll]"
    } else if m.frame == 10 {
        "DANGER: tenth-frame finale - strikes and spares earn fill balls"
    } else if m.frame >= 8 and leader_seat(m) > m.humans and leader_total(m) > best_human(m) {
        "DANGER: CPU leads the best human by ${(leader_total(m) - best_human(m)).to_str()} in the closing frames"
    } else if m.frame >= 8 {
        "DANGER: closing frames - spares and bonus balls swing the lead"
    } else if !cpu(m) and !m.fresh and List.len(m.pins) <= 3 {
        "DANGER: spare chance - ${List.len(m.pins).to_str()} standing, cover it for the bonus"
    } else { "DANGER: open frames leak bonus chains - strikes/spares compound and rivals punish misses" }

stage_text : Model -> Str
stage_text = |m|
    if !playing(m) { "Stage: match over" }
    else if m.frame <= 3 { "Stage: settle in (frames 1-3; pressure rises 8-10)" }
    else if m.frame <= 7 { "Stage: chase (frames 4-7; build bonus chains)" }
    else if m.frame <= 9 { "Stage: closing (frames 8-9; protect the lead)" }
    else { "Stage: finale (frame 10; fill balls decide it)" }

# State-aware deck: only controls that can succeed right now are
# declared (typed labels still answer with a notice when invalid).
buttons_text : Model -> Str
buttons_text = |m|
    if !playing(m) { "Buttons: [next] [reset] [hint]" }
    else if cpu(m) { "Buttons: [cpu] [auto] [hint] [reset]" }
    else {
        left = if m.shot.aim > 0 { "[left] " } else { "" }
        right = if m.shot.aim < 12 { "[right] " } else { "" }
        assist = if m.assists < 3 { "[auto] " } else { "" }
        setup = if List.is_empty(m.turns) { "[humans] [skill] " } else { "" }
        hint = if m.assists < 3 { "[hint] " } else { "" }
        "Buttons: ${left}${right}[power] [spin] [roll] ${assist}${setup}${hint}[reset]"
    }

# Invalid presses answer in the notice instead of failing silently;
# they never touch cards, pins or the turn tape.
update : Model, U64, Str -> Model
update = |m, pid, raw| {
    s = m.shot
    key = canon(raw)
    if pid == 0 { m }
    else if key == "reset" { { ..init(m.seed), humans: m.humans, difficulty: m.difficulty } }
    else if key == "endless" {
        if !playing(m) {
            next_series = m.series + 1
            next_diff = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
            banked = m.carry_score + best_human(m)
            {
                ..init(m.seed + 1),
                humans: m.humans,
                difficulty: next_diff,
                series: next_series,
                carry_score: banked,
                endless: Bool.True,
                notice: "Endless Series ${next_series.to_str()} (Skill ${next_diff.to_str()}) - ${banked.to_str()} pts banked!",
            }
        } else {
            { ..m, endless: !m.endless, notice: if !m.endless { "Endless series ON: frame 10 rolls into harder lanes keeping cumulative score." } else { "Endless series OFF." } }
        }
    }
    else if key == "next" {
        if playing(m) {
            { ..m, notice: "Match in progress - finish it, or [reset] to restart this lane." }
        } else { { ..init(m.seed + 1), humans: m.humans, difficulty: if m.difficulty < 3 { m.difficulty + 1 } else { 3 } } }
    }
    else if key == "hint" {
        if playing(m) and !cpu(m) and m.assists >= 3 {
            { ..m, notice: "Assists exhausted (3/3 used, -5 grade points each) - bowl your own line with [roll]." }
        } else if playing(m) and !cpu(m) {
            { ..m, assists: m.assists + 1, notice: hint_text(m) }
        } else { { ..m, notice: hint_text(m) } }
    }
    else if !playing(m) {
        { ..m, notice: "Match over - [next] rematch harder (humans kept, skill+1 capped) or [reset] same lane/setup." }
    }
    else if key == "u" {
        if List.is_empty(m.turns) { { ..m, humans: m.humans % 4 + 1 } }
        else { { ..m, notice: "Setup locked after the first roll - [reset], then [humans]/[skill]." } }
    }
    else if key == "v" {
        if List.is_empty(m.turns) { { ..m, difficulty: m.difficulty % 3 + 1 } }
        else { { ..m, notice: "Setup locked after the first roll - [reset], then [humans]/[skill]." } }
    }
    else if cpu(m) {
        if key == "c" or key == "b" { roll(m, encode(computer(m))) }
        else { { ..m, notice: "CPU turn (P${m.seat.to_str()}) - press [cpu] or [auto] to roll it." } }
    }
    else if key == "c" {
        { ..m, notice: "Not a CPU turn - [roll] your line, or spend an assist on [auto] to let the computer bowl it." }
    }
    else if key == "b" {
        if m.assists >= 3 {
            { ..m, notice: "Assists exhausted (3/3 used, -5 grade points each) - bowl your own line with [roll]." }
        } else {
            rolled = roll(m, encode(computer(m)))
            { ..rolled, assists: m.assists + 1 }
        }
    }
    else if key == "x" { roll(m, encode(s)) }
    else if key == "a" {
        if s.aim > 0 { { ..m, shot: { ..s, aim: s.aim - 1 } } }
        else { { ..m, notice: "Aim already at the left edge." } }
    }
    else if key == "d" {
        if s.aim < 12 { { ..m, shot: { ..s, aim: s.aim + 1 } } }
        else { { ..m, notice: "Aim already at the right edge." } }
    }
    else if key == "w" { { ..m, shot: { ..s, power: 1 + s.power % 3 } } }
    else if key == "s" { { ..m, shot: { ..s, spin: (s.spin + 1) % 3 } } }
    else { { ..m, notice: "Unknown control - use the Buttons row below, or [hint]." } }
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
    body = List.fold(m.turns, head, |s, code| "${s}${pair(code)}")
    # Additive assist suffix: absent at 0, so legacy snapshots are
    # byte-identical. Turn pairs never contain H, so it is unambiguous.
    core = if m.assists == 0 { body } else { "${body}H${m.assists.to_str()}" }
    if m.endless or m.series > 1 or m.carry_score > 0 {
        e_flag = if m.endless { "1" } else { "0" }
        "${core}|E${e_flag}:${m.series.to_str()}:${m.carry_score.to_str()}"
    } else {
        core
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b
    Err(_) => 0
}

restore : Str -> Model
restore = |raw_text| {
    split = Str.split_on(raw_text, "|E")
    text = List.get(split, 0) ?? raw_text
    has_e = List.len(split) == 2
    e_parts = Str.split_on(List.get(split, 1) ?? "", ":")
    e_flag = has_e and (List.get(e_parts, 0) ?? "0") == "1"
    e_series = match U64.from_str(List.get(e_parts, 1) ?? "1") {
        Ok(v) => if v == 0 { 1 } else { v }
        Err(_) => 1
    }
    e_carry = match U64.from_str(List.get(e_parts, 2) ?? "0") {
        Ok(v) => v
        Err(_) => 0
    }
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    has_assists = size >= 12 and byte_at(bytes, size - 2) == 72
    core = if has_assists { size - 2 } else { size }
    assists = if has_assists { digit(bytes, size - 1) } else { 0 }
    if core < 10 or core > 178 or core % 2 != 0 or !Str.starts_with(text, "L1") or assists > 3 {
        init(0)
    } else {
        humans = number(bytes, 4)
        difficulty = number(bytes, 6)
        pending = number(bytes, 8)
        if humans < 1 or humans > 4 or difficulty < 1 or difficulty > 3 or pending > 116 {
            init(0)
        } else {
            base = init(number(bytes, 2))
            start = { ..base, humans: humans, difficulty: difficulty, series: if has_e { e_series } else { 1 }, carry_score: if has_e { e_carry } else { 0 }, endless: e_flag }
            codes = List.map_with_index(List.repeat("", (core - 10) / 2), |_v, i| number(bytes, 10 + 2 * i))
            replay = List.fold(codes, start, roll)
            candidate = { ..replay, shot: decode(pending), assists: assists }
            if snapshot(candidate) == raw_text { candidate } else { init(0) }
        }
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    next_cpu = if cpu(m) { "true" } else { "false" }
    points = List.fold(seats, "", |s, i| "${s}\"p${i.to_str()}\":${card(m, i).total.to_str()},")
    score = card(m, 1).total.to_str()
    result = "{\"app_id\":\"lantern-lanes\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\",\"p3\",\"p4\"],\"score\":${score},\"outcome\":\"${m.outcome}\",\"summary\":\"Lantern Lanes / ${m.outcome} / P1 ${score}\"}"
    "{${points}\"score\":${score},\"turns\":${List.len(m.turns).to_str()},\"frame\":${m.frame.to_str()},\"ball\":${m.ball.to_str()},\"humans\":${m.humans.to_str()},\"difficulty\":${m.difficulty.to_str()},\"seat\":${m.seat.to_str()},\"cpu\":${next_cpu},\"grade\":\"${grade_of(effective_human(m))}\",\"best_human\":${best_human(m).to_str()},\"effective_human\":${effective_human(m).to_str()},\"assists\":${m.assists.to_str()},\"app_result\":${result}}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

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
    spin = spin_name(m.shot.spin)
    grade = grade_of(effective_human(m))
    who =
        if playing(m) {
            if cpu(m) { "P${m.seat.to_str()} (CPU) to roll" } else { "P${m.seat.to_str()} (human) to roll" }
        } else if m.outcome == "draw" {
            "DRAW at ${leader_total(m).to_str()} - best human ${best_human(m).to_str()}, Grade ${grade}"
        } else if leader_seat(m) <= m.humans {
            if m.humans == 1 {
                "YOU WIN - P${leader_seat(m).to_str()} ${leader_total(m).to_str()}, Grade ${grade}"
            } else {
                "HUMANS WIN - P${leader_seat(m).to_str()} ${leader_total(m).to_str()}, Grade ${grade}"
            }
        } else {
            "YOU LOSE - CPU P${leader_seat(m).to_str()} wins ${leader_total(m).to_str()}; best human ${best_human(m).to_str()}, Grade ${grade}"
        }
    scores = List.fold(seats, "", |s, i| "${s}P${i.to_str()} ${card(m, i).total.to_str()}  ")
    cards = List.fold(seats, "", |s, i| "${s}\nP${i.to_str()}  ${card(m, i).marks}")
    hint =
        if !playing(m) { "Hint: [next] rematch harder (skill+1 capped Hard, humans kept), [reset] same lane/setup." }
        else if cpu(m) { "Hint: [cpu] or [auto] rolls the computer seat free." }
        else if List.is_empty(m.turns) { "Hint: [humans]/[skill] set the match before play; [hint]/[auto] are assists (3 max, -5 grade points each)." }
        else { "Hint: assists left ${(3 - m.assists).to_str()} ([hint]/[auto], -5 grade points each); the + preview includes drift, ! warns gutter." }
    leader =
        if leader_total(m) == 0 { "  Leader: -" }
        else if leader_count(m) > 1 { "  Leader: tied at ${leader_total(m).to_str()}" }
        else if leader_seat(m) <= m.humans { "  Leader: p${leader_seat(m).to_str()} (human) ${leader_total(m).to_str()}" }
        else { "  Leader: p${leader_seat(m).to_str()} (CPU) by ${(leader_total(m) - best_human(m)).to_str()} over best human" }
    controls =
        if !playing(m) { "Final: best human ${best_human(m).to_str()}  Grade ${grade}  (marks D60 C100 B140 A180 S240)" }
        else if cpu(m) { "Ball ${m.ball.to_str()}  CPU line hidden - [cpu] rolls it" }
        else {
            "Ball ${m.ball.to_str()}  Aim ${m.shot.aim.to_str()}  Power ${m.shot.power.to_str()}  Spin ${spin}  Pins standing ${List.len(m.pins).to_str()}"
        }
    danger_line = "\n${danger_text(m)}"
    grade_line = "Grade: ${grade} (best human ${best_human(m).to_str()} raw, ${effective_human(m).to_str()} effective after ${m.assists.to_str()} assists; marks D60 C100 B140 A180 S240)"
    buttons = buttons_text(m)
    goal = "GOAL: highest total after 10 frames. X strike = 10 + next 2 rolls, / spare = 10 + next 1. Grade marks D60 C100 B140 A180 S240."
    "LANTERN LANES  ${who}  Frame ${m.frame.to_str()}/10\n${goal}\n${board}\n${scores}${leader}\n${setup}  ${stage_text(m)}\n${controls}\n${grade_line}\n${m.notice}${danger_line}\n${buttons}\n${hint}${cards}"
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
    and List.len(play(strike, "uvx").turns) == 1 and Str.contains(play(strike, "x").notice, "CPU turn")
    and Str.contains(play(strike, "u").notice, "Setup locked")
    and List.len(play(strike, "b").turns) == 2 and List.len(play(strike, "c").turns) == 2
    and strike.shot.power == 3 and strike.shot.spin == 1
    and List.is_empty(play(start, "c").turns) and Str.contains(play(start, "c").notice, "Not a CPU turn")
    and Str.contains(play(start, "?").notice, "Hint:") and play(start, "?").assists == 1
    and snapshot(play(start, "?")) == "L100010219H1" and snapshot(start) == "L100010219"
    and update(start, 0, "x") == start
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
    and Str.contains(view(side), "DANGER: gutter") and Str.contains(view(start), "GOAL:")
    and Str.contains(view(start), "Buttons: [left] [right] [power] [spin] [roll] [auto] [humans] [skill] [hint] [reset]")
    and Str.contains(view(start), "DANGER:") and Str.contains(view(start), "Grade: E")
    and Str.contains(view(start), "Grade marks") and Str.contains(view(start), "Stage: settle")
    and Str.contains(update(side, 1, "left").notice, "left edge")
    and layout(start, 50, 30) == view(start) and Str.starts_with(wants(start), "{")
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
    and restore(snapshot(final)) == final and List.len(play(final, "cxb").turns) == 48
    and Str.contains(play(final, "x").notice, "Match over") and Str.contains(view(final), "DRAW")
    and update(final, 1, "reset").humans == 4 and update(final, 1, "reset").seed == 0
    and update(final, 1, "next").seed == 1 and update(final, 1, "next").humans == 4
    and playing(update(final, 1, "next")) and List.is_empty(update(init(0), 1, "next").turns)
    and Str.contains(update(init(0), 1, "next").notice, "in progress")
    and restore("${snapshot(final)}00") == init(0)
}

# At each difficulty the computer seats plus manual human rolls
# within 21 deliveries per seat, including fill balls in frame ten.
expect {
    List.all([1, 2, 3], |d| {
        base = init(9)
        start = { ..base, difficulty: d }
        final = List.fold(List.repeat("", 84), start, |m, _v| {
            if playing(m) { update(m, 1, if cpu(m) { "c" } else { "x" }) } else { m }
        })
        !playing(final) and !cpu(final) and restore(snapshot(final)) == final
        and List.all(final.cards, |c| c.total <= 300 and c.first == 0 and c.second == 0)
    })
}

# Snapshot guards, including a legacy CPU-turn snapshot whose
# pending shot was the default (19) after a roll.
expect {
    base = init(0)
    human = snapshot(play(base, "aawsx"))
    restore("bad") == base and restore("L101000219") == base and restore("L101010419") == base
    and restore("L1010102B7") == base and restore("L1010102190") == base
    and restore("${human}00") == base and restore("X10001021969") == base
    and restore("L20001021969") == base
    and card(restore("L10001021969"), 1).marks == "X "
    and restore("L10001021969").shot == default_shot and restore("L10001021969").seat == 2
    and restore(human) == play(base, "aawsx")
    and pair(109) == "A9" and pair(116) == "B6" and encode(decode(116)) == 116
}

# Buttons/arrows/words drive the same shot as the letter keys.
# Unknown words are whole-word rejects, never key decompositions.
expect {
    start = init(0)
    update(start, 1, "left") == play(start, "a") and update(start, 1, "<") == play(start, "a")
    and update(start, 1, "LEFT") == play(start, "a") and update(start, 1, "ArrowRight") == play(start, "d")
    and update(start, 1, "power") == play(start, "w") and update(start, 1, "Spin") == play(start, "s")
    and update(start, 1, "roll") == play(start, "x") and update(start, 1, "ROLL") == play(start, "x")
    and update(start, 1, "X") == play(start, "x") and update(start, 1, "Auto").turns == play(start, "b").turns
    and update(start, 1, "HUMANS").humans == 2 and update(start, 1, "Skill").difficulty == 3
    and Str.contains(update(start, 1, "Hint").notice, "Hint:")
    and Str.contains(view(start), "[roll]") and Str.contains(view(play(start, "aawsx")), "Leader: p1")
    and update(play(start, "uu"), 1, "Reset").humans == 3
    and List.is_empty(update(start, 1, "banana").turns)
    and Str.contains(update(start, 1, "banana").notice, "Unknown control")
    and List.is_empty(update(start, 1, "rollx").turns)
    and List.len(update(play(start, "uux"), 1, "resetx").turns) == 1
    and Str.contains(update(start, 1, "nextplease").notice, "Unknown control")
}

# Win completion: P1 throws twelve strikes against Normal CPU seats
# (seed 0); the match must end as a graded YOU WIN and round-trip.
expect {
    start = init(0)
    final = List.fold(List.repeat("", 84), start, |m, _z| {
        if cpu(m) { update(m, 1, "c") }
        else { roll(m, encode({ aim: 5 - drift(m), power: 3, spin: 1 })) }
    })
    final.outcome == "p1" and card(final, 1).total == 300 and grade_of(best_human(final)) == "S"
    and Str.contains(view(final), "YOU WIN") and Str.contains(records(final), "\"grade\":\"S\"")
    and restore(snapshot(final)) == final
    and update(final, 1, "Next").humans == 1 and update(final, 1, "Next").difficulty == 3
    and update(final, 1, "Next").seed == 1 and playing(update(final, 1, "Next"))
}

# Lose completion: P1 gutters every ball (aim 0, power 1, left hook
# always leaves the lane) against the same CPU seats.
expect {
    start = init(0)
    final = List.fold(List.repeat("", 84), start, |m, _z| {
        if cpu(m) { update(m, 1, "cpu") } else { roll(m, 78) }
    })
    final.outcome == "p4" and card(final, 1).total == 0 and grade_of(best_human(final)) == "E"
    and Str.contains(view(final), "YOU LOSE") and restore(snapshot(final)) == final
    and update(final, 1, "reset").seed == 0 and update(final, 1, "reset").humans == 1
    and grade_of(59) == "E" and grade_of(60) == "D" and grade_of(100) == "C"
    and grade_of(140) == "B" and grade_of(180) == "A" and grade_of(240) == "S"
}

# Assists are capped/costed, buttons are state-aware, mixed-case
# aliases canonicalise, and the H snapshot suffix is bounded.
# Seed 0 frame 1: drift 1, so the paid hint line is Aim 4.
expect {
    start = init(0)
    hinted = update(start, 1, "hint")
    strike = play(start, "aawsx")
    spent = { ..start, assists: 3 }
    over = { ..start, outcome: "p1" }
    rich = { ..start, assists: 1, cards: [{ ..empty_card, total: 100 }, empty_card, empty_card, empty_card] }
    hinted.assists == 1 and Str.contains(hinted.notice, "Aim 4 Power 3 Spin Right")
    and Str.contains(hinted.notice, "assist 1/3") and snapshot(hinted) == "L100010219H1"
    and restore("L100010219H1").assists == 1 and restore("L100010219H2").assists == 2
    and snapshot(restore("L100010219H2")) == "L100010219H2"
    and restore("L100010219H0") == start and restore("L100010219H4") == start
    and restore("L100010219H9") == start and restore("L100010219HH1") == start
    and update(start, 1, "AUTO").assists == 1 and List.len(update(start, 1, "AUTO").turns) == 1
    and update(strike, 1, "auto").assists == 0 and List.len(update(strike, 1, "auto").turns) == 2
    and update(strike, 1, "hint").assists == 0 and Str.contains(update(strike, 1, "hint").notice, "free")
    and update(over, 1, "hint").assists == 0
    and Str.contains(update(spent, 1, "hint").notice, "Assists exhausted")
    and Str.contains(update(spent, 1, "auto").notice, "Assists exhausted")
    and List.is_empty(update(spent, 1, "auto").turns) and update(spent, 1, "hint").assists == 3
    and Str.contains(view(spent), "Buttons: [left] [right] [power] [spin] [roll] [humans] [skill] [reset]")
    and Str.contains(view(strike), "Buttons: [cpu] [auto] [hint] [reset]")
    and Str.contains(view(over), "Buttons: [next] [reset] [hint]")
    and Str.contains(view(over), "DANGER:") and Str.contains(view(over), "Grade:")
    and Str.contains(view(play(start, "aaaaaa")), "Buttons: [right] [power] [spin] [roll] [auto] [humans] [skill] [hint] [reset]")
    and update(start, 1, "LeFt") == play(start, "a") and update(start, 1, "ArrowLEFT") == play(start, "a")
    and update(start, 1, "BoWl").turns == play(start, "x").turns
    and update(start, 1, "PLAYERS").humans == 2 and update(start, 1, "DiFfIcUlTy").difficulty == 3
    and update(start, 1, "ReStArT") == start
    and update({ ..init(0), difficulty: 3, outcome: "p1" }, 1, "next").difficulty == 3
    and update({ ..init(0), difficulty: 3, outcome: "p1" }, 1, "next").seed == 1
    and effective_human(rich) == 95 and grade_of(effective_human(rich)) == "D"
    and Str.contains(records(rich), "\"assists\":1") and Str.contains(records(rich), "\"grade\":\"D\"")
}

# Endless series preserves cumulative score, escalates lane skill, and round-trips through snapshot/restore.
expect {
    done1 = { ..init(0), difficulty: 2, outcome: "p1", cards: [{ ..empty_card, total: 210 }, empty_card, empty_card, empty_card] }
    s2 = update(done1, 1, "endless")
    restored = restore(snapshot(s2))
    s2.endless
        and playing(s2)
        and s2.series == 2
        and s2.difficulty == 3
        and s2.carry_score == 210
        and restored.endless
        and restored.series == 2
        and restored.carry_score == 210
}

# Oracle (R4.16): records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_norm = init(1)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
}
