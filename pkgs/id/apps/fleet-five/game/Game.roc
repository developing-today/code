# Fleet Five — Assemble a ship (6), captain (5) and crew (4) across escalating
# harbor charters. Any two remaining dice score their sum as cargo.
# Features three charter modes (Harbor, Channel, Tempest), deterministic rival
# convoy AI, Helm Tack (+1 die nudge), Sonar Scout (peek next 5 draws),
# Auto-Lock, Undo, paid Intel Hints, Wind conditions, Streak/Efficiency/Rating
# scoring, Ship Status Panel, and backward-compatible F1/F2 save snapshots.
import lib.RocText
import kit.Tape


VoyageLog : {
    num : U64,
    hand : Str,
    points : U64,
    rolls : U64,
    wind : Str,
    bonus : U64,
}

RivalSummary : {
    total : U64,
    ships : U64,
    scores : List(U64),
}

ModeConfig : {
    id : U64,
    slug : Str,
    label : Str,
    voyages : U64,
    quota : U64,
    tacks : U64,
    scouts : U64,
    hints : U64,
    rival_name : Str,
}

Model : {
    seed : U64,
    mode : U64,
    rng : U64,
    dice : List(U64),
    pos : U64,
    held : U64,
    rolls : U64,
    total_rolls : U64,
    voyages : U64,
    ships : U64,
    score : U64,
    bonus : U64,
    streak : U64,
    best_streak : U64,
    high_cargo : U64,
    tacks : U64,
    scouts : U64,
    hints : U64,
    intel : Str,
    panel : Str,
    phase : Str,
    last : Str,
    path : Str,
    history : List(VoyageLog),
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

# ---- RNG & basic helpers ---------------------------------------------------

# A full-period LCG over 6000 states. Each face occupies 1000 consecutive
# states. Held dice never consume a draw.
advance : U64 -> U64
advance = |rng| (61 * rng + 1723) % 6000

face : U64 -> U64
face = |rng| 1 + rng / 1000

slots : List(U64)
slots = [0, 1, 2, 3, 4]

bit : U64 -> U64
bit = |i|
    if i == 0 { 1 }
    else if i == 1 { 2 }
    else if i == 2 { 4 }
    else if i == 3 { 8 }
    else { 16 }

held : U64, U64 -> Bool
held = |mask, i| (mask / bit(i)) % 2 == 1

count_held : U64 -> U64
count_held = |mask| List.fold(slots, 0, |acc, i| if held(mask, i) { acc + 1 } else { acc })

die_at : List(U64), U64 -> U64
die_at = |dice, i|
    match List.get(dice, i) {
        Ok(v) => v
        Err(_) => 0
    }

hand_str : List(U64) -> Str
hand_str = |dice| List.fold(dice, "", |s, n| "${s}${n.to_str()}")

sub_floor : U64, U64 -> U64
sub_floor = |a, b| if a >= b { a - b } else { 0 }

# ---- Mode, ship, wind & rank definitions -----------------------------------

mode_config : U64 -> ModeConfig
mode_config = |mode|
    if mode == 1 {
        { id: 1, slug: "channel", label: "CHANNEL", voyages: 4, quota: 22, tacks: 2, scouts: 2, hints: 2, rival_name: "Gale Brig" }
    } else if mode == 2 {
        { id: 2, slug: "tempest", label: "TEMPEST", voyages: 5, quota: 30, tacks: 3, scouts: 2, hints: 3, rival_name: "Iron Frigate" }
    } else {
        { id: 0, slug: "harbor", label: "HARBOR", voyages: 3, quota: 14, tacks: 2, scouts: 2, hints: 2, rival_name: "Harbor Sloop" }
    }

ship_name : U64 -> Str
ship_name = |idx|
    if idx == 0 { "Petrel" }
    else if idx == 1 { "Tern" }
    else if idx == 2 { "Osprey" }
    else if idx == 3 { "Albatross" }
    else { "Leviathan" }

voyage_wind : U64, U64, U64 -> Str
voyage_wind = |seed, mode, voyage_idx|
    if mode == 0 {
        "Calm"
    } else {
        pick = (seed + voyage_idx * 17 + mode * 11) % 5
        if pick == 0 { "Calm" }
        else if pick == 1 { "Tailwind" }
        else if pick == 2 { "Headwind" }
        else if pick == 3 { "Fogbank" }
        else { "Kingtide" }
    }

rank_name : U64 -> Str
rank_name = |rating|
    if rating >= 45 { "Admiral" }
    else if rating >= 35 { "Commodore" }
    else if rating >= 26 { "Captain" }
    else if rating >= 18 { "Bosun" }
    else if rating >= 10 { "Mate" }
    else { "Deckhand" }

efficiency_x10 : Model -> U64
efficiency_x10 = |m|
    if m.total_rolls == 0 { 0 } else { (m.score * 10) / m.total_rolls }

fmt_x10 : U64 -> Str
fmt_x10 = |v| "${(v / 10).to_str()}.${(v % 10).to_str()}"

rating_of : Model -> U64
rating_of = |m| m.score + m.bonus

# ---- Core dice & scoring logic ---------------------------------------------

aboard_dice : List(U64), U64 -> Bool
aboard_dice = |dice, target| List.any(dice, |n| n == target)

aboard : Model, U64 -> Bool
aboard = |m, die| aboard_dice(m.dice, die)

cargo_of : List(U64) -> U64
cargo_of = |dice|
    if aboard_dice(dice, 6) and aboard_dice(dice, 5) and aboard_dice(dice, 4) {
        total = List.fold(dice, 0, |sum, n| sum + n)
        sub_floor(total, 15)
    } else {
        0
    }

cargo : Model -> U64
cargo = |m| cargo_of(m.dice)

# Roll left to right. Only free slots advance the dice stream.
roll : Model -> Model
roll = |m| {
    rolled = List.fold(slots, m, |acc, i| {
        if held(acc.held, i) {
            acc
        } else {
            rng = advance(acc.rng)
            match List.set(acc.dice, i, face(rng)) {
                Ok(dice) => { ..acc, dice: dice, rng: rng }
                Err(_) => acc
            }
        }
    })
    { ..rolled, rolls: m.rolls + 1, total_rolls: m.total_rolls + 1 }
}

init_mode : U64, U64 -> Model
init_mode = |seed, mode| {
    cfg = mode_config(mode)
    clean_seed = seed % 6000
    roll({
        seed: clean_seed,
        mode: cfg.id,
        rng: clean_seed,
        dice: [0, 0, 0, 0, 0],
        pos: 0,
        held: 0,
        rolls: 0,
        total_rolls: 0,
        voyages: 0,
        ships: 0,
        score: 0,
        bonus: 0,
        streak: 0,
        best_streak: 0,
        high_cargo: 0,
        tacks: cfg.tacks,
        scouts: cfg.scouts,
        hints: cfg.hints,
        intel: "",
        panel: "board",
        phase: "in_progress",
        last: "Three rolls per voyage. Charter: ${cfg.label}.",
        path: "",
        history: [],
    })
}

init : U64 -> Model
init = |seed| init_mode(seed, 0)

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

# ---- Tactical helpers: Auto-lock, Scout peek, Hint -------------------------

pick_role_slot : List(U64), U64, U64 -> U64
pick_role_slot = |dice, used_mask, target| {
    # Prefer an already-used slot? No, pick the first unused slot matching target.
    List.fold(slots, used_mask, |mask, i| {
        if mask != used_mask {
            mask
        } else if !held(mask, i) and die_at(dice, i) == target {
            mask + bit(i)
        } else {
            mask
        }
    })
}

auto_lock_mask : List(U64) -> U64
auto_lock_mask = |dice| {
    m1 = pick_role_slot(dice, 0, 6)
    m2 = pick_role_slot(dice, m1, 5)
    m3 = pick_role_slot(dice, m2, 4)
    if aboard_dice(dice, 6) and aboard_dice(dice, 5) and aboard_dice(dice, 4) {
        # All roles secured: hold any remaining 5s or 6s as high cargo.
        List.fold(slots, m3, |mask, i| {
            d = die_at(dice, i)
            if !held(mask, i) and (d == 5 or d == 6) {
                mask + bit(i)
            } else {
                mask
            }
        })
    } else {
        m3
    }
}

peek_faces : U64, U64 -> List(U64)
peek_faces = |rng, count|
    peek_step([], rng, count)

peek_step : List(U64), U64, U64 -> List(U64)
peek_step = |acc, rng, rem|
    if rem == 0 {
        acc
    } else {
        next_rng = advance(rng)
        peek_step(List.append(acc, face(next_rng)), next_rng, rem - 1)
    }

sonar_text : U64 -> Str
sonar_text = |rng| {
    faces = peek_faces(rng, 5)
    joined = List.fold(faces, "", |s, d| if s == "" { d.to_str() } else { "${s} ${d.to_str()}" })
    "Sonar next 5: ${joined}"
}

missing_roles_text : List(U64) -> Str
missing_roles_text = |dice| {
    parts = List.fold([6, 5, 4], "", |acc, r| {
        if aboard_dice(dice, r) {
            acc
        } else {
            label = if r == 6 { "Ship(6)" } else if r == 5 { "Capt(5)" } else { "Crew(4)" }
            if acc == "" { label } else { "${acc} ${label}" }
        }
    })
    if parts == "" { "none" } else { parts }
}

find_tack_tip : Model -> Str
find_tack_tip = |m|
    if m.tacks == 0 {
        ""
    } else {
        List.fold(slots, "", |tip, i| {
            if tip != "" {
                tip
            } else {
                d = die_at(m.dice, i)
                need =
                    if d == 5 and !aboard(m, 6) { "Ship(6)" }
                    else if d == 4 and !aboard(m, 5) { "Capt(5)" }
                    else if d == 3 and !aboard(m, 4) { "Crew(4)" }
                    else { "" }
                if need != "" {
                    "Tack D${(i + 1).to_str()} (${d.to_str()}->${(d + 1).to_str()}) for ${need}"
                } else {
                    ""
                }
            }
        })
    }

compute_hint : Model -> Str
compute_hint = |m| {
    pts = cargo(m)
    if m.phase != "in_progress" {
        "Finished (${m.phase}). Press next (new seed) or reset (replay)."
    } else if pts > 0 {
        if m.rolls == 2 and pts >= 7 {
            "Bank ${pts.to_str()} now (strong cargo, avoids risk on roll 3)."
        } else if m.rolls == 1 and pts >= 9 {
            "Bank ${pts.to_str()} now for +2 early bonus and locked ship."
        } else if m.held == 31 {
            "All dice held. Press B to bank ${pts.to_str()} or X to reroll."
        } else {
            "Ship complete (${pts.to_str()}). Press R to lock 6/5/4 + high cargo."
        }
    } else {
        tack_tip = find_tack_tip(m)
        if tack_tip != "" {
            "${tack_tip}!"
        } else {
            missing = missing_roles_text(m.dice)
            if m.scouts > 0 and m.intel == "" {
                "Need ${missing}. Press R to lock, or S for sonar peek."
            } else {
                "Need ${missing}. Press R to lock found roles, then Z to roll."
            }
        }
    }
}

# ---- Rival Convoy AI -------------------------------------------------------

rival_ai_mask : List(U64), U64 -> U64
rival_ai_mask = |dice, difficulty| {
    m1 = pick_role_slot(dice, 0, 6)
    m2 = pick_role_slot(dice, m1, 5)
    m3 = pick_role_slot(dice, m2, 4)
    if difficulty == 0 or !(aboard_dice(dice, 6) and aboard_dice(dice, 5) and aboard_dice(dice, 4)) {
        m3
    } else {
        min_keep = if difficulty == 2 { 4 } else { 5 }
        List.fold(slots, m3, |mask, i| {
            d = die_at(dice, i)
            if !held(mask, i) and d >= min_keep { mask + bit(i) } else { mask }
        })
    }
}

rival_roll_once : List(U64), U64, U64 -> { dice : List(U64), rng : U64 }
rival_roll_once = |dice, rng, mask|
    List.fold(slots, { dice: dice, rng: rng }, |acc, i| {
        if held(mask, i) {
            acc
        } else {
            nr = advance(acc.rng)
            match List.set(acc.dice, i, face(nr)) {
                Ok(nd) => { dice: nd, rng: nr }
                Err(_) => acc
            }
        }
    })

rival_voyage_step : List(U64), U64, U64, U64 -> { points : U64, rng : U64 }
rival_voyage_step = |dice, rng, roll_num, difficulty| {
    pts = cargo_of(dice)
    bank_now =
        if roll_num >= 3 { Bool.True }
        else if difficulty == 0 { pts >= 11 }
        else if difficulty == 1 { pts >= 8 }
        else { pts >= 7 or (roll_num == 2 and pts >= 5) }
    if bank_now {
        { points: pts, rng: rng }
    } else {
        mask = rival_ai_mask(dice, difficulty)
        if mask == 31 {
            { points: pts, rng: rng }
        } else {
            next = rival_roll_once(dice, rng, mask)
            rival_voyage_step(next.dice, next.rng, roll_num + 1, difficulty)
        }
    }
}

rival_simulate_loop : U64, U64, U64, U64, U64, List(U64) -> RivalSummary
rival_simulate_loop = |rng, rem, difficulty, total, ships, scores|
    if rem == 0 {
        { total: total, ships: ships, scores: scores }
    } else {
        first = rival_roll_once([0, 0, 0, 0, 0], rng, 0)
        res = rival_voyage_step(first.dice, first.rng, 1, difficulty)
        next_ships = if res.points > 0 { ships + 1 } else { ships }
        rival_simulate_loop(res.rng, rem - 1, difficulty, total + res.points, next_ships, List.append(scores, res.points))
    }

simulate_rival : U64, U64, U64 -> RivalSummary
simulate_rival = |seed, mode, count| {
    rival_seed = (seed + 3137 + mode * 733) % 6000
    rival_simulate_loop(rival_seed, count, mode, 0, 0, [])
}

# ---- Voyage settlement -----------------------------------------------------

voyage_bonus : U64, U64, U64, Str -> U64
voyage_bonus = |points, rolls, new_streak, wind|
    if points == 0 {
        0
    } else {
        early = if rolls == 1 { 2 } else if rolls == 2 { 1 } else { 0 }
        streak_b = if new_streak >= 2 { new_streak - 1 } else { 0 }
        cargo_b = if points >= 12 { 4 } else if points >= 9 { 2 } else { 0 }
        wind_b =
            if wind == "Tailwind" { 1 }
            else if wind == "Headwind" and rolls <= 2 { 2 }
            else if wind == "Kingtide" and points >= 8 { 2 }
            else { 0 }
        early + streak_b + cargo_b + wind_b
    }

land : Model -> Model
land = |m| {
    cfg = mode_config(m.mode)
    points = cargo(m)
    score = m.score + points
    voyages = m.voyages + 1
    ships = if points > 0 { m.ships + 1 } else { m.ships }
    new_streak = if points > 0 { m.streak + 1 } else { 0 }
    new_best_streak = if new_streak > m.best_streak { new_streak } else { m.best_streak }
    new_high = if points > m.high_cargo { points } else { m.high_cargo }
    wind = voyage_wind(m.seed, m.mode, m.voyages)
    vb = voyage_bonus(points, m.rolls, new_streak, wind)
    end_bonus =
        if voyages < cfg.voyages {
            0
        } else {
            perfect_b = if ships == cfg.voyages { 3 } else { 0 }
            rival = simulate_rival(m.seed, m.mode, cfg.voyages)
            rival_b = if score > rival.total { 3 } else { 0 }
            perfect_b + rival_b
        }
    total_bonus = m.bonus + vb + end_bonus
    phase =
        if voyages < cfg.voyages { "in_progress" }
        else if score >= cfg.quota { "delivered" }
        else { "short" }
    hand = hand_str(m.dice)
    entry = { num: voyages, hand: hand, points: points, rolls: m.rolls, wind: wind, bonus: vb }
    bonus_note = if vb > 0 { " (+${vb.to_str()} bonus)" } else { "" }
    landed = {
        ..m,
        voyages: voyages,
        score: score,
        ships: ships,
        bonus: total_bonus,
        streak: new_streak,
        best_streak: new_best_streak,
        high_cargo: new_high,
        phase: phase,
        held: 0,
        pos: 0,
        intel: "",
        panel: "board",
        last: "Voyage ${voyages.to_str()}  ${hand}  Cargo +${points.to_str()}${bonus_note}",
        history: List.append(m.history, entry),
    }
    if voyages >= cfg.voyages { landed } else { roll({ ..landed, rolls: 0 }) }
}

# ---- Path replay & undo ----------------------------------------------------

apply_action_code : Model, U64 -> Model
apply_action_code = |m, code|
    if code == 200 {
        if m.phase == "in_progress" and cargo(m) > 0 {
            land({ ..m, path: "${m.path}200" })
        } else {
            m
        }
    } else if code >= 100 and code <= 131 {
        mask = code - 100
        if m.phase == "in_progress" and mask < 31 {
            rolled = roll({ ..m, held: mask, intel: "", panel: "board", path: "${m.path}${code.to_str()}" })
            if rolled.rolls == 3 { land(rolled) } else { rolled }
        } else {
            m
        }
    } else if code >= 300 and code <= 304 {
        slot = code - 300
        cur = die_at(m.dice, slot)
        if m.phase == "in_progress" and m.tacks > 0 and cur >= 1 and cur < 6 {
            match List.set(m.dice, slot, cur + 1) {
                Ok(next_dice) => {
                    ..m,
                    dice: next_dice,
                    tacks: m.tacks - 1,
                    panel: "board",
                    last: "Tack D${(slot + 1).to_str()}: ${cur.to_str()} -> ${(cur + 1).to_str()}",
                    path: "${m.path}${code.to_str()}",
                }
                Err(_) => m
            }
        } else {
            m
        }
    } else if code == 400 {
        if m.phase == "in_progress" and m.scouts > 0 {
            {
                ..m,
                scouts: m.scouts - 1,
                intel: sonar_text(m.rng),
                panel: "board",
                last: "Sonar peek active (0 draws used).",
                path: "${m.path}400",
            }
        } else {
            m
        }
    } else if code == 500 {
        # Paid hint: encoded in the path so snapshot/restore cannot refund it.
        if m.phase == "in_progress" and m.hints > 0 {
            {
                ..m,
                hints: m.hints - 1,
                panel: "hint",
                last: "Hint paid (${(m.hints - 1).to_str()} left). Press hint again to close.",
                path: "${m.path}500",
            }
        } else {
            m
        }
    } else {
        m
    }

notice : Model, Str -> Model
notice = |m, msg| { ..m, panel: "board", last: msg }

undo_last : Model -> Model
undo_last = |m| {
    bytes = Str.to_utf8(m.path)
    n = List.len(bytes)
    if n < 3 or n % 3 != 0 {
        notice(m, "Notice: nothing to undo yet.")
    } else {
        last_code = number(bytes, n - 3, 3)
        if last_code == 400 {
            # The sonar peek was seen; undo must not refund the scout token.
            notice(m, "Notice: undo cannot refund a scout peek already seen.")
        } else if last_code == 500 {
            notice(m, "Notice: undo cannot refund a paid hint already read.")
        } else {
            prev_bytes = List.sublist(bytes, { start: 0, len: n - 3 })
            replay_codes(init_mode(m.seed, m.mode), prev_bytes, 0, n - 3)
        }
    }
}

# ---- State transition ------------------------------------------------------

toggle_panel : Model, Str -> Model
toggle_panel = |m, target|
    { ..m, panel: if m.panel == target { "board" } else { target } }

# Aliases normalize to canonical keys before dispatch, so path encoding,
# F1/F2 snapshots, restore, and replay are unchanged by alias use.
lower_str : Str -> Str
lower_str = |text|
    RocText.text_of(List.fold(Str.to_utf8(text), [], |acc, b| List.append(acc, if b >= 65 and b <= 90 { b + 32 } else { b })))

# Every capitalisation canonicalises here, before dispatch and before any
# path/tape recording, so aliases never change snapshots or replay.
normalize_key : Str -> Str
normalize_key = |raw_key| {
    key = lower_str(raw_key)
    if key == "left" or key == "<" or key == "arrowleft" { "a" }
    else if key == "right" or key == ">" or key == "arrowright" { "d" }
    else if key == "hold" or key == "release" { "x" }
    else if key == "roll" or key == "reroll" { "z" }
    else if key == "bank" { "b" }
    else if key == "help" { "h" }
    else if key == "legend" { "l" }
    else if key == "hint" { "i" }
    else if key == "undo" { "u" }
    else if key == "lock" { "r" }
    else if key == "clear" { "c" }
    else if key == "tack" { "t" }
    else if key == "scout" { "s" }
    else if key == "mode" { "m" }
    else { key }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize_key(raw_key)
    if key == "reset" { init_mode(m.seed, m.mode) }
    else if key == "new" or key == "next" { init_mode((m.seed + 1) % 6000, m.mode) }
    else if key == "m" { init_mode(m.seed, (m.mode + 1) % 3) }
    else if key == "mode:harbor" or key == "harbor" { init_mode(m.seed, 0) }
    else if key == "mode:channel" or key == "channel" { init_mode(m.seed, 1) }
    else if key == "mode:tempest" or key == "tempest" { init_mode(m.seed, 2) }
    else if key == "h" { toggle_panel(m, "help") }
    else if key == "l" { toggle_panel(m, "legend") }
    else if key == "i" {
        if m.panel == "hint" { { ..m, panel: "board" } }
        else if m.phase != "in_progress" { toggle_panel(m, "hint") }
        else if m.hints == 0 { notice(m, "Notice: no paid hints left this run.") }
        else { apply_action_code(m, 500) }
    }
    else if m.phase != "in_progress" {
        notice(m, "Notice: run finished (${m.phase}) - press next, reset, or mode.")
    }
    else if key == "u" { undo_last(m) }
    else if key == "a" { { ..m, pos: (m.pos + 4) % 5, panel: "board" } }
    else if key == "d" { { ..m, pos: (m.pos + 1) % 5, panel: "board" } }
    else if key == "x" or key == " " {
        flag = bit(m.pos)
        mask = if held(m.held, m.pos) { m.held - flag } else { m.held + flag }
        { ..m, held: mask, panel: "board" }
    }
    else if key == "r" {
        mask = auto_lock_mask(m.dice)
        if mask == m.held { notice(m, "Notice: auto-lock already holds the best roles.") }
        else { { ..m, held: mask, panel: "board" } }
    }
    else if key == "c" {
        if m.held == 0 { notice(m, "Notice: no dice are held to clear.") }
        else { { ..m, held: 0, panel: "board" } }
    }
    else if key == "t" {
        if m.tacks == 0 { notice(m, "Notice: no Helm Tacks left this run.") }
        else if die_at(m.dice, m.pos) >= 6 { notice(m, "Notice: cannot tack a 6 any higher.") }
        else { apply_action_code(m, 300 + m.pos) }
    }
    else if key == "s" {
        if m.scouts == 0 { notice(m, "Notice: no Sonar Scouts left this run.") }
        else { apply_action_code(m, 400) }
    }
    else if key == "b" {
        if cargo(m) > 0 { apply_action_code(m, 200) }
        else { notice(m, "Notice: cannot bank yet - missing ${missing_roles_text(m.dice)}.") }
    }
    else if key == "z" {
        if m.held < 31 { apply_action_code(m, 100 + m.held) }
        else { notice(m, "Notice: all dice held - release one or bank.") }
    }
    else {
        bytes = Str.to_utf8(key)
        safe = List.len(bytes) >= 1 and List.len(bytes) <= 12 and !List.any(bytes, |b| b < 32 or b > 126)
        if safe { notice(m, "Notice: unknown command '${key}' - press help.") }
        else { notice(m, "Notice: unknown command - press help.") }
    }
}

# ---- Escape-free ASCII UI (<= 78 cols) -------------------------------------

repeat_step : Str, U64, Str -> Str
repeat_step = |acc, rem, unit|
    if rem == 0 {
        acc
    } else {
        next_acc = if rem % 2 == 1 { "${acc}${unit}" } else { acc }
        repeat_step(next_acc, rem / 2, "${unit}${unit}")
    }

repeat_str : Str, U64 -> Str
repeat_str = |ch, n| repeat_step("", n, ch)

str_len : Str -> U64
str_len = |s| List.len(Str.to_utf8(s))

clip_str : Str, U64 -> Str
clip_str = |s, max_len| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= max_len {
        s
    } else {
        RocText.text_of(List.sublist(bytes, { start: 0, len: max_len }))
    }
}

