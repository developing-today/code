# Fleet Five — Assemble a ship (6), captain (5) and crew (4) across escalating
# harbor charters. Any two remaining dice score their sum as cargo.
# Features three charter modes (Harbor, Channel, Tempest), deterministic rival
# convoy AI, Helm Tack (+1 die nudge), Sonar Scout (peek next 5 draws),
# Auto-Lock, limited Undo, paid Intel Hints, Wind conditions, Streak/
# Efficiency/Rating/Grade scoring, Ship Status Panel, verbatim Buttons rows,
# a GOAL line, DANGER warnings, a NOTICE for every refused command, and
# backward-compatible F1/F2 save snapshots (F3 only when a notice/panel/undo/
# spent-hint state must persist). Undo never refunds a scout peek or a hint.
import lib.RocNum
import lib.RocText
import kit.Tape
import primitives.Cohort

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
    undos : U64,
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
    notice : Str,
    undos : U64,
    phase : Str,
    last : Str,
    path : Str,
    history : List(VoyageLog),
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

# ---- Mode, ship, wind & rank definitions -----------------------------------

mode_config : U64 -> ModeConfig
mode_config = |mode|
    if mode == 1 {
        { id: 1, slug: "channel", label: "CHANNEL", voyages: 4, quota: 22, tacks: 2, scouts: 2, hints: 2, undos: 2, rival_name: "Gale Brig" }
    } else if mode == 2 {
        { id: 2, slug: "tempest", label: "TEMPEST", voyages: 5, quota: 30, tacks: 3, scouts: 2, hints: 3, undos: 3, rival_name: "Iron Frigate" }
    } else {
        { id: 0, slug: "harbor", label: "HARBOR", voyages: 3, quota: 14, tacks: 2, scouts: 2, hints: 2, undos: 2, rival_name: "Harbor Sloop" }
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

# Letter grade for a finished run, judged on cargo versus quota (bonus and
# rating are a separate ladder). "-" while the run is still in progress.
grade_of : Model -> Str
grade_of = |m| {
    cfg = mode_config(m.mode)
    if m.phase == "delivered" {
        if m.score >= cfg.quota + 6 { "S" }
        else if m.score >= cfg.quota + 3 { "A" }
        else { "B" }
    } else if m.phase == "short" {
        if m.score + 3 >= cfg.quota { "C" }
        else if m.score * 2 >= cfg.quota { "D" }
        else { "F" }
    } else {
        "-"
    }
}

# ---- Core dice & scoring logic ---------------------------------------------

aboard_dice : List(U64), U64 -> Bool
aboard_dice = |dice, target| List.any(dice, |n| n == target)

aboard : Model, U64 -> Bool
aboard = |m, die| aboard_dice(m.dice, die)

cargo_of : List(U64) -> U64
cargo_of = |dice|
    if aboard_dice(dice, 6) and aboard_dice(dice, 5) and aboard_dice(dice, 4) {
        total = List.fold(dice, 0, |sum, n| sum + n)
        RocNum.sub_floor(total, 15)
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
        notice: "",
        undos: 0,
        phase: "in_progress",
        last: "Charter ${cfg.label}: ${cfg.quota.to_str()} cargo in ${cfg.voyages.to_str()} voyages. Roll 1 done.",
        path: "",
        history: [],
        difficulty: "normal",
    })
}

init : U64 -> Model
init = |seed| init_mode(seed, 0)

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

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

role_label : U64 -> Str
role_label = |r|
    if r == 6 { "Ship(6)" } else if r == 5 { "Capt(5)" } else { "Crew(4)" }

missing_roles_text : List(U64) -> Str
missing_roles_text = |dice| {
    parts = List.fold([6, 5, 4], "", |acc, r| {
        if aboard_dice(dice, r) {
            acc
        } else if acc == "" {
            role_label(r)
        } else {
            "${acc} ${role_label(r)}"
        }
    })
    if parts == "" { "none" } else { parts }
}

count_face : List(U64), U64 -> U64
count_face = |dice, target| List.fold(dice, 0, |acc, n| if n == target { acc + 1 } else { acc })

# First role present exactly once on an unheld die: rolling would risk it.
unheld_unique_role : Model -> Str
unheld_unique_role = |m|
    List.fold([6, 5, 4], "", |acc, r| {
        if acc != "" or count_face(m.dice, r) != 1 {
            acc
        } else {
            slot = List.fold(slots, 99, |found, i| if die_at(m.dice, i) == r { i } else { found })
            if slot < 5 and !held(m.held, slot) { role_label(r) } else { acc }
        }
    })

# Every refused command sets m.notice to one of these codes; the board renders
# notice_text(m) so the player always sees why nothing happened. Codes are
# snapshot-encoded (F3) so a restored save keeps the same feedback.
notice_text : Model -> Str
notice_text = |m| {
    cfg = mode_config(m.mode)
    undos_left = RocNum.sub_floor(cfg.undos, m.undos)
    if m.notice == "unknown" { "Unknown command - try help, or Buttons: [roll] [bank] [hint]" }
    else if m.notice == "bank-none" { "Cannot bank yet - missing ${missing_roles_text(m.dice)}; need 6+5+4" }
    else if m.notice == "roll-held" { "Cannot roll - all 5 dice held; release one or bank" }
    else if m.notice == "tack-six" { "Cannot tack a 6 - move the cursor to a lower die" }
    else if m.notice == "tack-none" { "No tacks left this charter" }
    else if m.notice == "scout-none" { "No scouts left this charter" }
    else if m.notice == "scout-active" { "Sonar already active - token kept; roll to use the peek" }
    else if m.notice == "undo-empty" { "Nothing to undo yet" }
    else if m.notice == "undo-none" { "No undos left this charter" }
    else if m.notice == "clear-none" { "Nothing held to clear" }
    else if m.notice == "lock-none" { "Auto-lock found nothing new to hold" }
    else if m.notice == "finished" { "Run finished - press next, reset, or mode for a new charter" }
    else if m.notice == "restore" { "Save not recognized - started fresh at seed 0 (Harbor)" }
    else if m.notice == "mode" { "Charter ${cfg.label} - run restarted, seed kept; quota ${cfg.quota.to_str()} in ${cfg.voyages.to_str()} voyages" }
    else if m.notice == "undo-done" { "Undid last action - ${undos_left.to_str()} undo(s) left this charter" }
    else if m.notice == "hint-none" { "No paid hints left this charter" }
    else if m.notice == "undo-scout" { "Undo cannot refund a scout peek already seen - token kept" }
    else if m.notice == "undo-hint" { "Undo cannot refund a paid hint already read - token kept" }
    else { "" }
}

