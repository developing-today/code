# Pig Picnic: a multi-round risk-reward dice game with hot-streak bonuses,
# combo hazards, exact milestones, Golden Acorn shields, and AI rivals.
# Only packed treats are safe; hazards raid your active basket and streak.
# ABI boundary note: pure Roc game module exposing `Game.program`
# (8-callback `init`/`update`/`view`/`layout`/`records`/`wants`/`snapshot`/`restore`
# contract aligned with `pkgs/id/examples/roc-world/ABI.md` and
# `pkgs/id/examples/roc-web-wasm/ABI.md`); defines no direct host FFI exports
# (native stdio host contract lives in `pkgs/id/examples/roc-stdio/platform.roc`).
import lib.RocText
import kit.Tape
import primitives.Cohort


Rival : [Hotseat, Cautious, Greedy, Adaptive]
SettleKind : [SafePack, BustAll, BustHalf]
AiAction : [AiRoll, AiPack, AiShield]

Model : {
    difficulty : Str,
    seed : U64,
    rng : U64,
    round : U64,
    p1 : U64,
    p2 : U64,
    p1_rounds : U64,
    p2_rounds : U64,
    p1_match_score : U64,
    p2_match_score : U64,
    p1_acorns : U64,
    p2_acorns : U64,
    p1_best : U64,
    p2_best : U64,
    seat : U64,
    basket : U64,
    streak : U64,
    die : U64,
    prev_die : U64,
    shield : Bool,
    round_rolls : U64,
    total_rolls : U64,
    rival : Rival,
    exhibition : Bool,
    mode_switches : U64,
    next_starter : U64,
    turn_dice : Str,
    ledger : List(Str),
    phase : Str,
    notice : Str,
    path : Str,
}

