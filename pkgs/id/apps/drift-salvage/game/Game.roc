import lib.RocJson
import lib.RocText

# A rescue tug drifts under inertia on a toroidal cargo yard. Centered
# velocities 0..4 encode -2..+2. Both half-steps visit cells, so a fast
# pass cannot skip a crate or ghost through a rock on a cardinal lane.
Model : {
    shift : U64,
    pos : U64,
    vx : U64,
    vy : U64,
    remaining : List(U64),
    ticks : U64,
    fuel : U64,
    pending : Str,
    phase : Str,
    logbook : Str,
    sector : U64,
    bank : U64,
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

dock : U64
dock = 87

cargo_for : U64 -> List(U64)
cargo_for = |sector| List.map([91, 95, 163, 155], |p| (p + 37 * (sector - 1)) % 187)

fuel_for : U64 -> U64
fuel_for = |sector| if sector >= 6 { 14 } else { 24 - 2 * (sector - 1) }

time_for : U64 -> U64
time_for = |sector| if sector >= 7 { 60 } else { 120 - 10 * (sector - 1) }

start : U64, U64, U64 -> Model
start = |shift, sector, bank| {
    shift: shift % 17, pos: dock, vx: 2, vy: 2,
    remaining: cargo_for(sector), ticks: 0, fuel: fuel_for(sector),
    pending: ".", phase: "in_progress", logbook: "",
    sector: sector, bank: bank,
}

init : U64 -> Model
init = |seed| start(seed, 1, 0)

score : Model -> U64
score = |m| {
    bonus = if m.phase == "docked" { 220 + m.fuel - m.ticks } else { 0 }
    m.bank + (count(m) * 100 + bonus) * m.sector
}

# Four independent orbit lanes. The clock includes the seed offset.
rock : U64, U64 -> Bool
rock = |p, t|
    p == 51 + ((32 - (t % 17)) % 17) or p == 119 + ((t + 3) % 17) or p == 8 + 17 * ((t + 3) % 11) or p == 13 + 17 * ((19 - (t % 11)) % 11)

impulse : U64, Str, Str, Str -> U64
impulse = |v, key, negative, positive|
    if key == "x" { 2 }
    else if key == negative and v > 0 { v - 1 }
    else if key == positive and v < 4 { v + 1 }
    else { v }

step_axis : U64, U64, U64, Bool -> U64
step_axis = |coord, span, v, second|
    if second and v > 0 and v < 4 { coord }
    else if v < 2 { (coord + span - 1) % span }
    else if v > 2 { (coord + 1) % span }
    else { coord }

advance : U64, U64, U64, Bool -> U64
advance = |p, vx, vy, second| {
    x = step_axis(p % 17, 17, vx, second)
    y = step_axis(p / 17, 11, vy, second)
    y * 17 + x
}

# The tug moves first, then the rocks. Thrust takes effect once per tick
# and coasting costs no fuel. A full hold must stop on the dock to win.
tick : Model -> Model
tick = |m|
    if m.phase != "in_progress" or (m.ticks == 0 and m.pending == ".") {
        m
    } else {
        vx = impulse(m.vx, m.pending, "a", "d")
        vy = impulse(m.vy, m.pending, "w", "s")
        mid = advance(m.pos, vx, vy, Bool.False)
        end_pos = advance(mid, vx, vy, Bool.True)
        now = m.ticks + m.shift
        pos = if rock(mid, now) { mid } else { end_pos }
        hit = rock(pos, now) or rock(pos, now + 1)
        fuel = if m.pending == "." { m.fuel } else { m.fuel - 1 }
        cargo = List.keep_if(m.remaining, |p| p != mid and p != pos)
        phase =
            if hit { "collision" }
            else if pos == dock and vx == 2 and vy == 2 and List.len(cargo) == 0 { "docked" }
            else if fuel == 0 { "out_of_fuel" }
            else if m.ticks + 1 == time_for(m.sector) { "timeout" }
            else { "in_progress" }
        {
            ..m,
            pos: pos,
            vx: vx,
            vy: vy,
            remaining: cargo,
            fuel: fuel,
            ticks: m.ticks + 1,
            pending: ".",
            phase: phase,
            logbook: "${m.logbook}${m.pending}",
        }
    }

control : Str -> Bool
control = |key| key == "w" or key == "a" or key == "s" or key == "d" or key == "x"

# Arrow glyphs / words from on-screen buttons normalize to the tape
# keys, so snapshots and replays stay canonical.
normalize : Str -> Str
normalize = |key|
    if key == "^" or key == "up" or key == "north" { "w" }
    else if key == "<" or key == "left" or key == "west" { "a" }
    else if key == "v" or key == "down" or key == "south" { "s" }
    else if key == ">" or key == "right" or key == "east" { "d" }
    else if key == "stop" or key == "brake" { "x" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize(raw_key)
    if key == "reset" {
        start(m.shift, m.sector, m.bank)
    } else if (key == "next" or key == "n") and m.phase == "docked" {
        start(m.shift, m.sector + 1, score(m))
    } else if m.phase != "in_progress" {
        m
    } else if control(key) {
        { ..m, pending: key }
    } else if key == "tick" {
        tick(m)
    } else {
        match RocJson.decode(key) {
            Ok(doc) =>
                match RocJson.get(doc, "cap") {
                    Ok(cap) =>
                        match RocJson.as_string(cap) {
                            Ok(name) => if name == "time.tick" { tick(m) } else { m }
                            Err(_) => m
                        }
                    Err(_) => m
                }
            Err(_) => m
        }
    }
}

tile : Model, U64 -> Str
tile = |m, p| {
    now = m.ticks + m.shift
    if p == m.pos { if m.phase == "collision" { "!" } else { "@" } }
    else if p == dock { "H" }
    else if rock(p, now) { "O" }
    else if rock(p, now + 1) { "+" }
    else if List.any(m.remaining, |box| p == box) { "*" }
    else if (p + m.shift) % 19 == 0 { "." }
    else { " " }
}

velocity : U64 -> Str
velocity = |v|
    if v == 0 { "-2" }
    else if v == 1 { "-1" }
    else if v == 2 { "0" }
    else if v == 3 { "+1" }
    else { "+2" }

count : Model -> U64
count = |m| 4 - List.len(m.remaining)

view : Model -> Str
view = |m| {
    grid = List.fold(
        List.map_with_index(List.repeat("", 187), |_v, i| i),
        "",
        |acc, p| {
            edge = if p % 17 == 0 { "\n|" } else { "" }
            tail = if p % 17 == 16 { "|" } else { " " }
            "${acc}${edge}${tile(m, p)}${tail}"
        },
    )
    hint =
        if m.phase == "docked" { "Docked! [next] sector ${(m.sector + 1).to_str()}: less fuel, faster clock" }
        else if m.phase != "in_progress" { "${m.phase} - [reset] to retry" }
        else if m.fuel <= 4 { "LOW FUEL - coast, burn only to dock!" }
        else if count(m) == 4 { "Return to H and stop with X" }
        else { "Collect *  Avoid O (+ next spot)" }
    time_left = time_for(m.sector) - m.ticks
    "DRIFT SALVAGE   SECTOR ${m.sector.to_str()}   HOLD ${count(m).to_str()}/4   SCORE ${score(m).to_str()}${grid}\nFuel ${m.fuel.to_str()}   Time ${time_left.to_str()}   V ${velocity(m.vx)},${velocity(m.vy)}\n${hint}\n[^][<][v][>] thrust  [X stop]  [reset]  Next ${m.pending}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.phase == "in_progress" {
        speed = if m.sector >= 7 { 200 } else { 350 - 25 * (m.sector - 1) }
        "{\"v\":1,\"subscribe\":[\"time.tick:${speed.to_str()}\"],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    }

records : Model -> Str
records = |m| {
    points = score(m)
    "{\"fuel\":${m.fuel.to_str()},\"ticks\":${m.ticks.to_str()},\"cargo\":${count(m).to_str()},\"sector\":${m.sector.to_str()},\"app_result\":{\"app_id\":\"drift-salvage\",\"result_kind\":\"completion\",\"players\":[\"pilot\"],\"outcome\":\"${m.phase}\",\"score\":${points.to_str()},\"summary\":\"sector ${m.sector.to_str()}, ${count(m).to_str()}/4 crates, ${m.phase}\"}}"
}

# D1 + two offset digits + pending impulse + up to 120 executed impulses.
# Replay never parses nested JSON or accepts impossible terminal states.
symbol : U64 -> Str
symbol = |i| match List.get(Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"), i % 64) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(text) => text
        Err(_) => "A"
    }
    Err(_) => "A"
}

number : List(U8), U64 -> U64
number = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 65 and b <= 90 { b.to_u64() - 65 }
        else if b >= 97 and b <= 122 { b.to_u64() - 71 }
        else if b >= 48 and b <= 57 { b.to_u64() + 4 }
        else if b == 45 { 62 }
        else if b == 95 { 63 }
        else { 64 }
    Err(_) => 64
}