# The single most urgent warning for the board, or "" when the run is safe.
# Max cargo per voyage is 12 (6+6+6+5+4), which bounds what is still possible.
danger_text : Model -> Str
danger_text = |m| {
    cfg = mode_config(m.mode)
    if m.phase != "in_progress" {
        ""
    } else {
        pts = cargo(m)
        need = RocNum.sub_floor(cfg.quota, m.score)
        voyages_left = RocNum.sub_floor(cfg.voyages, m.voyages)
        max_total = m.score + voyages_left * 12
        final_voyage = m.voyages + 1 >= cfg.voyages
        risky_role = unheld_unique_role(m)
        if max_total < cfg.quota {
            "DANGER: quota unreachable - max ${max_total.to_str()}/${cfg.quota.to_str()}; play for rating or press next"
        } else if m.rolls == 2 and pts == 0 {
            "DANGER: LAST ROLL, missing ${missing_roles_text(m.dice)} - voyage scores 0"
        } else if final_voyage and pts > 0 and m.score + pts < cfg.quota and m.rolls == 2 {
            "DANGER: bank ends short - final roll must reach ${need.to_str()} cargo"
        } else if pts > 0 and risky_role != "" {
            "DANGER: rolling may lose the only ${risky_role} - lock/hold it or bank ${pts.to_str()}"
        } else if need > voyages_left * 8 {
            "DANGER: need ${need.to_str()} in ${voyages_left.to_str()} voyage(s) - only strong cargo is worth banking"
        } else {
            ""
        }
    }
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
    cfg = mode_config(m.mode)
    pts = cargo(m)
    need = RocNum.sub_floor(cfg.quota, m.score)
    voyages_left = RocNum.sub_floor(cfg.voyages, m.voyages)
    final_voyage = m.voyages + 1 >= cfg.voyages
    if m.phase != "in_progress" {
        "Finished (${m.phase}, grade ${grade_of(m)}). Press next or reset."
    } else if m.score + voyages_left * 12 < cfg.quota {
        "Quota unreachable now - play for rating, or press next/reset."
    } else if pts > 0 and final_voyage and m.score + pts < cfg.quota {
        "Banking ${pts.to_str()} ends SHORT (${(m.score + pts).to_str()}/${cfg.quota.to_str()}) - roll/tack for ${need.to_str()}."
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
                "Need ${missing}. R locks roles, S peeks sonar."
            } else {
                "Need ${missing}. R locks found roles, then Z rolls."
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
    miss_note = if points == 0 { " (missing ${missing_roles_text(m.dice)})" } else { "" }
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
        notice: "",
        last: "Voyage ${voyages.to_str()}  ${hand}  Cargo +${points.to_str()}${bonus_note}${miss_note}",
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
            rolled = roll({ ..m, held: mask, intel: "", panel: "board", notice: "", path: "${m.path}${code.to_str()}" })
            if rolled.rolls == 3 {
                land(rolled)
            } else {
                note =
                    if cargo(rolled) > 0 { "cargo ${cargo(rolled).to_str()} - bank it or risk roll ${(rolled.rolls + 1).to_str()}" }
                    else { "missing ${missing_roles_text(rolled.dice)}" }
                { ..rolled, last: "Rolled ${hand_str(rolled.dice)} - ${note}" }
            }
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
                    notice: "",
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
                notice: "",
                last: "Sonar peek active (0 draws used).",
                path: "${m.path}400",
            }
        } else {
            m
        }
    } else if code == 500 {
        # Paid hint: encoded in the path so snapshot/restore replay (and any
        # undo of a later action) reconstructs the spent token exactly; it
        # can never be refunded by saving, reloading, or undoing past it.
        if m.phase == "in_progress" and m.hints > 0 {
            {
                ..m,
                hints: m.hints - 1,
                panel: "hint",
                notice: "",
                last: "Hint paid (${(m.hints - 1).to_str()} left). Press hint again to close.",
                path: "${m.path}500",
            }
        } else {
            m
        }
    } else {
        m
    }

# Undo is a limited charter resource (see mode_config.undos): without a cap,
# scout + roll + undo would let the player cherry-pick every draw for free.
# The spent count survives snapshot/restore via the F3 tail. Undo also never
# refunds information already seen: when the last path code is a scout peek
# (400) or a paid hint (500) it is refused outright, without consuming an
# undo. Undoing a later action replays past the 400/500, so the token stays
# spent, and the guard then blocks the next undo at that code.
undo_last : Model -> Model
undo_last = |m| {
    cfg = mode_config(m.mode)
    bytes = Str.to_utf8(m.path)
    n = List.len(bytes)
    if n < 3 or n % 3 != 0 {
        refuse(m, "undo-empty")
    } else {
        last_code = number(bytes, n - 3, 3)
        if last_code == 400 {
            refuse(m, "undo-scout")
        } else if last_code == 500 {
            refuse(m, "undo-hint")
        } else if m.undos >= cfg.undos {
            refuse(m, "undo-none")
        } else {
            prev_bytes = List.sublist(bytes, { start: 0, len: n - 3 })
            replayed = replay_codes(init_mode(m.seed, m.mode), prev_bytes, 0, n - 3)
            { ..replayed, undos: m.undos + 1, notice: "undo-done", panel: "board" }
        }
    }
}

# ---- State transition ------------------------------------------------------

toggle_panel : Model, Str -> Model
toggle_panel = |m, target|
    { ..m, panel: if m.panel == target { "board" } else { target } }

# Input is trimmed and lowercased, then aliases normalize to canonical keys
# before dispatch, so path encoding, F1/F2/F3 snapshots, restore, and replay
# are unchanged by alias use. Every label in the board's Buttons rows works
# verbatim ("left", "hold", "roll", ...). An unknown word is refused whole
# with a NOTICE - it never decomposes into single-key commands.
lower_bytes : List(U8) -> List(U8)
lower_bytes = |bytes|
    List.fold(bytes, [], |acc, b| List.append(acc, if b >= 65 and b <= 90 { b + 32 } else { b }))

drop_leading_space : List(U8) -> List(U8)
drop_leading_space = |bytes|
    match List.get(bytes, 0) {
        Ok(b) =>
            if b == 32 or b == 9 {
                drop_leading_space(List.sublist(bytes, { start: 1, len: List.len(bytes) - 1 }))
            } else {
                bytes
            }
        Err(_) => bytes
    }

drop_trailing_space : List(U8) -> List(U8)
drop_trailing_space = |bytes| {
    n = List.len(bytes)
    if n == 0 {
        bytes
    } else {
        match List.get(bytes, n - 1) {
            Ok(b) =>
                if b == 32 or b == 9 {
                    drop_trailing_space(List.sublist(bytes, { start: 0, len: n - 1 }))
                } else {
                    bytes
                }
            Err(_) => bytes
        }
    }
}