HazardInfo : {
    pig : Bool,
    ants : Bool,
    wasp : Bool,
    count : U64,
    pct : U64,
    label : Str,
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

max_seed : U64
max_seed = 6000

max_rounds : U64
max_rounds = 3

max_round_rolls : U64
max_round_rolls = 36

max_ledger : U64
max_ledger = 12

max_path_len : U64
max_path_len = 240

max_mode_switches : U64
max_mode_switches = 10

# Full-period LCG over 6000 states. Each die face occupies 1000 states.
advance : U64 -> U64
advance = |rng| (61 * rng + 1723) % max_seed

face : U64 -> U64
face = |rng| 1 + rng / 1000

round_target : U64 -> U64
round_target = |round|
    if round == 1 { 30 }
    else if round == 2 { 35 }
    else { 40 }

rival_name : Rival -> Str
rival_name = |rival| match rival {
    Hotseat => "Hotseat 2P"
    Cautious => "Cautious AI"
    Greedy => "Greedy AI"
    Adaptive => "Adaptive AI"
}

rival_tag : Rival -> Str
rival_tag = |rival| match rival {
    Hotseat => ""
    Cautious => "(Cautious)"
    Greedy => "(Greedy)"
    Adaptive => "(Adaptive)"
}

rival_key : Rival -> Str
rival_key = |rival| match rival {
    Hotseat => "h"
    Cautious => "c"
    Greedy => "g"
    Adaptive => "d"
}

parse_rival : Str -> [Ok(Rival), Err(Str)]
parse_rival = |key|
    if key == "h" or key == "H" { Ok(Hotseat) }
    else if key == "c" or key == "C" { Ok(Cautious) }
    else if key == "g" or key == "G" { Ok(Greedy) }
    else if key == "d" or key == "D" { Ok(Adaptive) }
    else { Err("unknown") }

active_score : Model -> U64
active_score = |m| if m.seat == 1 { m.p1 } else { m.p2 }

active_acorns : Model -> U64
active_acorns = |m| if m.seat == 1 { m.p1_acorns } else { m.p2_acorns }

set_active_acorns : Model, U64 -> Model
set_active_acorns = |m, count|
    if m.seat == 1 { { ..m, p1_acorns: count } }
    else { { ..m, p2_acorns: count } }

# Hot-streak bonus added on each consecutive safe roll in a single turn.
streak_bonus : U64 -> U64
streak_bonus = |streak|
    if streak <= 2 { 0 }
    else if streak == 3 { 2 }
    else if streak == 4 { 3 }
    else { 4 }

streak_label : U64 -> Str
streak_label = |streak|
    if streak <= 1 { "calm" }
    else if streak == 2 { "warm" }
    else if streak == 3 { "HOT +2/roll" }
    else if streak == 4 { "BLAZING +3/roll" }
    else { "FEAST +4/roll" }

# Basket bonus rewards gutsy turns that pack at least 12 treats at once.
basket_bonus_for : U64 -> U64
basket_bonus_for = |basket| if basket >= 12 { 3 } else { 0 }

# Compute exact hazard probabilities for the active player's next roll.
hazard_info : Model -> HazardInfo
hazard_info = |m| {
    ants = m.prev_die == 2
    wasp = m.streak >= 4
    count = 1 + (if ants { 1 } else { 0 }) + (if wasp { 1 } else { 0 })
    pct = (count * 100) / 6
    label =
        if ants and wasp { "Pig:1 Ants:2 Wasp:3" }
        else if ants { "Pig:1 Ants:2" }
        else if wasp { "Pig:1 Wasp:3" }
        else { "Pig:1" }
    { pig: Bool.True, ants: ants, wasp: wasp, count: count, pct: pct, label: label }
}

milestone_bonus : U64, U64, U64 -> { pts : U64, match_bonus : U64, acorns : U64, note : Str }
milestone_bonus = |prev_score, raw_total, target|
    if raw_total == target {
        { pts: 0, match_bonus: 5, acorns: 1, note: "EXACT ${target.to_str()} (+5 match, +1 acorn)" }
    } else if prev_score < 20 and raw_total == 20 {
        { pts: 3, match_bonus: 0, acorns: 1, note: "Milestone 20 (+3, +1 acorn)" }
    } else if prev_score < 10 and raw_total == 10 {
        { pts: 3, match_bonus: 0, acorns: 1, note: "Milestone 10 (+3, +1 acorn)" }
    } else {
        { pts: 0, match_bonus: 0, acorns: 0, note: "" }
    }

wants : Model -> Str
wants = |_m| "{}"

init : U64 -> Model
init = |seed| {
    difficulty: "normal",
    seed: seed % max_seed,
    rng: seed % max_seed,
    round: 1,
    p1: 0,
    p2: 0,
    p1_rounds: 0,
    p2_rounds: 0,
    p1_match_score: 0,
    p2_match_score: 0,
    p1_acorns: 1,
    p2_acorns: 1,
    p1_best: 0,
    p2_best: 0,
    seat: 1,
    basket: 0,
    streak: 0,
    die: 0,
    prev_die: 0,
    shield: Bool.False,
    round_rolls: 0,
    total_rolls: 0,
    rival: Hotseat,
    exhibition: Bool.False,
    mode_switches: 0,
    next_starter: 1,
    turn_dice: "",
    ledger: [],
    phase: "in_progress",
    notice: "R1: first to 30 wins the round (best of 3). Solo? Pick an AI rival below, then Roll.",
    path: "",
}

append_die_text : Str, U64 -> Str
append_die_text = |current, die|
    if current == "" { die.to_str() } else { "${current},${die.to_str()}" }

push_ledger : List(Str), Str -> List(Str)
push_ledger = |entries, line| {
    added = List.append(entries, line)
    len = List.len(added)
    if len > max_ledger { List.drop_first(added, len - max_ledger) } else { added }
}

player_label : Model -> Str
player_label = |m|
    if m.seat == 1 { "P1" } else { "P2${rival_tag(m.rival)}" }

total_match_with_acorns : U64, U64 -> U64
total_match_with_acorns = |score, acorns| score + acorns * 2

finish_round : Model, U64, U64, Str -> Model
finish_round = |m, p1_score, p2_score, last_note| {
    p1_won_round = p1_score > p2_score
    p2_won_round = p2_score > p1_score
    p1_rounds = m.p1_rounds + (if p1_won_round { 1 } else { 0 })
    p2_rounds = m.p2_rounds + (if p2_won_round { 1 } else { 0 })
    round_summary =
        if p1_won_round { "R${m.round.to_str()} -> P1 (${p1_score.to_str()}-${p2_score.to_str()})" }
        else if p2_won_round { "R${m.round.to_str()} -> P2 (${p1_score.to_str()}-${p2_score.to_str()})" }
        else { "R${m.round.to_str()} DRAW (${p1_score.to_str()}-${p2_score.to_str()})" }
    ledger = push_ledger(m.ledger, round_summary)
    match_done = p1_rounds >= 2 or p2_rounds >= 2 or m.round >= max_rounds
    next_starter =
        if p1_won_round { 2 }
        else if p2_won_round { 1 }
        else { 3 - m.seat }
    if match_done {
        p1_final = total_match_with_acorns(m.p1_match_score, m.p1_acorns)
        p2_final = total_match_with_acorns(m.p2_match_score, m.p2_acorns)
        phase =
            if p1_rounds > p2_rounds { "p1" }
            else if p2_rounds > p1_rounds { "p2" }
            else if p1_final > p2_final { "p1" }
            else if p2_final > p1_final { "p2" }
            else { "draw" }
        winner = if phase == "p1" { "P1" } else { "P2" }
        notice =
            if phase == "draw" { "${round_summary} | MATCH DRAW (${p1_final.to_str()}-${p2_final.to_str()} w/ acorns)! [next] rematch." }
            else { "${round_summary} | ${winner} WINS MATCH (${p1_rounds.to_str()}-${p2_rounds.to_str()} rds)! [next] rematch (new seed)." }
        {
            ..m,
            p1: p1_score,
            p2: p2_score,
            p1_rounds: p1_rounds,
            p2_rounds: p2_rounds,
            basket: 0,
            streak: 0,
            prev_die: 0,
            shield: Bool.False,
            turn_dice: "",
            ledger: ledger,
            next_starter: next_starter,
            phase: phase,
            notice: notice,
        }
    } else {
        next_target = round_target(m.round + 1)
        {
            ..m,
            p1: p1_score,
            p2: p2_score,
            p1_rounds: p1_rounds,
            p2_rounds: p2_rounds,
            basket: 0,
            streak: 0,
            prev_die: 0,
            shield: Bool.False,
            turn_dice: "",
            ledger: ledger,
            next_starter: next_starter,
            phase: "round_over",
            notice: "${last_note} ${round_summary}. [next] for R${(m.round + 1).to_str()} (target ${next_target.to_str()}, P${next_starter.to_str()} leads).",
        }
    }
}

# Cap the ledger dice list so a long turn cannot blow out the view width.
dice_display : Str -> Str
dice_display = |turn_dice|
    if turn_dice == "" { "-" }
    else if List.len(Str.to_utf8(turn_dice)) > 23 {
        "${RocText.text_of(List.sublist(Str.to_utf8(turn_dice), { start: 0, len: 20 }))}..."
    } else { turn_dice }

settle_turn : Model, SettleKind, Str -> Model
settle_turn = |m, kind, reason| {
    target = round_target(m.round)
    prev_score = active_score(m)
    cur_acorns = active_acorns(m)
    kept_basket = match kind {
        SafePack => m.basket
        BustAll => 0
        BustHalf => m.basket / 2
    }
    raw_total = prev_score + kept_basket
    b_bonus = match kind {
        SafePack => basket_bonus_for(m.basket)
        BustAll => 0
        BustHalf => 0
    }
    ms = match kind {
        SafePack => milestone_bonus(prev_score, raw_total, target)
        BustAll => { pts: 0, match_bonus: 0, acorns: 0, note: "" }
        BustHalf => { pts: 0, match_bonus: 0, acorns: 0, note: "" }
    }
    gain = kept_basket + b_bonus + ms.pts
    new_score = prev_score + gain
    match_gain = gain + ms.match_bonus
    p1 = if m.seat == 1 { new_score } else { m.p1 }
    p2 = if m.seat == 2 { new_score } else { m.p2 }
    p1_match = if m.seat == 1 { m.p1_match_score + match_gain } else { m.p1_match_score }
    p2_match = if m.seat == 2 { m.p2_match_score + match_gain } else { m.p2_match_score }
    p1_acorns = if m.seat == 1 { cur_acorns + ms.acorns } else { m.p1_acorns }
    p2_acorns = if m.seat == 2 { cur_acorns + ms.acorns } else { m.p2_acorns }
    p1_best = if m.seat == 1 and gain > m.p1_best { gain } else { m.p1_best }
    p2_best = if m.seat == 2 and gain > m.p2_best { gain } else { m.p2_best }
    bonus_parts =
        if b_bonus > 0 and ms.note != "" { " (Basket+${b_bonus.to_str()}, ${ms.note})" }
        else if b_bonus > 0 { " (Basket+${b_bonus.to_str()})" }
        else if ms.note != "" { " (${ms.note})" }
        else { "" }
    shield_part = if kind == SafePack and m.shield { " (shield unused, acorn spent)" } else { "" }
    outcome_text = match kind {
        SafePack => "pack +${gain.to_str()}${bonus_parts}${shield_part}"
        BustAll => "BUST (${reason}, lost ${m.basket.to_str()})"
        BustHalf => "${reason} (kept ${kept_basket.to_str()}/${m.basket.to_str()})"
    }
    dice_str = dice_display(m.turn_dice)
    entry = "R${m.round.to_str()} ${player_label(m)}: ${dice_str} -> ${outcome_text}"
    next_seat = 3 - m.seat
    updated = {
        ..m,
        p1: p1,
        p2: p2,
        p1_match_score: p1_match,
        p2_match_score: p2_match,
        p1_acorns: p1_acorns,
        p2_acorns: p2_acorns,
        p1_best: p1_best,
        p2_best: p2_best,
        basket: 0,
        streak: 0,
        prev_die: 0,
        shield: Bool.False,
        turn_dice: "",
        ledger: push_ledger(m.ledger, entry),
    }
    if p1 >= target or p2 >= target or m.round_rolls >= max_round_rolls {
        finish_round(updated, p1, p2, "${player_label(m)} ${outcome_text}.")
    } else {
        {
            ..updated,
            seat: next_seat,
            notice: "${player_label(m)} ${outcome_text}. Pass to P${next_seat.to_str()}.",
        }
    }
}

apply_roll : Model -> Model
apply_roll = |m| {
    rng = advance(m.rng)
    die = face(rng)
    round_rolls = m.round_rolls + 1
    total_rolls = m.total_rolls + 1
    turn_dice = append_die_text(m.turn_dice, die)
    is_pig = die == 1
    is_ants = m.prev_die == 2 and die == 2
    is_wasp = m.streak >= 4 and die == 3
    base_rolled = {
        ..m,
        rng: rng,
        die: die,
        round_rolls: round_rolls,
        total_rolls: total_rolls,
        turn_dice: turn_dice,
    }
    if is_pig or is_ants or is_wasp {
        hazard_name =
            if is_pig { "Pig" }
            else if is_ants { "Ant Raid" }
            else { "Wasp Buzz" }
        if m.shield {
            saved = {
                ..base_rolled,
                prev_die: 0,
                shield: Bool.False,
                notice: "Acorn Shield deflected ${hazard_name} (${die.to_str()})! Basket ${m.basket.to_str()} safe.",
            }
            if round_rolls >= max_round_rolls {
                settle_turn(saved, SafePack, "Final roll")
            } else {
                saved
            }
        } else if is_pig {
            settle_turn({ ..base_rolled, prev_die: die }, BustAll, "Pig")
        } else if is_ants {
            settle_turn({ ..base_rolled, prev_die: die }, BustHalf, "Ant Raid")
        } else {
            settle_turn({ ..base_rolled, prev_die: die }, BustHalf, "Wasp Buzz")
        }
    } else {
        new_streak = m.streak + 1
        s_bonus = streak_bonus(new_streak)
        jackpot = m.prev_die == 6 and die == 6
        j_bonus = if jackpot { 4 } else { 0 }
        new_basket = m.basket + die + s_bonus + j_bonus
        with_acorn =
            if jackpot { set_active_acorns(base_rolled, active_acorns(base_rolled) + 1) }
            else { base_rolled }
        rolled = {
            ..with_acorn,
            basket: new_basket,
            streak: new_streak,
            prev_die: die,
            notice:
                if jackpot { "JACKPOT double 6! +4 & +1 acorn! Basket ${new_basket.to_str()}." }
                else if s_bonus > 0 { "Rolled ${die.to_str()} (+${s_bonus.to_str()} ${streak_label(new_streak)})! Basket ${new_basket.to_str()}." }
                else { "Rolled ${die.to_str()}. Pack ${new_basket.to_str()} or roll again?" },
        }
        target = round_target(m.round)
        if active_score(rolled) + new_basket >= target or round_rolls >= max_round_rolls {
            settle_turn(rolled, SafePack, "Target")
        } else {
            rolled
        }
    }
}

apply_pack : Model -> Model
apply_pack = |m| settle_turn(m, SafePack, "Packed")

apply_shield : Model -> Model
apply_shield = |m| {
    acorns = active_acorns(m)
    updated = set_active_acorns(m, acorns - 1)
    {
        ..updated,
        shield: Bool.True,
        notice: "Acorn Shield armed! Next hazard on this turn is deflected.",
    }
}

start_next_round : Model -> Model
start_next_round = |m| {
    next_r = m.round + 1
    {
        ..m,
        round: next_r,
        p1: 0,
        p2: 0,
        round_rolls: 0,
        seat: m.next_starter,
        basket: 0,
        streak: 0,
        die: 0,
        prev_die: 0,
        shield: Bool.False,
        turn_dice: "",
        phase: "in_progress",
        notice: "Round ${next_r.to_str()}/${max_rounds.to_str()} begins! Target ${round_target(next_r).to_str()}. P${m.next_starter.to_str()} leads.",
    }
}

# AI decision engine with three genuinely distinct rival personalities.
ai_choose_action : Model -> AiAction
ai_choose_action = |m| {
    target = round_target(m.round)
    my_score = m.p2
    opp_score = m.p1
    proj = my_score + m.basket
    haz = hazard_info(m)
    hits_milestone =
        (my_score < 10 and proj == 10)
        or (my_score < 20 and proj == 20)
        or proj == target
    if m.basket == 0 {
        AiRoll
    } else if proj >= target {
        AiPack
    } else {
        match m.rival {
            Hotseat => AiPack
            Cautious =>
                if m.p2_acorns > 0 and !m.shield and m.basket >= 8 and haz.pct >= 33 { AiShield }
                else if hits_milestone and m.basket >= 3 { AiPack }
                else if m.basket >= 10 { AiPack }
                else if m.streak >= 2 and haz.pct >= 33 { AiPack }
                else { AiRoll }
            Greedy =>
                if m.p2_acorns > 0 and !m.shield and m.basket >= 14 and haz.pct >= 33 { AiShield }
                else if m.basket >= 20 { AiPack }
                else if m.streak >= 5 and m.basket >= 14 { AiPack }
                else if haz.pct >= 50 and m.basket >= 16 and !m.shield { AiPack }
                else { AiRoll }
            Adaptive => {
                ahead = my_score >= opp_score + 8 or my_score + 8 >= target
                behind = opp_score >= my_score + 8 or opp_score + 7 >= target
                hold =
                    if ahead { 9 }
                    else if behind and opp_score + 5 >= target { 22 }
                    else if behind { 18 }
                    else { 13 }
                if m.p2_acorns > 0 and !m.shield and ((m.basket >= 11 and haz.pct >= 33) or (opp_score + 6 >= target and m.basket >= 9)) {
                    AiShield
                } else if hits_milestone and m.basket >= 4 {
                    AiPack
                } else if m.basket >= hold {
                    AiPack
                } else if haz.pct >= 50 and !behind and m.basket >= 8 and !m.shield {
                    AiPack
                } else if ahead and haz.pct >= 33 and m.basket >= 6 and !m.shield {
                    AiPack
                } else {
                    AiRoll
                }
            }
        }
    }
}

run_ai_turn : Model, U64 -> Model
run_ai_turn = |m, steps_left|
    if steps_left == 0 or m.phase != "in_progress" or m.seat != 2 or m.rival == Hotseat {
        m
    } else {
        match ai_choose_action(m) {
            AiShield =>
                if m.p2_acorns > 0 and !m.shield {
                    run_ai_turn(apply_shield(m), steps_left - 1)
                } else {
                    run_ai_turn(apply_roll(m), steps_left - 1)
                }
            AiPack => apply_pack(m)
            AiRoll => run_ai_turn(apply_roll(m), steps_left - 1)
        }
    }

maybe_run_ai : Model -> Model
maybe_run_ai = |m|
    if m.phase == "in_progress" and m.seat == 2 and m.rival != Hotseat {
        run_ai_turn(m, 20)
    } else {
        m
    }

path_has_room : Model -> Bool
path_has_room = |m| List.len(Str.to_utf8(m.path)) < max_path_len

# Reset/rematch advances the seed, so memorized dice from the match just
# played cannot be farmed on an identical replay. Snapshot format is
# unchanged: the new seed is what the next P2 save records.
reset_match : Model -> Model
reset_match = |m| {
    fresh = init((m.seed + 1) % max_seed)
    if m.rival == Hotseat {
        fresh
    } else {
        k = rival_key(m.rival)
        { ..fresh, rival: m.rival, mode_switches: 1, path: k, notice: "Rival set to ${rival_name(m.rival)}." }
    }
}

# Word and arrow aliases from the on-screen buttons, text box, or terminal
# normalize to the canonical tape letters, so snapshots stay P2-compatible.
lower_ascii : Str -> Str
lower_ascii = |text|
    RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

trim_left_bytes : List(U8) -> List(U8)
trim_left_bytes = |bytes|
    match List.first(bytes) {
        Ok(b) =>
            if b == 32 or b == 9 or b == 10 or b == 13 {
                trim_left_bytes(List.drop_first(bytes, 1))
            } else {
                bytes
            }
        Err(_) => bytes
    }

reverse_bytes : List(U8), List(U8) -> List(U8)
reverse_bytes = |bytes, acc|
    match List.first(bytes) {
        Ok(b) => reverse_bytes(List.drop_first(bytes, 1), List.concat([b], acc))
        Err(_) => acc
    }

# Terminal/text-box input may carry surrounding whitespace.
trim_ascii : Str -> Str
trim_ascii = |text|
    RocText.text_of(reverse_bytes(trim_left_bytes(reverse_bytes(trim_left_bytes(Str.to_utf8(text)), [])), []))

canonical_key : Str -> Str
canonical_key = |raw| {
    key = if raw == " " { "x" } else { lower_ascii(trim_ascii(raw)) }
    if key == "x" or key == "roll" or key == "right" or key == "arrowright" or key == ">" or key == " " { "x" }
    else if key == "z" or key == "pack" or key == "bank" or key == "up" or key == "arrowup" or key == "^" { "z" }
    else if key == "a" or key == "shield" or key == "acorn" or key == "left" or key == "arrowleft" or key == "<" { "a" }
    else if key == "n" or key == "next" or key == "continue" or key == "down" or key == "arrowdown" or key == "v" { "n" }
    else if key == "h" or key == "hotseat" or key == "2p" { "h" }
    else if key == "c" or key == "cautious" { "c" }
    else if key == "g" or key == "greedy" { "g" }
    else if key == "d" or key == "adaptive" { "d" }
    else if key == "help" or key == "?" { "help" }
    else if key == "hint" { "hint" }
    else if key == "reset" or key == "restart" or key == "again" or key == "rematch" or key == "new" { "reset" }
    else { key }
}

apply_rival_switch : Model, Rival -> Model
apply_rival_switch = |m, new_rival|
    if new_rival == m.rival {
        { ..m, notice: "Already vs ${rival_name(m.rival)}." }
    } else if m.mode_switches >= max_mode_switches {
        { ..m, notice: "Rival switches exhausted (${max_mode_switches.to_str()} max)." }
    } else {
        # Switching rival mid-round (e.g. sabotaging P2 in hotseat, then
        # claiming a win vs AI) marks the match exhibition in records.
        # The switch still works, so legacy P2 tapes replay identically.
        mid_match = m.phase == "in_progress" and m.total_rolls > 0
        switched = {
            ..m,
            rival: new_rival,
            exhibition: m.exhibition or mid_match,
            mode_switches: m.mode_switches + 1,
            path: "${m.path}${rival_key(new_rival)}",
            notice:
                if mid_match { "Rival set to ${rival_name(new_rival)}: mid-match switch, exhibition match." }
                else { "Rival set to ${rival_name(new_rival)}." },
        }
        maybe_run_ai(switched)
    }

# Feedback for a known command that is unavailable right now, and for
# unknown input. Notices are transient: they never enter the tape/path,
# so P2 snapshots stay byte-identical.
unavailable_notice : Model, Str -> Str
unavailable_notice = |m, key|
    if m.phase != "in_progress" and m.phase != "round_over" {
        if key == "z" or key == "a" { "Match over: [next] rematch or [reset]." }
        else { "Unknown command: type [help] for commands." }
    } else if m.phase == "round_over" {
        if key == "z" or key == "a" { "Round over: [next] starts the next round." }
        else { "Unknown command: type [help] for commands." }
    } else if key == "z" {
        "Nothing to pack yet: [roll] first."
    } else if key == "a" and m.shield {
        "Shield already armed for this turn."
    } else if key == "a" and m.basket == 0 {
        "Shield needs a basket: [roll] first."
    } else if key == "a" {
        "No acorns left for shield."
    } else if key == "n" {
        "next works between rounds only."
    } else {
        "Unknown command: type [help] for commands."
    }

next_hint : Model -> Str
next_hint = |m| {
    target = round_target(m.round)
    haz = hazard_info(m)
    if m.phase == "round_over" {
        "[next] begins Round ${(m.round + 1).to_str()} (target ${round_target(m.round + 1).to_str()})."
    } else if m.phase != "in_progress" {
        "Match complete. [next] or [reset] rematch (new seed ${((m.seed + 1) % max_seed).to_str()})."
    } else if m.basket == 0 and m.total_rolls == 0 and m.rival == Hotseat {
        "Solo? [cautious]/[greedy]/[adaptive] for AI, else [roll]."
    } else if m.basket == 0 {
        "[roll] to roll (pack unlocks once basket > 0)."
    } else {
        raw = active_score(m) + m.basket
        b_bonus = basket_bonus_for(m.basket)
        ms = milestone_bonus(active_score(m), raw, target)
        if ms.note != "" {
            "Pack NOW [pack] -> ${ms.note}!"
        } else if b_bonus > 0 {
            "Pack NOW [pack] -> ${raw.to_str()} +${b_bonus.to_str()} Basket Bonus!"
        } else if haz.pct >= 50 and m.shield {
            "DANGER hazard ${haz.pct.to_str()}% (${haz.label}), shield armed: [roll] or [pack]."
        } else if haz.pct >= 50 and active_acorns(m) > 0 {
            "DANGER hazard ${haz.pct.to_str()}% (${haz.label})! [shield], [pack], or risk [roll]."
        } else if haz.pct >= 50 {
            "DANGER hazard ${haz.pct.to_str()}% (${haz.label}), no shield: [pack] banks ${m.basket.to_str()}."
        } else if m.shield {
            "Shield armed: [roll] survives one hazard, or [pack] banks ${m.basket.to_str()}."
        } else if active_acorns(m) > 0 and haz.pct >= 33 {
            "WARNING hazard ${haz.pct.to_str()}%! [shield], [pack], or risk [roll]."
        } else if haz.pct >= 33 {
            "WARNING hazard ${haz.pct.to_str()}%, no shield: [pack] banks ${m.basket.to_str()}, [roll] risks it."
        } else {
            "[pack] banks -> ${(raw + b_bonus).to_str()}, or [roll] again."
        }
    }
}

milestone_hint : Model -> Str
milestone_hint = |m| {
    cur = active_score(m)
    target = round_target(m.round)
    if cur < 10 { "Next milestone: 10 exact (+3 & +1 acorn)" }
    else if cur < 20 { "Next milestone: 20 exact (+3 & +1 acorn)" }
    else { "Target exact: ${target.to_str()} (+5 match & +1 acorn)" }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw_key| {
    key = canonical_key(raw_key)
    match_over = m.phase != "in_progress" and m.phase != "round_over"
    if key == "reset" or (match_over and (key == "n" or key == "x")) {
        reset_match(m)
    } else if key == "help" {
        { ..m, notice: "Commands: roll pack shield next reset | hotseat cautious greedy adaptive" }
    } else if key == "hint" {
        { ..m, notice: "Hint: ${next_hint(m)}" }
    } else if key == "" {
        m
    } else if !path_has_room(m) {
        { ..m, notice: "Tape full (${max_path_len.to_str()}): only [reset] works now." }
    } else if m.phase == "round_over" {
        if key == "n" or key == "x" {
            maybe_run_ai(start_next_round({ ..m, path: "${m.path}n" }))
        } else {
            match parse_rival(key) {
                Ok(new_rival) => apply_rival_switch(m, new_rival)
                Err(_) => { ..m, notice: unavailable_notice(m, key) }
            }
        }
    } else if match_over {
        match parse_rival(key) {
            Ok(new_rival) => apply_rival_switch(m, new_rival)
            Err(_) => { ..m, notice: unavailable_notice(m, key) }
        }
    } else {
        match parse_rival(key) {
            Ok(new_rival) => apply_rival_switch(m, new_rival)
            Err(_) =>
                if key == "x" {
                    maybe_run_ai(apply_roll({ ..m, path: "${m.path}x" }))
                } else if key == "z" and m.basket > 0 {
                    maybe_run_ai(apply_pack({ ..m, path: "${m.path}z" }))
                } else if key == "a" and m.basket > 0 and !m.shield and active_acorns(m) > 0 {
                    apply_shield({ ..m, path: "${m.path}a" })
                } else {
                    { ..m, notice: unavailable_notice(m, key) }
                }
        }
    }
}

join_lines : List(Str) -> Str
join_lines = |lines|
    List.fold(lines, "", |acc, line| if acc == "" { line } else { "${acc}\n${line}" })

# Declared button rows: every label is a verbatim accepted command, and
# rows are state-aware so no advertised button is dead.
buttons_line : Model -> Str
buttons_line = |m|
    if m.phase == "round_over" {
        if path_has_room(m) { "Buttons: [next] [reset]" } else { "Buttons: [reset]" }
    } else if m.phase != "in_progress" {
        "Buttons: [next] [reset]"
    } else if !path_has_room(m) {
        "Buttons: [reset]"
    } else if m.basket == 0 {
        "Buttons: [roll] [reset]"
    } else if !m.shield and active_acorns(m) > 0 {
        "Buttons: [roll] [pack] [shield] [reset]"
    } else {
        "Buttons: [roll] [pack] [reset]"
    }

# Rival row only where switching is advertised: before the first roll,
# between rounds, or after the match; never the current rival.
rival_buttons_line : Model -> Str
rival_buttons_line = |m|
    if (m.phase == "in_progress" and m.total_rolls > 0)
        or m.mode_switches >= max_mode_switches
        or !path_has_room(m) {
        ""
    } else {
        match m.rival {
            Hotseat => "Buttons: [cautious] [greedy] [adaptive]"
            Cautious => "Buttons: [hotseat] [greedy] [adaptive]"
            Greedy => "Buttons: [hotseat] [cautious] [adaptive]"
            Adaptive => "Buttons: [hotseat] [cautious] [greedy]"
        }
    }

layout : Model, U64, U64 -> Str
layout = |m, _width, height| {
    target = round_target(m.round)
    haz = hazard_info(m)
    max_lines = if height >= 22 { 8 } else { 4 }
    ledger_len = List.len(m.ledger)
    shown_ledger =
        if ledger_len > max_lines { List.drop_first(m.ledger, ledger_len - max_lines) }
        else { m.ledger }
    ledger_body =
        if ledger_len == 0 { "  (no turns yet)" }
        else { join_lines(List.fold(shown_ledger, [], |acc, l| List.append(acc, "  ${l}"))) }
    shield_tag = if m.shield { "  |  SHIELD: ON" } else { "" }
    p1_ms = total_match_with_acorns(m.p1_match_score, m.p1_acorns)
    p2_ms = total_match_with_acorns(m.p2_match_score, m.p2_acorns)
    header = "PIG PICNIC  (R${m.round.to_str()}/${max_rounds.to_str()}  Target ${target.to_str()})  vs ${rival_name(m.rival)}"
    goal_line = "Goal: reach ${target.to_str()} to win the round; first to 2 rounds wins."
    banner =
        if m.phase == "p1" { "*** P1 WINS MATCH ***  [next] rematch" }
        else if m.phase == "p2" { "*** P2 WINS MATCH ***  [next] rematch" }
        else if m.phase == "draw" { "*** MATCH DRAW ***  [next] rematch" }
        else if m.phase == "round_over" { "*** ROUND OVER ***  [next] for Round ${(m.round + 1).to_str()}" }
        else { "SCORE P1 ${m.p1.to_str()} - ${m.p2.to_str()} P2  (target ${target.to_str()}, basket ${m.basket.to_str()} at risk)" }
    exhibition_tag = if m.exhibition { "  (exhibition)" } else { "" }
    rounds_line = "Rounds: P1 ${m.p1_rounds.to_str()} - ${m.p2_rounds.to_str()} P2   Rolls: ${m.round_rolls.to_str()}/${max_round_rolls.to_str()} (Total ${m.total_rolls.to_str()})${exhibition_tag}"
    p1_line = "P1: ${m.p1.to_str()} pts  Acorns ${m.p1_acorns.to_str()}  Best ${m.p1_best.to_str()}  Match ${p1_ms.to_str()}"
    p2_line = "P2: ${m.p2.to_str()} pts  Acorns ${m.p2_acorns.to_str()}  Best ${m.p2_best.to_str()}  Match ${p2_ms.to_str()}"
    turn_line = "> P${m.seat.to_str()}  |  Basket: ${m.basket.to_str()} (Streak ${m.streak.to_str()}: ${streak_label(m.streak)})${shield_tag}"
    die_line = "  Die: ${m.die.to_str()} (prev ${m.prev_die.to_str()})  |  Hazard: ${haz.pct.to_str()}% (${haz.label})"
    ms_line = "  ${milestone_hint(m)}"
    hint_line = "  Next: ${next_hint(m)}"
    status_line = "  ${m.notice}"
    sep = "--------------------------------------------------"
    rival_btns = rival_buttons_line(m)
    controls =
        if rival_btns == "" { [buttons_line(m)] }
        else { [buttons_line(m), rival_btns] }
    join_lines(List.concat([
        header,
        goal_line,
        banner,
        rounds_line,
        p1_line,
        p2_line,
        sep,
        turn_line,
        die_line,
        ms_line,
        hint_line,
        status_line,
        sep,
        "Ledger (recent):",
        ledger_body,
        sep,
    ], List.concat(controls, ["Keys/arrows: x/z/a/n, right/up/left/down; help/hint work too"])))
}

view : Model -> Str
view = |m| layout(m, 80, 18)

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
    haz = hazard_info(m)
    p1_total = total_match_with_acorns(m.p1_match_score, m.p1_acorns)
    p2_total = total_match_with_acorns(m.p2_match_score, m.p2_acorns)
    score = if p1_total > p2_total { p1_total } else { p2_total }
    round_score = if m.p1 > m.p2 { m.p1 } else { m.p2 }
    rival_str = rival_name(m.rival)
    summary = "Pig Picnic ${m.phase} R${m.round.to_str()}, P1 ${m.p1_rounds.to_str()}-${m.p2_rounds.to_str()} P2 (${p1_total.to_str()} to ${p2_total.to_str()} match, vs ${rival_str})"
    result = "{\"app_id\":\"pig-picnic\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\"],\"score\":${score.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    "{\"p1\":${m.p1.to_str()},\"p2\":${m.p2.to_str()},\"score\":${round_score.to_str()},\"match_score\":${score.to_str()},\"p1_match_score\":${p1_total.to_str()},\"p2_match_score\":${p2_total.to_str()},\"round\":${m.round.to_str()},\"target\":${round_target(m.round).to_str()},\"p1_rounds\":${m.p1_rounds.to_str()},\"p2_rounds\":${m.p2_rounds.to_str()},\"p1_acorns\":${m.p1_acorns.to_str()},\"p2_acorns\":${m.p2_acorns.to_str()},\"basket\":${m.basket.to_str()},\"streak\":${m.streak.to_str()},\"shield\":${if m.shield { "true" } else { "false" }},\"hazard_pct\":${haz.pct.to_str()},\"rival\":\"${rival_str}\",\"exhibition\":${if m.exhibition { "true" } else { "false" }},\"seat\":${m.seat.to_str()},\"rolls\":${m.total_rolls.to_str()},\"round_rolls\":${m.round_rolls.to_str()},\"app_result\":${result}}"
}

all_digits : List(U8) -> Bool
all_digits = |bytes|
    List.fold(bytes, Bool.True, |ok, b| ok and b >= 48 and b <= 57)

parse_seed_4 : List(U8) -> [Ok(U64), Err(Str)]
parse_seed_4 = |bytes|
    if List.len(bytes) != 4 or !all_digits(bytes) {
        Err("bad_seed")
    } else {
        match U64.from_str(RocText.text_of(bytes)) {
            Ok(n) =>
                if n >= 1000 and n < 1000 + max_seed { Ok(n - 1000) }
                else { Err("seed_range") }
            Err(_) => Err("bad_num")
        }
    }

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, key| update(m, 1, key))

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
id_raw_snapshot = |m| "P2${(m.seed + 1000).to_str()}${m.path}"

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
    if n < 6 or n > 6 + max_path_len {
        init(0)
    } else {
        prefix = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
        seed_bytes = List.sublist(bytes, { start: 2, len: 4 })
        if prefix != "P2" {
            init(0)
        } else {
            match parse_seed_4(seed_bytes) {
                Ok(seed) => {
                    result = play(init(seed), RocText.text_of(List.drop_first(bytes, 6)))
                    if snapshot(result) == text { result } else { init(0) }
                }
                Err(_) => init(0)
            }
        }
    }
}

