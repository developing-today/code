import midway.HistorySave
import lib.RocJson
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Lantern Karts — dual-kart top-down festival arcade racer.
#
# Race 3 laps (72 rows) across 3 circuits:
#   1 Festival Route  — classic lantern loop (= lap, >/< apex, ~ slow, # skid, * fuel)
#   2 Harbor Switch   — tighter S-curves with ^ boost pads and o shield lanterns
#   3 Citadel Night   — technical chicane finale with boost pads, shields & traps
#
# Solo play: whoever accelerates first (W for A, I for B) races the CPU in the
# other kart. Any key for the CPU kart hands control to a second human player.
# AI rival personalities (cycle with V before race):
#   0 Apex    — seeks safe apex lanes & fuel, brakes on ~, boosts clear straights
#   1 Drafter — slipstream hunter with light rubber-banding & shield-cut tactics
#   2 Bully   — pad/shield rusher that blocks ahead and boosts aggressively
#
# Classic Circuit 1 compatibility: both karts read the same pre-tick
# state for drafting.

Kart : {
    row : U64,
    lane : U64,
    fuel : U64,
    shield : U64,
    skid : Bool,
    input : U8,
    drift : U64,
    boosted : Bool,
}

# cpu: 0 two-player, 1 CPU drives B, 2 CPU drives A (whoever did not start).
# rival: 0 Apex, 1 Drafter, 2 Bully.
Model : {
    a : Kart,
    b : Kart,
    tape : List(U8),
    cpu : U64,
    circuit : U64,
    rival : U64,
    paused : Bool,
    show_help : Bool,
    ticks : U64,
    best_score : U64,
    cup_wins : U64,
    drafts : U64,
    apex_hits : U64,
    shields_used : U64,
    notice : Str,
    cues : List(Str),
    hint_debt : U64,
    attempts : U64,
    forfeited : Bool,
    refused_caps : List(Str),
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

race_len : U64
race_len = 72

max_counter : U64
max_counter = 999999

max_tape_bytes : U64
max_tape_bytes = 288

max_cues_cap : U64
max_cues_cap = 8

max_notice_bytes : U64
max_notice_bytes = 72

start : Kart
start = {
    row: 0,
    lane: 1,
    fuel: 0,
    shield: 0,
    skid: Bool.False,
    input: 64,
    drift: 0,
    boosted: Bool.False,
}

init : U64 -> Model
init = |_seed| {
    a: start,
    b: start,
    tape: [],
    cpu: 1,
    circuit: 1,
    rival: 0,
    paused: Bool.False,
    show_help: Bool.False,
    ticks: 0,
    best_score: 0,
    cup_wins: 0,
    drafts: 0,
    apex_hits: 0,
    shields_used: 0,
    notice: "",
    cues: [],
    hint_debt: 0,
    attempts: 0,
    forfeited: Bool.False,
    refused_caps: [],
}

# Hint debt (capped 9) survives every fresh race; attempts penalise
# reset / circuit / rival replays of a live or won race (docking score
# and grade) and ease back to 0 after a loss or forfeit. Advancing with
# next after a win is progression (harder circuit), not a replay.
fresh_race : Model, U64, U64, Bool -> Model
fresh_race = |m, next_circuit, next_rival, penalise| {
    next_attempts =
        if idle(m) {
            m.attempts
        } else if m.forfeited or (over(m) and winner(m) == "B") {
            0
        } else if penalise and m.attempts < 9 {
            m.attempts + 1
        } else {
            m.attempts
        }
    {
        a: start,
        b: start,
        tape: [],
        cpu: 1,
        circuit: clamp_u64(next_circuit, 1, 3),
        rival: clamp_u64(next_rival, 0, 2),
        paused: Bool.False,
        show_help: Bool.False,
        ticks: 0,
        best_score: m.best_score,
        cup_wins: m.cup_wins,
        drafts: 0,
        apex_hits: 0,
        shields_used: 0,
        notice: "",
        cues: add_cue([], "menu"),
        hint_debt: m.hint_debt,
        attempts: next_attempts,
        forfeited: Bool.False,
        refused_caps: m.refused_caps,
    }
}

over : Model -> Bool
over = |m| m.forfeited or m.a.row >= race_len or m.b.row >= race_len

idle : Model -> Bool
idle = |m| m.a.input == 64

winner : Model -> Str
winner = |m|
    if m.forfeited {
        if m.cpu == 2 { "A" } else { "B" }
    } else if !over(m) {
        "in_progress"
    } else if m.a.row >= race_len and m.b.row >= race_len {
        "draw"
    } else if m.a.row >= race_len {
        "A"
    } else {
        "B"
    }

circuit_name : U64 -> Str
circuit_name = |c|
    if c == 2 {
        "Harbor Switch"
    } else if c == 3 {
        "Citadel Night"
    } else {
        "Festival Route"
    }

rival_name : U64 -> Str
rival_name = |r|
    if r == 1 {
        "Drafter"
    } else if r == 2 {
        "Bully"
    } else {
        "Apex"
    }

circuit_theme : U64 -> Str
circuit_theme = |c|
    if c == 2 {
        "tide"
    } else if c == 3 {
        "ember"
    } else {
        "dusk"
    }

# Paint map and rule map per circuit.
# Circuit 1 preserves the exact classic Festival Route tiles.
#   = lap line   > / < apex lane   ~ slow hairpin (skid if fast)
#   # oil/hazard * boost fuel      ^ boost pad    o shield lantern
tile_on : U64, U64, U64 -> Str
tile_on = |circuit, row, lane| {
    p = row % 24
    if row > race_len {
        " "
    } else if p == 0 {
        "="
    } else if circuit == 1 {
        if p == 8 {
            if lane == 0 { ">" } else { "~" }
        } else if p == 16 {
            if lane == 2 { "<" } else { "~" }
        } else if (p == 4 and lane == 0) or (p == 12 and lane == 1) or (p == 20 and lane == 2) {
            "#"
        } else if (p % 12 == 2 and lane == 2) or (p % 12 == 6 and lane == 0) or (p % 12 == 10 and lane == 1) {
            "*"
        } else {
            "."
        }
    } else if circuit == 2 {
        if p == 6 {
            if lane == 2 { "<" } else { "~" }
        } else if p == 12 {
            if lane == 0 { ">" } else { "~" }
        } else if p == 18 {
            if lane == 1 { ">" } else { "~" }
        } else if (p == 3 and lane == 1) or (p == 9 and lane == 2) or (p == 15 and lane == 0) or (p == 21 and lane == 1) {
            "#"
        } else if (p == 4 and lane == 0) or (p == 16 and lane == 2) {
            "^"
        } else if p == 10 and lane == 1 {
            "o"
        } else if (p == 2 and lane == 2) or (p == 8 and lane == 1) or (p == 14 and lane == 2) or (p == 20 and lane == 0) {
            "*"
        } else {
            "."
        }
    } else {
        if p == 5 or p == 17 {
            if lane == 0 { ">" } else { "~" }
        } else if p == 11 {
            if lane == 2 { "<" } else { "~" }
        } else if p == 21 {
            if lane == 1 { "<" } else { "~" }
        } else if (p == 3 and lane == 0) or (p == 7 and lane == 2) or (p == 9 and lane == 1) or (p == 14 and lane == 0) or (p == 19 and lane == 2) or (p == 22 and lane == 0) {
            "#"
        } else if (p == 2 and lane == 1) or (p == 13 and lane == 2) or (p == 15 and lane == 1) {
            "^"
        } else if (p == 6 and lane == 1) or (p == 18 and lane == 1) {
            "o"
        } else if (p == 4 and lane == 2) or (p == 10 and lane == 0) or (p == 16 and lane == 1) or (p == 20 and lane == 2) {
            "*"
        } else {
            "."
        }
    }
}

tile : U64, U64 -> Str
tile = |row, lane| tile_on(1, row, lane)

charge : U64 -> U64
charge = |fuel| if fuel < 3 { fuel + 1 } else { 3 }

step_on : U64, Kart, Bool -> { kart : Kart, got_fuel : Bool, got_shield : Bool, blocked_skid : Bool, hit_skid : Bool, hit_pad : Bool, hit_apex : Bool }
step_on = |circuit, car, speeding|
    if car.skid or car.row >= race_len {
        { kart: car, got_fuel: Bool.False, got_shield: Bool.False, blocked_skid: Bool.False, hit_skid: Bool.False, hit_pad: Bool.False, hit_apex: Bool.False }
    } else {
        row = car.row + 1
        ground = tile_on(circuit, row, car.lane)
        danger = ground == "#" or (speeding and ground == "~")
        blocked = danger and car.shield > 0
        skid = danger and !blocked
        shield_after =
            if blocked {
                car.shield - 1
            } else if ground == "o" and car.shield < 1 {
                1
            } else {
                car.shield
            }
        got_fuel = ground == "*"
        got_shield = ground == "o" and car.shield == 0 and !blocked
        # Safe low-gear cornering on ~ earns a drift point; every 2 earns 1 fuel.
        hit_apex = (!speeding and ground == "~") or (ground == ">" or ground == "<")
        drift_raw = if !speeding and ground == "~" { car.drift + 1 } else { car.drift }
        drift_bonus = drift_raw >= 2
        next_drift = if drift_bonus { drift_raw - 2 } else { drift_raw }
        fuel0 = if got_fuel { charge(car.fuel) } else { car.fuel }
        fuel1 = if drift_bonus { charge(fuel0) } else { fuel0 }
        hit_pad = ground == "^" and !skid
        {
            kart: {
                ..car,
                row: row,
                skid: skid,
                fuel: fuel1,
                shield: shield_after,
                drift: next_drift,
            },
            got_fuel: got_fuel or drift_bonus,
            got_shield: got_shield,
            blocked_skid: blocked,
            hit_skid: skid,
            hit_pad: hit_pad,
            hit_apex: hit_apex,
        }
    }

step_res : U64, { kart : Kart, got_fuel : Bool, got_shield : Bool, blocked_skid : Bool, hit_skid : Bool, hit_pad : Bool, hit_apex : Bool }, Bool -> { kart : Kart, got_fuel : Bool, got_shield : Bool, blocked_skid : Bool, hit_skid : Bool, hit_pad : Bool, hit_apex : Bool }
step_res = |circuit, prior, speeding| {
    s = step_on(circuit, prior.kart, speeding)
    {
        kart: s.kart,
        got_fuel: prior.got_fuel or s.got_fuel,
        got_shield: prior.got_shield or s.got_shield,
        blocked_skid: prior.blocked_skid or s.blocked_skid,
        hit_skid: prior.hit_skid or s.hit_skid,
        hit_pad: prior.hit_pad or s.hit_pad,
        hit_apex: prior.hit_apex or s.hit_apex,
    }
}

# Input bytes: '@' parked, 'A'..'L' encode 3 steers x 2 gears x 2 boost states.
fast : U8 -> Bool
fast = |code| code >= 65 and (code - 65) % 6 >= 3

MoveOut : {
    kart : Kart,
    drafted : Bool,
    got_fuel : Bool,
    got_shield : Bool,
    blocked_skid : Bool,
    hit_skid : Bool,
    hit_pad : Bool,
    hit_apex : Bool,
    used_boost : Bool,
}

move_on : U64, Kart, Kart, U8 -> MoveOut
move_on = |circuit, car, other, code| {
    turn = (code - 65) % 3
    off_track = (turn == 1 and car.lane == 0) or (turn == 2 and car.lane == 2)
    lane =
        if turn == 1 and car.lane > 0 {
            car.lane - 1
        } else if turn == 2 and car.lane < 2 {
            car.lane + 1
        } else {
            car.lane
        }
    ready = { ..car, lane: lane, input: if fast(code) { 68 } else { 65 }, boosted: Bool.False }
    if car.skid {
        {
            kart: { ..ready, skid: Bool.False },
            drafted: Bool.False,
            got_fuel: Bool.False,
            got_shield: Bool.False,
            blocked_skid: Bool.False,
            hit_skid: Bool.False,
            hit_pad: Bool.False,
            hit_apex: Bool.False,
            used_boost: Bool.False,
        }
    } else {
        # Slipstream draft: 1 row behind on Circuit 1 (classic), 1-2 rows behind on Circuits 2-3.
        # Pole-Position shoulder physics: running wide off-track scrubs speed and induces
        # high-speed oversteer/skid (unless shielded), while clean drafting pulls fuel & speed.
        gap_back = if other.row > car.row { other.row - car.row } else { 99 }
        draft_reach = if circuit == 1 { 1 } else { 2 }
        draft = !off_track and gap_back >= 1 and gap_back <= draft_reach and car.lane == other.lane
        boost = code >= 71 and car.fuel > 0
        spent = if boost { car.fuel - 1 } else { car.fuel }
        fuel = if draft { charge(spent) } else { spent }
        r0 = {
            kart: { ..ready, fuel: fuel, boosted: boost },
            got_fuel: Bool.False,
            got_shield: Bool.False,
            blocked_skid: Bool.False,
            hit_skid: Bool.False,
            hit_pad: Bool.False,
            hit_apex: Bool.False,
        }
        r1 = step_res(circuit, r0, fast(code) or boost)
        # Off-track gravel scrubs the second fast-gear step; clean driving keeps full speed.
        r2 = if fast(code) and !off_track { step_res(circuit, r1, Bool.True) } else { r1 }
        r3 = if boost { step_res(circuit, step_res(circuit, r2, Bool.True), Bool.True) } else { r2 }
        # On Circuits 2-3, clean slipstream drafting adds a subtle +1 row pull when clear ahead.
        r3_draft =
            if circuit >= 2 and draft and !r3.kart.skid and r3.kart.row < race_len and tile_on(circuit, r3.kart.row + 1, r3.kart.lane) != "#" {
                step_res(circuit, r3, Bool.False)
            } else {
                r3
            }
        r4 = if !off_track and r3_draft.hit_pad and !r3_draft.kart.skid and r3_draft.kart.row < race_len { step_res(circuit, r3_draft, Bool.True) } else { r3_draft }
        # High-speed off-track excursion triggers oversteer/skid (absorbed if shielded).
        oversteer = off_track and (fast(code) or boost) and !r4.kart.skid and r4.kart.row < race_len
        oversteer_blocked = oversteer and r4.kart.shield > 0
        final_kart =
            if oversteer and !oversteer_blocked {
                { ..r4.kart, skid: Bool.True }
            } else if oversteer_blocked {
                { ..r4.kart, shield: r4.kart.shield - 1 }
            } else {
                r4.kart
            }
        {
            kart: final_kart,
            drafted: draft,
            got_fuel: r4.got_fuel,
            got_shield: r4.got_shield,
            blocked_skid: r4.blocked_skid or oversteer_blocked,
            hit_skid: r4.hit_skid or (oversteer and !oversteer_blocked),
            hit_pad: r4.hit_pad,
            hit_apex: r4.hit_apex,
            used_boost: boost,
        }
    }
}

# --- AI rival personalities --------------------------------------------------

lane_score_ai : U64, U64, Kart, Kart, U64 -> I64
lane_score_ai = |circuit, rival, car, other, lane| {
    rows = [1, 2, 3, 4, 5, 6]
    base = List.fold(rows, 0, |acc, ahead| {
        ground = tile_on(circuit, car.row + ahead, lane)
        near = if ahead <= 2 { 3 } else { 1 }
        if ground == "#" {
            if car.shield > 0 and rival == 2 { acc - 8 } else { acc - 40 * near }
        } else if ground == "~" {
            if car.shield > 0 and rival == 1 { acc - 4 } else { acc - 12 * near }
        } else if ground == "*" {
            acc + (if rival == 0 { 8 } else { 6 })
        } else if ground == "^" {
            acc + (if rival == 2 { 18 } else { 11 })
        } else if ground == "o" {
            if car.shield == 0 { acc + (if rival == 2 { 16 } else { 12 }) } else { acc + 1 }
        } else if ground == ">" or ground == "<" {
            acc + (if rival == 0 { 5 } else { 2 })
        } else {
            acc + 1
        }
    })
    # Drafter (1) seeks player's lane when trailing within 1..5 rows.
    draft_bonus =
        if rival == 1 and other.row > car.row and other.row - car.row <= 5 and lane == other.lane {
            10
        } else {
            0
        }
    # Bully (2) blocks player's lane when leading closely by 1..3 rows.
    block_bonus =
        if rival == 2 and car.row > other.row and car.row - other.row <= 3 and lane == other.lane {
            8
        } else {
            0
        }
    base + draft_bonus + block_bonus
}

cpu_code_ai : U64, U64, Kart, Kart -> U8
cpu_code_ai = |circuit, rival, car, other| {
    lanes = List.keep_if([0, 1, 2], |lane| lane + 1 >= car.lane and car.lane + 1 >= lane)
    best = List.fold(lanes, car.lane, |acc, lane|
        if lane_score_ai(circuit, rival, car, other, lane) > lane_score_ai(circuit, rival, car, other, acc) {
            lane
        } else {
            acc
        })
    turn = if best < car.lane { 1 } else if best > car.lane { 2 } else { 0 }
    sc = lane_score_ai(circuit, rival, car, other, best)
    trailing = other.row > car.row + 1
    big_lead = car.row > other.row + 6
    clear = sc >= 0
    gear =
        if rival == 1 and big_lead and car.fuel == 0 and sc < 12 {
            0
        } else if clear or (rival == 2 and car.shield > 0) {
            3
        } else {
            0
        }
    can_boost = !car.skid and clear
    should_boost =
        if rival == 2 {
            can_boost and car.fuel >= 1 and (turn == 0 or trailing)
        } else if rival == 1 {
            can_boost and ((car.fuel >= 2 and turn == 0) or (trailing and car.fuel >= 1 and turn == 0))
        } else {
            can_boost and car.fuel >= 2 and turn == 0
        }
    boost = if should_boost { 6 } else { 0 }
    65 + turn + gear + boost
}

cpu_code : Kart -> U8
cpu_code = |car| cpu_code_ai(1, 0, car, start)

valid : Kart, U8 -> Bool
valid = |car, code| code >= 65 and code <= 76 and (code < 71 or (car.fuel > 0 and !car.skid))

race : Model, U8, U8 -> Model
race = |m, a_code, b_code|
    if over(m) or !valid(m.a, a_code) or !valid(m.b, b_code) {
        m
    } else {
        out_a = move_on(m.circuit, m.a, m.b, a_code)
        out_b = move_on(m.circuit, m.b, m.a, b_code)
        next_ticks = m.ticks + 1
        next_drafts = m.drafts + (if out_a.drafted { 1 } else { 0 })
        next_apex = m.apex_hits + (if out_a.hit_apex { 1 } else { 0 })
        next_shields = m.shields_used + (if out_a.blocked_skid { 1 } else { 0 })
        prior_final = m.a.row >= 48 or m.b.row >= 48
        now_final = out_a.kart.row >= 48 or out_b.kart.row >= 48
        c0 = []
        c1 = if out_a.used_boost or out_b.used_boost { add_cue(c0, "laser") } else { c0 }
        c2 = if out_a.hit_pad or out_b.hit_pad { add_cue(c1, "powerup") } else { c1 }
        c3 = if out_a.drafted { add_cue(c2, "combo") } else { c2 }
        c4 = if out_a.got_fuel or out_a.got_shield { add_cue(c3, "pickup") } else { c3 }
        c5 = if out_a.blocked_skid { add_cue(c4, "parry") } else { c4 }
        c6 = if out_a.hit_skid or out_b.hit_skid { add_cue(c5, "hit") } else { c5 }
        c7 = if !prior_final and now_final { add_cue(c6, "alarm") } else { c6 }
        next_m0 = {
            ..m,
            a: out_a.kart,
            b: out_b.kart,
            tape: if List.len(m.tape) + 2 <= max_tape_bytes { List.append(List.append(m.tape, a_code), b_code) } else { m.tape },
            ticks: next_ticks,
            drafts: next_drafts,
            apex_hits: next_apex,
            shields_used: next_shields,
            cues: c7,
        }
        w = winner(next_m0)
        sc_a = score(next_m0, next_m0.a, "A")
        best = if sc_a > m.best_score { sc_a } else { m.best_score }
        cup = if w == "A" and m.cup_wins < max_counter { m.cup_wins + 1 } else { m.cup_wins }
        final_cues =
            if w == "A" {
                add_cue(c7, "win")
            } else if w == "B" {
                add_cue(c7, "loss")
            } else if w == "draw" {
                add_cue(c7, "draw")
            } else {
                c7
            }
        notice =
            if w == "A" {
                if m.circuit == 3 { "GRAND PRIX CHAMPION! N or R to replay" } else { "WIN! N for next circuit or R to replay" }
            } else if w == "B" {
                "B takes the flag! R to rematch"
            } else if w == "draw" {
                "Photo finish tie! R to race again"
            } else if out_a.blocked_skid {
                "SHIELD PARRY! Avoided skid"
            } else if out_a.hit_skid {
                "SKID! Recovering next tick"
            } else if out_a.hit_pad {
                "BOOST PAD! +1 bonus row"
            } else if out_a.got_shield {
                "LANTERN SHIELD ARMED!"
            } else if out_a.drafted {
                "SLIPSTREAM DRAFT! +1 fuel"
            } else if out_a.got_fuel {
                "LANTERN FUEL! +1 charge"
            } else if !prior_final and now_final {
                "FINAL LAP! Full throttle!"
            } else {
                ""
            }
        { ..next_m0, best_score: best, cup_wins: cup, notice: notice, cues: final_cues }
    }

steer : Kart, Str -> Kart
steer = |car, key| {
    code = if car.input >= 65 and car.input <= 76 { car.input } else { 65 }
    base = code - ((code - 65) % 3)
    next =
        if key == "a" or key == "j" {
            base + 1
        } else if key == "d" or key == "l" {
            base + 2
        } else if (key == "w" or key == "i") and !fast(code) {
            code + 3
        } else if (key == "s" or key == "k") and fast(code) {
            code - 3
        } else if (key == "x" or key == "m") and code < 71 and car.fuel > 0 and !car.skid {
            code + 6
        } else {
            code
        }
    { ..car, input: next }
}

is_esc : Str -> Bool
is_esc = |k| k == "escape" or k == "esc"

is_pause_cmd : Str -> Bool
is_pause_cmd = |k| k == "p" or k == "pause" or k == "[pause]"

is_help_cmd : Str -> Bool
is_help_cmd = |k| k == "h" or k == "?" or k == "help" or k == "[help]"

is_tick_event : Str -> Bool
is_tick_event = |key|
    if key == "tick" {
        Bool.True
    } else if Str.starts_with(key, "{") {
        match RocJson.decode(key) {
            Ok(doc) => RocJson.get_string_or(doc, "cap", "") == "time.tick"
            Err(_) => Bool.False
        }
    } else {
        Bool.False
    }

toggle_pause : Model -> Model
toggle_pause = |m|
    if over(m) or idle(m) {
        m
    } else {
        next_p = !m.paused
        {
            ..m,
            paused: next_p,
            show_help: Bool.False,
            notice: if next_p { "PAUSED - P to resume" } else { "RESUMED" },
            cues: add_cue([], "menu"),
        }
    }

toggle_help : Model -> Model
toggle_help = |m| {
    next_h = !m.show_help
    {
        ..m,
        show_help: next_h,
        cues: add_cue([], "click"),
    }
}

hint_text : Model -> Str
hint_text = |m|
    if over(m) {
        "Race over: next, circuit, rival or reset"
    } else if idle(m) {
        "W start A vs ${rival_name(m.rival)} | C track | V rival"
    } else if m.a.shield > 0 {
        "Shield armed: cut # or ~ without skidding!"
    } else if m.a.fuel >= 2 {
        "X boosts +2 rows on a clear straight!"
    } else {
        "Draft rival lane or hit * for fuel, ~ slow!"
    }

# Loud refusal: notice/cues only, zero game-state change (no tick advance).
error_notice : Model, Str -> Model
error_notice = |m, msg| { ..m, notice: "ERROR: ${msg}", cues: add_cue([], "invalid") }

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
id_raw_update = |m, _pid, ev| {
    raw = if List.len(Str.to_utf8(ev)) <= 512 { RocText.trim(ev) } else { "" }
    key = RocText.lowercase(raw)
    cleared = { ..m, cues: [] }
    if is_tick_event(raw) {
        # Host clock: advances only a live, unpaused race; a stray tick in
        # any other state is an exact no-op, never junk.
        if over(m) or idle(m) or m.paused or m.show_help {
            m
        } else {
            a_cmd = if m.cpu == 2 { cpu_code_ai(m.circuit, m.rival, m.a, m.b) } else { m.a.input }
            b_cmd = if m.cpu == 1 { cpu_code_ai(m.circuit, m.rival, m.b, m.a) } else { m.b.input }
            race(cleared, a_cmd, b_cmd)
        }
    } else if key == "reset" or key == "restart" or key == "[restart]" or key == "r" {
        fresh_race(cleared, m.circuit, m.rival, Bool.True)
    } else if is_help_cmd(key) {
        toggle_help(cleared)
    } else if is_esc(key) {
        if m.show_help {
            { ..cleared, show_help: Bool.False, cues: add_cue([], "click") }
        } else if over(m) or idle(m) {
            error_notice(m, "nothing to pause - race is not live")
        } else {
            toggle_pause(cleared)
        }
    } else if is_pause_cmd(key) {
        if over(m) or idle(m) {
            error_notice(m, "nothing to pause - race is not live")
        } else {
            toggle_pause(cleared)
        }
    } else if key == "resume" or key == "[resume]" {
        if m.paused or m.show_help {
            { ..cleared, paused: Bool.False, show_help: Bool.False, notice: "RESUMED", cues: add_cue([], "menu") }
        } else {
            error_notice(m, "not paused - nothing to resume")
        }
    } else if key == "hint" or key == "[hint]" or key == "t" {
        if over(m) {
            error_notice(m, "race over - next, circuit, rival or reset")
        } else if m.paused or m.show_help {
            error_notice(m, "resume first - hint is not live while paused/help open")
        } else if m.hint_debt >= 9 {
            error_notice(m, "hint debt capped at 9/9 - no more hints")
        } else {
            debt = m.hint_debt + 1
            { ..cleared, hint_debt: debt, notice: "${hint_text(m)} (hint debt ${debt.to_str()}/9)", cues: add_cue([], "click") }
        }
    } else if key == "quit" or key == "[quit]" or key == "forfeit" {
        if idle(m) or over(m) {
            error_notice(m, "no live race to quit")
        } else {
            {
                ..cleared,
                forfeited: Bool.True,
                paused: Bool.False,
                show_help: Bool.False,
                notice: "FORFEIT - ${winner({ ..m, forfeited: Bool.True })} wins by quit. Grade F.",
                cues: add_cue([], "loss"),
            }
        }
    } else if m.show_help or m.paused {
        error_notice(m, "paused/help open - resume, hint, quit or reset")
    } else if key == "c" or key == "circuit" or key == "[circuit]" {
        if idle(m) or over(m) {
            next_c = (m.circuit % 3) + 1
            { ..fresh_race(cleared, next_c, m.rival, Bool.True), notice: "Circuit ${next_c.to_str()}: ${circuit_name(next_c)}" }
        } else {
            error_notice(m, "finish or quit the race to switch circuit")
        }
    } else if key == "v" or key == "rival" or key == "[rival]" {
        if idle(m) or over(m) {
            next_r = (m.rival + 1) % 3
            { ..fresh_race(cleared, m.circuit, next_r, Bool.True), notice: "Rival AI: ${rival_name(next_r)}" }
        } else {
            error_notice(m, "rival locked mid-race")
        }
    } else if key == "n" or key == "next" or key == "[next]" or key == "enter" {
        if over(m) {
            next_c = (m.circuit % 3) + 1
            { ..fresh_race(cleared, next_c, m.rival, Bool.False), notice: "Circuit ${next_c.to_str()}: ${circuit_name(next_c)}" }
        } else {
            error_notice(m, "next is only live after a finish")
        }
    } else if over(m) {
        error_notice(m, "race over - next, circuit, rival or reset")
    } else if idle(m) {
        if key == "w" or key == "i" {
            a = { ..start, input: if key == "w" { 68 } else { 65 } }
            b = { ..start, input: if key == "i" { 68 } else { 65 } }
            {
                ..cleared,
                a: a,
                b: b,
                cpu: if key == "w" { 1 } else { 2 },
                notice: "GO! ${circuit_name(m.circuit)}",
                cues: add_cue([], "start"),
            }
        } else {
            error_notice(m, "on the grid - w or i starts, circuit/rival/hint/help")
        }
    } else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" {
        if key == "x" and (m.a.fuel == 0 or m.a.skid or m.a.input >= 71) {
            error_notice(m, "A cannot boost - needs fuel, no skid, not already boosting")
        } else {
            { ..cleared, a: steer(m.a, key), cpu: if m.cpu == 2 { 0 } else { m.cpu } }
        }
    } else if key == "i" or key == "j" or key == "k" or key == "l" or key == "m" {
        if key == "m" and (m.b.fuel == 0 or m.b.skid or m.b.input >= 71) {
            error_notice(m, "B cannot boost - needs fuel, no skid, not already boosting")
        } else {
            { ..cleared, b: steer(m.b, key), cpu: if m.cpu == 1 { 0 } else { m.cpu } }
        }
    } else {
        error_notice(m, "unknown command - w a s d x / i j k l m, hint, pause, help, quit, reset")
    }
}