pad_right : Str, U64 -> Str
pad_right = |s, width| {
    clipped = clip_str(s, width)
    gap = sub_floor(width, str_len(clipped))
    "${clipped}${repeat_str(" ", gap)}"
}

box_border : Str
box_border = "+${repeat_str("-", 76)}+"

box_line : Str -> Str
box_line = |content| "| ${pad_right(content, 74)} |"

fleet_row : Model, U64 -> Str
fleet_row = |m, idx| {
    cfg = mode_config(m.mode)
    if idx >= cfg.voyages {
        ""
    } else {
        name = pad_right(ship_name(idx), 9)
        match List.get(m.history, idx) {
            Ok(log) => {
                mark = if log.points > 0 { "+" } else { "-" }
                "[${mark}]${(idx + 1).to_str()} ${name} ${pad_right(log.points.to_str(), 2)}"
            }
            Err(_) => {
                mark = if m.phase == "in_progress" and m.voyages == idx { ">" } else { " " }
                "[${mark}]${(idx + 1).to_str()} ${name} -"
            }
        }
    }
}

dice_row_box : Model -> Str
dice_row_box = |m|
    List.fold(slots, "", |s, i| {
        d = die_at(m.dice, i)
        cell = if m.pos == i { "[|${d.to_str()}|]" } else { " |${d.to_str()}| " }
        if s == "" { cell } else { "${s}  ${cell}" }
    })

