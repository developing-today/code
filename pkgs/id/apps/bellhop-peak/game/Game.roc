import lib.RocJson

# The courier aims on a ledge, launches, then steers in the air.
# Frame zero is at rest. On 1..3 we climb and on 4.. we descend,
# passing through the bells on the way up. Heights start at one.
Model : {
    x : U64,
    y : U64,
    aim : Str,
    frame : U64,
    bells : U64,
    lives : U64,
    score : U64,
    streak : U64,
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
init = |_seed| { x: 2, y: 1, aim: ">", frame: 0, bells: 0, lives: 3, score: 0, streak: 0, notice: "Land on * to ring the next bell" }

center : U64 -> U64
center = |n|
    if n == 0 { 2 } else if n == 1 { 6 } else if n == 2 { 10 }
    else if n == 3 { 14 } else if n == 4 { 12 } else { 9 }

# The first two bells have wide chimneys. The upper bells
# require braking on the second and third steps respectively.
ledge : U64, U64 -> Bool
ledge = |n, x| {
    c = center(n)
    radius = if n == 0 { 2 } else if n <= 2 { 1 } else { 0 }
    x >= c - radius and x <= c + radius
}

# A sentinel outside 0..5 means open air.
floor_at : U64, U64 -> U64
floor_at = |x, y|
    if y == 1 and ledge(0, x) { 0 }
    else if y == 3 and ledge(1, x) { 1 }
    else if y == 5 and ledge(2, x) { 2 }
    else if y == 7 and ledge(3, x) { 3 }
    else if y == 9 and ledge(4, x) { 4 }
    else if y == 11 and ledge(5, x) { 5 }
    else { 6 }

over : Model -> Bool
over = |m| m.bells == 5 or m.lives == 0

tick : Model -> Model
tick = |m|
    if m.frame == 0 or over(m) {
        m
    } else {
        x = if m.aim == "<" and m.x > 0 { m.x - 1 }
            else if m.aim == ">" and m.x < 16 { m.x + 1 }
            else { m.x }
        if m.frame <= 3 {
            { ..m, x: x, y: m.y + 1, frame: m.frame + 1 }
        } else if m.y <= 1 {
            {
                ..m, x: center(m.bells), y: 1 + 2 * m.bells,
                lives: m.lives - 1, frame: 0, streak: 0,
                notice: "Splash! ${(m.lives - 1).to_str()} lives left",
            }
        } else {
            y = m.y - 1
            land = floor_at(x, y)
            if land == 6 {
                { ..m, x: x, y: y, frame: m.frame + 1 }
            } else if land == m.bells + 1 {
                perfect = x == center(land)
                streak = if perfect { m.streak + 1 } else { 0 }
                points = 100 + (if perfect { 50 * streak } else { 0 })
                {
                    ..m, x: x, y: y, frame: 0, bells: land,
                    score: m.score + points, streak: streak,
                    notice: if perfect { "PERFECT bell! +${points.to_str()} (streak x${streak.to_str()})" }
                        else { "Bell rung! +${points.to_str()}" },
                }
            } else {
                {
                    ..m, x: x, y: y, frame: 0, streak: 0,
                    notice: "Back on a rung ledge - aim for *",
                }
            }
        }
    }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" {
        init(0)
    } else if over(m) {
        m
    } else if key == "d" {
        { ..m, aim: ">" }
    } else if key == "a" {
        { ..m, aim: "<" }
    } else if key == "s" {
        { ..m, aim: "|" }
    } else if (key == "x" or key == "w") and m.frame == 0 {
        { ..m, frame: 1 }
    } else if key == "tick" {
        tick(m)
    } else if List.len(Str.to_utf8(key)) <= 512 {
        match RocJson.decode(key) {
            Ok(doc) => if RocJson.get_string_or(doc, "cap", "") == "time.tick" { tick(m) } else { m }
            Err(_) => m
        }
    } else {
        m
    }

glyph : Model, U64, U64 -> Str
glyph = |m, x, y| {
    n = floor_at(x, y)
    if m.x == x and m.y == y { "@" }
    else if n == 6 { " " }
    else if n == 0 or x != center(n) { "=" }
    else if n <= m.bells { "+" }
    else if n == m.bells + 1 { "*" }
    else { "o" }
}

rows : List(U64)
rows = [12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1]

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]

status : Model -> Str
status = |m|
    if m.bells == 5 { "Summit reached!  reset to replay" }
    else if m.lives == 0 { "Out of lives.  reset to retry" }
    else if m.frame == 0 { m.notice }
    else if m.frame <= 3 { "Rising" }
    else { "Falling" }

view : Model -> Str
view = |m| {
    board = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| "${s}${glyph(m, x, y)}")
        "${acc}\n|${line}|"
    })
    "BELLHOP PEAK   ${m.bells.to_str()}/5   ${m.score.to_str()} pts\nLives ${m.lives.to_str()}   Streak x${m.streak.to_str()}   Aim ${m.aim}${board}\n|~~~~~~~~~~~~~~~~~|\n${status(m)}\na/d steer  s brake  x jump"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if over(m) { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:${(320 - 20 * m.bells).to_str()}\"],\"requests\":[]}" }

