import lib.RocCap
import lib.RocJson
import kit.Tape
import rng.Rng
import kit.Record
import lib.RocList

# Gravity Gunner: an orbital shooter with no direct steering.
#
# Three rings circle a central mass, each split into 24 sectors. Every
# body on a ring orbits prograde at the ring's pace: ring 1 moves three
# sectors a beat, ring 2 two and ring 3 one. A burn (W out, S in) moves the
# ship to the next ring at the same sector and costs one unit of fuel. A
# shot leaves the ship's sector and follows its ring at four sectors a beat
# for four beats, so it curves with the orbit. Debris orbits retrograde one
# sector a beat; it can be shot, and it costs a hull point if it meets the
# ship. Destroy all six satellites within 100 beats.
#
# Each beat runs four fixed sub-steps in a fixed order (ship, satellites,
# debris, shot, then collisions), so a tape of inputs always replays to the
# same state. Bodies moving in opposite directions also collide when they
# swap sectors inside one sub-step.
Spot : { ring : U64, sector : U64 }

Model : {
    seed : U64, difficulty : U64, ring : U64, sector : U64, fuel : U64, hull : U64,
    satellites : List(Spot), debris : List(Spot), shot : Spot, life : U64,
    beats : U64, kills : U64, wrecks : U64, phase : Str, notice : Str, path : Str,
    paused : Bool, show_help : Bool,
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

sectors : U64
sectors = 24

shot_life : U64
shot_life = 4

full_fuel : U64
full_fuel = 12

full_hull : U64
full_hull = 3

beat_limit : U64
beat_limit = 100

target_count : U64
target_count = 6

## Accepted inputs, beats included, before the run times out.
max_path : U64
max_path = 400

seed_count : U64
seed_count = 90

## The empty spot: no shot is flying.
none : Spot
none = { ring: 0, sector: 0 }

missing : U64
missing = 99

## ---- orbits --------------------------------------------------------------------

## Sectors a ring moves per beat: the inner ring is the fastest.
pace : U64 -> U64
pace = |ring| 4 - ring

## A prograde body moves on the first `pace` sub-steps of each beat.
drift : Spot, U64 -> Spot
drift = |spot, step| if step < pace(spot.ring) { forward(spot) } else { spot }

forward : Spot -> Spot
forward = |spot| { ring: spot.ring, sector: (spot.sector + 1) % sectors }

backward : Spot -> Spot
backward = |spot| { ring: spot.ring, sector: (spot.sector + sectors - 1) % sectors }

## Debris moves retrograde on the first sub-step only; this is where a
## piece of debris was before sub-step `step`.
earlier : Spot, U64 -> Spot
earlier = |spot, step| if step == 0 { forward(spot) } else { spot }

## A mover meets a retrograde piece when they share a sector or swap.
crosses : Spot, Spot, Spot, Spot -> Bool
crosses = |mover_before, mover_after, piece_before, piece_after|
    mover_after.ring == piece_after.ring and (mover_after.sector == piece_after.sector or (mover_before.sector == piece_after.sector and piece_before.sector == mover_after.sector))

index_where : List(Spot), (Spot -> Bool) -> U64
index_where = |spots, wanted| List.fold(RocList.indices(List.len(spots)), missing, |found, i| {
    spot = List.get(spots, i) ?? none
    if found == missing and wanted(spot) { i } else { found }
})

drop_at : List(Spot), U64 -> List(Spot)
drop_at = |spots, i| List.concat(List.take_first(spots, i), List.drop_first(spots, i + 1))

## ---- seeded field --------------------------------------------------------------

Field : { satellites : List(Spot), debris : List(Spot) }

## Six satellites anywhere, then three pieces of debris on the far side of
## the sky from the ship's start; the level uses the first one, two or three.
field_for : U64 -> Field
field_for = |seed| {
    placed = List.fold(RocList.indices(target_count), { rng: seed + 1, spots: [] }, |acc, _i| {
        ring = Rng.park_miller_sample(acc.rng, 3)
        sector = Rng.park_miller_sample(ring.rng, sectors)
        { rng: sector.rng, spots: List.append(acc.spots, { ring: ring.index + 1, sector: sector.index }) }
    })
    scattered = List.fold(RocList.indices(3), { rng: placed.rng, spots: [] }, |acc, _i| {
        ring = Rng.park_miller_sample(acc.rng, 3)
        sector = Rng.park_miller_sample(ring.rng, 12)
        { rng: sector.rng, spots: List.append(acc.spots, { ring: ring.index + 1, sector: 6 + sector.index }) }
    })
    { satellites: placed.spots, debris: scattered.spots }
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    sky = field_for(s)
    {
        seed: s, difficulty, ring: 2, sector: 0, fuel: full_fuel, hull: full_hull,
        satellites: sky.satellites, debris: List.take_first(sky.debris, difficulty), shot: none, life: 0,
        beats: 0, kills: 0, wrecks: 0, phase: "in_progress",
        notice: "Destroy the six satellites (o). The clock starts on your first input.", path: "",
        paused: Bool.False, show_help: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

settle : Model -> Model
settle = |m|
    if List.is_empty(m.satellites) { { ..m, phase: "won", notice: "WIN! Every satellite is down." } }
    else if m.hull == 0 { { ..m, phase: "lost", notice: "Hull breached. Reset to retry." } }
    else if m.beats >= beat_limit { { ..m, phase: "lost", notice: "Out of time. Reset to retry." } }
    else { m }

## One of the four sub-steps of a beat.
substep : Model, U64 -> Model
substep = |m, step| {
    ship_before = { ring: m.ring, sector: m.sector }
    ship_after = drift(ship_before, step)
    satellites = List.map(m.satellites, |t| drift(t, step))
    moved = if step == 0 { List.map(m.debris, backward) } else { m.debris }
    shot_before = m.shot
    flying = if m.shot.ring == 0 { none } else { forward(m.shot) }
    struck = if flying.ring == 0 { missing } else { index_where(satellites, |t| t == flying) }
    kept = if struck == missing { satellites } else { drop_at(satellites, struck) }
    after_strike = if struck == missing { flying } else { none }
    wreck = if after_strike.ring == 0 { missing } else { index_where(moved, |d| crosses(shot_before, after_strike, earlier(d, step), d)) }
    remaining = if wreck == missing { moved } else { drop_at(moved, wreck) }
    shot = if wreck == missing { after_strike } else { none }
    meets = |d| crosses(ship_before, ship_after, earlier(d, step), d)
    bumps = List.count_if(remaining, meets)
    hull = if bumps >= m.hull { 0 } else { m.hull - bumps }
    notice = if bumps > 0 { "Debris hit the hull." } else if struck != missing { "Satellite down. +1 fuel salvaged." } else if wreck != missing { "Debris cleared." } else { m.notice }
    {
        ..m,
        sector: ship_after.sector,
        satellites: kept,
        debris: List.keep_if(remaining, |d| !meets(d)),
        shot,
        hull,
        kills: if struck == missing { m.kills } else { m.kills + 1 },
        fuel: if struck == missing or m.fuel >= full_fuel { m.fuel } else { m.fuel + 1 },
        wrecks: if wreck == missing { m.wrecks } else { m.wrecks + 1 },
        notice,
    }
}

tick : Model -> Model
tick = |m| {
    stepped = List.fold(RocList.indices(4), { ..m, beats: m.beats + 1, path: "${m.path}." }, |acc, step| substep(acc, step))
    spent = stepped.shot.ring != 0 and stepped.life <= 1
    aged = if stepped.shot.ring == 0 { stepped } else if spent { { ..stepped, shot: none, life: 0 } } else { { ..stepped, life: stepped.life - 1 } }
    settle(aged)
}

burn : Model, Str -> Model
burn = |m, key| {
    outward = key == "w"
    room = if outward { m.ring < 3 } else { m.ring > 1 }
    if m.fuel == 0 or !room {
        m
    } else {
        ring = if outward { m.ring + 1 } else { m.ring - 1 }
        here = { ring, sector: m.sector }
        hit = index_where(m.debris, |d| d == here)
        moved = { ..m, ring, fuel: m.fuel - 1, path: "${m.path}${key}", notice: "Burned to ring ${ring.to_str()}." }
        if hit == missing {
            settle(moved)
        } else {
            settle({ ..moved, debris: drop_at(m.debris, hit), hull: m.hull - 1, notice: "Burned into debris." })
        }
    }
}

fire : Model -> Model
fire = |m|
    if m.shot.ring != 0 {
        m
    } else {
        here = { ring: m.ring, sector: m.sector }
        hit = index_where(m.satellites, |t| t == here)
        fired = { ..m, path: "${m.path}x" }
        if hit == missing {
            settle({ ..fired, shot: here, life: shot_life, notice: "Shot away on ring ${m.ring.to_str()}." })
        } else {
            settle({ ..fired, satellites: drop_at(m.satellites, hit), kills: m.kills + 1, fuel: if m.fuel >= full_fuel { m.fuel } else { m.fuel + 1 }, notice: "Satellite down. +1 fuel salvaged." })
        }
    }

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "Out of time. Reset to retry." } } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if Str.starts_with(key, "{") { button(m, key) }
    else if key == "reset" or key == "RESET" { init(m.seed) }
    else if key == "help" or key == "Help" or key == "HELP" or key == "?" { { ..m, show_help: !m.show_help } }
    else if m.phase != "in_progress" { m }
    else if key == "p" or key == "P" { { ..m, paused: !m.paused } }
    else if key == "pause" or key == "Pause" or key == "PAUSE" { { ..m, paused: Bool.True } }
    else if key == "resume" or key == "Resume" or key == "RESUME" { { ..m, paused: Bool.False } }
    else if m.paused { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "s" { capped(burn({ ..m, show_help: Bool.False }, key)) }
    else if key == "x" { capped(fire({ ..m, show_help: Bool.False })) }
    else { m }

# On-screen buttons (bottom row of the view): a click/tap sends the
# same key the keyboard would, so button play replays identically.
button : Model, Str -> Model
button = |m, raw| {
    match RocJson.decode(raw) {
        Ok(doc) => {
            is_click = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
            x = RocJson.get_number_u64_or(doc, "x", 255)
            y = RocJson.get_number_u64_or(doc, "y", 255)
            key = if !is_click or y != 8 { "" }
                else if x < 12 { "w" }
                else if x < 23 { "s" }
                else if x < 32 { "x" }
                else if x < 41 { "v" }
                else if x < 50 { "reset" }
                else { "" }
            if key == "" { m } else { update(m, 1, key) }
        }
        Err(_) => m
    }
}

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 200 + 2 * (beat_limit - m.beats) + 10 * m.fuel + 50 * m.hull } else { 0 }
    100 * m.kills + 20 * m.wrecks + bonus
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 500)