# --- Expect Tests ---

# Basic initial state; invalid/dead commands give feedback, change no
# game state, and never enter the tape (snapshot unchanged).
expect {
    m0 = init(2)
    junk = play(m0, "z?q!a")
    m0.round == 1
    and m0.p1_acorns == 1
    and m0.p2_acorns == 1
    and m0.rival == Hotseat
    and junk.path == ""
    and junk.p1 == 0 and junk.basket == 0 and junk.total_rolls == 0
    and snapshot(junk) == snapshot(m0)
    and Str.contains(junk.notice, "Shield needs a basket")
    and Str.contains((update(m0, 1, "bogus")).notice, "Unknown command")
    and Str.contains((update(m0, 1, "pack")).notice, "Nothing to pack")
    and Str.contains((update(m0, 1, "next")).notice, "between rounds only")
    and update(m0, 1, "") == m0
}

# Case-insensitive commands normalize cleanly into canonical path.
expect {
    upper = play(init(0), "XXZ")
    lower = play(init(0), "xxz")
    upper == lower and upper.path == "xxz"
}

# Classic Hungry Pig bust empties basket, resets streak, and passes turn.
expect {
    bust = play(init(2453), "xx")
    bust.p1 == 0
    and bust.seat == 2
    and bust.die == 1
    and bust.basket == 0
    and bust.streak == 0
    and List.len(bust.ledger) == 1
    and Str.contains(bust.notice, "BUST")
}

