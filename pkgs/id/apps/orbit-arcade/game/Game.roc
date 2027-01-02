import lib.RocCap
import lib.RocJson
import kit.Tape
import rng.Rng
import kit.Record
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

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
    refused_caps : List(Str),
    seed : U64, difficulty : U64, ring : U64, sector : U64, fuel : U64, hull : U64,
    satellites : List(Spot), debris : List(Spot), shot : Spot, life : U64,
    beats : U64, kills : U64, wrecks : U64, phase : Str, notice : Str, path : Str,
    paused : Bool, show_help : Bool, debt : U64, streak : U64, endless : Bool, banked : U64,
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
        refused_caps: [],
        seed: s, difficulty, ring: 2, sector: 0, fuel: full_fuel, hull: full_hull,
        satellites: sky.satellites, debris: List.take_first(sky.debris, difficulty), shot: none, life: 0,
        beats: 0, kills: 0, wrecks: 0, phase: "in_progress",
        notice: "Destroy the six satellites (o). The clock starts on your first input.", path: "",
        paused: Bool.False, show_help: Bool.False, debt: 0, streak: 0, endless: Bool.False, banked: 0,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

settle : Model -> Model
settle = |m|
    if List.is_empty(m.satellites) {
        if m.endless {
            earned = score({ ..m, phase: "won" })
            next_streak = m.streak + 1
            sky = field_for((m.seed + next_streak) % seed_count)
            deb_count = if m.difficulty + next_streak > 3 { 3 } else { m.difficulty + next_streak }
            {
                ..m,
                ring: 2,
                sector: 0,
                fuel: full_fuel,
                satellites: sky.satellites,
                debris: List.take_first(sky.debris, deb_count),
                shot: none,
                life: 0,
                beats: 0,
                kills: 0,
                wrecks: 0,
                streak: next_streak,
                banked: earned,
                phase: "in_progress",
                notice: "Sky cleared! Endless wave ${(next_streak + 1).to_str()} - score ${earned.to_str()} banked, faster orbits.",
            }
        } else {
            { ..m, phase: "won", notice: "WIN! Every satellite is down. Press n for the next, harder sky, or reset for a new sky." }
        }
    }
    else if m.hull == 0 { { ..m, phase: "lost", notice: "Hull breached. Press e to ease/retry, or reset for a new sky." } }
    else if m.beats >= beat_limit { { ..m, phase: "lost", notice: "Out of time. Press e to ease/retry, or reset for a new sky." } }
    else { m }

## Gameplay has begun once a burn, shot or beat is on the tape; the
## r/n meta prefix (reset debt / win streak) does not start the clock.
started : Model -> Bool
started = |m| Str.contains(m.path, "w") or Str.contains(m.path, "s") or Str.contains(m.path, "x") or Str.contains(m.path, ".")

## Loud rejection: only the notice changes, never the run.
error : Model, Str -> Model
error = |m, message| { ..m, notice: message }

meta_cap : U64
meta_cap = 20

meta_path : Str, U64 -> Str
meta_path = |symbol, count| Str.join_with(List.repeat(symbol, count), "")

## Reset reshuffles to the next seed at the same level and adds one
## debt (-25 pts), so neither memorising one sky nor cycling seeds
## for an easy layout is free. Ease (after a loss) shares the debt.
retry_notice : U64, U64, U64 -> Str
retry_notice = |seed, difficulty, debt| "New sky seed ${seed.to_str()}, ${Record.level_name(difficulty)} - debt ${debt.to_str()} (-25 pts each). Destroy the six satellites (o)."

reset_run : Model -> Model
reset_run = |m| {
    debt = if m.debt >= meta_cap { meta_cap } else { m.debt + 1 }
    base = start(m.seed + 1, m.difficulty)
    { ..base, debt, path: meta_path("r", debt), notice: retry_notice(base.seed, base.difficulty, debt) }
}

ease_run : Model -> Model
ease_run = |m| {
    debt = if m.debt >= meta_cap { meta_cap } else { m.debt + 1 }
    base = if m.difficulty > 1 { start(m.seed, m.difficulty - 1) } else { start(m.seed + 1, 1) }
    { ..base, debt, path: meta_path("r", debt), notice: retry_notice(base.seed, base.difficulty, debt) }
}