## ---- view ----------------------------------------------------------------------

mark : Model, Spot -> Str
mark = |m, spot|
    if spot.ring == m.ring and spot.sector == m.sector { "A" }
    else if List.any(m.satellites, |t| t == spot) { "o" }
    else if List.any(m.debris, |d| d == spot) { "*" }
    else if m.shot == spot { "-" }
    else { "." }

orbit_line : Model, U64 -> Str
orbit_line = |m, ring| {
    marks = Str.join_with(List.map(RocList.indices(sectors), |s| mark(m, { ring, sector: s })), "")
    "Ring ${ring.to_str()} (${pace(ring).to_str()}/beat) ${marks}"
}

view : Model -> Str
view = |m| {
    rings = Str.join_with(List.map([3, 2, 1], |r| orbit_line(m, r)), "\n")
    paused_note = if m.paused { "  PAUSED" } else { "" }
    status = "Satellites ${List.len(m.satellites).to_str()}  Hull ${m.hull.to_str()}  Fuel ${m.fuel.to_str()}  Beat ${m.beats.to_str()} of ${beat_limit.to_str()}"
    hint = if m.path == "" { "W burn out  S burn in  X fire  V level before play  P pause  ? help" } else { "W burn out  S burn in  X fire  P pause  ? help" }
    notice_line = if m.paused { "PAUSED  [Resume] P/resume  [Reset] reset  [Help] ?" } else { m.notice }
    help_line = if m.show_help { "\nHelp: W burns out, S burns in, X fires along ring, V picks level before play; destroy all 6 satellites (o) and avoid debris (*); P pause, ? help, reset restarts." } else { "" }
    nearest = match List.first(m.satellites) {
        Ok(t) => "Next satellite: ring ${t.ring.to_str()} sector ${t.sector.to_str()} (you: ring ${m.ring.to_str()} sector ${m.sector.to_str()})${if m.fuel <= 2 and m.phase == "in_progress" { "  LOW FUEL - kills salvage +1" } else { "" }}"
        Err(_) => "Sky clear."
    }
    "GRAVITY GUNNER  ${level(m)}  ${score(m).to_str()} pts${paused_note}\n${rings}\n${status}\n${nearest}\n${notice_line}${help_line}\n${hint}\n[burn out]  [burn in]  [FIRE]  [level]  [reset]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "orbit-arcade", title: "Gravity Gunner", phase: m.phase, level: level(m), difficulty: m.difficulty, score: score(m),
    fields: [{ name: "kills", value: m.kills }, { name: "wrecks", value: m.wrecks }, { name: "hull", value: m.hull }, { name: "fuel", value: m.fuel }, { name: "beats", value: m.beats }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore recomputes the sky, the orbits and the score.
# OA2 preserves paused state without altering path.
snapshot : Model -> Str
snapshot = |m| Tape.write(if m.paused { "OA2" } else { "OA1" }, m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "OA2") {
        match Tape.replay(text, "OA2", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, |m| Tape.write("OA2", m.seed, m.difficulty, m.path)) {
            Ok(m) => if m.phase == "in_progress" { { ..m, paused: Bool.True } } else { init(0) }
            Err(_) => init(0)
        }
    } else {
        Tape.replay(text, "OA1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)
    }

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: six satellites in 26 beats with ten burns, no
# damage, and +1 fuel salvaged per kill (12 - 10 + 6 = 8 left).
route_zero : Str
route_zero = "w..sx.sx.w...sx.wwx...ssx...........wx...."

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.beats == 26 and out.fuel == 8 and out.hull == 3 and out.kills == 6 and score(out) == 1178 and restore(snapshot(out)) == out
}
expect {
    out = play(start(0, 3), "x..sx.wwx.x..s.x.sx..w....sx.ww....x.....sx")
    out.phase == "won" and out.wrecks == 3 and out.fuel == 8 and score(out) == 1242
}
expect {
    sky = field_for(0)
    List.first(sky.satellites) == Ok({ ring: 1, sector: 17 }) and List.len(sky.satellites) == 6 and sky.debris == [{ ring: 3, sector: 14 }, { ring: 3, sector: 8 }, { ring: 2, sector: 7 }]
}
expect List.len(init(0).debris) == 2 and List.len(start(0, 1).debris) == 1 and List.len(start(0, 3).debris) == 3
expect List.all(RocList.indices(seed_count), |s| List.all(field_for(s).debris, |d| d.sector >= 6 and d.sector < 18 and d.ring >= 1 and d.ring <= 3))
expect play(init(0), "....").beats == 0 and play(init(0), "....").path == ""
expect {
    early = play(init(0), "w...")
    early.ring == 3 and early.sector == 3 and early.hull == 3 and early.fuel == 11
}
expect {
    bumped = play(init(0), "w....")
    bumped.hull == 2 and bumped.debris == [{ ring: 3, sector: 10 }] and bumped.sector == 4
}
expect {
    drifting = play(init(0), "w${Str.join_with(List.repeat(".", 100), "")}")
    drifting.phase == "lost" and drifting.hull == 1 and drifting.beats == 100 and drifting.notice == "Out of time. Reset to retry."
}
expect {
    flying = play(init(0), "x.")
    flying.shot == { ring: 2, sector: 4 } and flying.life == 3 and List.first(flying.satellites) == Ok({ ring: 1, sector: 20 })
}
expect play(init(0), "x...").shot == { ring: 2, sector: 12 } and play(init(0), "x....").shot == none
expect play(init(0), "xx").path == "x"
expect play(init(0), "wwww").ring == 3 and play(init(0), "wwww").path == "w"
expect {
    burned = play(init(0), "ssssw${Str.join_with(List.repeat("w", 20), "")}")
    burned.ring == 3 and burned.fuel == 9 and burned.path == "sww"
}
expect {
    empty = play(init(0), Str.join_with(List.repeat("ws", 6), ""))
    empty.fuel == 0 and play(empty, "w").ring == 2
}
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and List.len(harder.debris) == 3 and play(harder, "wv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect crosses({ ring: 1, sector: 5 }, { ring: 1, sector: 6 }, { ring: 1, sector: 6 }, { ring: 1, sector: 5 }) and !crosses({ ring: 1, sector: 5 }, { ring: 1, sector: 6 }, { ring: 2, sector: 6 }, { ring: 2, sector: 5 })
expect pace(1) == 3 and pace(3) == 1 and backward({ ring: 2, sector: 0 }) == { ring: 2, sector: 23 }
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "x."))}x") == init(0)
expect restore("OA1104") == init(0) and restore("OA1002") == init(0) and restore("OA1") == init(0) and restore("bad") == init(0)
expect Str.contains(view(init(0)), "Ring 2 (2/beat) A") and Str.contains(view(init(0)), "V level before play")
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")