flags_row : Model -> Str
flags_row = |m|
    List.fold(slots, "", |s, i| {
        cell = if held(m.held, i) { "HOLD " } else { "  .  " }
        if s == "" { cell } else { "${s}  ${cell}" }
    })

cursor_row : Model -> Str
cursor_row = |m|
    List.fold(slots, "", |s, i| {
        cell = if m.pos == i { "  ^  " } else { "     " }
        if s == "" { cell } else { "${s}  ${cell}" }
    })

join_lines : List(Str) -> Str
join_lines = |lines|
    List.fold(lines, "", |acc, line| if acc == "" { line } else { "${acc}\n${line}" })

buttons_row_1 : Str
buttons_row_1 = "Buttons: [left] [right] [hold] [roll] [bank] [hint] [next] [reset]"

buttons_row_2 : Str
buttons_row_2 = "Buttons: [tack] [scout] [lock] [clear] [undo] [help] [legend] [mode]"

view_help : Model -> Str
view_help = |m| {
    cfg = mode_config(m.mode)
    join_lines([
        box_border,
        box_line("FLEET FIVE - HELP   [${cfg.label}]   (press H to return)"),
        box_border,
        box_line("Objective: Land a Ship(6), Captain(5) and Crew(4) on each voyage."),
        box_line("The other two dice score their sum as cargo (duplicates count!)."),
        box_line("Reach the charter quota before your final voyage ends."),
        box_border,
        box_line("A/D or </> (left/right) : Move cursor across the 5 dice"),
        box_line("X / Space (hold/release) : Hold or release die under cursor"),
        box_line("Z (roll/reroll)     : Reroll all unheld dice (3 rolls/voyage)"),
        box_line("B / bank            : Bank a complete ship early (earns bonus)"),
        box_line("T / tack            : Helm Tack (+1 on cursor die, costs 1 Tack)"),
        box_line("S / scout           : Sonar peek at next 5 draws (0 RNG used)"),
        box_line("R / lock            : Auto-lock needed 6/5/4 (+ high cargo)"),
        box_line("C / clear           : Release all held dice"),
        box_line("U / undo            : Revert roll/bank/tack (never scout/hint)"),
        box_line("I / hint            : Paid tactical advisor (costs 1 Hint token)"),
        box_line("L / legend          : Symbols, modes, winds and rank ladder"),
        box_line("M / mode            : Cycle charter (restarts run, same seed)"),
        box_line("RESET / NEW / NEXT  : Replay same seed / advance to seed + 1"),
        box_line(buttons_row_1),
        box_line(buttons_row_2),
        box_border,
    ])
}