## A win escalates: same sky one level harder, or a fresh sky on Hard.
next_notice : U64, U64, U64 -> Str
next_notice = |seed, difficulty, streak| "Escalated: seed ${seed.to_str()}, ${Record.level_name(difficulty)} - streak ${streak.to_str()} (+50 pts each). Destroy the six satellites (o)."

next_run : Model -> Model
next_run = |m| {
    streak = if m.streak >= meta_cap { meta_cap } else { m.streak + 1 }
    base = if m.difficulty < 3 { start(m.seed, m.difficulty + 1) } else { start(m.seed + 1, 3) }
    { ..base, streak, path: meta_path("n", streak), notice: next_notice(base.seed, base.difficulty, streak) }
}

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
    if m.fuel == 0 {
        error(m, "ERROR: tank dry - no burn. Kills salvage +1 fuel; live commands are in the Buttons row.")
    } else if !room {
        error(m, "ERROR: already on the ${if outward { "outer" } else { "inner" }} ring - that burn is not live.")
    } else {
        ring = if outward { m.ring + 1 } else { m.ring - 1 }
        here = { ring, sector: m.sector }
        hit = index_where(m.debris, |d| d == here)
        moved = { ..m, ring, fuel: m.fuel - 1, path: "${m.path}${key}", show_help: Bool.False, notice: "Burned to ring ${ring.to_str()}." }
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
        error(m, "ERROR: a shot is already flying - fire is not live until it lands or fades.")
    } else {
        here = { ring: m.ring, sector: m.sector }
        hit = index_where(m.satellites, |t| t == here)
        fired = { ..m, path: "${m.path}x", show_help: Bool.False }
        if hit == missing {
            settle({ ..fired, shot: here, life: shot_life, notice: "Shot away on ring ${m.ring.to_str()}." })
        } else {
            settle({ ..fired, satellites: drop_at(m.satellites, hit), kills: m.kills + 1, fuel: if m.fuel >= full_fuel { m.fuel } else { m.fuel + 1 }, notice: "Satellite down. +1 fuel salvaged." })
        }
    }

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "Out of time. Press e to ease/retry, or reset for a new sky." } } else { m }

beat : Model -> Model
beat = |m|
    if m.phase != "in_progress" { error(m, "ERROR: the run is over - ${if m.phase == "won" { "n escalates" } else { "e eases/retries" }}, reset reshuffles, help explains.") }
    else if m.paused { error(m, "ERROR: paused - resume, reset or help are live; the clock is frozen.") }
    else if !started(m) { error(m, "ERROR: the clock has not started - burn (w/s) or fire (x) first; v picks the level.") }
    else { capped(tick(m)) }