# --- HUD & text rendering ----------------------------------------------------

line : U64, Kart, Str, Kart, Str, U64 -> Str
line = |circuit, car, name, rival, rival_name_s, ahead| {
    row = car.row + ahead
    cells = List.map([0, 1, 2], |lane|
        if ahead == 0 and lane == car.lane {
            name
        } else if row == rival.row and lane == rival.lane {
            rival_name_s
        } else {
            tile_on(circuit, row, lane)
        })
    road = Str.join_with(cells, " ")
    "| ${road} |"
}

lap : U64 -> Str
lap = |row| if row < 24 { "1" } else if row < 48 { "2" } else { "3" }

# Arcade score: distance + fuel + drafts + apex drifts + shield parries + win bonus.
score : Model, Kart, Str -> U64
score = |m, car, name| {
    bonus =
        if name == "A" {
            m.drafts * 20 + m.apex_hits * 15 + m.shields_used * 30
        } else {
            0
        }
    raw = car.row * 10 + car.fuel * 25 + bonus + (if winner(m) == name { 500 } else { 0 })
    dock = if name == "A" { m.hint_debt * 10 + m.attempts * 15 } else { 0 }
    if raw > dock { raw - dock } else { 0 }
}

# Final grade S-F (a loss or forfeit is always F); projected while racing.
grade_label : Model -> Str
grade_label = |m| {
    penalty = m.hint_debt + m.attempts
    if m.forfeited or (over(m) and winner(m) == "B") {
        "F"
    } else if over(m) and winner(m) == "draw" {
        if penalty >= 3 { "D" } else { "C" }
    } else if over(m) {
        if penalty == 0 and m.ticks <= 45 {
            "S"
        } else if penalty <= 1 {
            "A"
        } else if penalty <= 3 {
            "B"
        } else if penalty <= 5 {
            "C"
        } else {
            "D"
        }
    } else if idle(m) {
        "-"
    } else if m.a.row > m.b.row and penalty <= 2 {
        "B"
    } else if m.a.row >= m.b.row {
        "C"
    } else {
        "D"
    }
}

