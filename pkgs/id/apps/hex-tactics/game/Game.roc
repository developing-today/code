## Hex Tactics: pure deterministic radius-3 axial hex skirmish for two sides
## (hotseat or selectable AI bot). Imports `HexRules` for board geometry,
## seeded terrain, ranges, damage modifiers and move/attack legality.
import HexRules
import lib.RocText
import lib.RocJson
import lib.Line
import midway.HistorySave
import graph.RunGraph
import graph.Backup
import rng.Rng

Hex : { q : I64, r : I64 }

Unit : {
    id : Str,
    side : Str,
    kind : Str,
    q : I64,
    r : I64,
    hp : U64,
    max_hp : U64,
    moved : Bool,
    attacked : Bool,
}

Model : {
    seed : U64,
    round : U64,
    turn : Str,
    shrine_holder : Str,
    shrine_hold : U64,
    bot_enabled : Bool,
    outcome : Str,
    units : List(Unit),
    message : Str,
    history : List(Str),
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

    state_hash : Model -> U64
    state_hash = |m| compute_hash(m)
}

shrine_hex : Hex
shrine_hex = { q: 0, r: 0 }

max_rounds : U64
max_rounds = 24

shrine_target : U64
shrine_target = 3

help_text : Str
help_text = "move q1,r1 q2,r2 | attack q1,r1 q2,r2 | end | hint | auto | bot | next | reset"

init : U64 -> Model
init = |seed| {
    seed,
    round: 1,
    turn: "A",
    shrine_holder: "",
    shrine_hold: 0,
    bot_enabled: Bool.False,
    outcome: "in_progress",
    units: starting_units,
    message: "Side A to act. Hold shrine (0,0) for 3 rounds or eliminate Side B.",
    history: [],
}