snapshot = |m| {
    pad = if m.shift < 10 { "0" } else { "" }
    bank = "${symbol(m.bank / 4096)}${symbol(m.bank / 64)}${symbol(m.bank)}"
    "D2${pad}${m.shift.to_str()}${symbol(m.sector - 1)}${bank}${m.pending}${m.logbook}"
}

queue_key : Model, Str -> Model
queue_key = |m, key|
    if m.phase == "in_progress" and control(key) { { ..m, pending: key } } else { m }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    version = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
    if List.len(bytes) < 5 or List.len(bytes) > 129 or (version != "D1" and version != "D2") {
        init(0)
    } else {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 2 }))) {
            Ok(n) => n
            Err(_) => 0
        }
        legacy = version == "D1"
        sector = if legacy { 1 } else { number(bytes, 4) + 1 }
        bank = if legacy { 0 } else { number(bytes, 5) * 4096 + number(bytes, 6) * 64 + number(bytes, 7) }
        head = if legacy { 5 } else { 9 }
        played = List.fold(List.drop_first(bytes, head), start(shift, sector, bank), |acc, b| tick(queue_key(acc, RocText.text_of([b]))))
        m = queue_key(played, RocText.text_of(List.sublist(bytes, { start: head - 1, len: 1 })))
        if sector <= 64 and bank < 262144 and (snapshot(m) == text or (legacy and m.sector == 1 and m.bank == 0 and "D1${RocText.zero_pad(m.shift, 2)}${m.pending}${m.logbook}" == text)) { m } else { init(0) }
    }
}