danger_line : Model -> Str
danger_line = |m|
    if over(m) {
        "DANGER: none (race over)"
    } else if idle(m) {
        "DANGER: none (on the grid)"
    } else if m.b.row >= 64 {
        "DANGER: B is ${(race_len - m.b.row).to_str()} rows from the finish!"
    } else if m.a.skid {
        "DANGER: A is skidding and loses a recovery tick"
    } else if m.b.row > m.a.row {
        "DANGER: B leads A by ${(m.b.row - m.a.row).to_str()} rows"
    } else {
        "DANGER: none - A is level or ahead"
    }

score_line : Model -> Str
score_line = |m|
    "SCORE: A ${score(m, m.a, "A").to_str()} B ${score(m, m.b, "B").to_str()} BEST ${m.best_score.to_str()} CUP ${m.cup_wins.to_str()} hint debt ${m.hint_debt.to_str()}/9 attempts ${m.attempts.to_str()}"

grade_line : Model -> Str
grade_line = |m|
    if over(m) {
        "GRADE: ${grade_label(m)} (hint debt ${m.hint_debt.to_str()}/9, attempts ${m.attempts.to_str()})"
    } else {
        "GRADE: projected ${grade_label(m)} (hint debt ${m.hint_debt.to_str()}/9, attempts ${m.attempts.to_str()})"
    }

