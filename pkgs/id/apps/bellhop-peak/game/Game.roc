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
init = |_seed| { x: 2, y: 1, aim: ">", frame: 0, bells: 0, lives: 3 }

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
            { ..m, x: center(m.bells), y: 1 + 2 * m.bells, lives: m.lives - 1, frame: 0 }
        } else {
            y = m.y - 1
            land = floor_at(x, y)
            if land == 6 {
                { ..m, x: x, y: y, frame: m.frame + 1 }
            } else {
                count = if land == m.bells + 1 { land } else { m.bells }
                { ..m, x: x, y: y, frame: 0, bells: count }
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
            Ok(doc) => if string_field(doc, "cap") == "time.tick" { tick(m) } else { m }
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
    else if m.frame == 0 { "Land on * to ring the next bell" }
    else if m.frame <= 3 { "Rising" }
    else { "Falling" }

view : Model -> Str
view = |m| {
    board = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| "${s}${glyph(m, x, y)}")
        "${acc}\n|${line}|"
    })
    "BELLHOP PEAK   ${m.bells.to_str()}/5\nLives ${m.lives.to_str()}   Aim ${m.aim}${board}\n|~~~~~~~~~~~~~~~~~|\n${status(m)}\na/d steer  s brake  x jump"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if over(m) { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:320\"],\"requests\":[]}" }

records : Model -> Str
records = |m| {
    outcome = if m.bells == 5 { "won" } else if m.lives == 0 { "lost" } else { "in_progress" }
    "{\"bells\":${m.bells.to_str()},\"lives\":${m.lives.to_str()},\"app_result\":{\"app_id\":\"bellhop-peak\",\"result_kind\":\"completion\",\"players\":[\"courier\"],\"score\":${m.bells.to_str()},\"outcome\":\"${outcome}\",\"summary\":\"${m.bells.to_str()} of 5 bells rung\"}}"
}

snapshot : Model -> Str
snapshot = |m| "{\"v\":1,\"x\":${m.x.to_str()},\"y\":${m.y.to_str()},\"aim\":\"${m.aim}\",\"frame\":${m.frame.to_str()},\"bells\":${m.bells.to_str()},\"lives\":${m.lives.to_str()}}"

# All arithmetic bounds follow from the highest possible takeoff at
# height 9, a rise of three, and at most eleven free-fall steps above water.
valid : Model -> Bool
valid = |m| {
    facing = m.aim == "<" or m.aim == ">" or m.aim == "|"
    bounded = m.x <= 16 and m.y >= 1 and m.y <= 12 and m.lives <= 3 and m.bells <= 5 and m.frame <= 15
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
    if List.len(Str.to_utf8(text)) > 96 {
        init(0)
    } else {
        match RocJson.decode(text) {
            Err(_) => init(0)
            Ok(doc) => {
                m = {
                    x: u64_field(doc, "x"),
                    y: u64_field(doc, "y"),
                    aim: string_field(doc, "aim"),
                    frame: u64_field(doc, "frame"),
                    bells: u64_field(doc, "bells"),
                    lives: u64_field(doc, "lives"),
                }
                if valid(m) and snapshot(m) == text { m } else { init(0) }
            }
        }
    }

field = |value, name|
    match RocJson.get(value, name) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |value, name|
    match RocJson.as_string(field(value, name)) {
        Ok(text) => text
        Err(_) => ""
    }

## A non-negative integer field; 255 when absent or not a U64.
u64_field : RocJson, Str -> U64
u64_field = |value, name|
    match RocJson.as_number(field(value, name)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => 255
            }

        Err(_) => 255
    }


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
expect List.fold(List.concat(miss, route), third, |m, key| restore(snapshot(update(m, 1, key)))) == { ..summit, lives: 2 }