# Oracles: modular coordinates, fixed orbits, conserved fuel, scripted route.
coast : Model, Str, U64 -> Model
coast = |m, key, n| List.fold(List.repeat("tick", n), update(m, 1, key), |acc, ev| update(acc, 0, ev))

depart = update(init(0), 1, "d")
east = coast(init(0), "d", 8)
south = coast(coast(east, "x", 1), "s", 4)
west = coast(coast(south, "x", 1), "a", 8)
north = coast(coast(west, "x", 1), "w", 4)
delivered = coast(north, "x", 1)

expect tick(init(0)) == init(0) and update(init(1), 1, "?") == init(1)
expect update(depart, 0, "{\"cap\":\"time.tick\"}") == update(depart, 0, "tick")
expect update(depart, 1, "w") == update(init(0), 1, "w")
expect coast(init(0), "a", 3).pos == 101
expect coast(coast(init(0), "d", 1), "d", 2).pos == 92
expect count(coast(coast(init(0), "d", 1), "d", 2)) == 1
expect coast(init(7), "d", 6).phase == "collision"
expect coast(init(0), "x", 120).phase == "timeout"
expect List.fold(List.repeat("x", 24), init(0), |m, k| coast(m, k, 1)).phase == "out_of_fuel"
expect count(east) == 2 and count(south) == 3 and count(west) == 4
expect north.pos == dock and north.phase == "in_progress"
expect delivered.phase == "docked" and delivered.ticks == 28 and delivered.fuel == 16
expect tick(delivered) == delivered and update(delivered, 1, "reset") == init(0)
expect restore(snapshot(depart)) == depart and restore(snapshot(west)) == west
expect restore(snapshot(delivered)) == delivered and restore("D101...") == init(0)
expect restore("D115?a") == init(0) and restore("${snapshot(delivered)}.") == init(0)
expect Str.contains(records(delivered), "\"outcome\":\"docked\"")
expect coast(init(0), ">", 8) == east and update(init(0), 1, "brake").pending == "x"
expect update(delivered, 1, "next").sector == 2 and update(init(0), 1, "next") == init(0)
expect Str.contains(view(delivered), "[next]") and Str.contains(view({ ..init(0), fuel: 3 }), "LOW FUEL")

# Sector escalation: docking banks 608, next starts sector 2 with
# shifted cargo, less fuel/time, faster clock. Legacy D1 saves load.
expect {
    next = update(delivered, 1, "n")
    next.sector == 2 and next.bank == 608 and next.fuel == 22 and time_for(2) == 110
    and next.remaining == [128, 132, 13, 5] and restore(snapshot(next)) == next
    and Str.contains(wants(next), "time.tick:325")
}
expect restore("D100.${delivered.logbook}") == delivered