panel : Kart, Str -> Str
panel = |car, name| {
    gear = if car.skid { "!" } else if car.input == 64 { "N" } else if fast(car.input) { "2" } else { "1" }
    boost = if car.input >= 71 { "+" } else { "*" }
    sh = if car.shield > 0 { " o" } else { "" }
    "${name} L${lap(car.row)} ${car.row.to_str()}/72 G${gear} ${boost}${car.fuel.to_str()}${sh}"
}

help_view : Model -> Str
help_view = |m|
    Str.join_with([
        "LANTERN KARTS — CONTROLS & LEGEND",
        if Str.starts_with(m.notice, "ERROR") { m.notice } else { "GOAL/DANGER/SCORE/GRADE below; buttons are verbatim commands." },
        "Circuit ${m.circuit.to_str()}/3: ${circuit_name(m.circuit)} | Rival: ${rival_name(m.rival)}",
        "GOAL: First kart to row 72 (3 laps of 24) wins; quit forfeits (grade F).",
        danger_line(m),
        score_line(m),
        grade_line(m),
        "Controls: A: WASD+X (boost) | B: IJKL+M (boost)",
        "  W/I high gear (2/tick) | S/K low gear (1/tick)",
        "  A/D or J/L steer lane  | X/M boost (+2 rows)",
        "  C circuit  V rival AI  T hint",
        "  P/Esc pause  H/? help  R reset  N next circuit",
        "Legend: = lap  >/< apex  ~ slow (low gear safe)",
        "  # oil skid  * fuel (+1)  ^ boost pad  o shield",
        "Tactics: Draft 1-2 rows behind rival for free *;",
        "  2 low-gear ~ drifts earn *! Shield blocks #/~.",
        if idle(m) or over(m) {
            "Buttons: [help] [esc] [reset]"
        } else {
            "Buttons: [help] [esc] [quit] [reset]"
        },
        "Hints cost hint debt (cap 9) docking score/grade; it survives reset/next/restore.",
        "Press h, ?, or esc to close help.",
    ], "\n")

view : Model -> Str
view = |m|
    if m.show_help {
        help_view(m)
    } else {
        rows = List.map_with_index(List.repeat("", 9), |_z, i| {
            left = line(m.circuit, m.a, "A", m.b, "B", 8 - i)
            right = line(m.circuit, m.b, "B", m.a, "A", 8 - i)
            "  ${left}       ${right}"
        })
        board = Str.join_with(rows, "\n")
        a = panel(m.a, "A")
        b = panel(m.b, "B")
        gap =
            if m.a.row > m.b.row {
                "A leads +${(m.a.row - m.b.row).to_str()}"
            } else if m.b.row > m.a.row {
                "B leads +${(m.b.row - m.a.row).to_str()}"
            } else {
                "Dead level"
            }
        mode =
            if m.cpu == 1 {
                "CPU(${rival_name(m.rival)})"
            } else if m.cpu == 2 {
                "A=CPU(${rival_name(m.rival)})"
            } else {
                "2P"
            }
        status =
            if Str.starts_with(m.notice, "ERROR") {
                m.notice
            } else if m.paused {
                "PAUSED — Press P or Esc to resume | H Help"
            } else if over(m) {
                if winner(m) == "draw" {
                    "Tie! N next circuit or R rematch"
                } else {
                    "${winner(m)} wins! N next circuit or R rematch"
                }
            } else if m.notice != "" {
                m.notice
            } else if idle(m) {
                "W/I starts vs ${rival_name(m.rival)} | 3 laps of 24"
            } else if m.a.row >= 48 or m.b.row >= 48 {
                "FINAL LAP! ${gap}  # skid ~ slow * fuel ^ pad o shield"
            } else {
                "${gap}  # skid ~ slow * fuel ^ pad o shield"
            }
        boost_a = if m.a.fuel > 0 and !m.a.skid and m.a.input < 71 { " [x]" } else { "" }
        boost_b = if m.b.fuel > 0 and !m.b.skid and m.b.input < 71 { " [m]" } else { "" }
        hint_btn = if m.hint_debt < 9 { " [hint]" } else { "" }
        buttons =
            if m.paused {
                "Buttons: [resume] [pause] [help] [quit] [reset]"
            } else if over(m) {
                "Buttons: [next] [circuit] [rival] [reset] [help]"
            } else if idle(m) {
                "Buttons:${hint_btn} [w] [i] [circuit] [rival] [help] [reset]"
            } else {
                "Buttons: [w] [a] [s] [d]${boost_a} [i] [j] [k] [l]${boost_b}${hint_btn} [pause] [help] [quit] [reset]"
            }
        "LANTERN KARTS C${m.circuit.to_str()} ${circuit_name(m.circuit)} [${mode}]\nGOAL: First kart to row 72 (3 laps of 24) wins; quit forfeits (grade F).\n${danger_line(m)}\n${score_line(m)}\n${grade_line(m)}\n${a}   ${b}\n${board}\n WASD + X        IJKL + M\n${status}\n${buttons}"
    }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

# --- capability wants (frozen when paused, help open, idle, or finished) -----

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| {
    active = !over(m) and !idle(m) and !m.paused and !m.show_help
    ms : U64
    ms =
        if m.circuit == 3 {
            240
        } else if m.circuit == 2 {
            270
        } else {
            300
        }
    encode_or_fallback(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "subscribe", value: RocJson.Array(if active { [RocJson.String("time.tick:${ms.to_str()}")] } else { [] }) },
            { key: "requests", value: RocJson.Array([]) },
        ]),
        "{}",
    )
}

# --- adaptive MML music & declarative scene ----------------------------------

music_mml : Model -> Str
music_mml = |m| {
    final_lap = m.a.row >= 48 or m.b.row >= 48
    if final_lap {
        "t176 v12 o4 l16 e g b o5 e o4 b g e g f a o5 c f c a f a g b o5 d g d b g b a o5 c e a e c o4 a"
    } else if m.circuit == 3 {
        "t158 v11 o4 l8 a e o5 c o4 b a e g e f c a g f c e d"
    } else if m.circuit == 2 {
        "t146 v11 o4 l8 g b o5 d o4 b a f# a f# e g b g d f# a f#"
    } else {
        "t134 v11 o4 l8 c e g b a e g e f a o5 c o4 a g b o5 d o4 b"
    }
}

intensity_json : Model -> Str
intensity_json = |m| {
    final_lap = m.a.row >= 48 or m.b.row >= 48
    if final_lap {
        "0.90"
    } else if m.circuit == 3 {
        "0.72"
    } else if m.circuit == 2 {
        "0.52"
    } else if !idle(m) {
        "0.35"
    } else {
        "0.18"
    }
}