update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps }
        }
    } else {
        { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key|
    if Str.starts_with(key, "{") { button(m, key) }
    else if key == "reset" or key == "RESET" { reset_run(m) }
    else if key == "help" or key == "Help" or key == "HELP" or key == "?" { { ..m, show_help: !m.show_help } }
    else if key == "endless" or key == "Endless" or key == "ENDLESS" {
        if m.phase == "won" {
            earned = score(m)
            next_streak = m.streak + 1
            sky = field_for((m.seed + next_streak) % seed_count)
            deb_count = if m.difficulty + next_streak > 3 { 3 } else { m.difficulty + next_streak }
            {
                ..m,
                ring: 2, sector: 0, fuel: full_fuel, satellites: sky.satellites,
                debris: List.take_first(sky.debris, deb_count), shot: none, life: 0,
                beats: 0, kills: 0, wrecks: 0, streak: next_streak, banked: earned,
                endless: Bool.True, phase: "in_progress", path: "${m.path}m",
                notice: "Endless wave ${(next_streak + 1).to_str()}! Score ${earned.to_str()} banked.",
            }
        } else {
            { ..m, endless: !m.endless, path: "${m.path}m", notice: if !m.endless { "Endless mode ON: clearing all satellites launches the next faster sky." } else { "Endless mode OFF." } }
        }
    }
    else if key == "n" or key == "N" {
        if m.phase == "won" { next_run(m) } else { error(m, "ERROR: n (next, harder sky) is live only after a win.") }
    }
    else if key == "e" or key == "E" {
        if m.phase == "lost" { ease_run(m) } else { error(m, "ERROR: e (ease/retry) is live only after a loss.") }
    }
    else if m.phase != "in_progress" { error(m, "ERROR: the run is over - ${if m.phase == "won" { "n escalates" } else { "e eases/retries" }}, reset reshuffles, help explains.") }
    else if key == "p" or key == "P" { { ..m, paused: !m.paused } }
    else if key == "pause" or key == "Pause" or key == "PAUSE" {
        if m.paused { error(m, "ERROR: already paused - resume, reset or help are live.") } else { { ..m, paused: Bool.True } }
    }
    else if key == "resume" or key == "Resume" or key == "RESUME" {
        if m.paused { { ..m, paused: Bool.False } } else { error(m, "ERROR: not paused - resume is not live.") }
    }
    else if m.paused { error(m, "ERROR: paused - resume, reset or help are live; the clock is frozen.") }
    else if RocCap.is_beat(key) { beat(m) }
    else if key == "v" or key == "V" {
        if started(m) {
            error(m, "ERROR: level (v) is live only before play - reset reshuffles at this level, e eases after a loss.")
        } else {
            base = start(m.seed, 1 + m.difficulty % 3)
            notice = if m.debt > 0 { retry_notice(base.seed, base.difficulty, m.debt) } else if m.streak > 0 { next_notice(base.seed, base.difficulty, m.streak) } else { m.notice }
            { ..base, debt: m.debt, streak: m.streak, path: m.path, show_help: m.show_help, notice }
        }
    }
    else if key == "w" or key == "W" { capped(burn(m, "w")) }
    else if key == "s" or key == "S" { capped(burn(m, "s")) }
    else if key == "x" or key == "X" { capped(fire(m)) }
    else { error(m, "ERROR: unknown input - live commands are exactly the tokens in the Buttons row.") }

# On-screen buttons (last view row, y = 9): labels are the exact typed
# tokens, only live commands are shown, and click geometry is derived
# from the same token list the view renders, so they cannot drift apart.
buttons_for : Model -> List(Str)
buttons_for = |m|
    if m.paused { ["resume", "reset", "help"] }
    else if m.phase == "won" { ["n", "reset", "help"] }
    else if m.phase == "lost" { ["e", "reset", "help"] }
    else {
        with_w = if m.ring < 3 and m.fuel > 0 { ["w"] } else { [] }
        with_s = if m.ring > 1 and m.fuel > 0 { List.append(with_w, "s") } else { with_w }
        with_x = if m.shot.ring == 0 { List.append(with_s, "x") } else { with_s }
        with_v = if !started(m) { List.append(with_x, "v") } else { with_x }
        List.concat(with_v, ["pause", "reset", "help"])
    }

buttons_row : Model -> Str
buttons_row = |m| "Buttons: ${Str.join_with(List.map(buttons_for(m), |token| "[${token}]"), "  ")}"

button : Model, Str -> Model
button = |m, raw|
    if RocCap.is_beat(raw) {
        beat(m)
    } else {
        match RocJson.decode(raw) {
            Ok(doc) => {
                is_click = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
                click_x = RocJson.get_number_u64_or(doc, "x", 255)
                click_y = RocJson.get_number_u64_or(doc, "y", 255)
                picked = List.fold(buttons_for(m), { at: 9, key: "" }, |acc, token| {
                    width = Str.count_utf8_bytes(token) + 2
                    { at: acc.at + width + 2, key: if acc.key == "" and click_x >= acc.at and click_x < acc.at + width { token } else { acc.key } }
                })
                if !is_click or click_y != 9 or picked.key == "" { m } else { update(m, 1, picked.key) }
            }
            Err(_) => m
        }
    }

## Difficulty scales the score (Easy half, Normal as-is, Hard 1.5x) so
## farming Easy cannot match a Hard run; reset/ease debt costs 25 each
## and a win streak pays 50 each. Debris and salvage are finite, so
## fuel/hull/wreck farming is bounded by the sky itself.
score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 200 + 2 * (beat_limit - m.beats) + 10 * m.fuel + 50 * m.hull } else { 0 }
    scaled = (100 * m.kills + 20 * m.wrecks + bonus) * m.difficulty / 2
    earned = m.banked + scaled + (if m.endless { 0 } else { 50 * m.streak })
    penalty = 25 * m.debt
    if earned > penalty { earned - penalty } else { 0 }
}