# Buttons: the bottom row burns/fires/resets exactly like the keys.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
expect update(init(0), 1, click_at("3", "8")) == play(init(0), "w")
expect update(init(0), 1, click_at("25", "8")) == play(init(0), "x")
expect update(play(init(0), "w"), 1, click_at("43", "8")) == init(0)
expect update(init(0), 1, click_at("3", "0")) == init(0)
expect Str.contains(view(init(0)), "[FIRE]") and Str.contains(view(init(0)), "Next satellite: ring 1 sector 17")

# Oracle: pause freezes ticks/burns/fire/buttons and drops time.tick without altering path,
# round-trips via OA2 snapshot, rejects forged won OA2, and help shows cleanly.
expect {
    running = play(init(0), "w.")
    paused = update(running, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    helped = update(paused, 1, "help")
    closed = update(helped, 1, "?")
    out = play(init(0), route_zero)
    forged_won = Tape.write("OA2", out.seed, out.difficulty, out.path)
    paused.paused
        and paused.path == running.path
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 1, "{\"cap\":\"time.tick\"}") == paused
        and update(paused, 1, "s") == paused
        and update(paused, 1, "x") == paused
        and update(paused, 1, click_at("25", "8")) == paused
        and !Str.contains(wants(paused), "time.tick")
        and Str.contains(wants(running), "time.tick:500")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[Resume]")
        and helped.paused and helped.show_help
        and Str.contains(view(helped), "Help:")
        and Str.contains(view(helped), "PAUSED")
        and closed == paused
        and restore(snapshot(paused)) == paused
        and restore(forged_won) == init(0)
        and restore("OA2102z") == init(0)
        and update(paused, 1, "reset") == init(0)
        and update(paused, 1, click_at("43", "8")) == init(0)
        and update(out, 1, "pause") == out
}

# Oracle: paused on-screen [reset] resets to init(seed) with paused == Bool.False,
# while mapped gameplay action buttons ([burn out], [burn in], [FIRE], [level]) stay blocked.
expect {
    running = play(init(0), "w.")
    paused = update(running, 1, "pause")
    reset_from_click = update(paused, 1, click_at("43", "8"))
    fresh_paused = update(init(0), 1, "pause")
    paused.paused
        and reset_from_click == init(0)
        and !reset_from_click.paused
        and update(paused, 1, click_at("3", "8")) == paused
        and update(paused, 1, click_at("15", "8")) == paused
        and update(paused, 1, click_at("25", "8")) == paused
        and update(paused, 1, click_at("35", "8")) == paused
        and fresh_paused.paused
        and update(fresh_paused, 1, click_at("35", "8")) == fresh_paused
}