records : Model -> Str
records = |m| {
    outcome = if m.bells == 5 { "won" } else if m.lives == 0 { "lost" } else { "in_progress" }
    "{\"bells\":${m.bells.to_str()},\"lives\":${m.lives.to_str()},\"app_result\":{\"app_id\":\"bellhop-peak\",\"result_kind\":\"completion\",\"players\":[\"courier\"],\"score\":${m.score.to_str()},\"outcome\":\"${outcome}\",\"summary\":\"${m.bells.to_str()} of 5 bells rung\"}}"
}

snapshot : Model -> Str
snapshot = |m| "{\"v\":2,\"x\":${m.x.to_str()},\"y\":${m.y.to_str()},\"aim\":\"${m.aim}\",\"frame\":${m.frame.to_str()},\"bells\":${m.bells.to_str()},\"lives\":${m.lives.to_str()},\"score\":${m.score.to_str()},\"streak\":${m.streak.to_str()},\"notice\":\"${m.notice}\"}"

snapshot_v1 = |m| "{\"v\":1,\"x\":${m.x.to_str()},\"y\":${m.y.to_str()},\"aim\":\"${m.aim}\",\"frame\":${m.frame.to_str()},\"bells\":${m.bells.to_str()},\"lives\":${m.lives.to_str()}}"

# All arithmetic bounds follow from the highest possible takeoff at
# height 9, a rise of three, and at most eleven free-fall steps above water.
valid : Model -> Bool
valid = |m| {
    facing = m.aim == "<" or m.aim == ">" or m.aim == "|"
    bounded = m.x <= 16 and m.y >= 1 and m.y <= 12 and m.lives <= 3 and m.bells <= 5 and m.frame <= 15 and m.score <= 2000 and m.streak <= 5
    if !bounded or !facing {
        Bool.False
    } else if m.bells == 5 {
        m.frame == 0 and m.lives > 0 and floor_at(m.x, m.y) == 5
    } else if m.lives == 0 {
        m.frame == 0 and m.x == center(m.bells) and m.y == 1 + m.bells * 2
    } else if m.frame <= 1 {
        floor_at(m.x, m.y) <= m.bells
    } else {
        takeoff_limit = 1 + m.bells * 2
        if m.frame <= 4 {
            m.y >= m.frame and m.y <= takeoff_limit + m.frame - 1
        } else {
            m.y + m.frame <= takeoff_limit + 7 and floor_at(m.x, m.y) == 6
        }
    }
}

restore : Str -> Model
restore = |text|
    if List.len(Str.to_utf8(text)) > 220 {
        init(0)
    } else {
        match RocJson.decode(text) {
            Err(_) => init(0)
            Ok(doc) => {
                m = {
                    x: RocJson.get_number_u64_or(doc, "x", 255),
                    y: RocJson.get_number_u64_or(doc, "y", 255),
                    aim: RocJson.get_string_or(doc, "aim", ""),
                    frame: RocJson.get_number_u64_or(doc, "frame", 255),
                    bells: RocJson.get_number_u64_or(doc, "bells", 255),
                    lives: RocJson.get_number_u64_or(doc, "lives", 255),
                    score: RocJson.get_number_u64_or(doc, "score", 0),
                    streak: RocJson.get_number_u64_or(doc, "streak", 0),
                    notice: RocJson.get_string_or(doc, "notice", "Land on * to ring the next bell"),
                }
                if valid(m) and (snapshot(m) == text or snapshot_v1(m) == text) { m } else { init(0) }
            }
        }
    }

## A non-negative integer field; 255 when absent or not a U64.


# Oracles: exact flight geometry and state equality through resume.
play : Model, List(Str) -> Model
play = |m, keys| List.fold(keys, m, |state, key| update(state, 1, key))

jump : List(Str)
jump = ["x", "tick", "tick", "tick", "tick"]

third : Model
third = play(play(play(init(0), jump), jump), jump)

route : List(Str)
route = ["a", "x", "tick", "tick", "s", "tick", "tick", "a", "w", "tick", "tick", "tick", "s", "tick"]

summit : Model
summit = play(third, route)

expect play(init(0), ["x", "tick"]) == play(init(0), ["w", "{\"cap\":\"time.tick\"}"])
expect play(init(0), ["x", "tick", "x"]).frame == 2
expect third.bells == 3 and third.x == 14 and third.y == 7
expect summit.bells == 5 and summit.lives == 3 and summit.x == 9
expect third.score == 600 and summit.score == 1250 and summit.streak == 5
expect Str.contains(view(summit), "1250 pts")
expect Str.contains(wants(third), "time.tick:260")
expect Str.contains(records(summit), "\"outcome\":\"won\"")
expect play(summit, ["a", "tick", "x"]) == summit
expect play(summit, ["reset"]) == init(0)

# Leaving the highest narrow ledge to the right falls into water.
miss : List(Str)
miss = List.concat(["d", "x"], List.repeat("tick", 15))

expect play(third, miss).lives == 2 and play(third, miss).x == 14
expect play(play(play(third, miss), miss), miss).lives == 0
expect restore("bad save") == init(0)
expect restore(snapshot({ ..third, x: 80 })) == init(0)
expect restore(snapshot({ ..third, y: 12, frame: 1 })) == init(0)
expect restore(snapshot(summit)) == summit
expect List.fold(List.concat(miss, route), third, |m, key| restore(snapshot(update(m, 1, key)))) == { ..summit, lives: 2, score: 950, streak: 2, notice: "PERFECT bell! +200 (streak x2)" }