grade : Model -> Str
grade = |m| {
    points = score(m)
    if m.phase == "won" and points >= 1150 { "S" }
    else if m.phase == "won" and points >= 1000 { "A" }
    else if m.phase == "won" and points >= 800 { "B" }
    else if points >= 550 { "C" }
    else if points >= 300 { "D" }
    else if points >= 100 { "E" }
    else { "F" }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

wave_beat_ms : U64 -> U64
wave_beat_ms = |streak| {
    drop = streak * 40
    if drop >= 280 { 220 } else { 500 - drop }
}

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !m.paused, wave_beat_ms(m.streak))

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
    goal = "GOAL destroy all 6 satellites (o): ${List.len(m.satellites).to_str()} left, by beat ${beat_limit.to_str()}"
    danger = "DANGER debris (*) ${List.len(m.debris).to_str()}  hull ${m.hull.to_str()}/${full_hull.to_str()}  fuel ${m.fuel.to_str()}/${full_fuel.to_str()}  beat ${m.beats.to_str()}/${beat_limit.to_str()}  SCORE ${score(m).to_str()} pts  GRADE ${grade(m)}${if m.debt > 0 { "  debt ${m.debt.to_str()}" } else { "" }}${if m.streak > 0 { "  streak ${m.streak.to_str()}" } else { "" }}"
    hint = if m.paused { "Controls: resume unfreezes  reset new sky (+debt)  help controls" }
        else if m.phase == "won" { "Controls: n next harder sky  reset new sky (+debt)  help controls" }
        else if m.phase == "lost" { "Controls: e ease/retry (+debt)  reset new sky (+debt)  help controls" }
        else if !started(m) { "Controls: w burn out  s burn in  x fire  v level before play  pause  ? help" }
        else { "Controls: w burn out  s burn in  x fire  pause  ? help  reset new sky (+debt)" }
    notice_line = if m.show_help { "Help: w burns out, s burns in, x fires along ring, v picks level before play; destroy all 6 satellites (o), avoid debris (*); pause/resume, n after a win, e after a loss, reset reshuffles with debt.${paused_note}" }
        else if m.paused { "PAUSED - resume, reset or help are live; the clock is frozen." }
        else { m.notice }
    nearest = match List.first(m.satellites) {
        Ok(t) => "Next satellite: ring ${t.ring.to_str()} sector ${t.sector.to_str()} (you: ring ${m.ring.to_str()} sector ${m.sector.to_str()})${if m.fuel <= 2 and m.phase == "in_progress" { "  LOW FUEL - kills salvage +1" } else { "" }}${if m.shot.ring != 0 { "  shot flying ring ${m.shot.ring.to_str()} sector ${m.shot.sector.to_str()}" } else { "" }}"
        Err(_) => "Sky clear."
    }
    "GRAVITY GUNNER  ${level(m)}  seed ${m.seed.to_str()}  SCORE ${score(m).to_str()} pts  GRADE ${grade(m)}${paused_note}\n${rings}\n${goal}\n${danger}\n${nearest}\n${notice_line}\n${hint}\n${buttons_row(m)}"
}


layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = score(m).to_str()
    ar_elig_json = if m.debt == 0 { "true" } else { "false" }
    ar_summary = "Gravity Gunner ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"orbit-arcade\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"kills\":${m.kills.to_str()},\"ticks\":${m.beats.to_str()},\"streak\":${m.streak.to_str()},\"debt\":${m.debt.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"kills\":${m.kills.to_str()},\"wrecks\":${m.wrecks.to_str()},\"hull\":${m.hull.to_str()},\"fuel\":${m.fuel.to_str()},\"beats\":${m.beats.to_str()},\"debt\":${m.debt.to_str()},\"streak\":${m.streak.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick. r/n are the meta prefix only:
## r restores one reset/ease debt, n one win streak, and either after
## gameplay (or mixed with the other) is left unrecorded so the
## canonical-tape check in Tape.replay rejects the forgery.
tape_key : Model, Str -> Model
tape_key = |m, key|
    if key == "." { update(m, 1, "tick") }
    else if key == "r" {
        if !started(m) and m.streak == 0 and m.debt < meta_cap {
            debt = m.debt + 1
            { ..m, debt, path: "${m.path}r", notice: retry_notice(m.seed, m.difficulty, debt) }
        } else { m }
    }
    else if key == "n" {
        if !started(m) and m.debt == 0 and m.streak < meta_cap {
            streak = m.streak + 1
            { ..m, streak, path: "${m.path}n", notice: next_notice(m.seed, m.difficulty, streak) }
        } else { m }
    }
    else if key == "m" { update(m, 1, "endless") }
    else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore recomputes the sky, the orbits and the score.
