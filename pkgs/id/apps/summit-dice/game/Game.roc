# Summit Dice: push-your-luck alpine ascent with forked routes, seeded weather,
# base camp checkpoints, stamina/rope management, and an AI rival climber.
import lib.RocText
import kit.Tape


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

base_altitude : U64
base_altitude = 3200

step_altitude : U64
step_altitude = 150

# Saturating arithmetic and safe list helpers.
sub_sat : U64, U64 -> U64
sub_sat = |a, b| if a > b { a - b } else { 0 }

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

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
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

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
    if rope { sub_sat(raw, 2) } else { raw }
}

# Deterministic hazard check (0..9) that never consumes the dice RNG stream.
hazard_roll : Model -> U64
hazard_roll = |m|
    (m.seed * 13 + m.rng * 3 + m.pitches * 7 + m.left * 5 + m.right * 11 + route_code(m.route) * 17) % 10

init : U64 -> Model
init = |seed| {
    s = seed % 6000
    roll({
        seed: s,
        rng: s,
        left: 0,
        right: 0,
        climbs: [0, 0, 0, 0, 0, 0],
        camp_climbs: [0, 0, 0, 0, 0, 0],
        ropes: 2,
        stamina: max_stamina,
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
        last_event: "Base camp ready. Choose a route (1/2/3) or climb (A/D/X).",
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
    })
}

peaks : List(U64) -> U64
peaks = |climbs| List.fold(climbs, 0, |n, h| if h >= 3 { n + 1 } else { n })

steps : List(U64) -> U64
steps = |climbs| List.fold(climbs, 0, |n, h| n + h)

altitude_m : U64 -> U64
altitude_m = |total_steps| base_altitude + total_steps * step_altitude

speed_bonus : Model -> U64
speed_bonus = |m| if m.phase == "summited" { sub_sat(max_pitches, m.pitches) * 2 } else { 0 }

score : Model -> U64
score = |m|
    steps(m.climbs) + 5 * peaks(m.climbs) + speed_bonus(m) + m.route_bonus + m.gear_bonus

rival_peaks : Model -> U64
rival_peaks = |m| min_u64(peak_target, m.rival_steps / 4)

rival_speed_bonus : Model -> U64
rival_speed_bonus = |m| if m.rival_phase == "summited" { sub_sat(max_pitches, m.rival_pitches) * 2 } else { 0 }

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
        set_u64(climbs, i, min_u64(3, cur + amount))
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
            r_phase = if next_pitch == max_pitches { "nightfall" } else { "in_progress" }
            {
                ..m,
                rival_camp: m.rival_steps,
                rival_stamina: max_stamina,
                rival_ropes: if earned_rope { m.rival_ropes + 1 } else { m.rival_ropes },
                rival_slips: sub_sat(m.rival_slips, 1),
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
            next_stam = sub_sat(m.rival_stamina, r_cost)
            next_ropes_after_use = if use_rope { sub_sat(m.rival_ropes, 1) } else { m.rival_ropes }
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
                    sub_sat(m.rival_steps, dropped)
                } else {
                    m.rival_steps
                }
            next_steps = min_u64(18, raw_steps + gain)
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
                else if next_pitch == max_pitches { "nightfall" }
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
    next_phase = if next_pitches == max_pitches { "nightfall" } else { "in_progress" }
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
        slips: sub_sat(m.slips, 1),
        pitch_start_route: m.route,
        route_switched: Bool.False,
        phase: next_phase,
        path: "${m.path}c",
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
    ropes_after_use = if rope { sub_sat(m.ropes, 1) } else { m.ropes }

    # Climbing while exhausted (0 stamina) immediately triggers a fall to camp.
    if m.stamina == 0 {
        lost = sub_sat(steps(m.climbs), steps(m.camp_climbs))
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

        step_loss = sub_sat(before_steps, steps(after_climbs))
        extra_stam =
            if avalanche { 1 }
            else if slipped and m.route == Glacier { 1 }
            else { 0 }
        stam_cost = route_stamina_cost(m.route) + extra_stam
        next_stam = sub_sat(m.stamina, stam_cost)

        slip_inc =
            if avalanche { 1 }
            else if slipped and m.route == Ridge { 1 }
            else if slipped and m.route == Glacier and w == Blizzard and hz == 0 { 1 }
            else { 0 }
        next_slips = m.slips + slip_inc
        next_avalanches = if avalanche { m.avalanches + 1 } else { m.avalanches }

        glacier_ok = m.route == Glacier and !slipped
        next_glacier = if glacier_ok { m.glacier_pitches + 1 } else { m.glacier_pitches }
        got_cache = glacier_ok and next_glacier % 2 == 0
        next_ropes =
            if got_cache and ropes_after_use < max_ropes { ropes_after_use + 1 }
            else { ropes_after_use }
        next_caches = if got_cache { m.gear_caches + 1 } else { m.gear_caches }
        next_gear_bonus = if got_cache { m.gear_bonus + 2 } else { m.gear_bonus }
        next_route_bonus = if m.route == Ridge and !slipped { m.route_bonus + 2 } else { m.route_bonus }

        fell = next_slips >= max_slips
        final_climbs = if fell { m.camp_climbs } else { after_climbs }
        fall_loss = if fell { sub_sat(before_steps, steps(m.camp_climbs)) } else { step_loss }
        next_lost = m.lost_steps + fall_loss
        next_phase =
            if fell { "fallen" }
            else if peaks(final_climbs) >= peak_target { "summited" }
            else if next_pitches == max_pitches { "nightfall" }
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
            last_event: event_msg,
        }
        with_rival = advance_rival(moved, next_pitches, w)
        if next_phase == "in_progress" { roll(with_rival) } else { with_rival }
    }
}