# Hot-streak bonus kicks in at streak 3 (+2), 4 (+3), and 5+ (+4).
expect {
    streak_bonus(1) == 0
    and streak_bonus(2) == 0
    and streak_bonus(3) == 2
    and streak_bonus(4) == 3
    and streak_bonus(5) == 4
    and streak_bonus(7) == 4
}

# Live rolling with seed 0 exercises hot-streak bonus (+2 on 3rd, +3 on 4th)
# and Picnic Basket Bonus (+3 when packing >= 12).
expect {
    m = play(init(0), "xxxx")
    # Seed 0 rolls: 2, 5, 3 (+2 hot), 5 (+3 blazing) => 20 in basket
    m.basket == 20 and m.streak == 4 and m.die == 5
    and (hazard_info(m)).pct == 33
}
expect {
    packed = play(init(0), "xxxxz")
    # 20 basket + 3 Basket Bonus + 3 exact Milestone 20 = 26, plus +1 Golden Acorn
    packed.p1 == 26 and packed.p1_best == 26 and packed.p1_acorns == 2 and packed.seat == 2
    and List.len(packed.ledger) == 1
    and Str.contains(packed.notice, "Milestone 20")
}

# Exact milestone bonuses: 10 and 20 grant +3 pts and +1 Golden Acorn.
expect {
    ms10 = milestone_bonus(0, 10, 30)
    ms20 = milestone_bonus(13, 20, 30)
    ms30 = milestone_bonus(22, 30, 30)
    miss = milestone_bonus(0, 11, 30)
    ms10.pts == 3 and ms10.acorns == 1
    and ms20.pts == 3 and ms20.acorns == 1
    and ms30.match_bonus == 5 and ms30.acorns == 1
    and miss.pts == 0 and miss.acorns == 0
}