row_str_for : U64, U64, U64, U64 -> Str
row_str_for = |circuit, row_a, row_b, ahead| {
    ra = row_a + ahead
    rb = row_b + ahead
    ta = "${tile_on(circuit, ra, 0)}${tile_on(circuit, ra, 1)}${tile_on(circuit, ra, 2)}"
    tb = "${tile_on(circuit, rb, 0)}${tile_on(circuit, rb, 1)}${tile_on(circuit, rb, 2)}"
    "|${ta}| |${tb}|"
}

scene_json : Model -> RocJson
scene_json = |m| {
    # 11-wide x 10-tall side-by-side scrolling tracks: cols 1..3 = A, col 5 = gap, cols 7..9 = B.
    rows = List.map_with_index(List.repeat("", 10), |_z, i| row_str_for(m.circuit, m.a.row, m.b.row, 9 - i))
    colors = RocJson.Object([
        { key: "|", value: RocJson.String("#596482") },
        { key: ".", value: RocJson.String("#241c4c") },
        { key: "=", value: RocJson.String("#fff6eb") },
        { key: "~", value: RocJson.String("#ff8837") },
        { key: "#", value: RocJson.String("#e44948") },
        { key: "*", value: RocJson.String("#ffc94c") },
        { key: "^", value: RocJson.String("#6ab844") },
        { key: "o", value: RocJson.String("#5bbaf8") },
        { key: ">", value: RocJson.String("#c4ea75") },
        { key: "<", value: RocJson.String("#c4ea75") },
    ])
    layer = RocJson.Object([
        { key: "name", value: RocJson.String("track") },
        { key: "w", value: RocJson.Number("11") },
        { key: "h", value: RocJson.Number("10") },
        { key: "cells", value: RocJson.Array(List.map(rows, |r| RocJson.String(r))) },
        { key: "tileColors", value: colors },
    ])
    kart_a = RocJson.Object([
        { key: "id", value: RocJson.String("kart-a") },
        { key: "kind", value: RocJson.String("player") },
        { key: "role", value: RocJson.String("player") },
        { key: "x", value: RocJson.Number((1 + m.a.lane).to_str()) },
        { key: "y", value: RocJson.Number("9") },
        { key: "w", value: RocJson.Number("0.9") },
        { key: "h", value: RocJson.Number("0.9") },
        { key: "tint", value: RocJson.String(if m.a.skid { "#ff725c" } else { "#5bbaf8" }) },
        { key: "shield", value: RocJson.Bool(m.a.shield > 0) },
        { key: "flash", value: RocJson.Bool(m.a.boosted) },
    ])
    kart_b = RocJson.Object([
        { key: "id", value: RocJson.String("kart-b") },
        { key: "kind", value: RocJson.String("drone") },
        { key: "role", value: RocJson.String("enemy") },
        { key: "x", value: RocJson.Number((7 + m.b.lane).to_str()) },
        { key: "y", value: RocJson.Number("9") },
        { key: "w", value: RocJson.Number("0.9") },
        { key: "h", value: RocJson.Number("0.9") },
        { key: "tint", value: RocJson.String(if m.b.skid { "#ff725c" } else { "#ff7ca6" }) },
        { key: "shield", value: RocJson.Bool(m.b.shield > 0) },
        { key: "flash", value: RocJson.Bool(m.b.boosted) },
    ])
    boost_beams =
        List.concat(
            if m.a.boosted {
                [RocJson.Object([
                    { key: "x", value: RocJson.Number((1 + m.a.lane).to_str()) },
                    { key: "y", value: RocJson.Number("8.2") },
                    { key: "w", value: RocJson.Number("0.9") },
                    { key: "h", value: RocJson.Number("1.8") },
                    { key: "color", value: RocJson.String("#35d6bd") },
                    { key: "alpha", value: RocJson.Number("0.55") },
                    { key: "kind", value: RocJson.String("glow") },
                ])]
            } else {
                []
            },
            if m.b.boosted {
                [RocJson.Object([
                    { key: "x", value: RocJson.Number((7 + m.b.lane).to_str()) },
                    { key: "y", value: RocJson.Number("8.2") },
                    { key: "w", value: RocJson.Number("0.9") },
                    { key: "h", value: RocJson.Number("1.8") },
                    { key: "color", value: RocJson.String("#ff8cc0") },
                    { key: "alpha", value: RocJson.Number("0.55") },
                    { key: "kind", value: RocJson.String("glow") },
                ])]
            } else {
                []
            },
        )
    sparks =
        if m.a.skid or m.a.boosted {
            [RocJson.Object([
                { key: "x", value: RocJson.Number((1 + m.a.lane).to_str()) },
                { key: "y", value: RocJson.Number("9.4") },
                { key: "size", value: RocJson.Number("0.4") },
                { key: "color", value: RocJson.String(if m.a.skid { "#ff725c" } else { "#ffc94c" }) },
                { key: "shape", value: RocJson.String("spark") },
            ])]
        } else {
            []
        }
    RocJson.Object([
        { key: "w", value: RocJson.Number("11") },
        { key: "h", value: RocJson.Number("10") },
        { key: "stage", value: RocJson.String(circuit_name(m.circuit)) },
        { key: "theme", value: RocJson.String(circuit_theme(m.circuit)) },
        { key: "layers", value: RocJson.Array([layer]) },
        { key: "entities", value: RocJson.Array([kart_a, kart_b]) },
        { key: "beams", value: RocJson.Array(boost_beams) },
        { key: "particles", value: RocJson.Array(sparks) },
    ])
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.circuit <= 1 { "easy" } else if m.circuit == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    result = winner(m)
    a = m.a.row.to_str()
    b = m.b.row.to_str()
    sc_a = score(m, m.a, "A")
    mml = music_mml(m)
    final_lap = m.a.row >= 48 or m.b.row >= 48
    cues_json = RocJson.Array(List.map(m.cues, |c| RocJson.String(sanitize_str(c, 24))))
    summary = sanitize_str("${result} after A ${a}/72, B ${b}/72 on ${circuit_name(m.circuit)}", 120)
    encode_or_fallback(
        RocJson.Object([
            { key: "a", value: RocJson.Number(a) },
            { key: "b", value: RocJson.Number(b) },
            { key: "score", value: RocJson.Number(sc_a.to_str()) },
            { key: "best_score", value: RocJson.Number(m.best_score.to_str()) },
            { key: "circuit", value: RocJson.Number(m.circuit.to_str()) },
            { key: "stage", value: RocJson.Number(m.circuit.to_str()) },
            { key: "rival", value: RocJson.String(rival_name(m.rival)) },
            { key: "paused", value: RocJson.Bool(m.paused) },
            { key: "help", value: RocJson.Bool(m.show_help) },
            { key: "phase", value: RocJson.String(if m.paused { "paused" } else { result }) },
            { key: "cup_wins", value: RocJson.Number(m.cup_wins.to_str()) },
            { key: "hint_debt", value: RocJson.Number(m.hint_debt.to_str()) },
            { key: "attempts", value: RocJson.Number(m.attempts.to_str()) },
            { key: "forfeited", value: RocJson.Bool(m.forfeited) },
            { key: "grade", value: RocJson.String(grade_label(m)) },
            { key: "drafts", value: RocJson.Number(m.drafts.to_str()) },
            { key: "audio_cues", value: cues_json },
            { key: "cues", value: cues_json },
            { key: "mml", value: RocJson.String(mml) },
            {
                key: "music",
                value: RocJson.Object([
                    { key: "theme", value: RocJson.String("synthwave") },
                    { key: "boss", value: RocJson.Bool(final_lap and m.circuit == 3) },
                    { key: "intensity", value: RocJson.Number(intensity_json(m)) },
                    { key: "mml", value: RocJson.String(mml) },
                ]),
            },
            { key: "scene", value: scene_json(m) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("lantern-karts") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array([RocJson.String("A"), RocJson.String("B")]) },
                    { key: "outcome", value: RocJson.String(result) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
        "{\"a\":0,\"b\":0,\"score\":0}",
    )
}

# --- snapshot & hardened overflow-safe restore -------------------------------

encode_kart : Kart -> RocJson
encode_kart = |k|
    RocJson.Object([
        { key: "r", value: RocJson.Number(k.row.to_str()) },
        { key: "l", value: RocJson.Number(k.lane.to_str()) },
        { key: "f", value: RocJson.Number(k.fuel.to_str()) },
        { key: "sh", value: RocJson.Number(k.shield.to_str()) },
        { key: "sk", value: RocJson.Bool(k.skid) },
        { key: "in", value: RocJson.Number(k.input.to_u64().to_str()) },
        { key: "dr", value: RocJson.Number(k.drift.to_str()) },
        { key: "bo", value: RocJson.Bool(k.boosted) },
    ])

snapshot_body : Model -> Str
snapshot_body = |m|
    if m.circuit == 1 and m.rival == 0 and !m.paused and !m.show_help and m.best_score == 0 and m.cup_wins == 0 and m.hint_debt == 0 and m.attempts == 0 and !m.forfeited {
        # Compact K2 replay snapshot for default Circuit 1 games.
        RocText.text_of(List.concat([75, 50, (48 + m.cpu).to_u8_wrap(), m.a.input, m.b.input], m.tape))
    } else {
        encode_or_fallback(
            RocJson.Object([
                { key: "v", value: RocJson.Number("1") },
                { key: "circuit", value: RocJson.Number(m.circuit.to_str()) },
                { key: "rival", value: RocJson.Number(m.rival.to_str()) },
                { key: "cpu", value: RocJson.Number(m.cpu.to_str()) },
                { key: "paused", value: RocJson.Bool(m.paused) },
                { key: "show_help", value: RocJson.Bool(m.show_help) },
                { key: "ticks", value: RocJson.Number(m.ticks.to_str()) },
                { key: "best_score", value: RocJson.Number(m.best_score.to_str()) },
                { key: "cup_wins", value: RocJson.Number(m.cup_wins.to_str()) },
                { key: "drafts", value: RocJson.Number(m.drafts.to_str()) },
                { key: "apex_hits", value: RocJson.Number(m.apex_hits.to_str()) },
                { key: "shields_used", value: RocJson.Number(m.shields_used.to_str()) },
                { key: "hint_debt", value: RocJson.Number(m.hint_debt.to_str()) },
                { key: "attempts", value: RocJson.Number(m.attempts.to_str()) },
                { key: "forfeited", value: RocJson.Bool(m.forfeited) },
                { key: "notice", value: RocJson.String(sanitize_str(m.notice, max_notice_bytes)) },
                { key: "a", value: encode_kart(m.a) },
                { key: "b", value: encode_kart(m.b) },
                { key: "tape", value: RocJson.Array(List.map(m.tape, |b| RocJson.Number(b.to_u64().to_str()))) },
            ]),
            "",
        )
    }

with_input : Kart, U8 -> Kart
with_input = |car, code| { ..car, input: code }

decode_kart : RocJson, Str -> Kart
decode_kart = |doc, key|
    match RocJson.get(doc, key) {
        Err(_) => start
        Ok(obj) => {
            fuel = clamp_u64(safe_num_field(obj, "f", 0), 0, 3)
            skid = RocJson.get_bool_or(obj, "sk", Bool.False)
            raw_in = safe_num_field(obj, "in", 64)
            bounded_in = if raw_in == 64 or (raw_in >= 65 and raw_in <= 76) { raw_in } else { 64 }
            clamped_in = if bounded_in >= 71 and (fuel == 0 or skid) { bounded_in - 6 } else { bounded_in }
            {
                row: clamp_u64(safe_num_field(obj, "r", 0), 0, race_len),
                lane: clamp_u64(safe_num_field(obj, "l", 1), 0, 2),
                fuel: fuel,
                shield: clamp_u64(safe_num_field(obj, "sh", 0), 0, 1),
                skid: skid,
                input: clamped_in.to_u8_wrap(),
                drift: clamp_u64(safe_num_field(obj, "dr", 0), 0, 1),
                boosted: RocJson.get_bool_or(obj, "bo", Bool.False),
            }
        }
    }

decode_tape : RocJson -> List(U8)
decode_tape = |doc|
    match RocJson.get_array(doc, "tape") {
        Err(_) => []
        Ok(items) =>
            List.fold(items, [], |acc, item|
                if List.len(acc) >= max_tape_bytes {
                    acc
                } else {
                    n = safe_num_val(item, 0)
                    if n >= 65 and n <= 76 {
                        List.append(acc, n.to_u8_wrap())
                    } else {
                        acc
                    }
                })
    }

restore_json : Str -> Model
restore_json = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if safe_num_field(doc, "v", 0) != 1 {
                init(0)
            } else {
                raw_a = decode_kart(doc, "a")
                raw_b = decode_kart(doc, "b")
                # Keep parked/active state coupled across both karts.
                a = raw_a
                b =
                    if raw_a.input == 64 {
                        { ..raw_b, input: 64 }
                    } else if raw_b.input == 64 {
                        { ..raw_b, input: 65 }
                    } else {
                        raw_b
                    }
                cpu = clamp_u64(safe_num_field(doc, "cpu", 1), 0, 2)
                circuit = clamp_u64(safe_num_field(doc, "circuit", 1), 1, 3)
                rival = clamp_u64(safe_num_field(doc, "rival", 0), 0, 2)
                finished = a.row >= race_len or b.row >= race_len
                paused = if finished { Bool.False } else { RocJson.get_bool_or(doc, "paused", Bool.False) }
                {
                    a: a,
                    b: b,
                    tape: decode_tape(doc),
                    cpu: cpu,
                    circuit: circuit,
                    rival: rival,
                    paused: paused,
                    show_help: RocJson.get_bool_or(doc, "show_help", Bool.False),
                    ticks: clamp_u64(safe_num_field(doc, "ticks", 0), 0, max_counter),
                    best_score: clamp_u64(safe_num_field(doc, "best_score", 0), 0, max_counter),
                    cup_wins: clamp_u64(safe_num_field(doc, "cup_wins", 0), 0, max_counter),
                    drafts: clamp_u64(safe_num_field(doc, "drafts", 0), 0, max_counter),
                    apex_hits: clamp_u64(safe_num_field(doc, "apex_hits", 0), 0, max_counter),
                    shields_used: clamp_u64(safe_num_field(doc, "shields_used", 0), 0, max_counter),
                    notice: sanitize_str(RocJson.get_string_or(doc, "notice", ""), max_notice_bytes),
                    cues: [],
                    hint_debt: clamp_u64(safe_num_field(doc, "hint_debt", 0), 0, 9),
                    attempts: clamp_u64(safe_num_field(doc, "attempts", 0), 0, 9),
                    forfeited: RocJson.get_bool_or(doc, "forfeited", Bool.False) and a.input != 64 and !finished,
                    refused_caps: [],
                }
            }
    }

restore_body : Str -> Model
restore_body = |text|
    if Str.starts_with(text, "{") {
        restore_json(text)
    } else {
        bytes = Str.to_utf8(text)
        n = List.len(bytes)
        version = RocText.byte_at(bytes, 1)
        header = if version == 50 { 5 } else { 4 }
        b2 = RocText.byte_at(bytes, 2)
        if RocText.byte_at(bytes, 0) != 75 or !(version == 49 or version == 50) or (version == 50 and (b2 < 48 or b2 > 50)) or n < header or n > header + 288 or (n - header) % 2 != 0 {
            init(0)
        } else {
            cpu = if version == 50 { b2.to_u64() - 48 } else { 0 }
            a = RocText.byte_at(bytes, header - 2)
            b = RocText.byte_at(bytes, header - 1)
            tape = List.drop_first(bytes, header)
            indices = List.map_with_index(tape, |_z, i| i)
            start_model = { ..init(0), cpu: cpu }
            m = List.fold(indices, start_model, |prior, i|
                if i % 2 == 0 {
                    race(prior, RocText.byte_at(tape, i), RocText.byte_at(tape, i + 1))
                } else {
                    prior
                })
            candidate =
                if over(m) or (a == 64 and b == 64) {
                    m
                } else if valid(m.a, a) and valid(m.b, b) {
                    { ..m, a: with_input(m.a, a), b: with_input(m.b, b) }
                } else {
                    init(0)
                }
            # Strip transient notice/cues for canonical K1/K2 tape match check.
            canon = { ..candidate, notice: "", cues: [] }
            legacy_k1 = RocText.text_of(List.concat([75, 49, a, b], canon.tape))
            legacy_k2 = RocText.text_of(List.concat([75, 50, (48 + canon.cpu).to_u8_wrap(), canon.a.input, canon.b.input], canon.tape))
            if (version == 49 and legacy_k1 == text) or (version == 50 and legacy_k2 == text) {
                canon
            } else {
                init(0)
            }
        }
    }

## The last frame's audio cues ride along in the snapshot, so a world host
## that restores the snapshot publishes the same records (#32066). Older
## snapshots without them restore as before.
snapshot : Model -> Str
snapshot = |model| HistorySave.with_list(snapshot_body(model), "audio_cues", model.cues)

restore : Str -> Model
restore = |text| HistorySave.keep_list(text, "audio_cues", restore_body(text), |m| m.cues, |m, cues| { ..m, cues }, snapshot)


# --- safe helpers ------------------------------------------------------------

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |val, lo, hi| if val < lo { lo } else if val > hi { hi } else { val }

safe_num_val : RocJson, U64 -> U64
safe_num_val = |value, fallback|
    match RocJson.as_number(value) {
        Err(_) => fallback
        Ok(text) => RocText.digits_u64_or(text, 19, fallback)
    }

safe_num_field : RocJson, Str, U64 -> U64
safe_num_field = |value, key, fallback|
    match RocJson.get(value, key) {
        Ok(found) => safe_num_val(found, fallback)
        Err(_) => fallback
    }

add_cue : List(Str), Str -> List(Str)
add_cue = |cues, name|
    if List.contains(cues, name) or List.len(cues) >= max_cues_cap {
        cues
    } else {
        List.append(cues, name)
    }

sanitize_str : Str, U64 -> Str
sanitize_str = |text, max_bytes| {
    kept = List.fold(Str.to_utf8(text), [], |acc, b|
        if List.len(acc) >= max_bytes {
            acc
        } else if b >= 32 and b != 127 {
            List.append(acc, b)
        } else {
            acc
        })
    match Str.from_utf8(kept) {
        Ok(s) => s
        Err(_) =>
            # Drop trailing partial multi-byte UTF-8 if truncated.
            clean_utf8_prefix(kept, List.len(kept))
    }
}

clean_utf8_prefix : List(U8), U64 -> Str
clean_utf8_prefix = |bytes, n|
    if n == 0 {
        ""
    } else {
        match Str.from_utf8(List.sublist(bytes, { start: 0, len: n })) {
            Ok(s) => s
            Err(_) => clean_utf8_prefix(bytes, n - 1)
        }
    }

encode_or_fallback : RocJson, Str -> Str
encode_or_fallback = |value, fallback|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => fallback
    }

# --- tests (named-oracle expects) --------------------------------------------

run : List(Str) -> Model
run = |events| List.fold(events, init(0), |m, ev| update(m, 1, ev))

# Oracle 1: Classic symmetric input, drafting, boost, skid & recovery on Circuit 1.
expect run(["tick"]) == init(0)
expect run(["i", "a", "l", "tick"]).a == run(["i", "l", "a", "{\"cap\":\"time.tick\"}"]).a
expect run(["w", "tick", "tick"]).b.fuel == 1
expect run(["w", "d", "tick"]).a.fuel == 1
expect run(["w", "d", "tick", "x", "tick"]).a.row == 6
expect run(["w", "a", "tick", "tick"]).a.skid
expect run(["w", "a", "tick", "tick", "tick"]).a.row == 4
expect run(["w", "tick", "tick", "tick", "tick"]).a.skid
expect !run(["w", "tick", "tick", "tick", "s", "tick", "tick"]).a.skid

# Oracle 2: Classic Circuit 1 race finishes & draw compatibility (playthroughs.mjs).
finish : Model
finish = run(List.concat(["w"], List.repeat("tick", 60)))

expect over(finish) and winner(finish) == "B" and finish.a.row < 72 and score(finish, finish.b, "B") > score(finish, finish.a, "A")
expect winner(run(List.concat(["w", "j"], List.repeat("tick", 45)))) == "A"
expect winner(run(List.concat(["i"], List.repeat("tick", 45)))) == "A"
expect {
    both = run(List.concat(["i", "w"], List.repeat("tick", 45)))
    winner(both) == "draw" and both.a.row == 72 and both.b.row == 72
}
expect run(["i", "tick"]).cpu == 2 and run(["w", "tick"]).cpu == 1 and run(["w", "j", "tick"]).cpu == 0 and run(["i", "w", "tick"]).cpu == 0
expect update(finish, 1, "tick").a == finish.a and update(finish, 1, "tick").b == finish.b
# The host accepts whole milliseconds only. Verify the closing quote too.
expect Str.contains(wants(run(["w"])), "\"time.tick:300\"")
expect Str.contains(wants(run(["c", "w"])), "\"time.tick:270\"")
expect Str.contains(wants(run(["c", "c", "w"])), "\"time.tick:240\"")
expect Str.contains(wants(finish), "\"subscribe\":[]")
expect update(finish, 1, "reset").a == init(0).a and update(finish, 1, "reset").best_score == finish.best_score

# Oracle 3: Legacy K1/K2 snapshot round-trip and malformed rejection (incl. byte < 48 guard).
expect restore(snapshot(finish)).a == finish.a and restore(snapshot(finish)).b == finish.b
expect restore("K1AAXA") == init(0)
expect restore("K1AAA") == init(0)
expect restore("K1GA") == init(0)
expect restore("K1AAGA") == init(0)
expect restore("K2\u(01)AA") == init(0)
expect {
    pending = run(["i", "w", "l", "tick", "m", "j", "s"])
    r = restore(snapshot(pending))
    r.a == pending.a and r.b == pending.b and r.cpu == pending.cpu
}

# Oracle 4: Circuit selection (1 -> 2 -> 3 -> 1) and distinct track features (^ pads, o shields).
expect {
    c2 = run(["c"])
    c3 = run(["c", "c"])
    c1 = run(["c", "c", "c"])
    c2.circuit == 2 and c3.circuit == 3 and c1.circuit == 1
    and tile_on(2, 4, 0) == "^" and tile_on(2, 10, 1) == "o"
    and tile_on(3, 2, 1) == "^" and tile_on(3, 6, 1) == "o"
}

# Oracle 5: Shield lantern absorbs a hazard skid on Circuit 2 instead of stopping.
expect {
    k0 = { ..start, row: 2, lane: 1, shield: 1, input: 65 }
    s = step_on(2, k0, Bool.False)
    !s.kart.skid and s.blocked_skid and s.kart.shield == 0
}

# Oracle 6: Boost pad gives an extra forward step.
expect {
    m0 = { ..init(0), circuit: 2, a: { ..start, row: 3, lane: 0, input: 65 }, b: { ..start, row: 0, lane: 2, input: 65 } }
    m1 = race(m0, 65, 65)
    m1.a.row == 5
}

# Oracle 7: Distinct AI rival personalities behave differently (Drafter seeks lane, Bully boosts at fuel=1).
expect {
    car = { ..start, row: 1, lane: 1, fuel: 1, input: 68 }
    ahead_right = { ..start, row: 3, lane: 2, fuel: 0, input: 68 }
    bully_code = cpu_code_ai(1, 2, car, ahead_right)
    apex_code = cpu_code_ai(1, 0, car, ahead_right)
    bully_code >= 71 and apex_code < 71
}

# Oracle 8: Pause and Help freeze ticks AND empty wants() subscription.
expect {
    started = run(["w", "tick"])
    paused = update(started, 1, "p")
    after_p = update(paused, 1, "tick")
    helped = update(started, 1, "?")
    after_h = update(helped, 1, "tick")
    paused.paused and after_p.ticks == started.ticks
    and Str.contains(wants(paused), "\"subscribe\":[]")
    and helped.show_help and after_h.ticks == started.ticks
    and Str.contains(wants(helped), "\"subscribe\":[]")
}

# Oracle 9: Esc closes Help first, then toggles Pause; never leaks control chars.
expect {
    started = run(["w", "tick"])
    h = update(started, 1, "h")
    after_esc1 = update(h, 1, "Escape")
    after_esc2 = update(after_esc1, 1, "esc")
    after_esc3 = update(after_esc2, 1, "escape")
    h.show_help and !after_esc1.show_help and !after_esc1.paused
    and after_esc2.paused and !after_esc3.paused
}

# Oracle 10: Help overlay & HUD contain controls legend and goal summary.
expect {
    hv = view(update(init(0), 1, "?"))
    Str.contains(hv, "Controls:") and Str.contains(hv, "GOAL:") and Str.contains(hv, "Shield")
    and Str.contains(view(init(0)), "Buttons: [hint] [w] [i] [circuit] [rival] [help] [reset]")
}

# Oracle 11: Overflow-safe JSON restore clamps huge, negative, and malformed fields without trapping.
expect {
    evil = "{\"v\":1,\"circuit\":99999999999999999999,\"rival\":-5,\"cpu\":99,\"ticks\":99999999999999999999,\"best_score\":-1,\"a\":{\"r\":9999,\"l\":99,\"f\":99,\"sh\":99,\"in\":200},\"b\":{\"r\":-10,\"l\":0,\"f\":0,\"in\":10},\"notice\":\"hi\\u0007\\nworld\"}"
    r = restore(evil)
    r.circuit == 1 and r.rival == 0 and r.cpu == 2 and r.ticks == 0 and r.best_score == 0
    and r.a.row == 72 and r.a.lane == 2 and r.a.fuel == 3 and r.a.shield == 1
    and r.a.input == 64 and r.b.row == 0 and r.b.input == 64
    and !Str.contains(r.notice, "\n")
}

# Oracle 12: JSON v1 snapshot round-trips non-default circuit, rival, pause, and best score.
expect {
    m = update(run(["c", "v", "w", "tick", "tick"]), 1, "p")
    r = restore(snapshot(m))
    r.circuit == 2 and r.rival == 1 and r.paused and r.ticks == m.ticks and r.a == m.a and r.b == m.b
}

# Oracle 13: records() emits valid JSON with theme, mml, audio_cues, cues, and declarative scene.
expect {
    m = run(["c", "w", "d", "tick"])
    rec = records(m)
    match RocJson.decode(rec) {
        Ok(doc) =>
            RocJson.get_string_or(doc, "mml", "") != ""
            and match RocJson.get(doc, "music") {
                Ok(mus) => RocJson.get_string_or(mus, "theme", "") == "synthwave"
                Err(_) => Bool.False
            }
            and match RocJson.get(doc, "scene") {
                Ok(sc) =>
                    RocJson.get_string_or(sc, "theme", "") == "tide"
                    and safe_num_field(sc, "w", 0) == 11
                    and match RocJson.get_array(sc, "layers") {
                        Ok(layers) =>
                            match List.first(layers) {
                                Ok(layer0) => safe_num_field(layer0, "w", 0) == 11
                                Err(_) => Bool.False
                            }
                        Err(_) => Bool.False
                    }
                Err(_) => Bool.False
            }
            and match RocJson.get_array(doc, "cues") {
                Ok(_) => Bool.True
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
}

# Oracle 14: MML scales on final lap (tempo jumps to 176).
expect {
    early = music_mml(run(["w", "tick"]))
    late = music_mml({ ..run(["w", "tick"]), a: { ..start, row: 50, lane: 1, input: 68 } })
    Str.contains(early, "t134") and Str.contains(late, "t176")
}

# Oracle 15: cpu_code_ai always emits a valid() code (never boosts while skidding) across all circuits, rivals & fuels.
expect {
    circuits = [1, 2, 3]
    rivals = [0, 1, 2]
    fuels = [0, 1, 2, 3]
    all_valid = List.all(circuits, |c|
        List.all(rivals, |r|
            List.all(fuels, |f| {
                skidding = { ..start, row: 17, lane: 1, fuel: f, skid: Bool.True, input: 68 }
                other = { ..start, row: 20, lane: 1, fuel: 0, input: 68 }
                valid(skidding, cpu_code_ai(c, r, skidding, other))
            })))
    # Natural 36-race sweep: 3 circuits x 3 rivals x 4 strategies must all reach over(m) without soft-locking.
    strats = [0, 1, 2, 3]
    step_strat = |m, strat, t| {
        m1 =
            if strat == 0 {
                m
            } else if strat == 1 {
                update(m, 1, "s")
            } else if strat == 2 {
                update(m, 1, if t % 2 == 0 { "a" } else { "d" })
            } else {
                update(m, 1, if t % 2 == 0 { "d" } else { "a" })
            }
        update(m1, 1, "tick")
    }
    no_softlock = List.all(circuits, |c|
        List.all(rivals, |r|
            List.all(strats, |strat| {
                m0 = update({ ..init(0), circuit: c, rival: r }, 1, "w")
                m_end = List.fold(List.map_with_index(List.repeat("", 120), |_z, i| i), m0, |acc, t|
                    if over(acc) { acc } else { step_strat(acc, strat, t) })
                over(m_end)
            })))
    all_valid and no_softlock
}

# Oracle 16: steer() and restore_json() never underflow U8 when b.in == 64 alongside active a.in.
expect {
    s_low = steer({ ..start, input: 64 }, "j")
    s_zero = steer({ ..start, input: 0 }, "s")
    crafted = "{\"v\":1,\"circuit\":1,\"rival\":0,\"cpu\":1,\"a\":{\"r\":4,\"l\":1,\"f\":0,\"sh\":0,\"sk\":false,\"in\":68},\"b\":{\"r\":4,\"l\":1,\"f\":0,\"sh\":0,\"sk\":false,\"in\":64}}"
    r = restore(crafted)
    after_j = update(r, 1, "j")
    after_tick = update(after_j, 1, "tick")
    s_low.input >= 65 and s_zero.input >= 65 and r.b.input == 65 and after_tick.a.row > 4 and after_tick.b.row > 4
}

# Oracle 17: decode_kart() clears boost bit (71..76 -> 65..70) when fuel == 0 or skid == true so race never freezes.
expect {
    no_fuel = "{\"v\":1,\"circuit\":2,\"rival\":0,\"cpu\":1,\"a\":{\"r\":10,\"l\":1,\"f\":0,\"sh\":0,\"sk\":false,\"in\":74},\"b\":{\"r\":10,\"l\":1,\"f\":0,\"sh\":0,\"sk\":false,\"in\":68}}"
    skidding = "{\"v\":1,\"circuit\":2,\"rival\":0,\"cpu\":1,\"a\":{\"r\":10,\"l\":1,\"f\":2,\"sh\":0,\"sk\":true,\"in\":75},\"b\":{\"r\":10,\"l\":1,\"f\":0,\"sh\":0,\"sk\":false,\"in\":68}}"
    r_nf = restore(no_fuel)
    r_sk = restore(skidding)
    after_nf = update(r_nf, 1, "tick")
    r_nf.a.input == 68 and r_sk.a.input == 69 and after_nf.a.row > 10
}

# Oracle 18: Literal legacy K1 and K2 replays restore exact state even when best_score > 0.
expect {
    k2 = restore("K21DDDD")
    k1 = restore("K1DDDDDD")
    forged_k2 = restore("K21AA")
    k2.a.row == 2 and k2.b.row == 2 and k2.cpu == 1 and k2.a.input == 68 and k2.b.input == 68
    and k1.a.row == 4 and k1.b.row == 4 and k1.cpu == 0
    and forged_k2.a.row == 0 and forged_k2.b.row == 0 and forged_k2.a.input == 65 and forged_k2.b.input == 65
    and restore("K21AA${RocText.text_of(List.repeat(68, 90))}") == init(0)
}

# Oracle 19: Win/lose to completion carry GOAL/DANGER/SCORE/GRADE (loss F)
# and a verbatim over-state button row whose tokens all fire.
expect {
    won = run(List.concat(["w", "j"], List.repeat("tick", 45)))
    wv = view(won)
    winner(won) == "A" and grade_label(won) != "F"
    and Str.contains(wv, "GOAL: First kart to row 72")
    and Str.contains(wv, "DANGER: none (race over)")
    and Str.contains(wv, "SCORE: A ") and Str.contains(wv, "GRADE: ")
    and Str.contains(wv, "Buttons: [next] [circuit] [rival] [reset] [help]")
    and update(won, 1, "next").circuit == 2
    and update(won, 1, "circuit").circuit == 2
    and update(won, 1, "rival").rival == 1
    and winner(finish) == "B" and grade_label(finish) == "F"
    and Str.contains(view(finish), "GRADE: F")
}

# Oracle 20: Junk/inapplicable input is a loud ERROR with zero game-state
# change and no race advance; stray host ticks stay exact no-ops.
expect {
    started = run(["w", "tick", "tick"])
    junk = update(started, 1, "banana")
    paused = update(started, 1, "p")
    junk_paused = update(paused, 1, "w")
    junk.a == started.a and junk.b == started.b and junk.ticks == started.ticks
    and junk.cpu == started.cpu and junk.circuit == started.circuit
    and junk.hint_debt == started.hint_debt and junk.attempts == started.attempts
    and Str.starts_with(junk.notice, "ERROR") and Str.contains(view(junk), "ERROR:")
    and Str.starts_with(update(init(0), 1, "a").notice, "ERROR")
    and update(init(0), 1, "a").a == init(0).a
    and Str.starts_with(update(finish, 1, "w").notice, "ERROR")
    and update(finish, 1, "w").a == finish.a and update(finish, 1, "w").b == finish.b
    and Str.starts_with(update(started, 1, "next").notice, "ERROR")
    and Str.starts_with(update(run(["w"]), 1, "x").notice, "ERROR")
    and update(run(["w"]), 1, "x").a.input == 68
    and Str.starts_with(junk_paused.notice, "ERROR") and junk_paused.paused
    and junk_paused.ticks == started.ticks and junk_paused.a == started.a
    and update(paused, 1, "tick") == paused
    and Str.starts_with(update(init(0), 1, "quit").notice, "ERROR")
    and !update(init(0), 1, "quit").forfeited
    and Str.starts_with(update(finish, 1, "hint").notice, "ERROR")
    and update(finish, 1, "hint").hint_debt == finish.hint_debt
}

# Oracle 21: Verbatim state-aware buttons in idle/racing/paused/help states;
# boost buttons appear only when that kart can actually boost.
expect {
    started = run(["w"])
    paused = update(run(["w", "tick"]), 1, "p")
    Str.contains(view(started), "Buttons: [w] [a] [s] [d] [i] [j] [k] [l] [hint] [pause] [help] [quit] [reset]")
    and Str.contains(view(paused), "Buttons: [resume] [pause] [help] [quit] [reset]")
    and Str.contains(view(update(started, 1, "help")), "Buttons: [help] [esc] [quit] [reset]")
    and Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER: none (on the grid)")
    and Str.contains(view(init(0)), "SCORE: A 0 B 0") and Str.contains(view(init(0)), "GRADE: projected -")
}

# Oracle 22: Priced hint debt (cap 9) docks score and survives reset, quit,
# next and restore; quit forfeits at grade F and eases attempts on reset.
expect {
    hinted = run(["hint", "hint"])
    capped = run(List.repeat("hint", 10))
    live = run(["w", "tick"])
    live_hinted = update(live, 1, "hint")
    quit = run(["w", "hint", "quit"])
    restored_quit = restore(snapshot(quit))
    hinted.hint_debt == 2 and update(hinted, 1, "reset").hint_debt == 2
    and restore(snapshot(hinted)).hint_debt == 2
    and capped.hint_debt == 9 and Str.starts_with(capped.notice, "ERROR")
    and score(live, live.a, "A") == score(live_hinted, live_hinted.a, "A") + 10
    and quit.forfeited and winner(quit) == "B" and grade_label(quit) == "F"
    and quit.hint_debt == 1 and update(quit, 1, "reset").hint_debt == 1
    and update(quit, 1, "reset").attempts == 0
    and update(quit, 1, "next").hint_debt == 1
    and restored_quit.forfeited and restored_quit.hint_debt == 1
    and winner(restored_quit) == "B" and grade_label(restored_quit) == "F"
}

# Oracle 23: Replay attempts penalise mid-race/win resets but not next-circuit
# progression, and a loss eases them back to zero (never escalates).
expect {
    won = run(List.concat(["w", "j"], List.repeat("tick", 45)))
    run(["w", "tick", "reset"]).attempts == 1
    and update(won, 1, "reset").attempts == 1
    and update(won, 1, "next").attempts == 0
    and update(won, 1, "next").circuit == 2
    and update(finish, 1, "reset").attempts == 0
    and update(finish, 1, "next").attempts == 0
    and restore(snapshot(run(["w", "tick", "reset"]))).attempts == 1
}

# Oracle 24: Legacy K1/K2 and pre-debt JSON snapshots restore with zero
# debt/attempts; fresh compact snapshot is byte-identical; forged new
# fields are bounds-clamped before any arithmetic.
expect {
    legacy = restore("K21DDDD")
    old_json = restore("{\"v\":1,\"circuit\":1,\"rival\":0,\"cpu\":1,\"a\":{\"r\":4,\"l\":1,\"f\":0,\"sh\":0,\"sk\":false,\"in\":68},\"b\":{\"r\":4,\"l\":1,\"f\":0,\"sh\":0,\"sk\":false,\"in\":64}}")
    forged = restore("{\"v\":1,\"hint_debt\":9999999999999999999,\"attempts\":9999999999999999999,\"forfeited\":true,\"a\":{\"in\":64},\"b\":{\"in\":64}}")
    legacy.hint_debt == 0 and legacy.attempts == 0 and !legacy.forfeited
    and old_json.hint_debt == 0 and old_json.attempts == 0 and !old_json.forfeited
    and snapshot_body(init(0)) == "K21@@"
    and forged.hint_debt == 9 and forged.attempts == 9 and !forged.forfeited
}

# Oracle (R4.10, R4.16, R4.18): OptionalCap runtime refusal suppresses time.tick in wants,
# dynamic Cohort reflects selected circuit, and Pole-Position off-track/oversteer/drafting physics work.
expect {
    live = update(init(0), 1, "w")
    refused = update(live, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:300\",\"ok\":false,\"error\":\"cap_denied\"}")
    c1 = { ..init(0), circuit: 1 }
    c2 = { ..init(0), circuit: 2 }
    c3 = { ..init(0), circuit: 3 }
    # Off-track penalty + oversteer/skid: steering left from lane 0 in fast gear (code 69 = fast + left)
    # scrubs speed from 2 rows to 1 row and induces skid.
    edge_car = { ..start, row: 1, lane: 0 }
    off = move_on(1, edge_car, { ..start, row: 10, lane: 2 }, 69)
    on_track = move_on(1, { ..start, row: 1, lane: 1 }, { ..start, row: 10, lane: 2 }, 68)
    # Clean drafting on Circuit 2 charges fuel and gives slipstream speed pull.
    drafter = { ..start, row: 1, lane: 2, fuel: 0 }
    leader = { ..start, row: 3, lane: 2 }
    drafted_move = move_on(2, drafter, leader, 68)
    solo_move = move_on(2, drafter, { ..start, row: 20, lane: 0 }, 68)
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and Str.contains(records(c1), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(c2), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(c3), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(c3), "\"score_multiplier_pct\":150")
        and off.kart.row == 2
        and on_track.kart.row == 3
        and off.kart.skid
        and off.hit_skid
        and drafted_move.drafted
        and drafted_move.kart.fuel > solo_move.kart.fuel
        and drafted_move.kart.row > solo_move.kart.row
}
