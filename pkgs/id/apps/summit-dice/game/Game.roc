# Summit Dice: push-your-luck alpine ascent with forked routes, seeded weather,
# base camp checkpoints, stamina/rope management, and an AI rival climber.
import lib.RocNum
import lib.RocText
import kit.Tape
import primitives.Cohort

Route : [Sheltered, Glacier, Ridge]
Weather : [Clear, Gusty, Blizzard]

Model : {
    seed : U64,
    rng : U64,
    left : U64,
    right : U64,
    climbs : List(U64),
    camp_climbs : List(U64),
    ropes : U64,
    stamina : U64,
    pitches : U64,
    camps : U64,
    slips : U64,
    avalanches : U64,
    glacier_pitches : U64,
    gear_caches : U64,
    route_bonus : U64,
    gear_bonus : U64,
    lost_steps : U64,
    route : Route,
    pitch_start_route : Route,
    route_switched : Bool,
    phase : Str,
    path : Str,
    last_event : Str,
    rival_steps : U64,
    rival_camp : U64,
    rival_stamina : U64,
    rival_ropes : U64,
    rival_route : Route,
    rival_slips : U64,
    rival_glacier : U64,
    rival_bonus : U64,
    rival_pitches : U64,
    rival_phase : Str,
    level : U64,
    notice : Str,
    debt : U64,
    hints : U64,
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

max_pitches : U64
max_pitches = 12

max_stamina : U64
max_stamina = 10

max_ropes : U64
max_ropes = 4

max_slips : U64
max_slips = 3

peak_target : U64
peak_target = 3

# Next mountains escalate: each level loses a pitch before nightfall
# (floor 8 from level 5); higher levels also start short on gear/stamina
# (see fresh), so escalation never goes flat at the old level-5 cap.
pitch_limit_level : U64 -> U64
pitch_limit_level = |level|
    if level <= 1 { max_pitches }
    else if level >= 5 { 8 }
    else { 13 - level }

pitch_limit : Model -> U64
pitch_limit = |m| pitch_limit_level(m.level)

base_altitude : U64
base_altitude = 3200

step_altitude : U64
step_altitude = 150

# Saturating arithmetic and safe list helpers.

get_u64 : List(U64), U64 -> U64
get_u64 = |items, i| match List.get(items, i) {
    Ok(v) => v
    Err(_) => 0
}

set_u64 : List(U64), U64, U64 -> List(U64)
set_u64 = |items, i, v| match List.set(items, i, v) {
    Ok(next) => next
    Err(_) => items
}

# A full-period stream over 6000 states. Each face occupies 1000 states.
advance : U64 -> U64
advance = |rng| (61 * rng + 1723) % 6000

face : U64 -> U64
face = |rng| 1 + rng / 1000

roll : Model -> Model
roll = |m| {
    first = advance(m.rng)
    second = advance(first)
    { ..m, rng: second, left: face(first), right: face(second) }
}

wants : Model -> Str
wants = |_m| "{}"

route_name : Route -> Str
route_name = |r| match r {
    Sheltered => "Sheltered"
    Glacier => "Glacier"
    Ridge => "Ridge"
}

route_short : Route -> Str
route_short = |r| match r {
    Sheltered => "Shl"
    Glacier => "Glc"
    Ridge => "Rdg"
}

route_code : Route -> U64
route_code = |r| match r {
    Sheltered => 1
    Glacier => 2
    Ridge => 3
}

route_stamina_cost : Route -> U64
route_stamina_cost = |r| match r {
    Sheltered => 1
    Glacier => 1
    Ridge => 2
}

route_from_key : Str -> [Pick(Route), None]
route_from_key = |key|
    if key == "1" { Pick(Sheltered) }
    else if key == "2" { Pick(Glacier) }
    else if key == "3" { Pick(Ridge) }
    else { None }

# Seeded weather evolves in 2-pitch fronts independently of the dice stream.
weather_slot : U64, U64 -> U64
weather_slot = |seed, pitch| (seed * 7 + (pitch / 2) * 3 + seed / 5) % 10

weather_at : U64, U64 -> Weather
weather_at = |seed, pitch| {
    s = weather_slot(seed, pitch)
    if s < 5 { Clear }
    else if s < 8 { Gusty }
    else { Blizzard }
}

weather_name : Weather -> Str
weather_name = |w| match w {
    Clear => "Clear"
    Gusty => "Gusty"
    Blizzard => "Blizzard"
}

# Slip threshold out of 10 before rope anchoring. Sheltered is always safe.
base_slip_threshold : Route, Weather -> U64
base_slip_threshold = |r, w| match r {
    Sheltered => 0
    Glacier => match w {
        Clear => 0
        Gusty => 2
        Blizzard => 4
    }
    Ridge => match w {
        Clear => 1
        Gusty => 4
        Blizzard => 7
    }
}

effective_slip_threshold : Route, Weather, Bool -> U64
effective_slip_threshold = |r, w, rope| {
    raw = base_slip_threshold(r, w)
    if rope { RocNum.sub_floor(raw, 2) } else { raw }
}

# Deterministic hazard check (0..9) that never consumes the dice RNG stream.
hazard_roll : Model -> U64
hazard_roll = |m|
    (m.seed * 13 + m.rng * 3 + m.pitches * 7 + m.left * 5 + m.right * 11 + route_code(m.route) * 17) % 10

fresh : U64, U64 -> Model
fresh = |seed, level| {
    s = seed % 6000
    roll({ difficulty: "normal",
        seed: s,
        rng: s,
        left: 0,
        right: 0,
        climbs: [0, 0, 0, 0, 0, 0],
        camp_climbs: [0, 0, 0, 0, 0, 0],
        ropes: if level >= 6 { 1 } else { 2 },
        stamina: if level >= 8 { 8 } else if level >= 7 { 9 } else { max_stamina },
        pitches: 0,
        camps: 0,
        slips: 0,
        avalanches: 0,
        glacier_pitches: 0,
        gear_caches: 0,
        route_bonus: 0,
        gear_bonus: 0,
        lost_steps: 0,
        route: Sheltered,
        pitch_start_route: Sheltered,
        route_switched: Bool.False,
        phase: "in_progress",
        path: "",
        last_event: "Base camp ready. Pick a route, then climb — Hint gives advice (first 2 free).",
        rival_steps: 0,
        rival_camp: 0,
        rival_stamina: max_stamina,
        rival_ropes: 2,
        rival_route: Sheltered,
        rival_slips: 0,
        rival_glacier: 0,
        rival_bonus: 0,
        rival_pitches: 0,
        rival_phase: "in_progress",
        level: level,
        notice: "",
        debt: 0,
        hints: 0,
    })
}

init : U64 -> Model
init = |seed| fresh(seed, 1)

peaks : List(U64) -> U64
peaks = |climbs| List.fold(climbs, 0, |n, h| if h >= 3 { n + 1 } else { n })

steps : List(U64) -> U64
steps = |climbs| List.fold(climbs, 0, |n, h| n + h)

altitude_m : U64 -> U64
altitude_m = |total_steps| base_altitude + total_steps * step_altitude

speed_bonus : Model -> U64
speed_bonus = |m| if m.phase == "summited" { RocNum.sub_floor(pitch_limit(m), m.pitches) * 2 } else { 0 }

# Debt is the anti-farm penalty: rematching a mountain you have already
# pitched on (memorised dice/weather) costs 3, hints past the first two
# cost 1 each, capped at 9. It survives Rematch and snapshot quit/restore,
# and is deducted from the score, so a farmed win cannot grade like a clean one.
score : Model -> U64
score = |m|
    RocNum.sub_floor(
        steps(m.climbs) + 5 * peaks(m.climbs) + speed_bonus(m) + m.route_bonus + m.gear_bonus,
        m.debt)

rival_peaks : Model -> U64
rival_peaks = |m| RocNum.min_u64(peak_target, m.rival_steps / 4)

rival_speed_bonus : Model -> U64
rival_speed_bonus = |m| if m.rival_phase == "summited" { RocNum.sub_floor(pitch_limit(m), m.rival_pitches) * 2 } else { 0 }

rival_score : Model -> U64
rival_score = |m|
    m.rival_steps + 5 * rival_peaks(m) + rival_speed_bonus(m) + m.rival_bonus

verdict : Model -> Str
verdict = |m| {
    you = score(m)
    riv = rival_score(m)
    if you > riv { "VICTORY" }
    else if you == riv { "TIE" }
    else { "RIVAL LED" }
}

# S-F grade for a finished expedition ("-" while climbing). S demands a
# fast, slip-free, debt-free summit; a summit never grades below D, and a
# loss grades D/E/F by how much mountain was banked before it ended.
grade : Model -> Str
grade = |m|
    if m.phase == "summited" {
        if score(m) >= 32 and m.slips == 0 and m.debt == 0 { "S" }
        else if score(m) >= 28 { "A" }
        else if score(m) >= 24 { "B" }
        else if score(m) >= 20 { "C" }
        else { "D" }
    } else if m.phase == "in_progress" {
        "-"
    } else if peaks(m.climbs) >= 2 or score(m) >= 18 {
        "D"
    } else if peaks(m.climbs) >= 1 or score(m) >= 10 {
        "E"
    } else {
        "F"
    }

# Drop one uncamped step on a single trail, clamped to its locked camp height.
slip_trail : List(U64), List(U64), U64 -> List(U64)
slip_trail = |climbs, camp, trail_num| {
    if trail_num < 1 or trail_num > 6 {
        climbs
    } else {
        i = trail_num - 1
        cur = get_u64(climbs, i)
        floor = get_u64(camp, i)
        if cur > floor { set_u64(climbs, i, cur - 1) } else { climbs }
    }
}

# Avalanche drops one uncamped step on every trail above its camp checkpoint.
apply_avalanche : List(U64), List(U64) -> List(U64)
apply_avalanche = |climbs, camp|
    List.map_with_index(climbs, |h, i| {
        floor = get_u64(camp, i)
        if h > floor { h - 1 } else { h }
    })

add_steps : List(U64), U64, U64 -> List(U64)
add_steps = |climbs, trail_num, amount| {
    if trail_num < 1 or trail_num > 6 or amount == 0 {
        climbs
    } else {
        i = trail_num - 1
        cur = get_u64(climbs, i)
        set_u64(climbs, i, RocNum.min_u64(3, cur + amount))
    }
}

# Choose the lowest unfinished trail (for Ridge rope spillover).
lowest_open_trail : List(U64) -> U64
lowest_open_trail = |climbs| {
    res = List.fold_with_index(climbs, { trail: 0, best: 4 }, |acc, h, i| {
        if h < 3 and h < acc.best {
            { trail: i + 1, best: h }
        } else {
            acc
        }
    })
    res.trail
}

# Apply a normal climb on the current route before hazard resolution.
apply_climb : List(U64), U64, U64, Str, Route, Bool -> List(U64)
apply_climb = |climbs, left, right, key, route, rope| {
    pair = left == right
    bonus_step = if route == Ridge { 1 } else { 0 }
    if pair {
        add_steps(climbs, left, 2)
    } else if rope {
        both = add_steps(add_steps(climbs, left, 1), right, 1)
        if bonus_step > 0 {
            spill = lowest_open_trail(both)
            add_steps(both, spill, 1)
        } else {
            both
        }
    } else if key == "a" {
        add_steps(climbs, left, 1 + bonus_step)
    } else {
        add_steps(climbs, right, 1 + bonus_step)
    }
}

# Advance the AI rival one pitch using the shared mountain weather.
advance_rival : Model, U64, Weather -> Model
advance_rival = |m, next_pitch, w| {
    if m.rival_phase != "in_progress" {
        m
    } else {
        rrng = (m.seed * 29 + next_pitch * 97 + m.rival_steps * 13 + 541) % 10
        needs_camp =
            m.rival_stamina <= 2
            or (m.rival_slips >= 2 and m.rival_steps > m.rival_camp)
        if needs_camp {
            earned_rope = m.rival_steps >= m.rival_camp + 2 and m.rival_ropes < max_ropes
            r_phase = if next_pitch == pitch_limit(m) { "nightfall" } else { "in_progress" }
            {
                ..m,
                rival_camp: m.rival_steps,
                rival_stamina: max_stamina,
                rival_ropes: if earned_rope { m.rival_ropes + 1 } else { m.rival_ropes },
                rival_slips: RocNum.sub_floor(m.rival_slips, 1),
                rival_pitches: next_pitch,
                rival_phase: r_phase,
            }
        } else {
            r_route = match w {
                Clear => if m.rival_stamina >= 4 { Ridge } else { Sheltered }
                Gusty => Glacier
                Blizzard => Sheltered
            }
            use_rope = r_route == Glacier and m.rival_ropes > 0 and rrng >= 6
            r_thresh = effective_slip_threshold(r_route, w, use_rope)
            r_slipped = rrng < r_thresh
            r_cost = route_stamina_cost(r_route) + (if r_route == Glacier and r_slipped { 1 } else { 0 })
            next_stam = RocNum.sub_floor(m.rival_stamina, r_cost)
            next_ropes_after_use = if use_rope { RocNum.sub_floor(m.rival_ropes, 1) } else { m.rival_ropes }
            gain =
                if r_slipped { 0 }
                else if r_route == Ridge { 2 }
                else if use_rope { 2 }
                else if r_route == Sheltered and rrng >= 8 { 2 }
                else { 1 }
            dropped =
                if r_slipped and r_route == Ridge { 1 }
                else if r_slipped and r_route == Glacier and w == Blizzard and rrng == 0 { 1 }
                else { 0 }
            raw_steps =
                if dropped > 0 and m.rival_steps > m.rival_camp {
                    RocNum.sub_floor(m.rival_steps, dropped)
                } else {
                    m.rival_steps
                }
            next_steps = RocNum.min_u64(18, raw_steps + gain)
            next_glacier = if r_route == Glacier and !r_slipped { m.rival_glacier + 1 } else { m.rival_glacier }
            got_cache = r_route == Glacier and !r_slipped and next_glacier % 2 == 0
            next_ropes =
                if got_cache and next_ropes_after_use < max_ropes { next_ropes_after_use + 1 }
                else { next_ropes_after_use }
            next_bonus =
                m.rival_bonus
                + (if r_route == Ridge and !r_slipped { 2 } else { 0 })
                + (if got_cache { 2 } else { 0 })
            next_slips =
                if r_slipped and (r_route == Ridge or (r_route == Glacier and w == Blizzard and rrng == 0)) {
                    m.rival_slips + 1
                } else {
                    m.rival_slips
                }
            r_fallen = next_slips >= max_slips
            r_final_steps = if r_fallen { m.rival_camp } else { next_steps }
            r_phase =
                if r_fallen { "fallen" }
                else if r_final_steps >= 12 { "summited" }
                else if next_pitch == pitch_limit(m) { "nightfall" }
                else { "in_progress" }
            {
                ..m,
                rival_steps: r_final_steps,
                rival_stamina: next_stam,
                rival_ropes: next_ropes,
                rival_route: r_route,
                rival_slips: next_slips,
                rival_glacier: next_glacier,
                rival_bonus: next_bonus,
                rival_pitches: next_pitch,
                rival_phase: r_phase,
            }
        }
    }
}

# Handle switching routes before committing the next pitch.
switch_route : Model, Route, Str -> Model
switch_route = |m, target, key| {
    if target == m.route {
        m
    } else {
        base_path =
            if m.route_switched {
                RocText.text_of(List.drop_last(Str.to_utf8(m.path), 1))
            } else {
                m.path
            }
        reverted = target == m.pitch_start_route
        next_path = if reverted { base_path } else { "${base_path}${key}" }
        msg = "Route: ${route_name(target)} (cost ${route_stamina_cost(target).to_str()} stam)."
        {
            ..m,
            route: target,
            route_switched: !reverted,
            path: next_path,
            notice: "",
            last_event: msg,
        }
    }
}

# Handle resting at base camp to lock progress, restore stamina, and clear a slip.
rest_at_camp : Model -> Model
rest_at_camp = |m| {
    w = weather_at(m.seed, m.pitches)
    cur_steps = steps(m.climbs)
    prev_camp_steps = steps(m.camp_climbs)
    earned_rope = cur_steps >= prev_camp_steps + 2 and m.ropes < max_ropes
    next_ropes = if earned_rope { m.ropes + 1 } else { m.ropes }
    next_pitches = m.pitches + 1
    next_phase = if next_pitches == pitch_limit(m) { "nightfall" } else { "in_progress" }
    rope_note = if earned_rope { ", +1 rope" } else { "" }
    slip_note = if m.slips > 0 { ", -1 slip" } else { "" }
    msg = "Camp set! Locked ${cur_steps.to_str()} steps, stamina ${max_stamina.to_str()}${rope_note}${slip_note}."
    camped = {
        ..m,
        camp_climbs: m.climbs,
        ropes: next_ropes,
        stamina: max_stamina,
        pitches: next_pitches,
        camps: m.camps + 1,
        slips: RocNum.sub_floor(m.slips, 1),
        pitch_start_route: m.route,
        route_switched: Bool.False,
        phase: next_phase,
        path: "${m.path}c",
        notice: "",
        last_event: msg,
    }
    with_rival = advance_rival(camped, next_pitches, w)
    if next_phase == "in_progress" { roll(with_rival) } else { with_rival }
}

# Execute one climbing pitch (a, d, or x).
climb_pitch : Model, Str, Bool -> Model
climb_pitch = |m, key, rope| {
    w = weather_at(m.seed, m.pitches)
    next_pitches = m.pitches + 1
    ropes_after_use = if rope { RocNum.sub_floor(m.ropes, 1) } else { m.ropes }

    # Climbing while exhausted (0 stamina) immediately triggers a fall to camp.
    if m.stamina == 0 {
        lost = RocNum.sub_floor(steps(m.climbs), steps(m.camp_climbs))
        fallen = {
            ..m,
            climbs: m.camp_climbs,
            ropes: ropes_after_use,
            pitches: next_pitches,
            slips: m.slips + 1,
            lost_steps: m.lost_steps + lost,
            pitch_start_route: m.route,
            route_switched: Bool.False,
            phase: "fallen",
            path: "${m.path}${key}",
            notice: "",
            last_event: "Exhausted! Fell back to camp (lost ${lost.to_str()} uncamped steps).",
        }
        advance_rival(fallen, next_pitches, w)
    } else {
        thresh = effective_slip_threshold(m.route, w, rope)
        hz = hazard_roll(m)
        slipped = hz < thresh
        avalanche = m.route == Ridge and w == Blizzard and !rope and hz < 2
        chosen_trail = if key == "a" { m.left } else { m.right }
        before_steps = steps(m.climbs)

        after_climbs =
            if avalanche {
                apply_avalanche(m.climbs, m.camp_climbs)
            } else if slipped and m.route == Ridge {
                slip_trail(m.climbs, m.camp_climbs, chosen_trail)
            } else if slipped and m.route == Glacier and w == Blizzard and hz == 0 {
                slip_trail(m.climbs, m.camp_climbs, chosen_trail)
            } else if slipped and m.route == Glacier {
                m.climbs
            } else {
                apply_climb(m.climbs, m.left, m.right, key, m.route, rope)
            }

        step_loss = RocNum.sub_floor(before_steps, steps(after_climbs))
        extra_stam =
            if avalanche { 1 }
            else if slipped and m.route == Glacier { 1 }
            else { 0 }
        stam_cost = route_stamina_cost(m.route) + extra_stam
        next_stam = RocNum.sub_floor(m.stamina, stam_cost)

        slip_inc =
            if avalanche { 1 }
            else if slipped and m.route == Ridge { 1 }
            else if slipped and m.route == Glacier and w == Blizzard and hz == 0 { 1 }
            else { 0 }
        next_slips = m.slips + slip_inc
        next_avalanches = if avalanche { m.avalanches + 1 } else { m.avalanches }

        gained = steps(after_climbs) > before_steps
        glacier_ok = m.route == Glacier and !slipped and gained
        next_glacier = if glacier_ok { m.glacier_pitches + 1 } else { m.glacier_pitches }
        got_cache = glacier_ok and next_glacier % 2 == 0
        next_ropes =
            if got_cache and ropes_after_use < max_ropes { ropes_after_use + 1 }
            else { ropes_after_use }
        next_caches = if got_cache { m.gear_caches + 1 } else { m.gear_caches }
        next_gear_bonus = if got_cache { m.gear_bonus + 2 } else { m.gear_bonus }
        next_route_bonus = if m.route == Ridge and !slipped and gained { m.route_bonus + 2 } else { m.route_bonus }

        fell = next_slips >= max_slips
        final_climbs = if fell { m.camp_climbs } else { after_climbs }
        fall_loss = if fell { RocNum.sub_floor(before_steps, steps(m.camp_climbs)) } else { step_loss }
        next_lost = m.lost_steps + fall_loss
        next_phase =
            if fell { "fallen" }
            else if peaks(final_climbs) >= peak_target { "summited" }
            else if next_pitches == pitch_limit(m) { "nightfall" }
            else { "in_progress" }

        event_msg =
            if fell {
                "Fall! Slips hit ${max_slips.to_str()}/${max_slips.to_str()}. Reverted to camp."
            } else if avalanche {
                "AVALANCHE! Lost ${step_loss.to_str()} uncamped step(s) across trails."
            } else if slipped and m.route == Ridge {
                "Slip on Ridge! Lost ${step_loss.to_str()} uncamped step(s) on trail ${chosen_trail.to_str()}."
            } else if slipped and m.route == Glacier and step_loss > 0 {
                "Ice crack! -1 extra stamina and lost ${step_loss.to_str()} step on trail ${chosen_trail.to_str()}."
            } else if slipped and m.route == Glacier {
                "Glacier slip! Anchored safely (-1 extra stamina)."
            } else if !slipped and !gained {
                "No progress: chosen trail(s) already peaked — pitch spent, no bonus."
            } else if got_cache {
                "Glacier cache! +1 rope, +2 gear bonus pts."
            } else if m.route == Ridge {
                "Ridge push! +2 exposure bonus pts."
            } else if rope {
                "Rope climb on trails ${m.left.to_str()} & ${m.right.to_str()}."
            } else if m.left == m.right {
                "Doubles ${m.left.to_str()}! Climbed twice."
            } else {
                "Climbed trail ${chosen_trail.to_str()} on ${route_name(m.route)}."
            }

        moved = {
            ..m,
            climbs: final_climbs,
            ropes: next_ropes,
            stamina: next_stam,
            pitches: next_pitches,
            slips: next_slips,
            avalanches: next_avalanches,
            glacier_pitches: next_glacier,
            gear_caches: next_caches,
            route_bonus: next_route_bonus,
            gear_bonus: next_gear_bonus,
            lost_steps: next_lost,
            pitch_start_route: m.route,
            route_switched: Bool.False,
            phase: next_phase,
            path: "${m.path}${key}",
            notice: "",
            last_event: event_msg,
        }
        with_rival = advance_rival(moved, next_pitches, w)
        if next_phase == "in_progress" { roll(with_rival) } else { with_rival }
    }
}

# Word/button aliases canonicalise to the tape keys, so the path
# and snapshot replay are unchanged. Input is lower-cased and stripped
# of spaces/brackets BEFORE canonicalisation (and thus before any tape
# recording), so "LEFT", "[Left]" and "left" are the same command and
# snapshots stay canonical. Unknown words never decompose into keys.
normalize : Str -> Str
normalize = |raw| {
    lowered = List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    kept = List.keep_if(lowered, |b| b != 32 and b != 9 and b != 91 and b != 93)
    RocText.text_of(kept)
}

canonical : Str -> Str
canonical = |key|
    if key == "left" or key == "l" or key == "<" { "a" }
    else if key == "right" or key == ">" { "d" }
    else if key == "rope" { "x" }
    else if key == "camp" or key == "rest" { "c" }
    else if key == "sheltered" { "1" }
    else if key == "glacier" { "2" }
    else if key == "ridge" { "3" }
    else if key == "hint" or key == "help" or key == "h" or key == "?" { "hint" }
    else if key == "rematch" or key == "restart" { "reset" }
    else if key == "again" { "next" }
    else { key }

known_action : Str -> Bool
known_action = |key|
    key == "a" or key == "d" or key == "x" or key == "c"
    or key == "1" or key == "2" or key == "3"

# Free advice from visible state only (never peeks at the dice stream or
# future weather). First two hints are free; later hints add debt (see update).
hint_text : Model -> Str
hint_text = |m|
    if m.phase != "in_progress" {
        "Hint: expedition over — Next for the next mountain (harder after a summit, easier after a loss), Rematch to retry this seed and level."
    } else if m.stamina == 0 {
        "Hint: you are exhausted — Camp now; climbing would make you fall."
    } else if m.slips >= max_slips - 1 {
        "Hint: one more slip ends the climb — Camp clears a slip and locks progress."
    } else if m.route == Ridge and weather_at(m.seed, m.pitches) == Blizzard {
        "Hint: Ridge in a Blizzard risks an avalanche — switch Sheltered or spend a Rope."
    } else if m.left == m.right {
        "Hint: doubles — Left or Right climbs trail ${m.left.to_str()} twice."
    } else if get_u64(m.climbs, RocNum.sub_floor(m.left, 1)) == 2 or get_u64(m.climbs, RocNum.sub_floor(m.right, 1)) == 2 {
        "Hint: a die points at a trail one step from its peak — take that die."
    } else if m.ropes > 0 {
        "Hint: split roll — Rope climbs both trails ${m.left.to_str()} and ${m.right.to_str()} in one pitch."
    } else if m.stamina <= 2 {
        "Hint: stamina is low — consider Camp to lock progress and recover."
    } else {
        "Hint: climb the higher trail; Glacier caches gear, Ridge pays a bonus but risks slips."
    }

# Notices are stored as one-letter codes; the text is derived from the
# current state, so a restored snapshot shows the identical notice.
notice_text : Model -> Str
notice_text = |m|
    if m.notice == "u" {
        "ERROR: unknown command — nothing changed. Use the Buttons row (words work in any case)."
    } else if m.notice == "r" {
        if m.left == m.right {
            "NOTICE: rope needs a split roll — doubles already climb twice. Nothing changed."
        } else {
            "NOTICE: no ropes left — climb Left/Right, or Camp after banking steps to earn one. Nothing changed."
        }
    } else if m.notice == "s" {
        "NOTICE: already on the ${route_name(m.route)} route. Nothing changed."
    } else if m.notice == "e" {
        "NOTICE: expedition over (${m.phase}) — press Next or Rematch. Nothing changed."
    } else if m.notice == "n" {
        "NOTICE: Next unlocks after a summit, fall, or nightfall — finish this mountain first. Nothing changed."
    } else if m.notice == "h" {
        hint_text(m)
    } else {
        ""
    }

danger_text : Model -> Str
danger_text = |m| {
    w = weather_at(m.seed, m.pitches)
    live = m.phase == "in_progress"
    warnings = [
        if live and m.stamina == 0 { "DANGER: exhausted — Camp now or the next climb falls!" } else { "" },
        if live and m.slips >= max_slips - 1 { "DANGER: one more slip and you fall to camp; Camp clears a slip." } else { "" },
        if live and m.route == Ridge and w == Blizzard { "DANGER: avalanche risk on Ridge in a Blizzard without a rope." } else { "" },
        if live and m.pitches + 1 == pitch_limit(m) { "DANGER: last pitch before nightfall." } else { "" },
        if live and m.stamina == 1 { "Stamina critical (1 left)." } else { "" },
    ]
    List.fold(warnings, "", |acc, item|
        if item == "" { acc } else if acc == "" { item } else { "${acc} ${item}" })
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    key = canonical(normalize(raw))
    if key == "reset" {
        # Rematch preserves the setup (same seed, same level) but not a clean
        # slate: once a pitch has been committed the mountain is memorised,
        # so each rematch adds 3 debt (cap 9) and hints carry over. Resetting
        # before any pitch is free and cannot shed existing debt/hints.
        base = fresh(m.seed, m.level)
        if m.pitches == 0 {
            { ..base, debt: m.debt, hints: m.hints }
        } else {
            { ..base, debt: RocNum.min_u64(9, m.debt + 3), hints: m.hints }
        }
    } else if key == "next" {
        if m.phase != "in_progress" {
            # Escalation on a summit, easing on a loss (no death spiral):
            # win climbs a level (cap 9), fall/nightfall drops one (floor 1).
            # The seed jumps by a level-scaled offset, not +1, so the next
            # mountain is not the memorised neighbour of this one. Debt and
            # hints are per-mountain and clear on Next.
            next_level =
                if m.phase == "summited" { RocNum.min_u64(9, m.level + 1) }
                else if m.level <= 1 { 1 }
                else { m.level - 1 }
            fresh(m.seed + 101 + m.level * 17, next_level)
        } else {
            { ..m, notice: "n" }
        }
    } else if key == "hint" {
        if m.notice == "h" {
            # Re-pressing Hint on the same advice is idempotent and free.
            m
        } else {
            extra_debt = if m.hints >= 2 { 1 } else { 0 }
            {
                ..m,
                notice: "h",
                hints: RocNum.min_u64(9, m.hints + 1),
                debt: RocNum.min_u64(9, m.debt + extra_debt),
            }
        }
    } else if m.phase != "in_progress" {
        { ..m, notice: if known_action(key) { "e" } else { "u" } }
    } else {
        match route_from_key(key) {
            Pick(target) =>
                if target == m.route {
                    { ..m, notice: "s" }
                } else {
                    switch_route(m, target, key)
                }
            None =>
                if key == "c" {
                    rest_at_camp(m)
                } else if key == "x" {
                    if m.ropes > 0 and m.left != m.right {
                        climb_pitch(m, key, Bool.True)
                    } else {
                        { ..m, notice: "r" }
                    }
                } else if key == "a" or key == "d" {
                    climb_pitch(m, key, Bool.False)
                } else {
                    { ..m, notice: "u" }
                }
        }
    }
}

# Render a 3-step trail gauge: '=' locked at camp, '#' exposed, '.' open, '^' peak.
trail_bar : U64, U64 -> Str
trail_bar = |height, locked| {
    c1 = if locked >= 1 { "=" } else if height >= 1 { "#" } else { "." }
    c2 = if locked >= 2 { "=" } else if height >= 2 { "#" } else { "." }
    c3 = if locked >= 3 { "=" } else if height >= 3 { "#" } else { "." }
    cap = if height >= 3 { "^" } else { " " }
    "${c1}${c2}${c3}${cap}"
}

route_line : Route -> Str
route_line = |active| {
    s = if active == Sheltered { "1:Shl*" } else { "1:Shl" }
    g = if active == Glacier { "2:Glc*" } else { "2:Glc" }
    r = if active == Ridge { "3:Rdg*" } else { "3:Rdg" }
    "Routes ${s} ${g} ${r} (* = current)"
}

# The Buttons row is the exact, verbatim command set valid in the current
# state — the default-controls deck, text box, and terminal all send these
# labels unchanged. Rope appears only when it would be accepted (ropes left
# and a split roll), the current route is omitted (re-picking it is refused),
# Next appears only once the expedition is over, and after the end only
# Next/Rematch/Hint remain. No other bracketed tokens appear in the view.
buttons : Model -> Str
buttons = |m|
    if m.phase != "in_progress" {
        "Buttons: [Next] [Rematch] [Hint]"
    } else {
        rope_part = if m.ropes > 0 and m.left != m.right { " [Rope]" } else { "" }
        route_part = match m.route {
            Sheltered => " [Glacier] [Ridge]"
            Glacier => " [Sheltered] [Ridge]"
            Ridge => " [Sheltered] [Glacier]"
        }
        "Buttons: [Left] [Right]${rope_part} [Camp]${route_part} [Hint] [Rematch]"
    }

breakdown_block : Model -> Str
breakdown_block = |m| {
    p_steps = steps(m.climbs)
    p_peaks = peaks(m.climbs)
    p_speed = speed_bonus(m)
    p_bonus = m.route_bonus + m.gear_bonus
    p_total = score(m)
    r_peaks = rival_peaks(m)
    r_speed = rival_speed_bonus(m)
    r_total = rival_score(m)
    banner =
        if m.phase == "summited" { "YOU WIN — THREE SUMMITS!  Points: ${verdict(m)}" }
        else if m.phase == "fallen" { "YOU LOSE — FALLEN! Reverted to camp.  Points: ${verdict(m)}" }
        else { "YOU LOSE — NIGHT FELL.  Points: ${verdict(m)}" }
    row1 = "Steps ${p_steps.to_str()} vs ${m.rival_steps.to_str()}   Peaks(x5) ${(p_peaks * 5).to_str()} vs ${(r_peaks * 5).to_str()}   Speed ${p_speed.to_str()} vs ${r_speed.to_str()}"
    row2 = "Bonus ${p_bonus.to_str()} vs ${m.rival_bonus.to_str()}   Camps ${m.camps.to_str()}  Lost ${m.lost_steps.to_str()}   TOTAL ${p_total.to_str()} vs ${r_total.to_str()}"
    "--- ${banner}  Grade: ${grade(m)} ---\n${row1}\n${row2}"
}

view : Model -> Str
view = |m| {
    w = weather_at(m.seed, m.pitches)
    risk = base_slip_threshold(m.route, w) * 10
    rope_risk = effective_slip_threshold(m.route, w, Bool.True) * 10
    bars = List.fold_with_index(m.climbs, "Climb ", |s, h, i| {
        "${s} ${trail_bar(h, get_u64(m.camp_climbs, i))} "
    })
    locks = List.fold(m.camp_climbs, "Lock  ", |s, l| "${s}  ${l.to_str()}   ")
    alt = altitude_m(steps(m.climbs))
    camp_alt = altitude_m(steps(m.camp_climbs))
    r_alt = altitude_m(m.rival_steps)
    r_camp_alt = altitude_m(m.rival_camp)
    header = "SUMMIT DICE Lv${m.level.to_str()}   Score ${score(m).to_str()}   Pitch ${m.pitches.to_str()}/${pitch_limit(m).to_str()}   Alt ${alt.to_str()}m (Camp ${camp_alt.to_str()}m)"
    goal = "GOAL: peak ${peak_target.to_str()} trails (3 steps each) within ${pitch_limit(m).to_str()} pitches, before a fall or nightfall; outscore the rival. Grade S-F at the end; rematch +3 debt, hints free x2 then +1."
    wx = "Weather ${weather_name(w)}   Slip ${risk.to_str()}% (rope ${rope_risk.to_str()}%)   Slips ${m.slips.to_str()}/${max_slips.to_str()}"
    av_warn = if m.route == Ridge and w == Blizzard { "  !AVALANCHE!" } else { "" }
    dice = "Dice ${m.left.to_str()} / ${m.right.to_str()}   Ropes ${m.ropes.to_str()}/${max_ropes.to_str()}   Stam ${m.stamina.to_str()}/${max_stamina.to_str()}   Peaks ${peaks(m.climbs).to_str()}/${peak_target.to_str()}"
    bonuses = "Camps ${m.camps.to_str()}   Cache ${(m.glacier_pitches % 2).to_str()}/2   Ridge+${m.route_bonus.to_str()}   Gear+${m.gear_bonus.to_str()}   Debt ${m.debt.to_str()}   Hints ${m.hints.to_str()}${av_warn}"
    rival = "Rival Alt ${r_alt.to_str()}m (Camp ${r_camp_alt.to_str()}m)  Peaks ${rival_peaks(m).to_str()}/${peak_target.to_str()}  ${route_short(m.rival_route)}  Stam ${m.rival_stamina.to_str()}  Score ${rival_score(m).to_str()} (${m.rival_phase})"
    notice_line = if m.notice == "" { "" } else { "\n${notice_text(m)}" }
    danger = danger_text(m)
    danger_line = if danger == "" { "" } else { "\n${danger}" }
    end_line =
        if m.phase != "in_progress" {
            "\n${breakdown_block(m)}\nPress Next for the next mountain (harder after a summit, easier after a loss) or Rematch to retry this seed and level."
        } else {
            ""
        }
    controls = buttons(m)
    "${header}\n${goal}\n${wx}\n${route_line(m.route)}\nTrail   1     2     3     4     5     6\n${bars}\n${locks}\n${dice}\n${bonuses}\n${rival}\nEvent: ${m.last_event}${notice_line}${danger_line}${end_line}\n${controls}"
}

layout : Model, U64, U64 -> Str
layout = |m, width, _height|
    if width > 0 and width < 56 {
        w = weather_at(m.seed, m.pitches)
        risk = base_slip_threshold(m.route, w) * 10
        row = List.fold(m.climbs, "T", |s, h| "${s} ${h.to_str()}")
        outcome_word = if m.phase == "summited" { "YOU WIN" } else { "YOU LOSE" }
        end_line = if m.phase != "in_progress" { "\n${outcome_word} ${verdict(m)} Grade:${grade(m)} Y:${score(m).to_str()} R:${rival_score(m).to_str()}" } else { "" }
        notice_line = if m.notice == "" { "" } else { "\n${notice_text(m)}" }
        danger = danger_text(m)
        danger_line = if danger == "" { "" } else { "\n${danger}" }
        "SUMMIT DICE Lv${m.level.to_str()} S:${score(m).to_str()} P:${m.pitches.to_str()}/${pitch_limit(m).to_str()} Goal:3 peaks\n${weather_name(w)} ${route_short(m.route)} Risk:${risk.to_str()}%\n${row}  Lk:${steps(m.camp_climbs).to_str()}\nD:${m.left.to_str()}-${m.right.to_str()} R:${m.ropes.to_str()} St:${m.stamina.to_str()} Sl:${m.slips.to_str()}/3\nRival:${m.rival_steps.to_str()}s/${rival_score(m).to_str()}p (${rival_peaks(m).to_str()}^)${notice_line}${danger_line}${end_line}\n${buttons(m)}"
    } else {
        view(m)
    }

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
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    points = score(m)
    count = peaks(m.climbs)
    total_steps = steps(m.climbs)
    camp_total = steps(m.camp_climbs)
    w = weather_at(m.seed, m.pitches)
    r_score = rival_score(m)
    r_peaks = rival_peaks(m)
    v = verdict(m)
    summary = "Summit Dice ${m.phase}, ${count.to_str()} peaks in ${m.pitches.to_str()} pitches (${v})"
    result = "{\"app_id\":\"summit-dice\",\"result_kind\":\"completion\",\"players\":[\"climber\"],\"score\":${points.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    "{\"peaks\":${count.to_str()},\"steps\":${total_steps.to_str()},\"pitches\":${m.pitches.to_str()},\"ropes\":${m.ropes.to_str()},\"score\":${points.to_str()},\"route\":\"${route_name(m.route)}\",\"weather\":\"${weather_name(w)}\",\"stamina\":${m.stamina.to_str()},\"camps\":${m.camps.to_str()},\"camp_steps\":${camp_total.to_str()},\"slips\":${m.slips.to_str()},\"avalanches\":${m.avalanches.to_str()},\"gear_caches\":${m.gear_caches.to_str()},\"route_bonus\":${m.route_bonus.to_str()},\"gear_bonus\":${m.gear_bonus.to_str()},\"lost_steps\":${m.lost_steps.to_str()},\"altitude_m\":${altitude_m(total_steps).to_str()},\"rival_steps\":${m.rival_steps.to_str()},\"rival_peaks\":${r_peaks.to_str()},\"rival_camp\":${m.rival_camp.to_str()},\"rival_score\":${r_score.to_str()},\"rival_outcome\":\"${m.rival_phase}\",\"level\":${m.level.to_str()},\"notice\":\"${m.notice}\",\"debt\":${m.debt.to_str()},\"hints\":${m.hints.to_str()},\"grade\":\"${grade(m)}\",\"verdict\":\"${v}\",\"app_result\":${result}}"
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len|
    match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
        Ok(n) => n
        Err(_) => 0
    }

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| update(m, 1, key))