starting_units : List(Unit)
starting_units = [
    { id: "Ai", side: "A", kind: "infantry", q: 0, r: 2, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
    { id: "Aa", side: "A", kind: "archer", q: -1, r: 2, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
    { id: "Ar", side: "A", kind: "rider", q: 1, r: 1, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
    { id: "Bi", side: "B", kind: "infantry", q: 0, r: -2, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
    { id: "Ba", side: "B", kind: "archer", q: 1, r: -2, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
    { id: "Br", side: "B", kind: "rider", q: -1, r: -1, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
]

wants : Model -> Str
wants = |_m| "{}"

update : Model, U64, Str -> Model
update = |model, pid, raw| {
    if pid == 0 {
        model
    } else if Str.count_utf8_bytes(raw) > 160 {
        { ..model, message: "Command too long." }
    } else {
        trimmed = Str.trim(raw)
        if trimmed == "" {
            model
        } else {
            lower = RocText.lowercase(trimmed)
            if lower == "reset" or lower == "restart" {
                init(model.seed)
            } else if (lower == "next" or lower == "n") and model.outcome != "in_progress" {
                { ..init(model.seed + 1), bot_enabled: model.bot_enabled }
            } else if model.outcome != "in_progress" {
                { ..model, message: "Match finished (${model.outcome}). Send reset for a new game." }
            } else {
                parts = List.drop_if(Str.split_on(lower, " "), |s| s == "")
                apply_parts(model, parts)
            }
        }
    }
}

apply_parts : Model, List(Str) -> Model
apply_parts = |model, parts| match parts {
    ["move", from_s, to_s] => match (parse_hex(from_s), parse_hex(to_s)) {
        (Ok(from), Ok(to)) => apply_move(model, from, to, Bool.True)
        _ => { ..model, message: "Invalid hex coordinates. Use q,r such as move 0,2 0,1." }
    }
    ["attack", from_s, to_s] => match (parse_hex(from_s), parse_hex(to_s)) {
        (Ok(from), Ok(to)) => apply_attack(model, from, to, Bool.True)
        _ => { ..model, message: "Invalid hex coordinates. Use q,r such as attack 0,1 0,0." }
    }
    ["end"] => finish_turn(model, Bool.True, Bool.True)
    ["pass"] => finish_turn(model, Bool.True, Bool.True)
    ["e"] => finish_turn(model, Bool.True, Bool.True)
    ["hint"] => hint_command(model)
    ["h"] => hint_command(model)
    ["auto"] => auto_command(model)
    ["solo"] => apply_parts(model, ["bot"])
    ["bot"] => {
        enabled = !model.bot_enabled
        toggled = {
            ..model,
            bot_enabled: enabled,
            message: if enabled { "Bot enabled for Side B." } else { "Bot disabled (hotseat)." },
            history: List.append(model.history, "bot"),
        }
        if enabled and toggled.turn == "B" and toggled.outcome == "in_progress" {
            run_bot_turn(toggled)
        } else {
            toggled
        }
    }
    _ => { ..model, message: "Unknown command. Use: ${help_text}" }
}

parse_hex : Str -> Try(Hex, [BadHex])
parse_hex = |text| match Str.split_on(text, ",") {
    [qs, rs] => match (I64.from_str(qs), I64.from_str(rs)) {
        (Ok(q), Ok(r)) => Ok({ q, r })
        _ => Err(BadHex)
    }
    _ => Err(BadHex)
}

fmt_hex : Hex -> Str
fmt_hex = |h| "${h.q.to_str()},${h.r.to_str()}"

same_hex : Hex, Hex -> Bool
same_hex = |a, b| a.q == b.q and a.r == b.r

unit_hex : Unit -> Hex
unit_hex = |u| { q: u.q, r: u.r }

living_units : Model -> List(Unit)
living_units = |m| List.keep_if(m.units, |u| u.hp > 0)

unit_at : List(Unit), Hex -> Try(Unit, [Empty])
unit_at = |units, hex|
    List.fold(units, Err(Empty), |acc, u| match acc {
        Ok(found) => Ok(found)
        Err(_) => if u.hp > 0 and u.q == hex.q and u.r == hex.r { Ok(u) } else { Err(Empty) }
    })

occupied_hexes : List(Unit) -> List(Hex)
occupied_hexes = |units| List.map(List.keep_if(units, |u| u.hp > 0), unit_hex)

side_units : List(Unit), Str -> List(Unit)
side_units = |units, side| List.keep_if(units, |u| u.hp > 0 and u.side == side)

side_hp : List(Unit), Str -> U64
side_hp = |units, side| List.fold(side_units(units, side), 0, |acc, u| acc + u.hp)

rival_side : Str -> Str
rival_side = |side| if side == "A" { "B" } else { "A" }

apply_move : Model, Hex, Hex, Bool -> Model
apply_move = |model, from, to, record_cmd| match unit_at(model.units, from) {
    Err(_) => { ..model, message: "No living unit at (${fmt_hex(from)})." }
    Ok(unit) => {
        if unit.side != model.turn {
            { ..model, message: "Unit ${unit.id} belongs to Side ${unit.side}; Side ${model.turn} to act." }
        } else if unit.moved {
            { ..model, message: "Unit ${unit.id} has already moved this turn." }
        } else if !HexRules.legal_move(unit.kind, from, to, occupied_hexes(model.units)) {
            { ..model, message: "Illegal move for ${unit.kind} from (${fmt_hex(from)}) to (${fmt_hex(to)})." }
        } else {
            updated = List.map(model.units, |u|
                if u.id == unit.id { { ..u, q: to.q, r: to.r, moved: Bool.True } } else { u })
            hist = if record_cmd { List.append(model.history, "move ${fmt_hex(from)} ${fmt_hex(to)}") } else { model.history }
            {
                ..model,
                units: updated,
                message: "${unit.id} (${unit.kind}) moved (${fmt_hex(from)}) -> (${fmt_hex(to)}) [${HexRules.terrain(model.seed, to)}].",
                history: hist,
            }
        }
    }
}

apply_attack : Model, Hex, Hex, Bool -> Model
apply_attack = |model, from, to, record_cmd| match (unit_at(model.units, from), unit_at(model.units, to)) {
    (Err(_), _) => { ..model, message: "No living attacker at (${fmt_hex(from)})." }
    (_, Err(_)) => { ..model, message: "No living target at (${fmt_hex(to)})." }
    (Ok(attacker), Ok(target)) => {
        from_t = HexRules.terrain(model.seed, from)
        target_t = HexRules.terrain(model.seed, to)
        if attacker.side != model.turn {
            { ..model, message: "Unit ${attacker.id} belongs to Side ${attacker.side}; Side ${model.turn} to act." }
        } else if target.side == model.turn {
            { ..model, message: "Cannot attack friendly unit ${target.id}." }
        } else if attacker.attacked {
            { ..model, message: "Unit ${attacker.id} has already attacked this turn." }
        } else if !HexRules.legal_attack(attacker.kind, from_t, from, to, target_t) {
            { ..model, message: "Target (${fmt_hex(to)}) is out of range for ${attacker.kind} on ${from_t}." }
        } else {
            dmg = HexRules.attack_power(attacker.kind, target_t)
            new_hp = if target.hp > dmg { target.hp - dmg } else { 0 }
            updated = List.map(model.units, |u|
                if u.id == attacker.id { { ..u, attacked: Bool.True } }
                else if u.id == target.id { { ..u, hp: new_hp } }
                else { u })
            enemy = rival_side(model.turn)
            outcome = if List.is_empty(side_units(updated, enemy)) { model.turn } else { "in_progress" }
            slain = if new_hp == 0 { " (eliminated!)" } else { " (${new_hp.to_str()} HP left)" }
            msg = if outcome != "in_progress" {
                "${attacker.id} hits ${target.id} for ${dmg.to_str()}${slain}. Side ${outcome} wins by elimination!"
            } else {
                "${attacker.id} hits ${target.id} for ${dmg.to_str()}${slain}."
            }
            hist = if record_cmd { List.append(model.history, "attack ${fmt_hex(from)} ${fmt_hex(to)}") } else { model.history }
            { ..model, units: updated, outcome, message: msg, history: hist }
        }
    }
}

update_shrine : Model -> { holder : Str, hold : U64, outcome : Str }
update_shrine = |m| {
    match unit_at(m.units, shrine_hex) {
        Err(_) => { holder: "", hold: 0, outcome: m.outcome }
        Ok(u) => {
            hold = if m.shrine_holder == u.side { m.shrine_hold + 1 } else { 1 }
            outcome = if hold >= shrine_target { u.side } else { m.outcome }
            { holder: u.side, hold, outcome }
        }
    }
}

finish_turn : Model, Bool, Bool -> Model
finish_turn = |model, record_cmd, trigger_bot| {
    refreshed = List.map(model.units, |u| { ..u, moved: Bool.False, attacked: Bool.False })
    hist = if record_cmd { List.append(model.history, "end") } else { model.history }
    if model.turn == "A" {
        next = {
            ..model,
            turn: "B",
            units: refreshed,
            message: "Side B to act (round ${model.round.to_str()}).",
            history: hist,
        }
        if trigger_bot and next.bot_enabled and next.outcome == "in_progress" {
            run_bot_turn(next)
        } else {
            next
        }
    } else {
        shrine = update_shrine({ ..model, units: refreshed })
        next_round = model.round + 1
        outcome = if shrine.outcome != "in_progress" {
            shrine.outcome
        } else if next_round > max_rounds {
            hp_a = side_hp(refreshed, "A")
            hp_b = side_hp(refreshed, "B")
            if hp_a > hp_b { "A" } else if hp_b > hp_a { "B" } else { "draw" }
        } else {
            "in_progress"
        }
        msg = if outcome == "draw" {
            "Round cap reached. Match ends in a draw."
        } else if outcome != "in_progress" {
            if shrine.hold >= shrine_target {
                "Side ${outcome} held the shrine for ${shrine_target.to_str()} rounds and wins!"
            } else {
                "Round cap reached. Side ${outcome} wins on remaining HP!"
            }
        } else if shrine.holder != "" {
            "Round ${next_round.to_str()}: Side A to act. Side ${shrine.holder} holds shrine (${shrine.hold.to_str()}/${shrine_target.to_str()})."
        } else {
            "Round ${next_round.to_str()}: Side A to act."
        }
        {
            ..model,
            round: if outcome == "in_progress" { next_round } else { model.round },
            turn: if outcome == "in_progress" { "A" } else { model.turn },
            shrine_holder: shrine.holder,
            shrine_hold: shrine.hold,
            outcome,
            units: refreshed,
            message: msg,
            history: hist,
        }
    }
}

## All 37 axial hexes of the radius-3 board in deterministic order.
all_hexes : List(Hex)
all_hexes = {
    coords = [-3, -2, -1, 0, 1, 2, 3]
    List.fold(coords, [], |acc, q|
        List.fold(coords, acc, |inner, r|
            if HexRules.on_board({ q, r }) { List.append(inner, { q, r }) } else { inner }))
}

## Count how many living enemy units can currently threaten `hex`.
threat_count : Model, Str, Hex -> U64
threat_count = |m, my_side, hex| {
    target_t = HexRules.terrain(m.seed, hex)
    enemies = side_units(m.units, rival_side(my_side))
    List.len(List.keep_if(enemies, |e| {
        e_hex = unit_hex(e)
        e_t = HexRules.terrain(m.seed, e_hex)
        HexRules.legal_attack(e.kind, e_t, e_hex, hex, target_t)
    }))
}

best_attack_for : Model, Unit -> Try(Hex, [None])
best_attack_for = |m, attacker| {
    from = unit_hex(attacker)
    from_t = HexRules.terrain(m.seed, from)
    enemies = side_units(m.units, rival_side(attacker.side))
    List.fold(enemies, { target: Err(None), score: -1 }, |acc, e| {
        to = unit_hex(e)
        to_t = HexRules.terrain(m.seed, to)
        if !HexRules.legal_attack(attacker.kind, from_t, from, to, to_t) {
            acc
        } else {
            dmg = HexRules.attack_power(attacker.kind, to_t)
            lethal = if dmg >= e.hp { 1000.I64 } else { 0.I64 }
            on_shrine = if same_hex(to, shrine_hex) { 200.I64 } else { 0.I64 }
            score = lethal + (dmg * 50).to_i64_wrap() + on_shrine + (10 - e.hp.to_i64_wrap())
            if score > acc.score { { target: Ok(to), score } } else { acc }
        }
    }).target
}

move_score : Model, Unit, Hex -> I64
move_score = |m, u, dest| {
    terr = HexRules.terrain(m.seed, dest)
    shrine_dist = HexRules.axial_distance(dest, shrine_hex).to_i64_wrap()
    shrine_bonus = if same_hex(dest, shrine_hex) { 500.I64 } else { (6 - shrine_dist) * 20 }
    terr_bonus = if terr == "hill" {
        if u.kind == "archer" { 80.I64 } else { 40.I64 }
    } else if terr == "forest" {
        50.I64
    } else {
        0.I64
    }
    threats = threat_count(m, u.side, dest).to_i64_wrap()
    threat_penalty = threats * (if u.hp <= 2 { 60.I64 } else { 25.I64 })
    attack_bonus = if u.attacked {
        0.I64
    } else {
        enemies = side_units(m.units, rival_side(u.side))
        can_hit = List.any(enemies, |e| {
            e_hex = unit_hex(e)
            HexRules.legal_attack(u.kind, terr, dest, e_hex, HexRules.terrain(m.seed, e_hex))
        })
        if can_hit { 120.I64 } else { 0.I64 }
    }
    shrine_bonus + terr_bonus + attack_bonus - threat_penalty
}

best_move_for : Model, Unit -> Try(Hex, [None])
best_move_for = |m, u| {
    from = unit_hex(u)
    occ = occupied_hexes(m.units)
    cur_score = move_score(m, u, from)
    List.fold(all_hexes, { dest: Err(None), score: cur_score }, |acc, h| {
        if !HexRules.legal_move(u.kind, from, h, occ) {
            acc
        } else {
            s = move_score(m, u, h)
            if s > acc.score { { dest: Ok(h), score: s } } else { acc }
        }
    }).dest
}

try_bot_attack : Model, Str -> Model
try_bot_attack = |m, id|
    if m.outcome != "in_progress" {
        m
    } else {
        match List.find_first(m.units, |u| u.id == id and u.hp > 0 and !u.attacked) {
            Err(_) => m
            Ok(u) => match best_attack_for(m, u) {
                Ok(target) => apply_attack(m, unit_hex(u), target, Bool.False)
                Err(_) => m
            }
        }
    }

try_bot_move : Model, Str -> Model
try_bot_move = |m, id|
    if m.outcome != "in_progress" {
        m
    } else {
        match List.find_first(m.units, |u| u.id == id and u.hp > 0 and !u.moved) {
            Err(_) => m
            Ok(u) => match best_move_for(m, u) {
                Ok(dest) => apply_move(m, unit_hex(u), dest, Bool.False)
                Err(_) => m
            }
        }
    }

run_bot_turn : Model -> Model
run_bot_turn = |model| {
    ids = List.map(side_units(model.units, model.turn), |u| u.id)
    after = List.fold(ids, model, |m, id|
        try_bot_attack(try_bot_move(try_bot_attack(m, id), id), id))
    if after.outcome != "in_progress" {
        after
    } else {
        ended = finish_turn(after, Bool.False, Bool.False)
        { ..ended, message: "Bot moved. ${ended.message}" }
    }
}

## Live score: 10 per remaining HP, 25 per living unit, 15 per shrine round.
score_side : Model, Str -> U64
score_side = |m, side|
    side_hp(m.units, side) * 10
        + List.len(side_units(m.units, side)) * 25
        + (if m.shrine_holder == side { m.shrine_hold * 15 } else { 0 })

## Hint names the bot's best action for the side to act without playing it.
hint_command : Model -> Model
hint_command = |model| {
    ids = List.map(side_units(model.units, model.turn), |u| u.id)
    suggestion = List.fold(ids, "", |acc, id|
        if acc != "" {
            acc
        } else {
            match List.find_first(model.units, |u| u.id == id and u.hp > 0) {
                Err(_) => acc
                Ok(u) => match best_attack_for(model, u) {
                    Ok(target) => if u.attacked { "" } else { "attack ${fmt_hex(unit_hex(u))} ${fmt_hex(target)}" }
                    Err(_) => match best_move_for(model, u) {
                        Ok(dest) => if u.moved { "" } else { "move ${fmt_hex(unit_hex(u))} ${fmt_hex(dest)}" }
                        Err(_) => ""
                    }
                }
            }
        })
    text = if suggestion == "" { "end" } else { suggestion }
    { ..model, message: "Hint for Side ${model.turn}: ${text}", history: List.append(model.history, "hint") }
}

## Auto lets the bot play the current side's whole turn (solo convenience).
auto_command : Model -> Model
auto_command = |model| {
    played = run_bot_turn({ ..model, history: List.append(model.history, "auto") })
    if played.bot_enabled and played.turn == "B" and played.outcome == "in_progress" {
        run_bot_turn(played)
    } else {
        played
    }
}

cell_glyph : Model, Hex -> Str
cell_glyph = |m, h| match unit_at(m.units, h) {
    Ok(u) => u.id
    Err(_) => {
        t = HexRules.terrain(m.seed, h)
        if t == "shrine" { " S" }
        else if t == "hill" { " H" }
        else if t == "forest" { " F" }
        else { " ." }
    }
}

render_row : Model, I64 -> Str
render_row = |m, r| {
    pad = List.fold(List.repeat(" ", (3 + r).to_u64_wrap()), "", |acc, sp| "${acc}${sp}")
    cells = List.fold([-3, -2, -1, 0, 1, 2, 3], [], |acc, q|
        if HexRules.on_board({ q, r }) { List.append(acc, cell_glyph(m, { q, r })) } else { acc })
    "${pad}r=${r.to_str()}: ${Str.join_with(cells, " ")}"
}

roster_line : List(Unit), Str -> Str
roster_line = |units, side| {
    items = List.map(List.keep_if(units, |u| u.side == side), |u| {
        if u.hp == 0 {
            "${u.id}:KO"
        } else {
            flags = "${if u.moved { "m" } else { "" }}${if u.attacked { "a" } else { "" }}"
            flag_s = if flags == "" { "" } else { "[${flags}]" }
            "${u.id}@${u.q.to_str()},${u.r.to_str()}:${u.hp.to_str()}hp${flag_s}"
        }
    })
    "${side}: ${Str.join_with(items, "  ")}"
}

view : Model -> Str
view = |m| {
    shrine_s = if m.shrine_holder == "" {
        "Shrine: open"
    } else {
        "Shrine: ${m.shrine_holder} (${m.shrine_hold.to_str()}/${shrine_target.to_str()})"
    }
    mode_s = if m.bot_enabled { "vs Bot" } else { "Hotseat" }
    rows = List.map([-3, -2, -1, 0, 1, 2, 3], |r| render_row(m, r))
    header = "HEX TACTICS  seed=${m.seed.to_str()}  round=${m.round.to_str()}/${max_rounds.to_str()}  turn=${m.turn}  ${shrine_s}  [${mode_s}]"
    outcome_s = if m.outcome == "in_progress" { "" } else { "  WINNER: ${m.outcome}" }
    danger = if m.outcome == "in_progress" and m.shrine_hold + 1 >= shrine_target and m.shrine_holder != "" {
        "DANGER: Side ${m.shrine_holder} wins next round if it keeps the shrine."
    } else if m.outcome == "in_progress" and m.round + 2 >= max_rounds {
        "DANGER: round cap near; remaining HP decides."
    } else if List.any(living_units(m), |u| u.hp == 1) {
        "DANGER: a unit is at 1 HP."
    } else {
        ""
    }
    Str.join_with(List.join([
        ["${header}${outcome_s}"],
        ["Goal: eliminate the rival squad or hold the shrine ${shrine_target.to_str()} rounds.  Score A ${score_side(m, "A").to_str()}  B ${score_side(m, "B").to_str()}"],
        rows,
        [roster_line(m.units, "A"), roster_line(m.units, "B")],
        ["Legend: S=shrine H=hill F=forest .=plain  i=infantry a=archer r=rider"],
        if danger == "" { [] } else { [danger] },
        [m.message, "[End] [Hint] [Auto] [Bot] [Next] [Reset]", help_text],
    ]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

mix_str : U64, Str -> U64
mix_str = |h, s| List.fold(Str.to_utf8(s), h, |acc, b| Rng.step(U64.bitwise_xor(acc, b.to_u64())))

compute_hash : Model -> U64
compute_hash = |m| {
    base = Rng.step(U64.bitwise_xor(m.seed, 11400714819323198485))
    h1 = Rng.step(U64.bitwise_xor(base, m.round * 17 + m.shrine_hold * 31 + (if m.bot_enabled { 1 } else { 0 })))
    h2 = mix_str(mix_str(mix_str(h1, m.turn), m.shrine_holder), m.outcome)
    List.fold(m.units, h2, |acc, u| {
        s1 = Rng.step(U64.bitwise_xor(acc, (u.q + 16).to_u64_wrap() * 7 + (u.r + 16).to_u64_wrap() * 13))
        s2 = Rng.step(U64.bitwise_xor(s1, u.hp * 29 + (if u.moved { 2 } else { 0 }) + (if u.attacked { 4 } else { 0 })))
        mix_str(s2, u.id)
    })
}

snapshot : Model -> Str
snapshot = |m| HistorySave.write(m.seed, m.history, compute_hash(m))

restore : Str -> Model
restore = |text|
    HistorySave.restore(text, init, |m, line| update(m, 1, line), |m| m.history, compute_hash)

graph_proposal : Model -> Str
graph_proposal = |m| {
    run_id = "hex-tactics-${m.seed.to_str()}-r${m.round.to_str()}"
    cohort = if m.bot_enabled { "bot" } else { "hotseat" }
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "hex-tactics",
        build_sha256: "hex-tactics-v1",
        seed: m.seed,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{\"operations\":[]}"
    }
    if m.outcome != "in_progress" {
        win_score = side_hp(m.units, m.outcome) * 10 + m.shrine_hold * 5 + 100
        match RunGraph.plan_leaderboard_entry({
            app_id: "hex-tactics",
            run_id,
            player_id: m.outcome,
            cohort,
            score: win_score,
            metric: "match",
            provenance: "verified",
            next_tick_assisted: Bool.False,
        }) {
            Ok(j) => j
            Err(_) => header_json
        }
    } else {
        header_json
    }
}

records : Model -> Str
records = |m| {
    gp = graph_proposal(m)
    snap = snapshot(m)
    hash_s = compute_hash(m).to_str()
    backup_json = Backup.manifest_json("hex-tactics", "hex-tactics-${m.seed.to_str()}-r${m.round.to_str()}", [
        Backup.artifact("instances/hex-tactics/graph-proposal.json", "application/json", gp),
        Backup.artifact("instances/hex-tactics/save.json", "application/json", snap),
    ])
    summary = if m.outcome == "in_progress" {
        "Round ${m.round.to_str()}, Side ${m.turn} to act (shrine ${if m.shrine_holder == "" { "open" } else { m.shrine_holder }} ${m.shrine_hold.to_str()}/${shrine_target.to_str()})"
    } else if m.outcome == "draw" {
        "Draw after ${max_rounds.to_str()} rounds"
    } else {
        "Side ${m.outcome} wins"
    }
    app_result = Str.join_with([
        "{\"app_id\":\"hex-tactics\"",
        "\"result_kind\":\"match\"",
        "\"players\":[\"A\",\"B\"]",
        "\"outcome\":${Line.json_quote(m.outcome)}",
        "\"summary\":${Line.json_quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"hex-tactics\"",
        "\"seed\":${m.seed.to_str()}",
        "\"round\":${m.round.to_str()}",
        "\"turn\":${Line.json_quote(m.turn)}",
        "\"shrine_holder\":${Line.json_quote(m.shrine_holder)}",
        "\"shrine_hold\":${m.shrine_hold.to_str()}",
        "\"bot_enabled\":${if m.bot_enabled { "true" } else { "false" }}",
        "\"outcome\":${Line.json_quote(m.outcome)}",
        "\"hp_a\":${side_hp(m.units, "A").to_str()}",
        "\"score_a\":${score_side(m, "A").to_str()}",
        "\"score_b\":${score_side(m, "B").to_str()}",
        "\"hp_b\":${side_hp(m.units, "B").to_str()}",
        "\"history_length\":${List.len(m.history).to_str()}",
        "\"state_hash\":${Line.json_quote(hash_s)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

play_cmds : U64, List(Str) -> Model
play_cmds = |seed, cmds| List.fold(cmds, init(seed), |m, c| update(m, 1, c))

# --- Expect Suite ---

# Initial state and HexRules terrain parity.
expect {
    m = init(4)
    List.len(living_units(m)) == 6
        and side_hp(m.units, "A") == 10
        and side_hp(m.units, "B") == 10
        and HexRules.terrain(4, { q: 1, r: -1 }) == "hill"
        and HexRules.terrain(5, { q: 1, r: -1 }) == "forest"
        and List.len(all_hexes) == 37
}

# Legal move, rider range 2, and illegal move rejection without state mutation.
expect {
    m0 = init(4)
    m1 = update(m0, 1, "move 1,1 0,0")
    moved = match unit_at(m1.units, shrine_hex) { Ok(u) => u.id == "Ar" Err(_) => Bool.False }
    bad_range = update(m0, 1, "move 0,2 0,0")
    bad_occ = update(m0, 1, "move 0,2 -1,2")
    bad_enemy = update(m0, 1, "move 0,-2 0,-1")
    bad_off = update(m0, 1, "move 0,2 0,4")
    moved
        and List.len(m1.history) == 1
        and bad_range.units == m0.units and bad_range.history == m0.history
        and bad_occ.units == m0.units and bad_occ.history == m0.history
        and bad_enemy.units == m0.units and bad_enemy.history == m0.history
        and bad_off.units == m0.units and bad_off.history == m0.history
}

# Archer on hill gets range 3; forest cuts infantry damage from 2 to 1 (min 1).
expect {
    hill_archer = {
        ..init(4),
        units: [
            { id: "Aa", side: "A", kind: "archer", q: 1, r: -1, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
            { id: "Bi", side: "B", kind: "infantry", q: -1, r: 1, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
            { id: "Ai", side: "A", kind: "infantry", q: 0, r: 1, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
        ],
    }
    after_arch = update(hill_archer, 1, "attack 1,-1 -1,1")
    after_inf = update(after_arch, 1, "attack 0,1 -1,1")
    arch_hp = match unit_at(after_arch.units, { q: -1, r: 1 }) { Ok(u) => u.hp Err(_) => 99 }
    inf_hp = match unit_at(after_inf.units, { q: -1, r: 1 }) { Ok(u) => u.hp Err(_) => 99 }
    arch_hp == 3 and inf_hp == 2
}

# Combat elimination victory.
expect {
    duel = {
        ..init(7),
        units: [
            { id: "Ai", side: "A", kind: "infantry", q: 0, r: 1, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
            { id: "Ba", side: "B", kind: "archer", q: 0, r: 0, hp: 2, max_hp: 3, moved: Bool.False, attacked: Bool.False },
        ],
    }
    won = update(duel, 1, "attack 0,1 0,0")
    won.outcome == "A" and Str.contains(records(won), "\"outcome\":\"A\"") and Str.contains(records(won), "\"result_kind\":\"match\"")
}

# 3-round shrine hold victory.
expect {
    m = play_cmds(4, ["move 1,1 0,0", "end", "end", "end", "end", "end", "end"])
    m.shrine_holder == "A" and m.shrine_hold == 3 and m.outcome == "A"
}

# AI bot toggle & deterministic execution (bot captures shrine / finishes lethal attack).
expect {
    b0 = {
        ..init(4),
        turn: "B",
        units: [
            { id: "Ai", side: "A", kind: "infantry", q: 0, r: 0, hp: 2, max_hp: 4, moved: Bool.False, attacked: Bool.False },
            { id: "Bi", side: "B", kind: "infantry", q: 0, r: -1, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
        ],
    }
    b1 = update(b0, 1, "bot")
    b1.bot_enabled and b1.outcome == "B"
}

# Bot shrine preference when no enemy is in attack range.
expect {
    b0 = {
        ..init(4),
        turn: "B",
        units: [
            { id: "Ai", side: "A", kind: "infantry", q: 0, r: 3, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
            { id: "Br", side: "B", kind: "rider", q: 0, r: -1, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
        ],
    }
    b1 = update(b0, 1, "bot")
    on_shrine = match unit_at(b1.units, shrine_hex) { Ok(u) => u.id == "Br" Err(_) => Bool.False }
    on_shrine and b1.shrine_holder == "B" and b1.shrine_hold == 1
}

# HistorySave snapshot/restore roundtrip + tamper rejection.
expect {
    m = play_cmds(4, ["move 1,1 0,0", "end", "move 0,-2 0,-1", "end"])
    saved = snapshot(m)
    restored = restore(saved)
    tampered = restore("{\"version\":1,\"seed\":4,\"history\":[\"move 1,1 0,0\"],\"hash\":\"0\"}")
    restored == m and tampered == init(0) and restore("garbage") == init(0)
}

# Valid records JSON with RunGraph + Backup id.backup/v2 manifest.
expect {
    rec = records(play_cmds(4, ["move 1,1 0,0"]))
    valid = match RocJson.decode(rec) { Ok(_) => Bool.True Err(_) => Bool.False }
    valid
        and Str.contains(rec, "\"app_id\":\"hex-tactics\"")
        and Str.contains(rec, "\"result_kind\":\"match\"")
        and Str.contains(rec, "\"id.backup/v2\"")
        and Str.contains(rec, "instances/hex-tactics/graph-proposal.json")
        and !List.any(Str.to_utf8(view(init(4))), |b| b == 27)
}

# Hint/auto/score/buttons/next (lane SP).
expect {
    hinted = update(init(4), 1, "hint")
    Str.contains(hinted.message, "Hint for Side A:") and hinted.units == init(4).units
        and restore(snapshot(hinted)) == hinted
}
expect {
    autoed = update(init(4), 1, "auto")
    autoed.turn == "B" and restore(snapshot(autoed)) == autoed
}
expect score_side(init(4), "A") == 175 and Str.contains(view(init(4)), "[Hint]")
expect {
    won = play_cmds(4, ["move 1,1 0,0", "end", "end", "end", "end", "end", "end"])
    nxt = update(won, 1, "next")
    won.outcome == "A" and nxt.seed == 5 and nxt.outcome == "in_progress" and nxt.round == 1
}
expect update(init(4), 1, "solo").bot_enabled