# Legacy OA1 (unpaused) / OA2 (paused in_progress) tapes are unchanged.
# Runs carrying reset debt or a win streak use OA3 (unpaused) / OA4
# (paused in_progress); an OA3/OA4 tape with no meta prefix, an OA1/OA2
# tape smuggling one, or a paused tape that is not in_progress is a
# forgery and falls back to init(0). Tape.replay bounds seeds to 90,
# levels to 3 and the tape to the 400-input budget, and its canonical
# rewrite check rejects junk, dead or out-of-order inputs on the tape.
extended : Model -> Bool
extended = |m| m.debt > 0 or m.streak > 0 or m.endless or m.banked > 0

snapshot : Model -> Str
snapshot = |m| Tape.write(if m.paused { if extended(m) { "OA4" } else { "OA2" } } else if extended(m) { "OA3" } else { "OA1" }, m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "OA4") {
        match Tape.replay(text, "OA4", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, |m| Tape.write("OA4", m.seed, m.difficulty, m.path)) {
            Ok(m) => if m.phase == "in_progress" and extended(m) { { ..m, paused: Bool.True } } else { init(0) }
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "OA3") {
        match Tape.replay(text, "OA3", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, |m| Tape.write("OA3", m.seed, m.difficulty, m.path)) {
            Ok(m) => if extended(m) { m } else { init(0) }
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "OA2") {
        match Tape.replay(text, "OA2", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, |m| Tape.write("OA2", m.seed, m.difficulty, m.path)) {
            Ok(m) => if m.phase == "in_progress" and !extended(m) { { ..m, paused: Bool.True } } else { init(0) }
            Err(_) => init(0)
        }
    } else {
        match Tape.replay(text, "OA1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) {
            Ok(m) => if extended(m) { init(0) } else { m }
            Err(_) => init(0)
        }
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
    out.phase == "won" and out.wrecks == 3 and out.fuel == 8 and score(out) == 1863 and grade(out) == "S"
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
    drifting.phase == "lost" and drifting.hull == 1 and drifting.beats == 100 and drifting.notice == "Out of time. Press e to ease/retry, or reset for a new sky."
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
expect {
    won = play(init(0), route_zero)
    reset = update(won, 1, "reset")
    dead = update(won, 1, "x")
    reset.seed == 1 and reset.difficulty == 2 and reset.debt == 1 and reset.path == "r" and reset.phase == "in_progress"
        and restore(snapshot(reset)) == reset
        and Str.starts_with(snapshot(reset), "OA3")
        and dead.path == won.path and dead.phase == "won" and Str.contains(dead.notice, "ERROR")
}
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "x."))}x") == init(0)
expect restore("OA1104") == init(0) and restore("OA1002") == init(0) and restore("OA1") == init(0) and restore("bad") == init(0)
expect Str.contains(view(init(0)), "Ring 2 (2/beat) A") and Str.contains(view(init(0)), "v level before play") and Str.contains(view(init(0)), "GOAL") and Str.contains(view(init(0)), "DANGER") and Str.contains(view(init(0)), "SCORE") and Str.contains(view(init(0)), "GRADE F")
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")