# Legacy snapshots are exactly "M1" + 4-digit seed offset + tape path and
# restore unchanged. Level/notice ride in an additive "~<level><notice>"
# suffix (notice code optional), present only when level > 1 or a notice
# is showing. Debt/hints (anti-farm state, so quitting cannot shed them)
# extend that suffix to "~<level><notice-or-'-'>;<debt><hints>" with
# single digits (both capped at 9), present only when either is nonzero.
# Level-1, notice-free, debt-free snapshots stay byte-identical to legacy.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    base = "M1${(m.seed + 1000).to_str()}${m.path}"
    if m.level <= 1 and m.notice == "" and m.debt == 0 and m.hints == 0 {
        base
    } else if m.debt == 0 and m.hints == 0 {
        "${base}~${m.level.to_str()}${m.notice}"
    } else {
        code = if m.notice == "" { "-" } else { m.notice }
        "${base}~${m.level.to_str()}${code};${m.debt.to_str()}${m.hints.to_str()}"
    }
}

valid_notice_code : Str -> Bool
valid_notice_code = |code|
    code == "" or code == "u" or code == "r" or code == "s"
    or code == "e" or code == "n" or code == "h"

byte_at : List(U8), U64 -> U8
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b
    Err(_) => 0
}

digit_at : List(U8), U64 -> Bool
digit_at = |bytes, i| {
    b = byte_at(bytes, i)
    b >= 48 and b <= 57
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    tilde = List.fold_with_index(bytes, 999, |acc, b, i|
        if b == 126 and acc == 999 { i } else { acc })
    base_len = if tilde == 999 { n } else { tilde }
    suffix_len = n - base_len
    level =
        if tilde == 999 { 1 }
        else if suffix_len >= 2 { number(bytes, base_len + 1, 1) }
        else { 0 }
    code =
        if tilde != 999 and (suffix_len == 3 or suffix_len == 6) {
            raw_code = RocText.text_of(List.sublist(bytes, { start: base_len + 2, len: 1 }))
            if raw_code == "-" and suffix_len == 6 { "" } else { raw_code }
        } else {
            ""
        }
    debt_val = if suffix_len == 6 { number(bytes, base_len + 4, 1) } else { 0 }
    hints_val = if suffix_len == 6 { number(bytes, base_len + 5, 1) } else { 0 }
    seed_num = if n >= 6 { number(bytes, 2, 4) } else { 0 }
    # Tape path may only carry pitch actions and route switches.
    path_ok = List.fold_with_index(bytes, Bool.True, |ok, b, i|
        ok and (i < 6 or i >= base_len or b == 97 or b == 100 or b == 120 or b == 99 or b == 49 or b == 50 or b == 51))
    shape_ok =
        base_len >= 6 and base_len <= 6 + 2 * pitch_limit_level(level)
        and (tilde == 999 or suffix_len == 2 or suffix_len == 3 or suffix_len == 6)
        and level >= 1 and level <= 9
        and valid_notice_code(code)
        and byte_at(bytes, 0) == 77 and byte_at(bytes, 1) == 49
        and seed_num >= 1000 and seed_num <= 6999
        and digit_at(bytes, 2) and digit_at(bytes, 3) and digit_at(bytes, 4) and digit_at(bytes, 5)
        and path_ok
        and (tilde == 999 or digit_at(bytes, base_len + 1))
        and (suffix_len != 6 or (byte_at(bytes, base_len + 3) == 59 and digit_at(bytes, base_len + 4) and digit_at(bytes, base_len + 5) and (debt_val > 0 or hints_val > 0)))
    if !shape_ok {
        init(0)
    } else {
        seed = (seed_num + 5000) % 6000
        played = play(fresh(seed, level), RocText.text_of(List.sublist(bytes, { start: 6, len: base_len - 6 })))
        plausible =
            (code == "" or code == "u" or code == "h"
                or (code == "s" and played.phase == "in_progress")
                or (code == "e" and played.phase != "in_progress")
                or (code == "n" and played.phase == "in_progress")
                or (code == "r" and played.phase == "in_progress" and (played.ropes == 0 or played.left == played.right)))
            # Debt/hints must be reachable: hints past two each added debt,
            # and with at most two hints debt only comes in rematch steps of 3.
            and debt_val >= RocNum.min_u64(9, RocNum.sub_floor(hints_val, 2))
            and (hints_val > 2 or debt_val % 3 == 0)
        result = { ..played, notice: code, debt: debt_val, hints: hints_val }
        if plausible and snapshot(result) == text { result } else { init(0) }
    }
}