# Word/button aliases canonicalise to the tape keys, so the path
# and snapshot replay are unchanged.
canonical : Str -> Str
canonical = |key|
    if key == "left" or key == "<" { "a" }
    else if key == "right" or key == ">" { "d" }
    else if key == "rope" { "x" }
    else if key == "camp" or key == "rest" { "c" }
    else if key == "sheltered" { "1" }
    else if key == "glacier" { "2" }
    else if key == "ridge" { "3" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canonical(raw)
    if key == "reset" {
        init(m.seed)
    } else if key == "next" and m.phase != "in_progress" {
        init(m.seed + 1)
    } else if m.phase != "in_progress" {
        m
    } else {
        match route_from_key(key) {
            Pick(target) => switch_route(m, target, key)
            None =>
                if key == "c" {
                    rest_at_camp(m)
                } else {
                    pair = m.left == m.right
                    rope = key == "x" and m.ropes > 0 and !pair
                    if key == "a" or key == "d" or rope {
                        climb_pitch(m, key, rope)
                    } else {
                        m
                    }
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
    s = if active == Sheltered { "[1:Shl*]" } else { " 1:Shl " }
    g = if active == Glacier { "[2:Glc*]" } else { " 2:Glc " }
    r = if active == Ridge { "[3:Rdg*]" } else { " 3:Rdg " }
    "Routes ${s} ${g} ${r}"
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
        if m.phase == "summited" { "THREE SUMMITS!  ${verdict(m)}" }
        else if m.phase == "fallen" { "FALLEN! Reverted to camp.  ${verdict(m)}" }
        else { "NIGHT FELL.  ${verdict(m)}" }
    row1 = "Steps ${p_steps.to_str()} vs ${m.rival_steps.to_str()}   Peaks(x5) ${(p_peaks * 5).to_str()} vs ${(r_peaks * 5).to_str()}   Speed ${p_speed.to_str()} vs ${r_speed.to_str()}"
    row2 = "Bonus ${p_bonus.to_str()} vs ${m.rival_bonus.to_str()}   Camps ${m.camps.to_str()}  Lost ${m.lost_steps.to_str()}   TOTAL ${p_total.to_str()} vs ${r_total.to_str()}"
    "--- ${banner} ---\n${row1}\n${row2}"
}

view : Model -> Str
view = |m| {
    w = weather_at(m.seed, m.pitches)
    next_w = weather_at(m.seed, m.pitches + 1)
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
    header = "SUMMIT DICE   Score ${score(m).to_str()}   Pitch ${m.pitches.to_str()}/${max_pitches.to_str()}   Alt ${alt.to_str()}m (Camp ${camp_alt.to_str()}m)"
    wx = "Weather ${weather_name(w)} (next ${weather_name(next_w)})   Slip ${risk.to_str()}% (rope ${rope_risk.to_str()}%)   Slips ${m.slips.to_str()}/${max_slips.to_str()}"
    av_warn = if m.route == Ridge and w == Blizzard { "  !AVALANCHE!" } else { "" }
    dice = "Dice [${m.left.to_str()}] [${m.right.to_str()}]   Ropes ${m.ropes.to_str()}/${max_ropes.to_str()}   Stam ${m.stamina.to_str()}/${max_stamina.to_str()}   Peaks ${peaks(m.climbs).to_str()}/${peak_target.to_str()}"
    bonuses = "Camps ${m.camps.to_str()}   Cache ${(m.glacier_pitches % 2).to_str()}/2   Ridge+${m.route_bonus.to_str()}   Gear+${m.gear_bonus.to_str()}${av_warn}"
    rival = "Rival Alt ${r_alt.to_str()}m (Camp ${r_camp_alt.to_str()}m)  Peaks ${rival_peaks(m).to_str()}/${peak_target.to_str()}  ${route_short(m.rival_route)}  Stam ${m.rival_stamina.to_str()}  Score ${rival_score(m).to_str()} [${m.rival_phase}]"
    tip =
        if m.phase != "in_progress" { breakdown_block(m) }
        else if m.stamina == 0 { "WARNING: Exhausted! Camp (C) now or next climb falls!" }
        else if m.slips >= max_slips - 1 { "DANGER: one more slip and you fall to camp. Camp (C) clears a slip." }
        else if m.left == m.right { "Doubles! Either die climbs twice.  ${m.last_event}" }
        else { m.last_event }
    controls = "[< left] [> right] [Rope x] [Camp c] [1 Sheltered] [2 Glacier] [3 Ridge] [Next next] [Reset reset]"
    "${header}\n${wx}\n${route_line(m.route)}\nTrail   1     2     3     4     5     6\n${bars}\n${locks}\n${dice}\n${bonuses}\n${rival}\n${tip}\n${controls}"
}

layout : Model, U64, U64 -> Str
layout = |m, width, _height|
    if width > 0 and width < 56 {
        w = weather_at(m.seed, m.pitches)
        risk = base_slip_threshold(m.route, w) * 10
        row = List.fold(m.climbs, "T", |s, h| "${s} ${h.to_str()}")
        end_line = if m.phase != "in_progress" { "\n${verdict(m)} Y:${score(m).to_str()} R:${rival_score(m).to_str()}" } else { "" }
        "SUMMIT DICE S:${score(m).to_str()} P:${m.pitches.to_str()}/12\n${weather_name(w)} ${route_short(m.route)} Risk:${risk.to_str()}%\n${row}  Lk:${steps(m.camp_climbs).to_str()}\nD:${m.left.to_str()}-${m.right.to_str()} R:${m.ropes.to_str()} St:${m.stamina.to_str()} Sl:${m.slips.to_str()}/3\nRival:${m.rival_steps.to_str()}s/${rival_score(m).to_str()}p (${rival_peaks(m).to_str()}^)${end_line}\nA/D/X climb C camp 1/2/3 route"
    } else {
        view(m)
    }

records : Model -> Str
records = |m| {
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
    "{\"peaks\":${count.to_str()},\"steps\":${total_steps.to_str()},\"pitches\":${m.pitches.to_str()},\"ropes\":${m.ropes.to_str()},\"score\":${points.to_str()},\"route\":\"${route_name(m.route)}\",\"weather\":\"${weather_name(w)}\",\"stamina\":${m.stamina.to_str()},\"camps\":${m.camps.to_str()},\"camp_steps\":${camp_total.to_str()},\"slips\":${m.slips.to_str()},\"avalanches\":${m.avalanches.to_str()},\"gear_caches\":${m.gear_caches.to_str()},\"route_bonus\":${m.route_bonus.to_str()},\"gear_bonus\":${m.gear_bonus.to_str()},\"lost_steps\":${m.lost_steps.to_str()},\"altitude_m\":${altitude_m(total_steps).to_str()},\"rival_steps\":${m.rival_steps.to_str()},\"rival_peaks\":${r_peaks.to_str()},\"rival_camp\":${m.rival_camp.to_str()},\"rival_score\":${r_score.to_str()},\"rival_outcome\":\"${m.rival_phase}\",\"verdict\":\"${v}\",\"app_result\":${result}}"
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len|
    match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
        Ok(n) => n
        Err(_) => 0
    }

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| update(m, 1, key))

snapshot : Model -> Str
snapshot = |m| "M1${(m.seed + 1000).to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 6 or n > 30 {
        init(0)
    } else {
        seed = (number(bytes, 2, 4) + 5000) % 6000
        result = play(init(seed), RocText.text_of(List.drop_first(bytes, 6)))
        if snapshot(result) == text { result } else { init(0) }
    }
}