# Hazard odds escalate accurately for Ant Raid (prev_die == 2) and Wasp Buzz (streak >= 4).
expect {
    base = init(0)
    ants = { ..base, prev_die: 2, streak: 1 }
    wasp = { ..base, prev_die: 5, streak: 4 }
    both = { ..base, prev_die: 2, streak: 5 }
    (hazard_info(base)).pct == 16
    and (hazard_info(ants)).pct == 33
    and (hazard_info(wasp)).pct == 33
    and (hazard_info(both)).pct == 50
}

# Ant Raid (double 2) keeps half the basket and passes turn.
expect {
    start = { ..init(0), basket: 10, streak: 2, prev_die: 2, turn_dice: "8,2" }
    # Seed 0 first roll is 2 -> triggers Ant Raid!
    raided = apply_roll(start)
    raided.p1 == 5 and raided.basket == 0 and raided.streak == 0 and raided.seat == 2
    and Str.contains(raided.notice, "Ant Raid")
}

# Wasp Buzz (streak >= 4 and die == 3) keeps half the basket and ends turn.
expect {
    base = init(0)
    # Advance twice from seed 0: rolls are 2, 5, 3 -> use rng after 2nd roll
    r1 = advance(base.rng)
    r2 = advance(r1)
    start = { ..base, rng: r2, basket: 16, streak: 4, prev_die: 5, turn_dice: "4,4,3,5" }
    buzzed = apply_roll(start)
    buzzed.die == 3 and buzzed.p1 == 8 and buzzed.seat == 2
    and Str.contains(buzzed.notice, "Wasp Buzz")
}