# --- Core compatibility & invariant tests ---
expect {
    junk = play(init(9), "zw")
    junk.notice == "u" and junk.pitches == 0 and junk.climbs == init(9).climbs
    and restore(snapshot(junk)) == junk
}
expect {
    split = play(init(0), "xdx")
    no_rope = play(split, "x")
    split.climbs == [0, 2, 0, 0, 3, 0] and split.ropes == 0
    and no_rope.notice == "r" and no_rope.climbs == split.climbs and no_rope.pitches == split.pitches
    and restore(snapshot(no_rope)) == no_rope and restore(snapshot(split)) == split
}
expect {
    twin = init(4415)
    pair = { ..twin, left: 3, right: 3 }
    refused = play(pair, "x")
    refused.notice == "r" and refused.climbs == pair.climbs and refused.pitches == pair.pitches
    and play(pair, "a").climbs == [0, 0, 2, 0, 0, 0]
}
expect {
    start = init(0)
    late = play({ ..start, pitches: 11 }, "a")
    late.phase == "nightfall" and score(late) == 1
}
summits = play(init(0), "xdxddddaa")
expect summits.phase == "summited" and summits.pitches == 9 and summits.climbs == [3, 3, 1, 2, 3, 0]
expect score(summits) == 33 and restore(snapshot(summits)) == summits
expect {
    late_try = play(summits, "a")
    late_try.notice == "e" and late_try.phase == "summited" and late_try.climbs == summits.climbs
    and update(summits, 1, "reset") == { ..init(0), debt: 3 }
    and snapshot(summits) == "M11000xdxddddaa" and restore("M11000xdxddddaa") == summits
}
expect restore("${snapshot(summits)}a") == init(0) and restore("M11001?") == init(0)
expect update(play(init(6101), "a"), 1, "reset") == { ..init(6101), debt: 3 }
    and update(init(6101), 1, "reset") == init(6101)