view_legend : Model -> Str
view_legend = |m| {
    cfg = mode_config(m.mode)
    join_lines([
        box_border,
        box_line("FLEET FIVE - LEGEND   [${cfg.label}]   (press L to return)"),
        box_border,
        box_line("Board Symbols: [|n|] cursor   HOLD locked   [+] role/ship landed"),
        box_line("               [>] current voyage   [-] missed   [ ] pending"),
        box_border,
        box_line("Charters:  Harbor  = 3 voyages, quota 14, 2 Tack, 2 Hint, Sloop"),
        box_line("           Channel = 4 voyages, quota 22, 2 Tack, 2 Hint, Brig"),
        box_line("           Tempest = 5 voyages, quota 30, 3 Tack, 3 Hint, Frigate"),
        box_border,
        box_line("Winds:     Calm (standard) | Tailwind (+1 bonus on landed ship)"),
        box_line("           Headwind (+2 if <=2 rolls) | Fogbank (use S sonar)"),
        box_line("           Kingtide (+2 bonus if cargo >= 8)"),
        box_border,
        box_line("Ranks (Rating = Cargo + Bonus):"),
        box_line("  0-9 Deckhand   10-17 Mate      18-25 Bosun"),
        box_line("  26-34 Captain  35-44 Commodore 45+   Admiral"),
        box_border,
    ])
}

view_hint : Model -> Str
view_hint = |m| {
    cfg = mode_config(m.mode)
    tip = compute_hint(m)
    missing = missing_roles_text(m.dice)
    sonar_line = if m.intel != "" { m.intel } else { "Sonar: unused (${m.scouts.to_str()} left)" }
    join_lines([
        box_border,
        box_line("FLEET FIVE - TACTICAL INTEL   [${cfg.label}]   (press I to return)"),
        box_border,
        box_line("Hand: ${hand_str(m.dice)}   Cargo: ${cargo(m).to_str()}   Missing: ${missing}"),
        box_line("Advice: ${tip}"),
        box_line(sonar_line),
        box_line("Tokens: Tack ${m.tacks.to_str()} | Scout ${m.scouts.to_str()} | Hint ${m.hints.to_str()} left (paid)"),
        box_line("Early bank bonus: Roll 1 = +2 | Roll 2 = +1 | Perfect fleet = +3"),
        box_border,
    ])
}