# Buttons: the last row (y = 9) shows only live exact tokens and a
# click on a token does exactly what typing it does.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
expect update(init(0), 1, click_at("10", "9")) == play(init(0), "w")
expect update(init(0), 1, click_at("20", "9")) == play(init(0), "x")
expect update(init(0), 1, click_at("25", "9")) == play(init(0), "v")
# After w the row is [s] [x] [pause] [reset] [help]: [reset] spans x 28-34.
expect Str.contains(view(play(init(0), "w")), "Buttons: [s]  [x]  [pause]  [reset]  [help]") and update(play(init(0), "w"), 1, click_at("30", "9")).seed == 1
expect update(init(0), 1, click_at("10", "0")) == init(0)
expect Str.contains(view(init(0)), "Buttons: [w]  [s]  [x]  [v]  [pause]  [reset]  [help]") and Str.contains(view(init(0)), "Next satellite: ring 1 sector 17")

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
        and update(paused, 1, "tick").path == paused.path
        and Str.contains(update(paused, 1, "tick").notice, "ERROR")
        and Str.contains(update(paused, 1, "{\"cap\":\"time.tick\"}").notice, "ERROR")
        and update(paused, 1, "s").path == paused.path
        and Str.contains(update(paused, 1, "s").notice, "ERROR")
        and Str.contains(update(paused, 1, "x").notice, "ERROR")
        and update(paused, 1, click_at("10", "9")) == resumed
        and !Str.contains(wants(paused), "time.tick")
        and Str.contains(wants(running), "time.tick:500")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "Buttons: [resume]  [reset]  [help]")
        and !Str.contains(view(paused), "[w]")
        and helped.paused and helped.show_help
        and Str.contains(view(helped), "Help:")
        and Str.contains(view(helped), "PAUSED")
        and closed == paused
        and restore(snapshot(paused)) == paused
        and restore(forged_won) == init(0)
        and restore("OA2102z") == init(0)
        and update(paused, 1, "reset").seed == 1
        and update(paused, 1, click_at("20", "9")).seed == 1
        and Str.contains(update(out, 1, "pause").notice, "ERROR")
        and update(out, 1, "pause").path == out.path
}

# Oracle: paused Buttons row is [resume] [reset] [help] only; [reset]
# reshuffles unpaused with debt, gameplay tokens are absent and typed
# gameplay is a loud zero-change ERROR.
expect {
    running = play(init(0), "w.")
    paused = update(running, 1, "pause")
    reset_from_click = update(paused, 1, click_at("20", "9"))
    fresh_paused = update(init(0), 1, "pause")
    paused.paused
        and reset_from_click.seed == 1
        and reset_from_click.debt == 1
        and !reset_from_click.paused
        and restore(snapshot(reset_from_click)) == reset_from_click
        and !Str.contains(view(paused), "[x]")
        and !Str.contains(view(paused), "[v]")
        and !Str.contains(view(paused), "[pause]")
        and Str.contains(update(paused, 1, "w").notice, "ERROR")
        and update(paused, 1, "w").path == paused.path
        and fresh_paused.paused
        and Str.contains(update(fresh_paused, 1, "v").notice, "ERROR")
        and update(fresh_paused, 1, "v").path == fresh_paused.path
}

# Win escalates (n) and loss eases (e), to completion on both sides:
# Normal win -> Hard same sky -> Hard win -> fresh Hard sky, streak 2;
# timed-out loss -> Easy same sky with debt, OA3 round-trip.
expect {
    won = play(init(0), route_zero)
    harder = update(won, 1, "n")
    won_hard = play(harder, "x..sx.wwx.x..s.x.sx..w....sx.ww....x.....sx")
    fresh_hard = update(won_hard, 1, "n")
    lost = play(init(0), "w${Str.join_with(List.repeat(".", 100), "")}")
    eased = update(lost, 1, "e")
    grade(won) == "S"
        and harder.difficulty == 3 and harder.seed == 0 and harder.streak == 1 and harder.path == "n"
        and List.len(harder.debris) == 3 and score(harder) == 50
        and restore(snapshot(harder)) == harder
        and won_hard.phase == "won" and score(won_hard) == 1913
        and fresh_hard.seed == 1 and fresh_hard.difficulty == 3 and fresh_hard.streak == 2 and fresh_hard.path == "nn"
        and restore(snapshot(fresh_hard)) == fresh_hard
        and lost.phase == "lost"
        and eased.difficulty == 1 and eased.seed == 0 and eased.debt == 1 and eased.path == "r"
        and List.len(eased.debris) == 1
        and restore(snapshot(eased)) == eased
        and Str.contains(view(won), "Buttons: [n]  [reset]  [help]")
        and Str.contains(view(lost), "Buttons: [e]  [reset]  [help]")
        and Str.contains(update(init(0), 1, "n").notice, "ERROR")
        and Str.contains(update(init(0), 1, "e").notice, "ERROR")
}