# --- Forked alpine routes (Sheltered, Glacier, Ridge) ---
expect {
    s = init(0)
    g = play(s, "2")
    r = play(g, "3")
    back = play(r, "1")
    g.route == Glacier and r.route == Ridge and back.route == Sheltered and back.path == "" and restore(snapshot(r)) == r
}
expect {
    glc = play(init(0), "2aa")
    glc.glacier_pitches == 2 and glc.gear_caches == 1 and glc.gear_bonus == 2 and glc.ropes == 3 and restore(snapshot(glc)) == glc
}
expect {
    rdg = play(init(0), "3a")
    rdg.route == Ridge and rdg.stamina == 8 and steps(rdg.climbs) == 2 and rdg.route_bonus == 2 and restore(snapshot(rdg)) == rdg
}

# --- Dynamic seeded weather modifiers ---
expect {
    w0 = weather_at(0, 0)
    w4 = weather_at(0, 4)
    w6 = weather_at(0, 6)
    w0 == Clear and w4 == Gusty and w6 == Blizzard
}
expect {
    base_slip_threshold(Sheltered, Blizzard) == 0
    and base_slip_threshold(Glacier, Gusty) == 2
    and base_slip_threshold(Glacier, Blizzard) == 4
    and base_slip_threshold(Ridge, Clear) == 1
    and base_slip_threshold(Ridge, Gusty) == 4
    and base_slip_threshold(Ridge, Blizzard) == 7
    and effective_slip_threshold(Ridge, Blizzard, Bool.True) == 5
}