view_board : Model -> Str
view_board = |m| {
    cfg = mode_config(m.mode)
    current = if m.voyages >= cfg.voyages { cfg.voyages } else { m.voyages + 1 }
    cur_idx = if m.voyages >= cfg.voyages { sub_floor(cfg.voyages, 1) } else { m.voyages }
    wind = voyage_wind(m.seed, m.mode, cur_idx)
    rating = rating_of(m)
    rank = rank_name(rating)
    rival = simulate_rival(m.seed, m.mode, m.voyages)
    marker = |die| if aboard(m, die) { "+" } else { "-" }
    pts = cargo(m)
    header = "FLEET FIVE [${cfg.label}] Seed ${m.seed.to_str()}  Cargo ${m.score.to_str()}/${cfg.quota.to_str()}  Rating ${rating.to_str()} (${rank})"
    sub1 = "Voy ${current.to_str()}/${cfg.voyages.to_str()} ${pad_right(ship_name(cur_idx), 9)} Roll ${m.rolls.to_str()}/3  Wind:${pad_right(wind, 8)} | Tack:${m.tacks.to_str()} Scout:${m.scouts.to_str()} Hint:${m.hints.to_str()} Str:${m.streak.to_str()}"
    sub2 = "Rival ${pad_right(cfg.rival_name, 12)} ${pad_right(rival.total.to_str(), 2)} (${rival.ships.to_str()} ships) | Best:${m.best_streak.to_str()} High:${m.high_cargo.to_str()} Eff:${fmt_x10(efficiency_x10(m))}"
    left_labels = " D1     D2     D3     D4     D5  "
    mid_head = "ROLES      "
    right_head = "FLEET STATUS"
    r1 = "${pad_right(left_labels, 36)} | ${pad_right(mid_head, 12)} | ${right_head}"
    r2 = "${pad_right(".---.  .---.  .---.  .---.  .---.", 36)} | [${marker(6)}] Ship  6  | ${fleet_row(m, 0)}"
    r3 = "${pad_right(dice_row_box(m), 36)} | [${marker(5)}] Capt  5  | ${fleet_row(m, 1)}"
    r4 = "${pad_right("'---'  '---'  '---'  '---'  '---'", 36)} | [${marker(4)}] Crew  4  | ${fleet_row(m, 2)}"
    r5 = "${pad_right(flags_row(m), 36)} | Cargo: ${pad_right(pts.to_str(), 5)} | ${fleet_row(m, 3)}"
    r6 = "${pad_right(cursor_row(m), 36)} | Hold:  ${count_held(m.held).to_str()}/5  | ${fleet_row(m, 4)}"
    goal_line = "Goal: ${cfg.quota.to_str()} cargo in ${cfg.voyages.to_str()} voyages - land 6/5/4 each voyage, bank spare dice."
    need = sub_floor(cfg.quota, m.score)
    voyages_left = sub_floor(cfg.voyages, m.voyages)
    pace = if voyages_left == 0 or need == 0 { 0 } else { (need + voyages_left - 1) / voyages_left }
    max_future = voyages_left * 12
    rolls_left = if m.phase == "in_progress" { sub_floor(3, m.rolls) } else { 0 }
    missing = missing_roles_text(m.dice)
    projected = m.score + pts
    need_after_bank = sub_floor(cfg.quota, projected)
    next_seed = (m.seed + 1) % 6000
    feedback =
        if m.phase == "delivered" { "*** DELIVERED *** Cargo ${m.score.to_str()}/${cfg.quota.to_str()} quota met! Press next for seed ${next_seed.to_str()}." }
        else if m.phase == "short" { "*** SHORT *** Cargo ${m.score.to_str()}/${cfg.quota.to_str()} - need ${need.to_str()} more. Press next for seed ${next_seed.to_str()}." }
        else if need == 0 { "Quota met (${m.score.to_str()}/${cfg.quota.to_str()}) | Rolls left: ${rolls_left.to_str()} | Missing: ${missing}" }
        else { "Need ${need.to_str()} more cargo (${pace.to_str()}/voyage) | Rolls left: ${rolls_left.to_str()} | Missing: ${missing}" }
    bank_line =
        if m.phase != "in_progress" { "Bank preview: none (run finished) - next=new seed, reset=replay" }
        else if pts > 0 { "Bank preview: +${pts.to_str()} -> ${projected.to_str()}/${cfg.quota.to_str()} (need ${need_after_bank.to_str()} more after bank)" }
        else { "Bank preview: none - missing ${missing} (need 6/5/4)" }
    danger_line =
        if m.phase != "in_progress" { "DANGER: none - run finished; next/reset/mode starts again." }
        else if need > max_future { "DANGER: quota out of reach (max ${max_future.to_str()} left); play for rating/rival." }
        else if m.rolls == 2 and missing != "none" { "DANGER: last roll - missing ${missing}; hold found roles or tack." }
        else if m.rolls == 2 and pts > 0 { "DANGER: last roll - bank ${pts.to_str()} now or risk the ship." }
        else if m.held == 31 { "DANGER: all dice held - roll blocked; bank cargo or release a die." }
        else if pace >= 9 { "DANGER: behind pace - need ${pace.to_str()}/voyage; use tack/scout/hint." }
        else { "DANGER: none yet - unheld 6/5/4 roles can be lost on a reroll." }
    advice =
        if m.phase == "delivered" { "Cargo delivered! Beats ${cfg.quota.to_str()} quota. Press next/reset/mode" }
        else if m.phase == "short" { "Short delivery (${m.score.to_str()}/${cfg.quota.to_str()}). Press next/reset/mode to retry" }
        else if pts > 0 and m.held == 31 { "All held. Bank ${pts.to_str()} or release a die." }
        else if pts > 0 { "Bank ${pts.to_str()} cargo or risk a roll." }
        else if m.held == 31 { "Release a die to roll again." }
        else { "Hint: press [hint] (paid, ${m.hints.to_str()} left) for tactical advice." }
    status_line = if m.intel != "" { "${m.last} | ${m.intel}" } else { m.last }
    join_lines([
        box_border,
        box_line(header),
        box_border,
        box_line(sub1),
        box_line(sub2),
        box_border,
        box_line(r1),
        box_line(r2),
        box_line(r3),
        box_line(r4),
        box_line(r5),
        box_line(r6),
        box_border,
        box_line(status_line),
        box_line("Advice: ${advice}"),
        box_line(goal_line),
        box_line(feedback),
        box_line(bank_line),
        box_line(danger_line),
        box_border,
        box_line(buttons_row_1),
        box_line(buttons_row_2),
        box_line("Keys: A/D X Z B T S R C U I H L M also work; mode/reset restart run"),
        box_border,
    ])
}

view : Model -> Str
view = |m|
    if m.panel == "help" { view_help(m) }
    else if m.panel == "legend" { view_legend(m) }
    else if m.panel == "hint" { view_hint(m) }
    else { view_board(m) }

# ---- Records JSON ----------------------------------------------------------

records : Model -> Str
records = |m| {
    cfg = mode_config(m.mode)
    rating = rating_of(m)
    rank = rank_name(rating)
    rival = simulate_rival(m.seed, m.mode, m.voyages)
    summary = "Fleet Five [${cfg.slug}] ${m.phase}, ${m.score.to_str()} cargo (rating ${rating.to_str()}) from ${m.ships.to_str()} ships"
    result = "{\"app_id\":\"fleet-five\",\"result_kind\":\"completion\",\"players\":[\"skipper\"],\"score\":${m.score.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    "{\"voyages\":${m.voyages.to_str()},\"ships\":${m.ships.to_str()},\"score\":${m.score.to_str()},\"bonus\":${m.bonus.to_str()},\"rating\":${rating.to_str()},\"rank\":\"${rank}\",\"cargo\":${cargo(m).to_str()},\"roll\":${m.rolls.to_str()},\"total_rolls\":${m.total_rolls.to_str()},\"mode\":\"${cfg.slug}\",\"quota\":${cfg.quota.to_str()},\"streak\":${m.streak.to_str()},\"best_streak\":${m.best_streak.to_str()},\"high_cargo\":${m.high_cargo.to_str()},\"tacks_left\":${m.tacks.to_str()},\"scouts_left\":${m.scouts.to_str()},\"hints_left\":${m.hints.to_str()},\"rival_score\":${rival.total.to_str()},\"efficiency_x10\":${efficiency_x10(m).to_str()},\"app_result\":${result}}"
}

# ---- Parsing, playback & canonical F1/F2 snapshots -------------------------

all_digits : List(U8), U64, U64 -> Bool
all_digits = |bytes, start, len| {
    slice = List.sublist(bytes, { start: start, len: len })
    List.len(slice) == len and !List.any(slice, |b| b < 48 or b > 57)
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len|
    if !all_digits(bytes, start, len) {
        999999
    } else {
        match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
            Ok(n) => n
            Err(_) => 999999
        }
    }

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| update(m, 1, key))