# Junk and dead commands are loud ERRORs with zero run change;
# uppercase burns/fire/level are live aliases recorded canonically.
expect {
    junk = update(init(0), 1, "jump")
    flying = play(init(0), "x")
    outer = play(init(0), "w")
    dry = play(init(0), Str.join_with(List.repeat("ws", 6), ""))
    Str.contains(junk.notice, "ERROR") and junk.path == "" and junk.ring == 2 and score(junk) == 0
        and play(init(0), "W") == play(init(0), "w")
        and play(init(0), "X").path == "x"
        and play(init(0), "V").difficulty == 3
        and Str.contains(update(flying, 1, "x").notice, "ERROR") and update(flying, 1, "x").path == "x"
        and !Str.contains(view(flying), "[x]")
        and Str.contains(update(outer, 1, "w").notice, "ERROR") and update(outer, 1, "w").path == "w"
        and !Str.contains(view(outer), "[w]") and Str.contains(view(outer), "[s]")
        and dry.fuel == 0 and Str.contains(update(dry, 1, "s").notice, "ERROR")
        and !Str.contains(view(dry), "[w]") and !Str.contains(view(dry), "[s]")
        and Str.contains(update(play(init(0), "w"), 1, "v").notice, "ERROR")
        and !Str.contains(view(play(init(0), "w")), "[v]")
        and Str.contains(update(init(0), 1, "tick").notice, "ERROR")
        and Str.contains(update(init(0), 1, "resume").notice, "ERROR")
}

# Reset debt accumulates across seed cycling, difficulty scaling makes
# Easy farming worth half, and a loss cannot grade above C.
expect {
    cycled = update(update(init(0), 1, "reset"), 1, "reset")
    won = play(init(0), route_zero)
    easy_won = { ..won, difficulty: 1 }
    indebted_won = { ..won, debt: 2, path: "rr${won.path}" }
    lost_rich = { ..won, phase: "lost" }
    cycled.seed == 2 and cycled.debt == 2 and cycled.path == "rr" and !started(cycled)
        and restore(snapshot(cycled)) == cycled
        and score(easy_won) == 589 and grade(easy_won) == "C"
        and score(indebted_won) == 1128 and grade(indebted_won) == "A"
        and grade(lost_rich) == "C"
        and update(cycled, 1, "v").debt == 2
        and restore(snapshot(update(cycled, 1, "v"))) == update(cycled, 1, "v")
}

# Snapshot forgery: OA3/OA4 need a meta prefix, OA1/OA2 reject one,
# meta after gameplay or mixed r/n is rejected, paused OA4 round-trips
# and a forged paused win falls back to init(0). Legacy OA1 still works.
expect {
    reset = update(init(0), 1, "reset")
    paused_reset = update(play(reset, "w."), 1, "pause")
    won = play(init(0), route_zero)
    Str.starts_with(snapshot(paused_reset), "OA4")
        and restore(snapshot(paused_reset)) == paused_reset
        and restore(Tape.write("OA3", 0, 2, "x")) == init(0)
        and restore(Tape.write("OA1", 1, 2, "r")) == init(0)
        and restore(Tape.write("OA2", 1, 2, "r")) == init(0)
        and restore(Tape.write("OA3", 0, 2, "wr")) == init(0)
        and restore(Tape.write("OA3", 0, 2, "rn")) == init(0)
        and restore(Tape.write("OA3", 0, 2, "nr")) == init(0)
        and restore(Tape.write("OA4", 0, 2, route_zero)) == init(0)
        and restore(Tape.write("OA3", 90, 2, "r")) == init(0)
        and restore(snapshot(won)) == won
        and Str.starts_with(snapshot(won), "OA1")
}

# Endless mode auto-advances past sky clear without stopping on "won", banking score, preserving hull, and escalating debris & tick speed.
expect {
    e0 = update(init(0), 1, "endless")
    e2 = play(e0, route_zero)
    e0.endless
        and e2.phase == "in_progress"
        and e2.streak == 1
        and score(e2) >= 1000
        and e2.hull == full_hull
        and List.len(e2.debris) > List.len(init(0).debris)
        and wave_beat_ms(e2.streak) < wave_beat_ms(0)
        and restore(snapshot(e2)) == e2
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:500 in wants without crashing,
# and records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:500\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = { ..init(1), difficulty: 1 }
    m_norm = { ..init(1), difficulty: 2 }
    m_hard = { ..init(1), difficulty: 3 }
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_debt_rec = records({ ..init(0), debt: 10 })
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"orbit-arcade\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_debt_rec, "\"leaderboard_eligible\":false")
}