# --- Base camp checkpoints & fall recovery ---
expect {
    camped = play(init(0), "xdc")
    camped.camps == 1
    and camped.stamina == max_stamina
    and steps(camped.camp_climbs) == steps(camped.climbs)
    and camped.ropes == 2
    and restore(snapshot(camped)) == camped
}
expect {
    # Exhausted climber falls and reverts to locked base camp progress.
    base = play(init(0), "xdc")
    pushed = { ..base, climbs: add_steps(base.climbs, 1, 2), stamina: 0 }
    fell = update(pushed, 1, "a")
    fell.phase == "fallen" and fell.climbs == base.camp_climbs and fell.lost_steps == 2
}
expect {
    # Uncamped exhaustion loses everything back to 0.
    base = play(init(0), "xd")
    tired = { ..base, stamina: 0 }
    fell = update(tired, 1, "a")
    fell.phase == "fallen" and steps(fell.climbs) == 0 and fell.lost_steps == steps(base.climbs)
}

# --- AI rival climber & score breakdown ---
expect {
    r_run = play(init(0), "xdxddddaa")
    r_run.rival_pitches >= 6 and r_run.rival_steps >= 9 and rival_score(r_run) > 0
}
expect {
    v = view(play(init(0), "xdxddddaa"))
    Str.contains(v, "THREE SUMMITS") and Str.contains(v, "TOTAL") and Str.contains(v, "Rival")
}
expect {
    v_narrow = layout(play(init(0), "2a"), 40, 20)
    v_wide = layout(play(init(0), "2a"), 80, 24)
    Str.contains(v_narrow, "Glc") and Str.contains(v_wide, "Weather") and Str.contains(v_wide, "Rival")
}
expect {
    rec = records(play(init(0), "xdxddddaa"))
    Str.contains(rec, "\"score\":33") and Str.contains(rec, "\"rival_score\":") and Str.contains(rec, "\"weather\":")
}
expect {
    # Avalanche never drops trails below their locked base camp height.
    base = play(init(0), "xdc")
    exposed = [2, 3, 1, 0, 3, 0]
    after = apply_avalanche(exposed, base.camp_climbs)
    List.fold_with_index(after, Bool.True, |ok, h, i| ok and h >= get_u64(base.camp_climbs, i))
}
expect {
    # Camp clears one slip and avoids granting ropes when <2 new steps were banked.
    c1 = play(init(0), "xdc")
    slipped = { ..c1, slips: 2 }
    c2 = update(slipped, 1, "c")
    c2.slips == 1 and c2.ropes == c1.ropes and c2.camps == 2
}
expect {
    # Resting on the final pitch locks progress and finishes safely at nightfall.
    late = play({ ..init(0), climbs: [1, 2, 0, 0, 0, 0], pitches: 11 }, "c")
    late.phase == "nightfall" and steps(late.camp_climbs) == 3 and late.stamina == max_stamina
}
expect {
    # Full multi-mechanic snapshot/restore round trip (route switch + glacier + camp + ridge).
    combo = play(init(17), "2aadc3aa")
    restore(snapshot(combo)) == combo
}
expect {
    # Route toggling before a pitch keeps at most one switch character in the path.
    toggled = play(init(0), "2323")
    toggled.route == Ridge and toggled.path == "3" and restore(snapshot(toggled)) == toggled
}
expect {
    # Ridge in Blizzard at hazard_roll == 0 triggers an avalanche without dropping below camp.
    base = play(init(0), "xdxc")
    storm = { ..base, climbs: [2, 3, 1, 0, 3, 0], route: Ridge, pitches: 6, rng: 0, left: 1, right: 2 }
    after_av = update(storm, 1, "a")
    base.camp_climbs == [0, 2, 0, 0, 3, 0]
    and after_av.avalanches == 1
    and after_av.slips == 1
    and after_av.climbs == [1, 2, 0, 0, 3, 0]
    and after_av.lost_steps == 3
}
expect {
    # Three slips trigger a fall and revert uncamped progress to camp.
    base = play(init(0), "xdc")
    peril = { ..base, climbs: [3, 3, 2, 0, 3, 0], route: Ridge, pitches: 6, slips: 2, rng: 1, left: 1, right: 2 }
    fell = update(peril, 1, "a")
    fell.phase == "fallen" and fell.climbs == base.camp_climbs and fell.slips == max_slips
}
expect {
    # slip_trail never drops a trail below its locked camp height.
    slip_trail([0, 2, 0, 0, 3, 0], [0, 2, 0, 0, 3, 0], 5) == [0, 2, 0, 0, 3, 0]
}