has_extended_code : List(U8), U64, U64 -> Bool
has_extended_code = |bytes, idx, end|
    if idx >= end {
        Bool.False
    } else {
        code = number(bytes, idx, 3)
        if code >= 300 { Bool.True } else { has_extended_code(bytes, idx + 3, end) }
    }

# Emit backward-compatible F1 for classic Harbor states without Tack/Scout.
# Emit F2 for Channel/Tempest modes or any run containing Tack (3xx), Scout (400), or paid Hint (500).
snapshot : Model -> Str
snapshot = |m| {
    pbytes = Str.to_utf8(m.path)
    plen = List.len(pbytes)
    tail = "${(m.seed + 1000).to_str()}${m.path}${m.pos.to_str()}${(m.held + 100).to_str()}"
    if m.mode == 0 and plen <= 18 and !has_extended_code(pbytes, 0, plen) {
        "F1${tail}"
    } else {
        "F2${m.mode.to_str()}${tail}"
    }
}

arrange : Model, U64, U64 -> Model
arrange = |m, pos, code|
    if m.phase == "in_progress" and pos < 5 and code >= 100 and code <= 131 {
        { ..m, pos: pos, held: code - 100 }
    } else {
        m
    }

replay_codes : Model, List(U8), U64, U64 -> Model
replay_codes = |m, bytes, idx, end|
    if idx >= end {
        m
    } else {
        code = number(bytes, idx, 3)
        next = apply_action_code(m, code)
        replay_codes(next, bytes, idx + 3, end)
    }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    prefix = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
    if prefix == "F1" and n >= 10 and n <= 28 and n % 3 == 1 {
        seed_code = number(bytes, 2, 4)
        if seed_code < 1000 or seed_code >= 7000 {
            init(0)
        } else {
            seed = seed_code - 1000
            played = replay_codes(init_mode(seed, 0), bytes, 6, n - 4)
            result = arrange(played, number(bytes, n - 4, 1), number(bytes, n - 3, 3))
            if snapshot(result) == text { result } else { init(0) }
        }
    } else if prefix == "F2" and n >= 11 and n <= 116 and n % 3 == 2 {
        mode = number(bytes, 2, 1)
        seed_code = number(bytes, 3, 4)
        if mode > 2 or seed_code < 1000 or seed_code >= 7000 {
            init(0)
        } else {
            seed = seed_code - 1000
            played = replay_codes(init_mode(seed, mode), bytes, 7, n - 4)
            result = arrange(played, number(bytes, n - 4, 1), number(bytes, n - 3, 3))
            if snapshot(result) == text { result } else { init(0) }
        }
    } else {
        init(0)
    }
}

# ---- Test helpers ----------------------------------------------------------

is_escape_free_ascii : Str -> Bool
is_escape_free_ascii = |text|
    !List.any(Str.to_utf8(text), |b| b == 27 or (b < 32 and b != 10) or b > 126)

max_line_len_step : List(U8), U64, U64, U64 -> U64
max_line_len_step = |bytes, idx, cur, best|
    match List.get(bytes, idx) {
        Err(_) => if cur > best { cur } else { best }
        Ok(b) =>
            if b == 10 {
                nb = if cur > best { cur } else { best }
                max_line_len_step(bytes, idx + 1, 0, nb)
            } else {
                max_line_len_step(bytes, idx + 1, cur + 1, best)
            }
    }

max_line_len : Str -> U64
max_line_len = |text| max_line_len_step(Str.to_utf8(text), 0, 0, 0)

view_ok : Model -> Bool
view_ok = |m| {
    rendered = view(m)
    is_escape_free_ascii(rendered) and max_line_len(rendered) <= 78 and str_len(rendered) > 0
}

# ---- Authored tests (44 expects) -------------------------------------------

# 1. Init & invalid input gives a notice without touching game state
expect {
    bad = play(init(0), "b?")
    init(0).dice == [2, 5, 3, 5, 5] and bad.dice == init(0).dice and bad.path == ""
        and bad.score == 0 and Str.contains(bad.last, "Notice:")
}

# 2. Original lock-all guard & F1 snapshot round-trip (oracle: baseline spec)
expect {
    locked = play(init(0), "xdxdxdxdx")
    blocked = play(locked, "z")
    locked.held == 31 and blocked.held == 31 and blocked.path == locked.path
        and Str.contains(blocked.last, "Notice: all dice held")
        and restore(snapshot(locked)) == locked
}

# 3. Original seed-zero voyage 1 hand (oracle: baseline spec)
expect {
    ready = play(init(0), "dxz")
    ready.dice == [2, 5, 6, 4, 1] and cargo(ready) == 3 and ready.held == 2 and restore(snapshot(ready)) == ready
}

# 4. Original short delivery (oracle: baseline spec)
expect {
    start = init(0)
    lost = land({ ..start, voyages: 2 })
    lost.phase == "short" and lost.score == 0 and lost.ships == 0
}

# 5. Original full seed-zero flotilla route (oracle: baseline spec)
flotilla = play(init(0), "dxzbdxdxzzddxdxzdxz")
expect flotilla.phase == "delivered" and flotilla.score == 15 and flotilla.ships == 3 and flotilla.voyages == 3

# 6. Completed round-trip & post-finish keys notice, never mutate the result
expect {
    after = play(flotilla, "dxzb")
    restore(snapshot(flotilla)) == flotilla and after.phase == "delivered"
        and after.score == 15 and after.path == flotilla.path
        and Str.contains(after.last, "Notice: run finished")
}

# 7. Original records score & reset (oracle: baseline spec)
expect Str.contains(records(flotilla), "\"score\":15") and update(flotilla, 1, "reset") == init(0)

# 8. Original seed wrapping & reset preserves seed (oracle: baseline spec)
expect update(play(init(7000), "xz"), 1, "reset") == init(7000)

# 9. Original malformed F1 fallback (oracle: baseline spec)
expect restore("F110012000100") == init(0) and restore("F110015100") == init(0)

# 10. Seed determinism & period wrapping (oracle: LCG mod 6000)
expect init(42) == init(42) and init(42) != init(43) and init(42) == init(6042)

# 11. Cargo arithmetic with duplicates & missing roles (oracle: 6-5-4 rules)
expect cargo_of([6, 5, 4, 1, 1]) == 2
    and cargo_of([6, 6, 5, 5, 4]) == 11
    and cargo_of([6, 6, 6, 5, 4]) == 12
    and cargo_of([6, 6, 5, 5, 3]) == 0

# 12. Cursor wrapping & movement/hold aliases (oracle: mod-5 ring)
expect {
    m0 = init(0)
    left = update(m0, 1, "a")
    wrap = update(left, 1, "d")
    alt_r = update(m0, 1, "right")
    alt_h = update(alt_r, 1, "hold")
    left.pos == 4 and wrap.pos == 0 and alt_r.pos == 1 and held(alt_h.held, 1)
}

# 13. Auto-lock secures 6/5/4 + high cargo; clear releases all (oracle: mask logic)
expect {
    base = { ..init(0), dice: [6, 5, 4, 6, 2], held: 0 }
    locked = update(base, 1, "r")
    cleared = update(locked, 1, "c")
    locked.held == 15 and cleared.held == 0
}

# 14. Tack nudges cursor die +1 & completes Crew to enable bank (oracle: seed 0 hand [2,5,3,5,5])
expect {
    after_t = play(init(0), "ddt")
    s = { ..init(0), dice: [6, 5, 3, 2, 1], pos: 2, tacks: 2 }
    tacked = update(s, 1, "t")
    after_t.tacks == 1 and die_at(after_t.dice, 2) == 4 and tacked.tacks == 1 and cargo(tacked) == 3
}