# Acorn Shield deflects a Hungry Pig bust, consumes 1 acorn, keeps basket and streak.
expect {
    armed = play(init(2453), "xa")
    saved = update(armed, 1, "x")
    armed.shield == Bool.True
    and armed.p1_acorns == 0
    and saved.die == 1
    and saved.shield == Bool.False
    and saved.seat == 1
    and saved.basket == armed.basket
    and saved.streak == armed.streak
    and saved.prev_die == 0
    and Str.contains(saved.notice, "deflected")
}

# Cannot arm shield with 0 basket, 0 acorns, or already armed.
expect {
    m0 = init(0)
    armed = play(m0, "xa")
    Str.contains((update(m0, 1, "a")).notice, "Shield needs a basket")
    and (update(m0, 1, "a")).path == ""
    and Str.contains((update(armed, 1, "a")).notice, "already armed")
    and (update(armed, 1, "a")).path == armed.path
    and Str.contains((update({ ..armed, shield: Bool.False }, 1, "a")).notice, "No acorns left")
}

# Double-Six Jackpot grants +4 bonus treats and +1 Golden Acorn.
expect {
    base = init(0)
    # rng=60 => (61 * 60 + 1723) % 6000 = 5383 => face 6
    jp = apply_roll({ ..base, rng: 60, prev_die: 6, basket: 6, streak: 1 })
    jp.die == 6 and jp.p1_acorns == 2 and jp.basket == 16
    and Str.contains(jp.notice, "JACKPOT")
}