# Arcade-quarter pass: buttons verbatim, case-insensitive aliases,
# notices instead of silent input, hint, win/lose to completion,
# escalating Next, setup-preserving Rematch, anti-farm bonuses.
expect update(init(0), 1, "left") == update(init(0), 1, "a")
    and update(init(0), 1, "LEFT") == update(init(0), 1, "a")
    and update(init(0), 1, "[Rope]") == update(init(0), 1, "x")
    and update(init(0), 1, "Camp") == update(init(0), 1, "c")
    and update(init(0), 1, "GLACIER") == update(init(0), 1, "2")
    and Str.contains(view(init(0)), "Buttons: [Left] [Right] [Rope] [Camp] [Glacier] [Ridge] [Hint] [Rematch]")
    and Str.contains(view(init(0)), "[Next]") == Bool.False
    and Str.contains(view(init(0)), "GOAL:")
expect {
    # Win to completion, with explicit WIN wording.
    v_win = view(summits)
    summits.phase == "summited" and Str.contains(v_win, "YOU WIN") and Str.contains(v_win, "[Next]")
}
expect {
    # Lose to completion at nightfall; Next eases instead of escalating,
    # Rematch keeps the setup.
    night = play(init(0), "cccccccccccc")
    nxt = update(night, 1, "Next")
    retry = update(nxt, 1, "Rematch")
    night.phase == "nightfall" and night.pitches == 12 and score(night) == 0
    and Str.contains(view(night), "YOU LOSE") and grade(night) == "F"
    and nxt.level == 1 and nxt.seed == 118 and Str.contains(view(nxt), "Pitch 0/12")
    and restore(snapshot(nxt)) == nxt
    and retry.level == 1 and retry.seed == 118 and retry.pitches == 0
}
expect {
    # Lose to completion by falling: ten sheltered climbs exhaust stamina,
    # the eleventh climb falls back to camp.
    exhausted = play(init(0), "aaaaaaaaaaa")
    exhausted.phase == "fallen" and exhausted.pitches == 11
    and Str.contains(view(exhausted), "YOU LOSE") and grade(exhausted) == "F"
}
expect {
    # Invalid / early / redundant commands give notices, cost nothing,
    # and round-trip through snapshots.
    hinted = update(init(0), 1, "Hint")
    unknown = update(init(0), 1, "climb")
    early_next = update(init(0), 1, "next")
    same_route = update(init(0), 1, "Sheltered")
    hinted.notice == "h" and hinted.pitches == 0 and score(hinted) == score(init(0))
    and update(hinted, 1, "hint") == hinted and Str.contains(view(hinted), "Hint:")
    and unknown.notice == "u" and unknown.pitches == 0 and restore(snapshot(unknown)) == unknown
    and early_next.notice == "n" and early_next.pitches == 0
    and same_route.notice == "s" and same_route.pitches == 0
    and restore("M11000~0") == init(0) and restore("M11000~1z") == init(0)
}
expect {
    # Bonuses cannot be farmed on an already-peaked trail.
    farm_ridge = update({ ..init(0), climbs: [3, 0, 0, 0, 0, 0], route: Ridge, rng: 1, left: 1, right: 2 }, 1, "a")
    farm_glc = update({ ..init(0), climbs: [3, 0, 0, 0, 0, 0], route: Glacier, glacier_pitches: 1, left: 1, right: 2 }, 1, "a")
    farm_ridge.route_bonus == 0 and steps(farm_ridge.climbs) == 3
    and farm_glc.gear_caches == 0 and farm_glc.glacier_pitches == 1 and farm_glc.gear_bonus == 0
}
expect Str.contains(view({ ..init(0), slips: 2 }), "DANGER: one more slip")
    and Str.contains(view({ ..init(0), pitches: 11 }), "last pitch before nightfall")

