import lib.RocJson

# Two clocksmiths share one sliding floor. A caught ring stays caught
# while either clocksmith continues to wind the floor from the chains.
Model : {
    floors : U64,
    gear : U64,
    amber : Bool,
    blue : Bool,
    beats : U64,
    a : Str,
    b : Str,
    missed : Bool,
    tape : Str,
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
init = |_seed| {
    floors: 0, gear: 2, amber: Bool.False, blue: Bool.False, beats: 0,
    a: "-", b: "-", missed: Bool.False, tape: "",
}

over : Model -> Bool
over = |m| m.floors == 5 or m.beats >= 45

idle : Model -> Bool
idle = |m| m.beats == 0 and m.a == "-" and m.b == "-"

hooks : Model -> U64
hooks = |m| {
    amber = if m.amber { 1 } else { 0 }
    blue = if m.blue { 1 } else { 0 }
    m.floors * 2 + amber + blue
}

left_ring : U64 -> U64
left_ring = |n| if n == 1 { 4 } else if n == 2 { 0 } else if n == 3 { 3 } else { 1 }

right_ring : U64 -> U64
right_ring = |n| if n == 0 { 3 } else if n == 1 { 2 } else if n == 3 { 0 } else { 4 }

# Offset the floor by two before summing, so two left turns are
# safe at the western end. Clamp only after both orders are in.
position : Model -> U64
position = |m| {
    left = if m.a == "a" { 0 } else if m.a == "d" { 2 } else { 1 }
    right = if m.b == "j" { 0 } else if m.b == "l" { 2 } else { 1 }
    n = m.gear + left + right
    if n <= 2 { 0 } else if n >= 6 { 4 } else { n - 2 }
}

beat : Model -> Model
beat = |m| {
    gear = position(m)
    amber = m.amber or (m.a == "x" and gear == left_ring(m.floors))
    blue = m.blue or (m.b == "m" and gear == right_ring(m.floors))
    climb = amber and blue
    {
        floors: if climb { m.floors + 1 } else { m.floors },
        gear: if climb { 2 } else { gear },
        amber: amber and !climb, blue: blue and !climb,
        beats: m.beats + 1, a: "-", b: "-",
        missed: (m.a == "x" and !amber) or (m.b == "m" and !blue),
        tape: "${m.tape}${m.a}${m.b}.",
    }
}

clock : Str -> Bool
clock = |key|
    if key == "tick" or key == "time.tick" { Bool.True }
    else if List.len(Str.to_utf8(key)) < 2 { Bool.False }
    else {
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
    }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(0) }
    else if over(m) or List.len(Str.to_utf8(key)) > 512 { m }
    else if key == "a" or key == "d" or key == "x" { { ..m, a: key } }
    else if key == "j" or key == "l" or key == "m" { { ..m, b: key } }
    else if !idle(m) and clock(key) { beat(m) }
    else { m }

lane : Model, U64, Str, U64, Bool -> Str
lane = |m, row, player, ring, held| {
    cells = List.map([0, 1, 2, 3, 4], |x|
        if row == 0 and ring == x { if held { "@" } else { "o" } }
        else if row == 1 and held and x == ring { player }
        else if row == 2 and !held and x == m.gear { player }
        else if row == 3 { if x == m.gear { "=" } else { "-" } }
        else { "." })
    Str.join_with(cells, " ")
}

view : Model -> Str
view = |m| {
    rows = List.map([0, 1, 2, 3], |row| {
        a = lane(m, row, "A", left_ring(m.floors), m.amber or m.floors == 5)
        b = lane(m, row, "B", right_ring(m.floors), m.blue or m.floors == 5)
        "${a} | ${b}"
    })
    board = Str.join_with(rows, "\n")
    left = 45 - m.beats
    hint = if m.floors == 5 { "Chimes restored!  reset to replay" }
        else if over(m) { "Time ran out!  reset to retry" }
        else if idle(m) { "Wind under o then hook both rings" }
        else if m.missed { "Miss! Hook after the floor moves" }
        else if m.amber { "Amber caught! Blue needs a hook" }
        else if m.blue { "Blue caught! Amber needs a hook" }
        else { "Same way moves 2. Opposites stop" }
    "CRANK CASTLE   Floors ${m.floors.to_str()}/5\n${left.to_str()} beats left   Hooks ${hooks(m).to_str()}/10\nAmber [${m.a}]    Blue [${m.b}]\n${board}\n${hint}\nA D wind  X hook | J L wind M hook"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| if idle(m) or over(m) { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:1200\"],\"requests\":[]}" }

records : Model -> Str
records = |m| {
    outcome = if m.floors == 5 { "won" } else if over(m) { "lost" } else { "in_progress" }
    caught = hooks(m).to_str()
    "{\"floors\":${m.floors.to_str()},\"hooks\":${caught},\"beats\":${m.beats.to_str()},\"gear\":${m.gear.to_str()},\"app_result\":{\"app_id\":\"crank-castle\",\"result_kind\":\"completion\",\"players\":[\"Amber\",\"Blue\"],\"score\":${caught},\"outcome\":\"${outcome}\",\"summary\":\"${caught} of 10 rings caught\"}}"
}

# Three bytes per completed beat plus the two uncommitted controls.
# Hyphens are empty slots. Replay also accepts a compact manual script.
snapshot : Model -> Str
snapshot = |m| "CC1${m.tape}${m.a}${m.b}"

send : Model, U8 -> Model
send = |m, b|
    if b == 46 { update(m, 1, "tick") }
    else if b == 45 { m }
    else {
        match Str.from_utf8([b]) {
            Ok(key) => update(m, 1, key)
            Err(_) => m
        }
    }

play : Model, Str -> Model
play = |m, text| List.fold(Str.to_utf8(text), m, |prior, b| send(prior, b))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 5 or n > 140 or (n - 5) % 3 != 0 {
        init(0)
    } else {
        candidate = List.fold(List.drop_first(bytes, 3), init(0), |prior, b| send(prior, b))
        if snapshot(candidate) == text { candidate } else { init(0) }
    }
}

pending : Model
pending = play(init(0), "a.x.dl")

first_floor : Model
first_floor = play(pending, ".m.")

chimes : Model
chimes = play(first_floor, "m.dl.x.aj.x.dl.dl.m.d.x.aj.j.m.dl.m.aj.j.x.")

timeout : Model
timeout = List.fold(List.repeat("tick", 45), play(init(0), "a"), |m, event| update(m, 1, event))

expect play(init(0), "...") == init(0) and wants(init(0)) == "{}"
expect play(init(0), "al.").gear == 2 and play(init(0), "dj.").gear == 2
expect play(init(0), "aj.aj.al.").gear == 0
expect play(init(0), "xj.").amber and play(init(0), "x.").missed
expect play(init(0), "ad.").gear == 3 and play(init(0), "d..").gear == 3
expect update(pending, 0, "{\"cap\":\"time.tick\"}") == play(pending, ".")
expect restore(snapshot(pending)) == pending and play(restore(snapshot(pending)), ".m.") == first_floor
expect first_floor.floors == 1 and first_floor.gear == 2 and hooks(first_floor) == 2
expect chimes.floors == 5 and hooks(chimes) == 10 and chimes.beats == 22
expect over(timeout) and timeout.floors == 0 and wants(timeout) == "{}"
expect play(chimes, "m.") == chimes and update(chimes, 1, "reset") == init(0)
expect restore(snapshot(chimes)) == chimes and restore(snapshot(timeout)) == timeout
expect restore("CC2a-") == init(0) and restore("CC1aa.") == init(0)