# 15. Tack guards: refuses die==6 and refuses when 0 tacks left (oracle: invariant)
expect {
    on_six = { ..init(0), dice: [6, 5, 4, 3, 2], pos: 0, tacks: 2 }
    no_tack = { ..init(0), tacks: 0 }
    Str.contains(update(on_six, 1, "t").last, "Notice: cannot tack")
        and update(on_six, 1, "t").tacks == 2 and update(on_six, 1, "t").dice == on_six.dice
        and Str.contains(update(no_tack, 1, "t").last, "Notice: no Helm Tacks")
        and update(no_tack, 1, "t").dice == no_tack.dice
}

# 16. Scout consumes 1 token, keeps rng unchanged, guards at 0 (oracle: zero-draw peek)
expect {
    s0 = init(0)
    s1 = update(s0, 1, "s")
    s2 = update(s1, 1, "s")
    s3 = update(s2, 1, "s")
    s1.rng == s0.rng and s1.scouts == 1 and Str.contains(s1.intel, "Sonar next 5:")
        and s2.scouts == 0 and s3.scouts == 0 and s3.path == s2.path
        and Str.contains(s3.last, "Notice: no Sonar Scouts")
}

# 17. Scout prediction matches exact next 5 rolled dice (oracle: RNG lookahead)
expect {
    s0 = init(123)
    predicted = peek_faces(s0.rng, 5)
    after_roll = update(s0, 1, "z")
    predicted == after_roll.dice
}

# 18. F2 snapshot round-trip after Tack & Scout (oracle: replay exactness)
expect {
    s = play(init(0), "sddtz")
    snap = snapshot(s)
    Str.contains(snap, "F201000") and restore(snap) == s
}

# 19. Undo reverses roll, tack, and bank; scout peek is never refunded
expect {
    s0 = init(0)
    tacked = play(s0, "ddt")
    scouted = play(s0, "s")
    rolled = play(s0, "dxz")
    banked = play(s0, "dxzb")
    update(s0, 1, "u").path == "" and Str.contains(update(s0, 1, "u").last, "Notice: nothing to undo")
        and update(tacked, 1, "u").dice == s0.dice
        and update(tacked, 1, "u").tacks == 2
        and update(scouted, 1, "u").scouts == 1 and update(scouted, 1, "u").path == scouted.path
        and update(rolled, 1, "u").rolls == 1
        and update(banked, 1, "u").voyages == 0
        and restore(snapshot(update(rolled, 1, "u"))) == update(rolled, 1, "u")
}

# 20. Mode cycling & explicit mode commands; reset preserves mode (oracle: mod-3 ring)
expect {
    h = init(55)
    c = update(h, 1, "m")
    t = update(c, 1, "m")
    back = update(t, 1, "m")
    c.mode == 1 and t.mode == 2 and back.mode == 0
        and update(h, 1, "mode:channel").mode == 1
        and update(h, 1, "mode:tempest").mode == 2
        and update(c, 1, "mode:harbor").mode == 0
        and update(play(t, "dxz"), 1, "reset") == t
}

# 21. Mode configs escalate cleanly (oracle: quota & voyage table)
expect {
    h = mode_config(0)
    c = mode_config(1)
    t = mode_config(2)
    h.voyages == 3 and h.quota == 14
        and c.voyages == 4 and c.quota == 22
        and t.voyages == 5 and t.quota == 30 and t.tacks == 3
}

# 22. Channel & Tempest F2 snapshot round-trip (oracle: canonical encoding)
expect {
    ch = play(init_mode(77, 1), "sddtz")
    tp = play(init_mode(99, 2), "rzt")
    Str.contains(snapshot(ch), "F21") and restore(snapshot(ch)) == ch
        and Str.contains(snapshot(tp), "F22") and restore(snapshot(tp)) == tp
}

# 23. Malformed F2 & corrupt digit fallbacks return init(0) (oracle: fail-closed restore)
expect restore("garbage") == init(0)
    and restore("") == init(0)
    and restore("F2910000100") == init(0)
    and restore("F21100a0100") == init(0)
    and restore("F201000") == init(0)
    and restore("F2010003050100") == init(0)
    and restore("F2010003003003000100") == init(0)
    and restore("F110003000100") == init(0)

# 24. Rival convoy AI is deterministic & bounded (oracle: simulation invariants)
expect {
    r0 = simulate_rival(0, 0, 3)
    r1 = simulate_rival(0, 1, 4)
    r2 = simulate_rival(0, 2, 5)
    r0 == simulate_rival(0, 0, 3)
        and r0.ships <= 3 and r0.total <= 36
        and r1.ships <= 4 and r1.total <= 48
        and r2.ships <= 5 and r2.total <= 60
        and List.len(r2.scores) == 5
}

# 25. Channel win & loss outcomes at quota 22 (oracle: mode 1 rules)
expect {
    win_c = land({ ..init_mode(0, 1), voyages: 3, score: 22 })
    lose_c = land({ ..init_mode(0, 1), voyages: 3, score: 21 })
    win_c.phase == "delivered" and lose_c.phase == "short"
}

# 26. Tempest win & loss outcomes at quota 30 (oracle: mode 2 rules)
expect {
    win_t = land({ ..init_mode(0, 2), voyages: 4, score: 30 })
    lose_t = land({ ..init_mode(0, 2), voyages: 4, score: 29 })
    win_t.phase == "delivered" and lose_t.phase == "short"
}

# 27. Streak, best_streak, high_cargo & rating invariant (oracle: scoring rules)
expect {
    s1 = land({ ..init(0), dice: [6, 5, 4, 6, 3], rolls: 1 })
    s2 = land({ ..s1, dice: [6, 5, 4, 1, 2], rolls: 2 })
    s3 = land({ ..s2, dice: [1, 2, 3, 2, 1], rolls: 3 })
    s1.streak == 1 and s1.high_cargo == 9
        and s2.streak == 2 and s2.best_streak == 2
        and s3.streak == 0 and s3.best_streak == 2 and s3.high_cargo == 9
        and rating_of(s3) == s3.score + s3.bonus
}

# 28. Rank ladder progression (oracle: rating thresholds)
expect rank_name(5) == "Deckhand"
    and rank_name(12) == "Mate"
    and rank_name(20) == "Bosun"
    and rank_name(30) == "Captain"
    and rank_name(40) == "Commodore"
    and rank_name(50) == "Admiral"

# 29. Overlays toggle cleanly & close on gameplay action (oracle: UI state)
expect {
    m0 = init(0)
    mh = update(m0, 1, "h")
    ml = update(m0, 1, "l")
    mi = update(m0, 1, "i")
    mh.panel == "help" and update(mh, 1, "h").panel == "board"
        and ml.panel == "legend" and update(ml, 1, "l").panel == "board"
        and mi.panel == "hint" and mi.hints == 1 and update(mi, 1, "a").panel == "board"
}

# 30. Records JSON contains required app_result fields & new metrics (oracle: schema)
expect {
    rec = records(flotilla)
    Str.contains(rec, "\"app_id\":\"fleet-five\"")
        and Str.contains(rec, "\"result_kind\":\"completion\"")
        and Str.contains(rec, "\"app_result\":")
        and Str.contains(rec, "\"outcome\":\"delivered\"")
        and Str.contains(rec, "\"mode\":\"harbor\"")
        and Str.contains(rec, "\"quota\":14")
        and Str.contains(rec, "\"streak\":3")
        and Str.contains(rec, "\"efficiency_x10\":")
        and !List.any(Str.to_utf8(rec), |b| b < 32)
}

# 31. New command advances seed mod 6000 preserving mode (oracle: seed ring)
expect {
    c = init_mode(5999, 1)
    n = update(c, 1, "new")
    n.seed == 0 and n.mode == 1 and n.path == ""
}

# 32. Escape-free ASCII & <= 78-col width across all views & modes (oracle: TUI contract)
expect view_ok(init(0))
    and view_ok(play(init(0), "s"))
    and view_ok(update(init(0), 1, "h"))
    and view_ok(update(init(0), 1, "l"))
    and view_ok(update(init(0), 1, "i"))
    and view_ok(flotilla)
    and view_ok(land({ ..init(0), voyages: 2 }))
    and view_ok(init_mode(42, 1))
    and view_ok(init_mode(99, 2))