# Round-end on max_round_rolls (36) settles cleanly and sets round_over.
expect {
    base = init(1356)
    last = update({ ..base, round_rolls: 35, basket: 9, streak: 1 }, 1, "x")
    last.phase == "round_over" and last.p1 == 0 and last.p2 == 0
}

# Multi-round progression escalates target 30 -> 35 -> 40 and completes best-of-3 match.
expect {
    r1 = play(init(0), "xxxxzx")
    # Check manual round win transition & next round startup
    won_r1 = finish_round(r1, 30, 10, "P1 reached 30.")
    r2 = update(won_r1, 1, "n")
    won_r2 = finish_round(r2, 35, 12, "P1 reached 35.")
    won_r1.phase == "round_over"
    and won_r1.p1_rounds == 1
    and won_r1.next_starter == 2
    and r2.round == 2
    and round_target(r2.round) == 35
    and r2.seat == 2
    and won_r2.phase == "p1"
    and won_r2.p1_rounds == 2
}

# Round 3 tiebreak uses match score including +2 per leftover acorn.
expect {
    m = { ..init(0), round: 3, p1_rounds: 1, p2_rounds: 1, p1_match_score: 50, p2_match_score: 50, p1_acorns: 3, p2_acorns: 1 }
    done = finish_round(m, 20, 20, "Tie round.")
    done.phase == "p1" and Str.contains(records(done), "\"p1_match_score\":56")
}

# All 3 AI personalities make distinct strategic decisions on the same state.
expect {
    mid = { ..init(0), seat: 2, p1: 12, p2: 8, basket: 11, streak: 2, prev_die: 4, p2_acorns: 1 }
    c_act = ai_choose_action({ ..mid, rival: Cautious })
    g_act = ai_choose_action({ ..mid, rival: Greedy })
    a_act = ai_choose_action({ ..mid, rival: Adaptive })
    c_act == AiPack and g_act == AiRoll and a_act == AiRoll
}
expect {
    ahead_state = { ..init(0), seat: 2, p1: 5, p2: 18, basket: 10, streak: 2, prev_die: 4, p2_acorns: 0 }
    behind_state = { ..init(0), seat: 2, p1: 24, p2: 6, basket: 12, streak: 2, prev_die: 4, p2_acorns: 0 }
    ai_choose_action({ ..ahead_state, rival: Adaptive }) == AiPack
    and ai_choose_action({ ..behind_state, rival: Adaptive }) == AiRoll
}

# AI turns execute deterministically when P1 passes, and snapshot/restore matches.
expect {
    vs_c = play(init(0), "cxz")
    vs_g = play(init(0), "gxz")
    vs_d = play(init(0), "dxz")
    vs_c.rival == Cautious and vs_c.seat == 1 and List.len(vs_c.ledger) >= 2
    and vs_g.rival == Greedy and vs_g.seat == 1 and List.len(vs_g.ledger) >= 2
    and vs_d.rival == Adaptive and vs_d.seat == 1 and List.len(vs_d.ledger) >= 2
    and restore(snapshot(vs_c)) == vs_c
    and restore(snapshot(vs_g)) == vs_g
    and restore(snapshot(vs_d)) == vs_d
}

# Reset preserves selected rival mode and round-trips through snapshot/restore.
expect {
    ai_match = play(init(7145), "dxx")
    ai_reset = update(ai_match, 1, "reset")
    hs_match = play(init(7145), "xx")
    hs_reset = update(hs_match, 1, "reset")
    ai_reset.rival == Adaptive and ai_reset.p1 == 0 and ai_reset.total_rolls == 0
    and ai_reset.seed == 1146
    and restore(snapshot(ai_reset)) == ai_reset
    and hs_reset == init(1146)
}

# View, layout, and records expose rich gameplay state and valid JSON keys.
expect {
    m = play(init(0), "dxxx")
    v = view(m)
    tall = layout(m, 80, 26)
    r = records(m)
    Str.contains(v, "Adaptive AI")
    and Str.contains(v, "Hazard:")
    and Str.contains(v, "Basket:")
    and Str.contains(v, "Streak 3")
    and Str.contains(v, "Ledger")
    and Str.contains(tall, "PIG PICNIC")
    and Str.contains(r, "\"app_id\":\"pig-picnic\"")
    and Str.contains(r, "\"rival\":\"Adaptive AI\"")
    and Str.contains(r, "\"hazard_pct\":")
    and Str.contains(r, "\"app_result\":")
}

# Full 2-round seeded match replay completes cleanly and verifies snapshot/restore invariants.
# X after the match now starts a rematch instead of sitting in the old dead end.
expect {
    picnic = play(init(0), "xxxxzxxxzxnxxxxxzxxxzxxxzxxzxzx")
    picnic.phase == "p1"
    and picnic.p1_rounds == 2
    and picnic.p2_rounds == 0
    and picnic.round == 2
    and picnic.p1 == 36
    and picnic.p2 == 9
    and picnic.total_rolls == 23
    and play(picnic, "x") == init(1)
    and update(picnic, 1, "reset") == init(1)
    and restore(snapshot(picnic)) == picnic
    and restore("${snapshot(picnic)}x") == init(0)
}

# Snapshot/restore strictly rejects malformed, legacy, bad-seed, empty-pack, and tampered saves.
expect {
    valid = play(init(0), "xxxxzxxxz")
    restore(snapshot(valid)) == valid
    and restore("${snapshot(valid)}z") == init(0)
    and restore("P11000z") == init(0)
    and restore("P2abcd") == init(0)
    and restore("P20500") == init(0)
    and restore("P29999") == init(0)
    and restore("P21000z") == init(0)
    and restore("short") == init(0)
}