normalize_key : Str -> Str
normalize_key = |raw|
    if raw == " " {
        "x"
    } else {
        word = RocText.text_of(drop_trailing_space(drop_leading_space(lower_bytes(Str.to_utf8(raw)))))
        if word == "a" or word == "left" or word == "arrowleft" or word == "<" { "a" }
        else if word == "d" or word == "right" or word == "arrowright" or word == ">" { "d" }
        else if word == "x" or word == "hold" or word == "release" or word == "space" { "x" }
        else if word == "z" or word == "roll" or word == "reroll" { "z" }
        else if word == "b" or word == "bank" { "b" }
        else if word == "next" or word == "new" or word == "reset" { word }
        else if word == "m" or word == "mode" or word == "charter" { "m" }
        else if word == "harbor" or word == "mode:harbor" { "mode:harbor" }
        else if word == "channel" or word == "mode:channel" { "mode:channel" }
        else if word == "tempest" or word == "mode:tempest" { "mode:tempest" }
        else if word == "h" or word == "help" { "h" }
        else if word == "l" or word == "legend" { "l" }
        else if word == "i" or word == "hint" { "i" }
        else if word == "u" or word == "undo" { "u" }
        else if word == "r" or word == "lock" { "r" }
        else if word == "c" or word == "clear" { "c" }
        else if word == "t" or word == "tack" or word == "nudge" { "t" }
        else if word == "s" or word == "scout" or word == "sonar" or word == "peek" { "s" }
        else { word }
    }

# A refusal returns to the board so its NOTICE is always visible, even when
# the command was typed while a help/legend/hint panel was open.
refuse : Model, Str -> Model
refuse = |m, code| { ..m, notice: code, panel: "board" }

is_gameplay_key : Str -> Bool
is_gameplay_key = |key|
    key == "a" or key == "d" or key == "x" or key == "z" or key == "b"
        or key == "t" or key == "s" or key == "r" or key == "c" or key == "u"
        or key == "1" or key == "2" or key == "3" or key == "4" or key == "5"