# Second arcade-quarter pass: state-aware Buttons, grade, debt anti-farm,
# win-escalates/loss-eases Next, loud junk, forecast/oracle removal,
# additive debt/hint snapshot suffix with tightened validation bounds.
expect {
    # Buttons list exactly the valid commands: no Next or current route
    # mid-climb, no Rope on doubles, only Next/Rematch/Hint after the end,
    # and the narrow layout carries the same row. No forecast leak either.
    start = init(0)
    doubles = { ..start, left: 3, right: 3 }
    Str.contains(view(start), "Buttons: [Left] [Right] [Rope] [Camp] [Glacier] [Ridge] [Hint] [Rematch]")
    and Str.contains(view(start), "[Sheltered]") == Bool.False
    and Str.contains(view(doubles), "[Rope]") == Bool.False
    and Str.contains(view(summits), "Buttons: [Next] [Rematch] [Hint]")
    and Str.contains(layout(start, 40, 20), "Buttons: [Left] [Right] [Rope] [Camp] [Glacier] [Ridge] [Hint] [Rematch]")
    and Str.contains(view(start), "Forecast") == Bool.False
    and Str.contains(view(start), "(next") == Bool.False
}
expect {
    # Button-only win and loss to completion, with grades, then Next:
    # a summit escalates a level, a nightfall eases back to level 1.
    won = List.fold(["Rope", "Right", "Rope", "Right", "Right", "Right", "Right", "Left", "Left"], init(0), |m, cmd| update(m, 1, cmd))
    lost = List.fold(["Camp", "Camp", "Camp", "Camp", "Camp", "Camp", "Camp", "Camp", "Camp", "Camp", "Camp", "Camp"], init(0), |m, cmd| update(m, 1, cmd))
    won_next = update(won, 1, "Next")
    lost_next = update(lost, 1, "Next")
    won.phase == "summited" and won == summits and grade(won) == "S"
    and Str.contains(view(won), "Grade: S")
    and lost.phase == "nightfall" and grade(lost) == "F"
    and won_next.level == 2 and won_next.seed == 118 and Str.contains(view(won_next), "Pitch 0/11")
    and lost_next.level == 1 and lost_next.seed == 118 and Str.contains(view(lost_next), "Pitch 0/12")
    and restore(snapshot(won_next)) == won_next and restore(snapshot(lost_next)) == lost_next
}
expect {
    # Rematch debt: pitching then rematching costs 3 each time, resetting
    # before any pitch neither adds nor sheds debt, and debt survives a
    # snapshot quit/restore in the additive suffix.
    rematched = update(play(init(0), "a"), 1, "Rematch")
    again = update(rematched, 1, "Rematch")
    rematched2 = update(play(rematched, "a"), 1, "Rematch")
    rematched.debt == 3 and again == rematched and rematched2.debt == 6
    and snapshot(rematched) == "M11000~1-;30"
    and restore(snapshot(rematched2)) == rematched2
    and score({ ..summits, debt: 3 }) == 30 and grade({ ..summits, debt: 3 }) == "A"
}
expect {
    # Hint debt: first two hints free, the third costs 1; re-pressing Hint
    # on the same advice is idempotent; hints/debt round-trip in snapshots.
    h1 = update(init(0), 1, "Hint")
    h2 = update(update(h1, 1, "zz"), 1, "Hint")
    h3 = update(update(h2, 1, "zz"), 1, "Hint")
    h1.hints == 1 and h1.debt == 0 and h2.hints == 2 and h2.debt == 0
    and h3.hints == 3 and h3.debt == 1 and update(h3, 1, "Hint") == h3
    and restore(snapshot(h3)) == h3 and snapshot(h3) == "M11000~1h;13"
}
expect {
    # Junk is loud and changes no gameplay state, including multi-word and
    # double-button junk that must not decompose into commands.
    junk = update(init(0), 1, "left right")
    junk2 = update(init(0), 1, "[Left][Right]")
    junk.notice == "u" and junk.pitches == 0 and junk.climbs == init(0).climbs
    and score(junk) == score(init(0)) and Str.contains(view(junk), "ERROR: unknown command")
    and junk2.notice == "u" and junk2.pitches == 0 and junk2.climbs == init(0).climbs
}
expect restore("M11000~1-;09") == init(0)
    and restore("M19999") == init(0)
    and restore("M11000q") == init(0)
    and restore("M11000~9").level == 9
    and restore("M11000~9").ropes == 1
    and restore("M11000~9").stamina == 8
    and snapshot(restore("M11000~9")) == "M11000~9"

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