# Word and arrow aliases normalize to the canonical tape, so saves stay P2.
expect {
    a1 = update(init(0), 1, "roll")
    a2 = update(a1, 1, "ROLL")
    a3 = update(a2, 1, "right")
    a4 = update(a3, 1, "ArrowRight")
    a5 = update(a4, 1, "pack")
    a5 == play(init(0), "xxxxz")
    and a5.path == "xxxxz"
    and restore(snapshot(a5)) == a5
    and update(play(init(2453), "x"), 1, "shield") == play(init(2453), "xa")
    and update(play(init(2453), "x"), 1, "left") == play(init(2453), "xa")
    and update(init(0), 1, "cautious") == play(init(0), "c")
    and update(init(0), 1, "Greedy") == play(init(0), "g")
    and update(init(0), 1, "adaptive") == play(init(0), "d")
    and update(play(init(0), "c"), 1, "hotseat") == play(init(0), "ch")
}

# Button row, goal, live score, and pack hint are visible in the view.
expect {
    start_view = view(init(0))
    hot = view(play(init(0), "xxxx"))
    Str.contains(start_view, "Goal: reach 30")
    and Str.contains(start_view, "SCORE P1 0 - 0 P2")
    and Str.contains(start_view, "Buttons: [roll] [reset]")
    and Str.contains(start_view, "Buttons: [cautious] [greedy] [adaptive]")
    and !Str.contains(start_view, "[pack]")
    and !Str.contains(start_view, "[shield]")
    and !Str.contains(start_view, "[hotseat]")
    and Str.contains(start_view, "Solo?")
    and Str.contains(hot, "SCORE P1 0 - 0 P2")
    and Str.contains(hot, "Buttons: [roll] [pack] [shield] [reset]")
    and Str.contains(hot, "Pack NOW [pack]")
}

# Round-over and match-end banners offer Next; Next progresses, never dead-ends.
expect {
    won_r1 = finish_round(play(init(0), "xxxxzx"), 30, 10, "P1 reached 30.")
    picnic = play(init(0), "xxxxzxxxzxnxxxxxzxxxzxxxzxxzxzx")
    Str.contains(view(won_r1), "ROUND OVER")
    and update(won_r1, 1, "next") == update(won_r1, 1, "n")
    and (update(won_r1, 1, "down")).round == 2
    and Str.contains(view(picnic), "P1 WINS MATCH")
    and Str.contains(view(won_r1), "Buttons: [next] [reset]")
    and !Str.contains(view(won_r1), "[roll]")
    and update(picnic, 1, "next") == init(1)
    and update(picnic, 1, "again") == init(1)
    and update(picnic, 1, "cautious") != picnic
    and (update(update(picnic, 1, "cautious"), 1, "next")).rival == Cautious
}

# Lose to completion: seed 0, P1 packs timidly after one roll while P2
# pushes to 13+; P2 takes both rounds. Then [next] rematches on seed 1.
expect {
    lost = play(init(0), "xzxxxzxzxxxnxxxxzxzxxzxxxxxxzxzx")
    lost.phase == "p2"
    and lost.p1_rounds == 0
    and lost.p2_rounds == 2
    and lost.round == 2
    and lost.p1 == 9
    and lost.p2 == 36
    and lost.total_rolls == 23
    and Str.contains(view(lost), "P2 WINS MATCH")
    and Str.contains(view(lost), "Buttons: [next] [reset]")
    and update(lost, 1, "next") == init(1)
    and restore(snapshot(lost)) == lost
}

# Declared Buttons rows are state-aware: no dead buttons advertised.
expect {
    armed = play(init(2453), "xa")
    vs_ai = play(init(0), "c")
    mid = play(init(0), "xx")
    Str.contains(view(armed), "Buttons: [roll] [pack] [reset]")
    and !Str.contains(view(armed), "[shield]")
    and Str.contains(view(vs_ai), "Buttons: [hotseat] [greedy] [adaptive]")
    and !Str.contains(view(vs_ai), "[cautious]")
    and !Str.contains(view(mid), "[cautious]")
    and buttons_line({ ..init(0), path: "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx" }) == "Buttons: [reset]"
    and rival_buttons_line({ ..init(0), path: "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx" }) == ""
}

# Whitespace/case from terminal or text box; space still rolls; help/hint
# are transient and never enter the tape.
expect {
    update(init(0), 1, "  Roll\n") == update(init(0), 1, "x")
    and update(init(0), 1, " ") == update(init(0), 1, "x")
    and update(play(init(0), "xx"), 1, "\tPACK ") == play(init(0), "xxz")
    and Str.contains((update(init(0), 1, "help")).notice, "Commands:")
    and (update(init(0), 1, "help")).path == ""
    and Str.contains((update(play(init(0), "xxxx"), 1, "hint")).notice, "Hint:")
    and snapshot(update(init(0), 1, "?")) == snapshot(init(0))
}

# DANGER tier at 50% hazard (ants + wasp), WARNING at 33%.
expect {
    danger = { ..init(0), basket: 9, streak: 4, prev_die: 2 }
    warn = { ..init(0), basket: 9, streak: 1, prev_die: 2 }
    Str.contains(view(danger), "DANGER hazard 50%")
    and Str.contains(view(warn), "WARNING hazard 33%")
}

# Mid-match rival switch marks exhibition (records + view); pre-match and
# between-rounds switches do not. Legacy tape with a mid-match switch
# still restores byte-identically.
expect {
    switched = play(init(0), "xxc")
    won_r1 = finish_round(play(init(0), "xxxxzx"), 30, 10, "P1 reached 30.")
    switched.exhibition == Bool.True
    and Str.contains(records(switched), "\"exhibition\":true")
    and Str.contains(view(switched), "(exhibition)")
    and (play(init(0), "c")).exhibition == Bool.False
    and (update(won_r1, 1, "cautious")).exhibition == Bool.False
    and restore("P21000xxc") == switched
    and snapshot(switched) == "P21000xxc"
}

# Same-rival and exhausted-switch feedback; tape-full feedback, reset escapes.
expect {
    capped = { ..init(0), mode_switches: 10 }
    full = { ..init(0), path: "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx" }
    Str.contains((update(init(0), 1, "hotseat")).notice, "Already vs Hotseat")
    and (update(init(0), 1, "hotseat")).path == ""
    and Str.contains((update(capped, 1, "cautious")).notice, "switches exhausted")
    and (update(capped, 1, "cautious")).rival == Hotseat
    and Str.contains((update(full, 1, "roll")).notice, "Tape full")
    and update(full, 1, "reset") == init(1)
}

# Shield spent but unused on pack is reported; long ledger dice truncate.
expect {
    packed_shield = apply_pack({ ..init(0), basket: 5, shield: Bool.True, turn_dice: "6" })
    long_turn = apply_pack({ ..init(0), basket: 5, streak: 9, turn_dice: "6,6,6,6,6,6,6,6,6,6,6,6,6" })
    Str.contains(packed_shield.notice, "shield unused")
    and Str.contains(view(long_turn), "...")
}

# Legacy P2 snapshot bytes unchanged for an ordinary tape.
expect {
    valid = play(init(0), "xxxxzxxxz")
    snapshot(valid) == "P21000xxxxzxxxz"
    and restore("P21000xxxxzxxxz") == valid
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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