# 33. wants manifest & layout parity (oracle: roc-world contract)
expect wants(init(0)) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and layout(init(0), 80, 24) == view(init(0))

# 34. Ship status history tracks landed voyages and appears in view (oracle: panel sync)
expect {
    after_v1 = play(init(0), "dxzb")
    List.len(after_v1.history) == 1
        and Str.contains(view(after_v1), "Petrel")
        and Str.contains(view(after_v1), "Tern")
        and Str.contains(view(after_v1), "[+]1 Petrel")
}

# 35. Arrow/word/uppercase aliases equal canonical keys (oracle: normalization)
expect {
    ready = play(init(0), "dxz")
    held_one = update(init(0), 1, "x")
    update(init(0), 1, "<") == update(init(0), 1, "a")
        and update(init(0), 1, ">") == update(init(0), 1, "d")
        and update(init(0), 1, "Left") == update(init(0), 1, "a")
        and update(init(0), 1, "RIGHT") == update(init(0), 1, "d")
        and update(held_one, 1, "release") == init(0)
        and update(init(0), 1, "reroll") == update(init(0), 1, "z")
        and update(init(0), 1, "Z") == update(init(0), 1, "z")
        and update(ready, 1, "BANK") == update(ready, 1, "b")
        and update(ready, 1, "Bank") == update(ready, 1, "b")
        and restore(snapshot(update(ready, 1, "BANK"))) == update(ready, 1, "b")
}

# 36. Button row and live feedback: need-N, rolls left, missing roles, bank
# preview (oracle: seed 0 opens [2,5,3,5,5], roll 1 of 3, score 0/14)
expect {
    board = view(init(0))
    ready_board = view(play(init(0), "dxz"))
    Str.contains(board, "Buttons: [left] [right] [hold] [roll] [bank] [hint] [next] [reset]")
        and Str.contains(board, "Buttons: [tack] [scout] [lock] [clear] [undo] [help] [legend] [mode]")
        and Str.contains(board, "Goal: 14 cargo in 3 voyages")
        and Str.contains(board, "DANGER:")
        and Str.contains(board, "Need 14 more cargo")
        and Str.contains(board, "Rolls left: 2")
        and Str.contains(board, "Missing: Ship(6) Crew(4)")
        and Str.contains(board, "Bank preview: none - missing Ship(6) Crew(4)")
        and Str.contains(ready_board, "Bank preview: +3 -> 3/14 (need 11 more after bank)")
        and view_ok(init(0))
}

# 37. Next after delivered/short starts a fresh seed+1 game (oracle: seed ring;
# no tally is stored, so F1 restore equality is preserved exactly)
expect {
    lost = land({ ..init(0), voyages: 2 })
    update(flotilla, 1, "next") == init(1)
        and update(flotilla, 1, "Next") == init(1)
        and update(lost, 1, "next") == init(1)
        and update(flotilla, 1, "next").phase == "in_progress"
        and update(flotilla, 1, "next").score == 0
        and restore(snapshot(update(flotilla, 1, "next"))) == init(1)
}

# 38. Seed-zero route still delivers 15 and shows the win banner (oracle:
# dxzb / dxdxzz / ddxdxzdxz route from the README)
expect {
    route = play(init(0), "dxzbdxdxzzddxdxzdxz")
    route.phase == "delivered" and route.score == 15
        and Str.contains(view(route), "*** DELIVERED ***")
        and Str.contains(view(route), "Press next for seed 1")
        and Str.contains(view(play(init(0), "dxzb")), "Need 11 more cargo")
        and view_ok(route)
}

# 39. Every declared Buttons label works verbatim (oracle: button deck contract)
expect {
    ready = play(init(0), "dxz")
    update(init(0), 1, "left") == update(init(0), 1, "a")
        and update(init(0), 1, "right") == update(init(0), 1, "d")
        and update(init(0), 1, "hold") == update(init(0), 1, "x")
        and update(init(0), 1, "roll") == update(init(0), 1, "z")
        and update(ready, 1, "bank") == update(ready, 1, "b")
        and update(init(0), 1, "hint").panel == "hint"
        and update(flotilla, 1, "next") == init(1)
        and update(flotilla, 1, "reset") == init(0)
        and update(init(0), 1, "tack").tacks == 1
        and update(init(0), 1, "scout").scouts == 1
        and update(init(0), 1, "lock").held == 2
        and update(update(init(0), 1, "lock"), 1, "clear").held == 0
        and update(update(init(0), 1, "roll"), 1, "undo").rolls == 1
        and update(init(0), 1, "help").panel == "help"
        and update(init(0), 1, "legend").panel == "legend"
        and update(init(0), 1, "mode").mode == 1
}

# 40. Hint is paid, encoded in F2 snapshot, and undo cannot refund it;
# the board itself no longer leaks the tactical advice for free
expect {
    h1 = update(init(0), 1, "hint")
    closed = update(h1, 1, "hint")
    h2 = update(closed, 1, "hint")
    denied = update(update(h2, 1, "hint"), 1, "hint")
    h1.hints == 1 and h1.panel == "hint" and closed.hints == 1 and closed.panel == "board"
        and h2.hints == 0 and denied.hints == 0 and denied.panel == "board"
        and Str.contains(denied.last, "Notice: no paid hints")
        and update(h1, 1, "undo").hints == 1 and update(h1, 1, "undo").path == h1.path
        and Str.contains(snapshot(h1), "F2") and restore(snapshot(h1)) == h1
        and Str.contains(view(init(0)), "paid") and !Str.contains(view(init(0)), "Press R to lock")
        and Str.contains(records(h1), "\"hints_left\":1")
}

# 41. Win and lose both play to completion through update (oracle: seed 0
# route delivers 15; blind rerolls zzzzzz settle 0+5+0=5, short of 14)
expect {
    won = play(init(0), "dxzbdxdxzzddxdxzdxz")
    lost = play(init(0), "zzzzzz")
    won.phase == "delivered" and won.score == 15
        and lost.phase == "short" and lost.score == 5 and lost.voyages == 3
        and Str.contains(view(lost), "*** SHORT ***")
        and update(lost, 1, "next") == init(1) and update(lost, 1, "reset") == init(0)
        and restore(snapshot(lost)) == lost and view_ok(lost)
}

# 42. Invalid commands notice; DANGER fires on last roll and dead quota
expect {
    last_roll = { ..init(0), rolls: 2 }
    dead = { ..init(0), voyages: 2, score: 0 }
    Str.contains(update(init(0), 1, "bank").last, "Notice: cannot bank yet - missing Ship(6) Crew(4)")
        and Str.contains(update(init(0), 1, "warp").last, "Notice: unknown command 'warp'")
        and update(init(0), 1, "warp").path == ""
        and Str.contains(view(last_roll), "DANGER: last roll - missing Ship(6) Crew(4)")
        and Str.contains(view(dead), "DANGER: quota out of reach")
        and view_ok(last_roll) and view_ok(dead)
}

# 43. Mixed-case aliases canonicalise before recording (oracle: lower-casing)
expect {
    ready = play(init(0), "dxz")
    update(ready, 1, "BaNk") == update(ready, 1, "b")
        and snapshot(update(ready, 1, "BaNk")) == snapshot(update(ready, 1, "b"))
        and update(init(0), 1, "LeFt") == update(init(0), 1, "a")
        and update(init(0), 1, "MoDe:TeMpEsT").mode == 2
        and update(init(0), 1, "CHANNEL").mode == 1
        and update(init(0), 1, "HiNt").hints == 1
}

# 44. Goal line is mode-aware; next/reset after a finish preserve charter
expect {
    done = land({ ..init_mode(0, 1), voyages: 3, score: 22 })
    Str.contains(view(init_mode(0, 1)), "Goal: 22 cargo in 4 voyages")
        and done.phase == "delivered"
        and update(done, 1, "next") == init_mode(1, 1)
        and update(done, 1, "reset") == init_mode(0, 1)
        and view_ok(done)
}