# reset/next preserve the setup (seed / charter mode); mode keeps the seed.
# Every other command either visibly acts or is refused with a NOTICE.
update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, raw_key| {
    key = normalize_key(raw_key)
    if key == "reset" { init_mode(m.seed, m.mode) }
    else if key == "new" or key == "next" { init_mode((m.seed + 1) % 6000, m.mode) }
    else if key == "m" { { ..init_mode(m.seed, (m.mode + 1) % 3), notice: "mode" } }
    else if key == "mode:harbor" { { ..init_mode(m.seed, 0), notice: "mode" } }
    else if key == "mode:channel" { { ..init_mode(m.seed, 1), notice: "mode" } }
    else if key == "mode:tempest" { { ..init_mode(m.seed, 2), notice: "mode" } }
    else if key == "h" { toggle_panel(m, "help") }
    else if key == "l" { toggle_panel(m, "legend") }
    else if key == "i" {
        # Paid hint: closing an open panel is free, a finished run may read
        # the advisor for free, otherwise opening costs 1 Hint token (500).
        if m.panel == "hint" { { ..m, panel: "board" } }
        else if m.phase != "in_progress" { toggle_panel(m, "hint") }
        else if m.hints == 0 { refuse(m, "hint-none") }
        else { apply_action_code(m, 500) }
    }
    else if m.phase != "in_progress" {
        if is_gameplay_key(key) { refuse(m, "finished") } else { refuse(m, "unknown") }
    }
    else if key == "u" { undo_last(m) }
    else if key == "a" { { ..m, pos: (m.pos + 4) % 5, panel: "board", notice: "" } }
    else if key == "d" { { ..m, pos: (m.pos + 1) % 5, panel: "board", notice: "" } }
    else if key == "1" or key == "2" or key == "3" or key == "4" or key == "5" {
        slot = if key == "1" { 0 } else if key == "2" { 1 } else if key == "3" { 2 } else if key == "4" { 3 } else { 4 }
        { ..m, pos: slot, panel: "board", notice: "" }
    }
    else if key == "x" {
        flag = bit(m.pos)
        mask = if held(m.held, m.pos) { m.held - flag } else { m.held + flag }
        { ..m, held: mask, panel: "board", notice: "" }
    }
    else if key == "r" {
        mask = auto_lock_mask(m.dice)
        if mask == m.held { refuse(m, "lock-none") } else { { ..m, held: mask, panel: "board", notice: "" } }
    }
    else if key == "c" {
        if m.held == 0 { refuse(m, "clear-none") } else { { ..m, held: 0, panel: "board", notice: "" } }
    }
    else if key == "t" {
        if m.tacks == 0 { refuse(m, "tack-none") }
        else if die_at(m.dice, m.pos) >= 6 { refuse(m, "tack-six") }
        else { apply_action_code(m, 300 + m.pos) }
    }
    else if key == "s" {
        if m.scouts == 0 { refuse(m, "scout-none") }
        else if m.intel != "" { refuse(m, "scout-active") }
        else { apply_action_code(m, 400) }
    }
    else if key == "b" {
        if cargo(m) == 0 { refuse(m, "bank-none") } else { apply_action_code(m, 200) }
    }
    else if key == "z" {
        if m.held >= 31 { refuse(m, "roll-held") } else { apply_action_code(m, 100 + m.held) }
    }
    else { refuse(m, "unknown") }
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
    gap = RocNum.sub_floor(width, str_len(clipped))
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

view_help : Model -> Str
view_help = |m| {
    cfg = mode_config(m.mode)
    join_lines([
        box_border,
        box_line("FLEET FIVE - HELP   [${cfg.label}]   (press H to return)"),
        box_border,
        box_line("GOAL: Bank the quota cargo before your voyages run out."),
        box_line("Each ship needs Ship(6), Captain(5), Crew(4) in one hand;"),
        box_line("the other two dice score their sum as cargo (dupes count!)."),
        box_line("Bonus raises Rating/Rank/Grade only - quota counts cargo."),
        box_border,
        box_line("A/D, </>, left/right, 1-5 : Move cursor across the 5 dice"),
        box_line("X / Space / hold/release  : Hold or release die under cursor"),
        box_line("Z / roll / reroll   : Reroll all unheld dice (3 rolls/voyage)"),
        box_line("B / bank            : Bank a complete ship early (earns bonus)"),
        box_line("T / tack            : Helm Tack (+1 on cursor die, costs 1 Tack)"),
        box_line("S / scout / sonar   : Sonar peek at next 5 draws (0 RNG used)"),
        box_line("R / lock            : Auto-lock needed 6/5/4 (+ high cargo)"),
        box_line("C / clear           : Release all held dice"),
        box_line("U / undo            : Revert roll/bank/tack (never scout/hint; capped)"),
        box_line("I / hint            : Paid tactical advisor (costs 1 Hint token)"),
        box_line("L / legend          : Symbols, modes, winds and rank ladder"),
        box_line("M / mode            : Cycle Harbor -> Channel -> Tempest"),
        box_line("                    (restarts the run, keeps the seed)"),
        box_line("harbor/channel/tempest : Jump to that charter (restarts run)"),
        box_line("RESET / NEXT        : Replay same seed+charter / seed + 1"),
        box_line("Words are case-insensitive; refused commands show a NOTICE."),
        box_line("Buttons: [left] [right] [hold] [roll] [bank] [tack] [scout]"),
        box_line("Buttons: [lock] [clear] [undo] [hint] [help] [mode] [reset] [next]"),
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
        box_line("Charters:  Harbor  = 3 voy, quota 14, 2 Tack/Scout/Hint/Undo, Sloop"),
        box_line("           Channel = 4 voy, quota 22, 2 Tack/Scout/Hint/Undo, Brig"),
        box_line("           Tempest = 5 voy, quota 30, 3 Tack/Hint/Undo, Frigate"),
        box_line("Beat the rival target cargo for +3 bonus at the end."),
        box_border,
        box_line("Winds:     Calm (standard) | Tailwind (+1 bonus on landed ship)"),
        box_line("           Headwind (+2 if <=2 rolls) | Fogbank (use S sonar)"),
        box_line("           Kingtide (+2 bonus if cargo >= 8)"),
        box_border,
        box_line("Ranks (Rating = Cargo + Bonus):"),
        box_line("  0-9 Deckhand   10-17 Mate      18-25 Bosun"),
        box_line("  26-34 Captain  35-44 Commodore 45+   Admiral"),
        box_line("Grades: S/A/B delivered (quota+6/+3/met), C/D/F short."),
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
        box_line("Tokens: Tack ${m.tacks.to_str()} | Scout ${m.scouts.to_str()} | Hint ${m.hints.to_str()} left (paid) | Undo ${RocNum.sub_floor(cfg.undos, m.undos).to_str()} left"),
        box_line("Early bank bonus: Roll 1 = +2 | Roll 2 = +1 | Perfect fleet = +3"),
        box_border,
    ])
}

view_board : Model -> Str
view_board = |m| {
    cfg = mode_config(m.mode)
    current = if m.voyages >= cfg.voyages { cfg.voyages } else { m.voyages + 1 }
    cur_idx = if m.voyages >= cfg.voyages { RocNum.sub_floor(cfg.voyages, 1) } else { m.voyages }
    wind = voyage_wind(m.seed, m.mode, cur_idx)
    rating = rating_of(m)
    rank = rank_name(rating)
    rival = simulate_rival(m.seed, m.mode, m.voyages)
    rival_target = simulate_rival(m.seed, m.mode, cfg.voyages).total
    marker = |die| if aboard(m, die) { "+" } else { "-" }
    pts = cargo(m)
    header = "FLEET FIVE [${cfg.label}] Seed ${m.seed.to_str()}  Cargo ${m.score.to_str()}/${cfg.quota.to_str()}  Rating ${rating.to_str()} (${rank})"
    goal = "GOAL: Bank ${cfg.quota.to_str()} cargo in ${cfg.voyages.to_str()} voyages - each ship needs 6+5+4, other 2 = cargo"
    sub1 = "Voy ${current.to_str()}/${cfg.voyages.to_str()} ${pad_right(ship_name(cur_idx), 9)} Roll ${m.rolls.to_str()}/3  Wind:${pad_right(wind, 8)} | Tack:${m.tacks.to_str()} Scout:${m.scouts.to_str()} Hint:${m.hints.to_str()} Undo:${RocNum.sub_floor(cfg.undos, m.undos).to_str()}"
    sub2 = "Rival ${pad_right(cfg.rival_name, 12)} ${pad_right(rival.total.to_str(), 2)} (${rival.ships.to_str()} ships) Target:${rival_target.to_str()} | Best:${m.best_streak.to_str()} High:${m.high_cargo.to_str()} Eff:${fmt_x10(efficiency_x10(m))}"
    left_labels = " D1     D2     D3     D4     D5  "
    mid_head = "ROLES      "
    right_head = "FLEET STATUS"
    r1 = "${pad_right(left_labels, 36)} | ${pad_right(mid_head, 12)} | ${right_head}"
    r2 = "${pad_right(".---.  .---.  .---.  .---.  .---.", 36)} | [${marker(6)}] Ship  6  | ${fleet_row(m, 0)}"
    r3 = "${pad_right(dice_row_box(m), 36)} | [${marker(5)}] Capt  5  | ${fleet_row(m, 1)}"
    r4 = "${pad_right("'---'  '---'  '---'  '---'  '---'", 36)} | [${marker(4)}] Crew  4  | ${fleet_row(m, 2)}"
    r5 = "${pad_right(flags_row(m), 36)} | Cargo: ${pad_right(pts.to_str(), 5)} | ${fleet_row(m, 3)}"
    r6 = "${pad_right(cursor_row(m), 36)} | Hold:  ${count_held(m.held).to_str()}/5  | ${fleet_row(m, 4)}"
    need = RocNum.sub_floor(cfg.quota, m.score)
    rolls_left = if m.phase == "in_progress" { RocNum.sub_floor(3, m.rolls) } else { 0 }
    missing = missing_roles_text(m.dice)
    projected = m.score + pts
    need_after_bank = RocNum.sub_floor(cfg.quota, projected)
    next_seed = (m.seed + 1) % 6000
    feedback =
        if m.phase == "delivered" { "*** DELIVERED *** Grade ${grade_of(m)} Cargo ${m.score.to_str()}/${cfg.quota.to_str()}! Press next for seed ${next_seed.to_str()}." }
        else if m.phase == "short" { "*** SHORT *** Grade ${grade_of(m)} Cargo ${m.score.to_str()}/${cfg.quota.to_str()} - need ${need.to_str()} more. Press next for seed ${next_seed.to_str()}." }
        else if need == 0 { "Quota met (${m.score.to_str()}/${cfg.quota.to_str()}) | Rolls left: ${rolls_left.to_str()} | Missing: ${missing}" }
        else { "Need ${need.to_str()} more cargo | Rolls left: ${rolls_left.to_str()} | Missing: ${missing}" }
    bank_line =
        if m.phase != "in_progress" { "Bank preview: none (run finished) - next=new seed, reset=replay" }
        else if pts > 0 { "Bank preview: +${pts.to_str()} -> ${projected.to_str()}/${cfg.quota.to_str()} (need ${need_after_bank.to_str()} more after bank)" }
        else { "Bank preview: none - missing ${missing} (need 6/5/4)" }
    final_voyage = m.voyages + 1 >= cfg.voyages
    advice =
        if m.phase == "delivered" { "Grade ${grade_of(m)}! Press next, reset, or mode for a harder charter." }
        else if m.phase == "short" { "Grade ${grade_of(m)}. Press next/reset to retry, mode to change charter." }
        else if pts > 0 and final_voyage and projected < cfg.quota { "Do NOT bank ${pts.to_str()} yet - that ends short; need ${need.to_str()} this voyage." }
        else if pts > 0 and m.held == 31 { "All held. Bank ${pts.to_str()} or release a die." }
        else if pts > 0 { "Bank ${pts.to_str()} cargo or risk a roll." }
        else if m.held == 31 { "Release a die to roll again." }
        else { "Hint: press [hint] (paid, ${m.hints.to_str()} left) for tactical advice." }
    status_line = if m.intel != "" { "${m.last} | ${m.intel}" } else { m.last }
    danger = danger_text(m)
    notice = notice_text(m)
    head_lines = [
        box_border,
        box_line(header),
        box_line(goal),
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
        box_line(feedback),
        box_line(bank_line),
    ]
    alert_lines =
        List.concat(
            if danger == "" { [] } else { [box_line(danger)] },
            if notice == "" { [] } else { [box_line("NOTICE: ${notice}")] },
        )
    foot_lines = [
        box_border,
        box_line("Buttons: [left] [right] [hold] [roll] [bank] [tack] [scout]"),
        box_line("Buttons: [lock] [clear] [undo] [hint] [help] [mode] [reset] [next]"),
        box_line("Keys: A/D move X hold Z roll B bank T tack S scout R lock C clear"),
        box_line("U undo I hint H help L legend M mode RESET replay NEXT next seed"),
        box_border,
    ]
    join_lines(List.concat(List.concat(head_lines, alert_lines), foot_lines))
}

view : Model -> Str
view = |m|
    if m.panel == "help" { view_help(m) }
    else if m.panel == "legend" { view_legend(m) }
    else if m.panel == "hint" { view_hint(m) }
    else { view_board(m) }

# ---- Records JSON ----------------------------------------------------------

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
    cfg = mode_config(m.mode)
    rating = rating_of(m)
    rank = rank_name(rating)
    rival = simulate_rival(m.seed, m.mode, m.voyages)
    summary = "Fleet Five [${cfg.slug}] ${m.phase}, ${m.score.to_str()} cargo (rating ${rating.to_str()}) from ${m.ships.to_str()} ships"
    result = "{\"app_id\":\"fleet-five\",\"result_kind\":\"completion\",\"players\":[\"skipper\"],\"score\":${m.score.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    "{\"voyages\":${m.voyages.to_str()},\"ships\":${m.ships.to_str()},\"score\":${m.score.to_str()},\"bonus\":${m.bonus.to_str()},\"rating\":${rating.to_str()},\"rank\":\"${rank}\",\"grade\":\"${grade_of(m)}\",\"cargo\":${cargo(m).to_str()},\"roll\":${m.rolls.to_str()},\"total_rolls\":${m.total_rolls.to_str()},\"mode\":\"${cfg.slug}\",\"quota\":${cfg.quota.to_str()},\"streak\":${m.streak.to_str()},\"best_streak\":${m.best_streak.to_str()},\"high_cargo\":${m.high_cargo.to_str()},\"tacks_left\":${m.tacks.to_str()},\"scouts_left\":${m.scouts.to_str()},\"hints_left\":${m.hints.to_str()},\"undos_left\":${RocNum.sub_floor(cfg.undos, m.undos).to_str()},\"rival_score\":${rival.total.to_str()},\"rival_target\":${simulate_rival(m.seed, m.mode, cfg.voyages).total.to_str()},\"efficiency_x10\":${efficiency_x10(m).to_str()},\"app_result\":${result}}"
}

# ---- Parsing, playback & canonical F1/F2/F3 snapshots ----------------------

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

# Snapshot formats (all verified by exact round-trip on restore):
#   F1<seed+1000:4><path><pos:1><held+100:3>            classic Harbor
#   F2<mode:1><seed+1000:4><path><pos:1><held+100:3>    other charters / Tack / Scout
#   F3<mode:1><seed+1000:4><path><pos:1><held+100:3><notice:1><panel:1><undos:1>
# F1/F2 are emitted byte-identically to before whenever the state carries no
# notice, board panel, no spent undos, and full hints, so every legacy save
# still restores to the exact same model. F3 is additive: it only appears for
# states F1/F2 could not represent (a refusal NOTICE, an open panel, a spent
# undo, or a spent hint). A spent hint needs F3 even though path code 500
# replays the token count: replaying 500 also reopens the hint panel, so a
# hint that was paid for and then closed (or followed by a cursor/hold move)
# would restore with the wrong panel under F2; the F3 tail pins panel/notice/
# undos while the path pins the hint count.
# Notice codes are one char (0-9, a-i) so the F3 tail stays fixed-width:
# <notice:1><panel:1><undos:1>.
notice_code_char : Str -> Str
notice_code_char = |notice|
    if notice == "unknown" { "1" }
    else if notice == "bank-none" { "2" }
    else if notice == "roll-held" { "3" }
    else if notice == "tack-six" { "4" }
    else if notice == "tack-none" { "5" }
    else if notice == "scout-none" { "6" }
    else if notice == "scout-active" { "7" }
    else if notice == "undo-empty" { "8" }
    else if notice == "undo-none" { "9" }
    else if notice == "clear-none" { "a" }
    else if notice == "lock-none" { "b" }
    else if notice == "finished" { "c" }
    else if notice == "restore" { "d" }
    else if notice == "mode" { "e" }
    else if notice == "undo-done" { "f" }
    else if notice == "hint-none" { "g" }
    else if notice == "undo-scout" { "h" }
    else if notice == "undo-hint" { "i" }
    else { "0" }

notice_of_byte : U8 -> Str
notice_of_byte = |b|
    if b == 48 { "" }
    else if b == 49 { "unknown" }
    else if b == 50 { "bank-none" }
    else if b == 51 { "roll-held" }
    else if b == 52 { "tack-six" }
    else if b == 53 { "tack-none" }
    else if b == 54 { "scout-none" }
    else if b == 55 { "scout-active" }
    else if b == 56 { "undo-empty" }
    else if b == 57 { "undo-none" }
    else if b == 97 { "clear-none" }
    else if b == 98 { "lock-none" }
    else if b == 99 { "finished" }
    else if b == 100 { "restore" }
    else if b == 101 { "mode" }
    else if b == 102 { "undo-done" }
    else if b == 103 { "hint-none" }
    else if b == 104 { "undo-scout" }
    else if b == 105 { "undo-hint" }
    else { "invalid" }

panel_code : Str -> U64
panel_code = |panel|
    if panel == "help" { 1 }
    else if panel == "legend" { 2 }
    else if panel == "hint" { 3 }
    else { 0 }

panel_of_code : U64 -> Str
panel_of_code = |code|
    if code == 1 { "help" }
    else if code == 2 { "legend" }
    else if code == 3 { "hint" }
    else { "board" }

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
    cfg = mode_config(m.mode)
    pbytes = Str.to_utf8(m.path)
    plen = List.len(pbytes)
    tail = "${(m.seed + 1000).to_str()}${m.path}${m.pos.to_str()}${(m.held + 100).to_str()}"
    if m.notice != "" or m.panel != "board" or m.undos > 0 or m.hints < cfg.hints {
        "F3${m.mode.to_str()}${tail}${notice_code_char(m.notice)}${panel_code(m.panel).to_str()}${m.undos.to_str()}"
    } else if m.mode == 0 and plen <= 18 and !has_extended_code(pbytes, 0, plen) {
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

# A non-empty save that fails validation restarts at seed 0 with a visible
# NOTICE instead of silently discarding the player's game. An empty save is
# the host's fresh-start signal and stays a plain init(0).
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
    prefix = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
    fallback = if text == "" { init(0) } else { { ..init(0), notice: "restore" } }
    if prefix == "F1" and n >= 10 and n <= 28 and n % 3 == 1 {
        seed_code = number(bytes, 2, 4)
        if seed_code < 1000 or seed_code >= 7000 {
            fallback
        } else {
            seed = seed_code - 1000
            played = replay_codes(init_mode(seed, 0), bytes, 6, n - 4)
            result = arrange(played, number(bytes, n - 4, 1), number(bytes, n - 3, 3))
            if snapshot(result) == text { result } else { fallback }
        }
    } else if prefix == "F2" and n >= 11 and n <= 116 and n % 3 == 2 {
        mode = number(bytes, 2, 1)
        seed_code = number(bytes, 3, 4)
        if mode > 2 or seed_code < 1000 or seed_code >= 7000 {
            fallback
        } else {
            seed = seed_code - 1000
            played = replay_codes(init_mode(seed, mode), bytes, 7, n - 4)
            result = arrange(played, number(bytes, n - 4, 1), number(bytes, n - 3, 3))
            snap = snapshot(result)
            # Sibling-era saves wrote every spent-hint state as F2 (path code
            # 500 replays the token count, and panel "hint" when it is last);
            # the union writes those states as F3, so accept the F2 spelling
            # only when it is exactly the canonical seed/path/pos/held tail
            # of the replayed state and F3 differs solely by the spent hint.
            legacy_spent_hint =
                result.notice == "" and result.undos == 0
                    and result.hints < mode_config(result.mode).hints
                    and List.len(Str.to_utf8(snap)) == n + 3
                    and List.sublist(Str.to_utf8(snap), { start: 3, len: n - 3 }) == List.sublist(bytes, { start: 3, len: n - 3 })
            if snap == text or legacy_spent_hint { result } else { fallback }
        }
    } else if prefix == "F3" and n >= 14 and n <= 125 and n % 3 == 2 {
        mode = number(bytes, 2, 1)
        seed_code = number(bytes, 3, 4)
        notice_c =
            match List.get(bytes, n - 3) {
                Ok(b) => notice_of_byte(b)
                Err(_) => "invalid"
            }
        panel_c = number(bytes, n - 2, 1)
        undos_c = number(bytes, n - 1, 1)
        if mode > 2 or seed_code < 1000 or seed_code >= 7000 or notice_c == "invalid" or panel_c > 3 or undos_c > 3 {
            fallback
        } else {
            seed = seed_code - 1000
            played = replay_codes(init_mode(seed, mode), bytes, 7, n - 7)
            arranged = arrange(played, number(bytes, n - 7, 1), number(bytes, n - 6, 3))
            result = { ..arranged, notice: notice_c, panel: panel_of_code(panel_c), undos: undos_c }
            if snapshot(result) == text { result } else { fallback }
        }
    } else {
        fallback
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

# ---- Authored tests (51 expects) -------------------------------------------

# 1. Init hand; refused bank/unknown input changes nothing but the NOTICE
# (updated: the old expect encoded silent refusal as exact model equality)
expect {
    refused_bank = update(init(0), 1, "b")
    refused_unknown = play(init(0), "b?")
    init(0).dice == [2, 5, 3, 5, 5]
        and refused_bank.notice == "bank-none" and refused_bank.dice == init(0).dice
        and refused_unknown.notice == "unknown" and refused_unknown.dice == init(0).dice
        and refused_unknown.score == 0 and refused_unknown.path == ""
        and Str.contains(view(refused_unknown), "NOTICE: Unknown command")
}

# 2. Lock-all guard: roll is refused with a NOTICE, dice unchanged; both the
# locked state (F1) and the refusal state (F3) round-trip exactly
# (updated: old expect encoded the silent no-op)
expect {
    locked = play(init(0), "xdxdxdxdx")
    refused = play(locked, "z")
    locked.held == 31 and restore(snapshot(locked)) == locked
        and refused.notice == "roll-held" and refused.dice == locked.dice
        and refused.rolls == locked.rolls and restore(snapshot(refused)) == refused
        and Str.contains(view(refused), "NOTICE: Cannot roll")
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

# 6. Completed round-trip; post-finish gameplay is refused with a NOTICE and
# cannot change the result (updated: old expect encoded the silent lock)
expect {
    after = play(flotilla, "dxzb")
    restore(snapshot(flotilla)) == flotilla
        and after.notice == "finished" and after.phase == "delivered"
        and after.score == 15 and after.dice == flotilla.dice
        and restore(snapshot(after)) == after
}

# 7. Original records score & reset (oracle: baseline spec)
expect Str.contains(records(flotilla), "\"score\":15") and update(flotilla, 1, "reset") == init(0)

# 8. Original seed wrapping & reset preserves seed (oracle: baseline spec)
expect update(play(init(7000), "xz"), 1, "reset") == init(7000)

# 9. Malformed F1 falls back to seed 0 with a visible restore NOTICE
# (updated: old expect encoded the silent discard)
expect restore("F110012000100").seed == 0 and restore("F110012000100").notice == "restore"
    and restore("F110015100").seed == 0 and restore("F110015100").notice == "restore"
    and Str.contains(view(restore("F110015100")), "NOTICE: Save not recognized")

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
    update(on_six, 1, "t").notice == "tack-six" and update(on_six, 1, "t").tacks == 2
        and update(on_six, 1, "t").dice == on_six.dice
        and update(no_tack, 1, "t").notice == "tack-none" and update(no_tack, 1, "t").dice == no_tack.dice
}

# 16. Scout consumes 1 token, keeps rng unchanged; re-scouting while the peek
# is active is refused and keeps the token; guards at 0 (zero-draw peek)
# (updated: old expect encoded burning both tokens for identical intel)
expect {
    s0 = init(0)
    s1 = update(s0, 1, "s")
    s2 = update(s1, 1, "s")
    rolled = update(s2, 1, "z")
    s3 = update(rolled, 1, "s")
    s4 = update(s3, 1, "z")
    s5 = update(s4, 1, "s")
    s1.rng == s0.rng and s1.scouts == 1 and Str.contains(s1.intel, "Sonar next 5:")
        and s2.notice == "scout-active" and s2.scouts == 1 and s2.intel == s1.intel
        and s3.scouts == 0 and Str.contains(s3.intel, "Sonar next 5:")
        and s5.notice == "scout-none" and s5.scouts == 0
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

# 19. Undo reverses roll, tack, and bank; empty undo and scout-peek undo are
# refused with a NOTICE (updated: old expect encoded the silent no-op and a
# refunded scout token)
expect {
    s0 = init(0)
    tacked = play(s0, "ddt")
    scouted = play(s0, "s")
    rolled = play(s0, "dxz")
    banked = play(s0, "dxzb")
    update(s0, 1, "u").notice == "undo-empty" and update(s0, 1, "u").dice == s0.dice
        and update(tacked, 1, "u").dice == s0.dice
        and update(tacked, 1, "u").tacks == 2
        and update(scouted, 1, "u").scouts == 1
        and update(scouted, 1, "u").notice == "undo-scout"
        and update(scouted, 1, "u").path == scouted.path
        and update(scouted, 1, "u").undos == 0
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
        and update(play(t, "dxz"), 1, "reset") == init_mode(55, 2)
}

# 21. Mode configs escalate cleanly (oracle: quota & voyage table)
expect {
    h = mode_config(0)
    c = mode_config(1)
    t = mode_config(2)
    h.voyages == 3 and h.quota == 14 and h.hints == 2
        and c.voyages == 4 and c.quota == 22 and c.hints == 2
        and t.voyages == 5 and t.quota == 30 and t.tacks == 3 and t.hints == 3
}

# 22. Channel & Tempest F2 snapshot round-trip (oracle: canonical encoding)
expect {
    ch = play(init_mode(77, 1), "sddtz")
    tp = play(init_mode(99, 2), "rzt")
    Str.contains(snapshot(ch), "F21") and restore(snapshot(ch)) == ch
        and Str.contains(snapshot(tp), "F22") and restore(snapshot(tp)) == tp
}

# 23. Malformed F2/F3 & corrupt saves fail closed to seed 0 with a restore
# NOTICE; only the empty host fresh-start signal is a plain init(0)
# (updated: old expect encoded the silent discard)
expect restore("garbage").notice == "restore" and restore("garbage").seed == 0
    and restore("") == init(0)
    and restore("F2910000100").notice == "restore"
    and restore("F21100a0100").notice == "restore"
    and restore("F201000").notice == "restore"
    and restore("F2010003050100").notice == "restore"
    and restore("F2010003003003000100").notice == "restore"
    and restore("F110003000100").notice == "restore"
    and restore("F3010000100zz").notice == "restore"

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
        and update(mi, 1, "i").panel == "board" and update(mi, 1, "i").hints == 1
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
expect wants(init(0)) == "{}"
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

# 36. GOAL line, verbatim Buttons rows and live feedback: need-N, rolls left,
# missing roles, bank preview (seed 0 opens [2,5,3,5,5], roll 1 of 3, 0/14)
# (updated: old button labels were not valid verbatim input)
expect {
    board = view(init(0))
    ready_board = view(play(init(0), "dxz"))
    Str.contains(board, "GOAL: Bank 14 cargo in 3 voyages")
        and Str.contains(board, "Buttons: [left] [right] [hold] [roll] [bank] [tack] [scout]")
        and Str.contains(board, "Buttons: [lock] [clear] [undo] [hint] [help] [mode] [reset] [next]")
        and Str.contains(board, "Target:7")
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

# 39. Every Buttons label works verbatim as input (oracle: deck sends label
# text; each label must act, preserving seed/charter setup where promised)
expect {
    ready = play(init(0), "dxz")
    rolled = update(init(0), 1, "roll")
    update(init(0), 1, "left").pos == 4
        and update(init(0), 1, "right").pos == 1
        and held(update(init(0), 1, "hold").held, 0)
        and rolled.rolls == 2
        and update(ready, 1, "bank").voyages == 1
        and update(init(0), 1, "tack").tacks == 1
        and update(init(0), 1, "scout").scouts == 1
        and update(init(0), 1, "lock").held != 0
        and update(update(init(0), 1, "hold"), 1, "clear").held == 0
        and update(rolled, 1, "undo").rolls == 1
        and update(init(0), 1, "hint").panel == "hint"
        and update(init(0), 1, "hint").hints == 1
        and update(init(0), 1, "help").panel == "help"
        and update(init(0), 1, "mode").mode == 1
        and update(ready, 1, "reset") == init(0)
        and update(ready, 1, "next") == init(1)
}

# 40. Word input: case/whitespace-insensitive, digits pick a die, and unknown
# words are refused whole - never decomposed into single-key commands
expect {
    ready = play(init(0), "dxz")
    update(init(0), 1, "  HOLD  ").held == 1
        and update(init(0), 1, "Roll").rolls == 2
        and update(ready, 1, " bank ").voyages == 1
        and update(init(0), 1, "3").pos == 2
        and update(init(0), 1, "bankrupt").notice == "unknown"
        and update(init(0), 1, "bankrupt").voyages == 0
        and update(init(0), 1, "xyz").notice == "unknown"
        and update(init(0), 1, "xyz").held == 0
        and update(init(0), 1, "rollz").notice == "unknown"
        and update(init(0), 1, "rollz").rolls == 1
        and update(init(0), 1, "9").notice == "unknown"
        and update(init(0), 1, "go left").notice == "unknown"
}

# 41. Lose played to completion in every charter (oracle: LCG simulation of
# the all-roll tape - Harbor 5/14, Channel 5/22, Tempest 12/30, all short),
# then next/reset escape the finished state preserving the charter
expect {
    lost_h = play(init(0), "zzzzzz")
    lost_c = play(init_mode(0, 1), "zzzzzzzz")
    lost_t = play(init_mode(0, 2), "zzzzzzzzzz")
    lost_h.phase == "short" and lost_h.score == 5 and lost_h.ships == 1
        and Str.contains(view(lost_h), "*** SHORT *** Grade F")
        and lost_c.phase == "short" and lost_c.score == 5 and lost_c.voyages == 4
        and lost_t.phase == "short" and lost_t.score == 12 and lost_t.voyages == 5
        and update(lost_c, 1, "next") == init_mode(1, 1)
        and update(lost_t, 1, "reset") == init_mode(0, 2)
        and restore(snapshot(lost_h)) == lost_h
        and view_ok(lost_h) and view_ok(lost_t)
}

# 42. Win played to completion shows grade + records grade/undos/rival target
# (oracle: seed-zero route delivers 15/14 = grade B; rival target is 7)
expect {
    grade_of(flotilla) == "B"
        and Str.contains(view(flotilla), "*** DELIVERED *** Grade B")
        and Str.contains(records(flotilla), "\"grade\":\"B\"")
        and Str.contains(records(flotilla), "\"undos_left\":2")
        and Str.contains(records(flotilla), "\"hints_left\":2")
        and Str.contains(records(flotilla), "\"rival_target\":7")
        and grade_of({ ..init(0), phase: "delivered", score: 20 }) == "S"
        and grade_of({ ..init(0), phase: "delivered", score: 17 }) == "A"
        and grade_of({ ..init(0), phase: "short", score: 11 }) == "C"
        and grade_of({ ..init(0), phase: "short", score: 7 }) == "D"
        and grade_of(init(0)) == "-"
}

# 43. Remaining refusal notices: clear/lock with nothing to do (oracle: a
# refused command must say why instead of silently doing nothing)
expect {
    no_roles = { ..init(0), dice: [1, 2, 3, 1, 2], held: 0 }
    update(init(0), 1, "clear").notice == "clear-none"
        and update(no_roles, 1, "lock").notice == "lock-none"
        and update(no_roles, 1, "lock").held == 0
        and Str.contains(view(update(init(0), 1, "c")), "NOTICE: Nothing held to clear")
        and view_ok(update(init(0), 1, "c"))
}

# 44. DANGER warnings: unreachable quota, last roll, unheld unique role, and
# banking into a guaranteed short delivery (oracle: max cargo/voyage is 12)
expect {
    unreachable = { ..init(0), voyages: 2, score: 0 }
    last_roll = { ..init(0), rolls: 2 }
    risky = { ..init(0), dice: [6, 5, 4, 2, 2], held: 0 }
    bank_short = { ..init(0), voyages: 2, score: 10, dice: [6, 5, 4, 1, 1], rolls: 1 }
    Str.contains(view(unreachable), "DANGER: quota unreachable - max 12/14")
        and Str.contains(view(last_roll), "DANGER: LAST ROLL, missing Ship(6) Crew(4)")
        and Str.contains(view(risky), "DANGER: rolling may lose the only Ship(6)")
        and Str.contains(view(bank_short), "Do NOT bank 2 yet - that ends short")
        and Str.contains(compute_hint(bank_short), "ends SHORT (12/14)")
        and danger_text(init(0)) == ""
        and view_ok(unreachable) and view_ok(last_roll) and view_ok(risky)
}

# 45. Undo is capped per charter so scout/roll/undo cannot cherry-pick draws
# forever; the spent count survives snapshot/restore (no save-scum refund)
expect {
    twice = play(init(0), "zuzu")
    third = play(twice, "zu")
    restored = restore(snapshot(twice))
    twice.undos == 2 and twice.rolls == 1
        and third.notice == "undo-none" and third.rolls == 2
        and restored == twice
        and update(play(restored, "z"), 1, "u").notice == "undo-none"
        and Str.contains(view(twice), "NOTICE: Undid last action - 0 undo(s) left")
}

# 46. Legacy snapshots are byte-identical and restore exactly; F3 only appears
# for notice/panel/undo/spent-hint states F1/F2 cannot represent (F1/F2 format)
expect {
    ready = play(init(0), "dxz")
    help_open = update(init(0), 1, "help")
    snapshot(ready) == "F110001021102"
        and restore("F110001021102") == ready
        and snapshot(init_mode(7, 1)) == "F2110070100"
        and restore("F2110070100") == init_mode(7, 1)
        and snapshot(flotilla) == "F110001022001061061121280100"
        and restore(snapshot(help_open)) == help_open
        and Str.contains(snapshot(help_open), "F3")
        and restore(snapshot(update(init(0), 1, "mode"))) == update(init(0), 1, "mode")
}

# 47. Mode switch keeps the seed, announces the restart, and reset/next keep
# the charter (setup is never silently dropped)
expect {
    switched = update(play(init(9), "dxz"), 1, "mode")
    switched.mode == 1 and switched.seed == 9 and switched.notice == "mode"
        and Str.contains(view(switched), "NOTICE: Charter CHANNEL - run restarted, seed kept")
        and update(init(9), 1, "tempest").mode == 2
        and update(init_mode(9, 2), 1, "harbor").mode == 0
        and update(play(init_mode(9, 2), "z"), 1, "reset") == init_mode(9, 2)
        and update(play(init_mode(9, 2), "z"), 1, "next") == init_mode(10, 2)
        and view_ok(switched)
}

# 48. Roll/bank feedback names the hand and the missing roles; a scoreless
# voyage says which role was missing (oracle: seed 0 hands from the LCG)
expect {
    rolled = update(init(0), 1, "z")
    settled = play(init(0), "zz")
    Str.contains(rolled.last, "Rolled 26412 - missing Capt(5)")
        and Str.contains(settled.last, "Cargo +0 (missing Ship(6))")
        and restore(snapshot(rolled)) == rolled
        and restore(snapshot(settled)) == settled
}

# 49. Paid hint lifecycle: opening costs 1 token (Harbor/Channel 2, Tempest 3),
# closing is free, exhaustion is refused with a NOTICE, a finished run reads
# for free, and the board no longer leaks the tactical advice (oracle: sibling
# paid-hint semantics on the WI notice/panel system)
expect {
    h1 = update(init(0), 1, "hint")
    closed = update(h1, 1, "hint")
    h2 = update(closed, 1, "hint")
    denied = update(update(h2, 1, "hint"), 1, "hint")
    h1.hints == 1 and h1.panel == "hint" and h1.path == "500"
        and closed.hints == 1 and closed.panel == "board"
        and h2.hints == 0 and h2.panel == "hint"
        and denied.hints == 0 and denied.panel == "board"
        and denied.notice == "hint-none"
        and Str.contains(view(denied), "NOTICE: No paid hints left")
        and init_mode(0, 1).hints == 2 and init_mode(0, 2).hints == 3
        and update(init(0), 1, "HiNt").hints == 1
        and update(flotilla, 1, "hint").panel == "hint"
        and update(flotilla, 1, "hint").hints == 2
        and Str.contains(view(init(0)), "paid, 2 left")
        and !Str.contains(view(init(0)), "Tack D3")
        and Str.contains(records(h1), "\"hints_left\":1")
        and view_ok(h1) and view_ok(denied)
}

# 50. Undo never refunds information already seen: scout (400) and paid hint
# (500) refusals keep the token, the path, and the undo budget; undoing a
# later roll replays past the code so the token stays spent, and the guard
# then blocks the next undo (oracle: no-refund invariant)
expect {
    scouted = update(init(0), 1, "s")
    hinted = update(init(0), 1, "i")
    scout_roll_undone = update(play(init(0), "sz"), 1, "u")
    hint_roll_undone = update(play(init(0), "iz"), 1, "u")
    update(scouted, 1, "undo").notice == "undo-scout"
        and update(scouted, 1, "undo").scouts == 1
        and update(hinted, 1, "undo").notice == "undo-hint"
        and update(hinted, 1, "undo").hints == 1
        and update(hinted, 1, "undo").path == hinted.path
        and update(hinted, 1, "undo").undos == 0
        and Str.contains(view(update(hinted, 1, "u")), "NOTICE: Undo cannot refund a paid hint")
        and scout_roll_undone.scouts == 1 and scout_roll_undone.undos == 1
        and update(scout_roll_undone, 1, "u").notice == "undo-scout"
        and hint_roll_undone.hints == 1 and hint_roll_undone.undos == 1
        and update(hint_roll_undone, 1, "u").notice == "undo-hint"
        and restore(snapshot(update(hinted, 1, "u"))) == update(hinted, 1, "u")
        and restore(snapshot(update(scouted, 1, "u"))) == update(scouted, 1, "u")
}

# 51. Spent hints survive snapshot/restore exactly via path code 500 + the F3
# tail: open, closed, cursor-moved, rolled-on, and exhausted states all
# round-trip, while full-hint legacy states stay F1/F2 (see #46) and the
# sibling-era F2 spellings of spent-hint states still restore (oracle: replay)
expect {
    h1 = update(init(0), 1, "hint")
    closed = update(h1, 1, "hint")
    moved = update(h1, 1, "d")
    rolled_on = play(init(0), "iz")
    denied = update(update(update(closed, 1, "hint"), 1, "hint"), 1, "hint")
    snapshot(h1) == "F3010005000100030"
        and restore(snapshot(h1)) == h1
        and restore("F2010005000100") == h1
        and restore("F2010005001000100") == rolled_on
        and restore(snapshot(closed)) == closed
        and restore(snapshot(moved)) == moved
        and restore(snapshot(rolled_on)) == rolled_on
        and restore(snapshot(denied)) == denied
        and denied.hints == 0 and denied.notice == "hint-none"
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