# --- Core compatibility & invariant tests ---
expect play(init(9), "zw?") == init(9)
expect {
    split = play(init(0), "xdx")
    split.climbs == [0, 2, 0, 0, 3, 0] and split.ropes == 0 and play(split, "x") == split and restore(snapshot(split)) == split
}
expect {
    twin = init(4415)
    pair = { ..twin, left: 3, right: 3 }
    play(pair, "x") == pair and play(pair, "a").climbs == [0, 0, 2, 0, 0, 0]
}
expect {
    start = init(0)
    late = play({ ..start, pitches: 11 }, "a")
    late.phase == "nightfall" and score(late) == 1
}
summits = play(init(0), "xdxddddaa")
expect summits.phase == "summited" and summits.pitches == 9 and summits.climbs == [3, 3, 1, 2, 3, 0]
expect score(summits) == 33 and restore(snapshot(summits)) == summits
expect play(summits, "adx") == summits and update(summits, 1, "reset") == init(0)
expect restore("${snapshot(summits)}a") == init(0) and restore("M11001?") == init(0)
expect update(play(init(6101), "a"), 1, "reset") == init(6101)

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



# Lane SL: aliases, next mountain, buttons, slip danger.
expect update(init(0), 1, "left") == update(init(0), 1, "a")
    and update(init(0), 1, "rope") == update(init(0), 1, "x")
    and update(init(0), 1, "glacier") == update(init(0), 1, "2")
    and update(summits, 1, "next") == init(1)
    and update(init(0), 1, "next") == init(0)
    and Str.contains(view(init(0)), "[Camp c]")
    and Str.contains(view({ ..init(0), slips: 2 }), "DANGER: one more slip")
