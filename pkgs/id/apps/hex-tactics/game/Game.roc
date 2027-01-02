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
import primitives.Cohort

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
    difficulty : Str,
    seed : U64,
    stage : U64,
    round : U64,
    turn : Str,
    shrine_holder : Str,
    shrine_hold : U64,
    bot_enabled : Bool,
    paused : Bool,
    show_help : Bool,
    selected : Str,
    flanks : U64,
    outcome : Str,
    units : List(Unit),
    message : Str,
    history : List(Str),
    cues : List(Str),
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

max_stage : U64
max_stage = 3

max_seed : U64
max_seed = 999999999

help_text : Str
help_text = "move q1,r1 q2,r2 | attack q1,r1 q2,r2 | preview q,r | end | hint | auto | bot | pause | help | next | reset"

terrain_at : Model, Hex -> Str
terrain_at = |m, hex| HexRules.stage_terrain(m.stage, m.seed, hex)

clamp_stage : U64 -> U64
clamp_stage = |s| if s <= 1 { 1 } else if s >= max_stage { max_stage } else { s }

add_cue : List(Str), Str -> List(Str)
add_cue = |cues, cue| {
    is_terminal = cue == "win" or cue == "loss" or cue == "draw"
    if List.len(cues) < 4 {
        List.append(cues, cue)
    } else if is_terminal {
        List.append(List.drop_first(cues, 1), cue)
    } else {
        cues
    }
}

init : U64 -> Model
init = |seed| init_stage(seed, 1, Bool.False)

init_stage : U64, U64, Bool -> Model
init_stage = |seed, raw_stage, bot_enabled| {
    st = clamp_stage(raw_stage)
    safe_seed = seed % (max_seed + 1)
    stage_hist = if st > 1 { ["stage ${st.to_str()}"] } else { [] }
    init_hist = if bot_enabled { List.append(stage_hist, "bot") } else { stage_hist }
    {
        difficulty: "normal",
        seed: safe_seed,
        stage: st,
        round: 1,
        turn: "A",
        shrine_holder: "",
        shrine_hold: 0,
        bot_enabled,
        paused: Bool.False,
        show_help: Bool.False,
        selected: "",
        flanks: 0,
        outcome: "in_progress",
        units: starting_units_for_stage(st),
        message: "Stage ${st.to_str()} (${HexRules.stage_label(st)}): Side A to act. Hold shrine (0,0) for 3 rounds or eliminate Side B.",
        history: init_hist,
        cues: ["menu"],
    }
}

starting_units_for_stage : U64 -> List(Unit)
starting_units_for_stage = |stage| {
    bi_hp = if stage >= 2 { 5 } else { 4 }
    br_hp = if stage >= 3 { 4 } else { 3 }
    [
        { id: "Ai", side: "A", kind: "infantry", q: 0, r: 2, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
        { id: "Aa", side: "A", kind: "archer", q: -1, r: 2, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
        { id: "Ar", side: "A", kind: "rider", q: 1, r: 1, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
        { id: "Bi", side: "B", kind: "infantry", q: 0, r: -2, hp: bi_hp, max_hp: bi_hp, moved: Bool.False, attacked: Bool.False },
        { id: "Ba", side: "B", kind: "archer", q: 1, r: -2, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
        { id: "Br", side: "B", kind: "rider", q: -1, r: -1, hp: br_hp, max_hp: br_hp, moved: Bool.False, attacked: Bool.False },
    ]
}

wants : Model -> Str
wants = |_m| "{}"

next_seed : U64 -> U64
next_seed = |s| if s >= max_seed { 0 } else { s + 1 }

next_stage : U64 -> U64
next_stage = |st| if st >= max_stage { 1 } else { st + 1 }

toggle_pause : Model -> Model
toggle_pause = |m| {
    now_paused = !m.paused
    {
        ..m,
        paused: now_paused,
        show_help: Bool.False,
        message: if now_paused { "PAUSED. Send p or Esc to resume." } else { "Resumed. Side ${m.turn} to act." },
        history: List.append(m.history, "pause"),
        cues: ["click"],
    }
}

toggle_help : Model -> Model
toggle_help = |m| {
    now_open = !m.show_help
    {
        ..m,
        show_help: now_open,
        message: if now_open { "Help open. Send h, ?, or Esc to close." } else { "Help closed. Side ${m.turn} to act." },
        history: List.append(m.history, "help"),
        cues: ["click"],
    }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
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
        Ok(d) => { ..m, difficulty: d }
        Err(_) => {
            next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and next.difficulty == "normal" {
                { ..next, difficulty: m.difficulty }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, pid, raw| {
    if pid == 0 {
        model
    } else if Str.count_utf8_bytes(raw) > 160 {
        { ..model, message: "Command too long.", cues: ["invalid"] }
    } else {
        clean_raw = Line.sanitize(raw)
        trimmed = Str.trim(raw)
        lower_raw = RocText.lowercase(trimmed)
        is_esc = trimmed == "\u(1b)" or lower_raw == "esc" or lower_raw == "escape"
        if is_esc {
            if model.show_help {
                toggle_help(model)
            } else if model.paused {
                toggle_pause(model)
            } else if model.outcome == "in_progress" {
                toggle_pause(model)
            } else {
                { ..model, message: "Match finished (${model.outcome}). Send next or reset.", cues: ["click"] }
            }
        } else {
            ct = Str.trim(clean_raw)
            if ct == "" {
                model
            } else {
                lower = RocText.lowercase(ct)
                if lower == "reset" or lower == "restart" or lower == "r" {
                    init_stage(model.seed, model.stage, model.bot_enabled)
                } else if lower == "help" or lower == "/help" or lower == "h" or lower == "?" {
                    toggle_help(model)
                } else if lower == "pause" or lower == "/pause" or lower == "p" {
                    if model.outcome == "in_progress" {
                        toggle_pause(model)
                    } else {
                        { ..model, message: "Match finished (${model.outcome}). Send next or reset.", cues: ["invalid"] }
                    }
                } else if model.show_help {
                    { ..model, message: "Help open. Send h, ?, or Esc to close.", cues: ["click"] }
                } else if model.paused {
                    { ..model, message: "PAUSED. Send p or Esc to resume.", cues: ["click"] }
                } else if (lower == "next" or lower == "n") and model.outcome != "in_progress" {
                    init_stage(next_seed(model.seed), next_stage(model.stage), model.bot_enabled)
                } else if model.outcome != "in_progress" {
                    { ..model, message: "Match finished (${model.outcome}). Send next or reset for a new game.", cues: ["invalid"] }
                } else {
                    parts = List.drop_if(Str.split_on(lower, " "), |s| s == "")
                    apply_parts({ ..model, cues: [] }, parts)
                }
            }
        }
    }
}

apply_parts : Model, List(Str) -> Model
apply_parts = |model, parts| match parts {
    ["move", from_s, to_s] => match (parse_hex(from_s), parse_hex(to_s)) {
        (Ok(from), Ok(to)) => apply_move(model, from, to, Bool.True)
        _ => { ..model, message: "Invalid hex coordinates. Use q,r such as move 0,2 0,1.", cues: ["invalid"] }
    }
    ["attack", from_s, to_s] => match (parse_hex(from_s), parse_hex(to_s)) {
        (Ok(from), Ok(to)) => apply_attack(model, from, to, Bool.True)
        _ => { ..model, message: "Invalid hex coordinates. Use q,r such as attack 0,1 0,0.", cues: ["invalid"] }
    }
    ["preview", hex_s] => select_preview(model, hex_s)
    ["select", hex_s] => select_preview(model, hex_s)
    ["clear"] => { ..model, selected: "", message: "Preview cleared.", history: List.append(model.history, "clear"), cues: ["click"] }
    ["stage", st_s] => select_stage(model, st_s)
    ["end"] => finish_turn(model, Bool.True, Bool.True)
    ["pass"] => finish_turn(model, Bool.True, Bool.True)
    ["e"] => finish_turn(model, Bool.True, Bool.True)
    ["hint"] => hint_command(model)
    ["auto"] => auto_command(model)
    ["solo"] => apply_parts(model, ["bot"])
    ["bot"] => {
        enabled = !model.bot_enabled
        toggled = {
            ..model,
            bot_enabled: enabled,
            message: if enabled { "Bot enabled for Side B." } else { "Bot disabled (hotseat)." },
            history: List.append(model.history, "bot"),
            cues: ["click"],
        }
        if enabled and toggled.turn == "B" and toggled.outcome == "in_progress" {
            run_bot_turn(toggled)
        } else {
            toggled
        }
    }
    _ => { ..model, message: "Unknown command. Use: ${help_text}", cues: ["invalid"] }
}

select_preview : Model, Str -> Model
select_preview = |model, hex_s| match parse_hex(hex_s) {
    Err(_) => { ..model, message: "Invalid hex for preview. Use preview q,r.", cues: ["invalid"] }
    Ok(hex) => match unit_at(model.units, hex) {
        Err(_) =>
            if model.selected == "" {
                { ..model, message: "No living unit at (${fmt_hex(hex)}).", cues: ["invalid"] }
            } else {
                {
                    ..model,
                    selected: "",
                    message: "No living unit at (${fmt_hex(hex)}).",
                    history: List.append(model.history, "clear"),
                    cues: ["invalid"],
                }
            }
        Ok(u) => {
            t = terrain_at(model, hex)
            moves = List.len(legal_moves_for(model, u))
            tgts = List.len(legal_targets_for(model, u))
            {
                ..model,
                selected: u.id,
                message: "Preview ${u.id} (${u.kind}, ${u.hp.to_str()}/${u.max_hp.to_str()} HP on ${t}): ${moves.to_str()} moves, ${tgts.to_str()} targets.",
                history: List.append(model.history, "preview ${fmt_hex(hex)}"),
                cues: ["click"],
            }
        }
    }
}

has_gameplay_cmd : List(Str) -> Bool
has_gameplay_cmd = |history|
    List.any(history, |cmd|
        Str.starts_with(cmd, "move ")
            or Str.starts_with(cmd, "attack ")
            or cmd == "end"
            or cmd == "pass"
            or cmd == "e"
            or cmd == "auto"
    )

select_stage : Model, Str -> Model
select_stage = |model, st_s|
    if has_gameplay_cmd(model.history) {
        { ..model, message: "Switch stage before your first move (or reset first).", cues: ["invalid"] }
    } else {
        match U64.from_str(st_s) {
            Ok(st) =>
                if st >= 1 and st <= max_stage {
                    init_stage(model.seed, st, model.bot_enabled)
                } else {
                    { ..model, message: "Stage must be 1, 2, or 3.", cues: ["invalid"] }
                }
            Err(_) => { ..model, message: "Stage must be 1, 2, or 3.", cues: ["invalid"] }
        }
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
    Err(_) => { ..model, message: "No living unit at (${fmt_hex(from)}).", cues: ["invalid"] }
    Ok(unit) => {
        if unit.side != model.turn {
            { ..model, message: "Unit ${unit.id} belongs to Side ${unit.side}; Side ${model.turn} to act.", cues: ["invalid"] }
        } else if unit.moved {
            { ..model, message: "Unit ${unit.id} has already moved this turn.", cues: ["invalid"] }
        } else if !HexRules.legal_move(unit.kind, from, to, occupied_hexes(model.units)) {
            { ..model, message: "Illegal move for ${unit.kind} from (${fmt_hex(from)}) to (${fmt_hex(to)}).", cues: ["invalid"] }
        } else {
            updated = List.map(model.units, |u|
                if u.id == unit.id { { ..u, q: to.q, r: to.r, moved: Bool.True } } else { u })
            hist = if record_cmd { List.append(model.history, "move ${fmt_hex(from)} ${fmt_hex(to)}") } else { model.history }
            dest_t = terrain_at(model, to)
            cue = if same_hex(to, shrine_hex) { "capture" } else { "move" }
            {
                ..model,
                units: updated,
                selected: unit.id,
                message: "${unit.id} (${unit.kind}) moved (${fmt_hex(from)}) -> (${fmt_hex(to)}) [${dest_t}].",
                history: hist,
                cues: add_cue(model.cues, cue),
            }
        }
    }
}

ally_hexes : Model, Str -> List(Hex)
ally_hexes = |m, side| List.map(side_units(m.units, side), unit_hex)

apply_attack : Model, Hex, Hex, Bool -> Model
apply_attack = |model, from, to, record_cmd| match (unit_at(model.units, from), unit_at(model.units, to)) {
    (Err(_), _) => { ..model, message: "No living attacker at (${fmt_hex(from)}).", cues: ["invalid"] }
    (_, Err(_)) => { ..model, message: "No living target at (${fmt_hex(to)}).", cues: ["invalid"] }
    (Ok(attacker), Ok(target)) => {
        from_t = terrain_at(model, from)
        target_t = terrain_at(model, to)
        if attacker.side != model.turn {
            { ..model, message: "Unit ${attacker.id} belongs to Side ${attacker.side}; Side ${model.turn} to act.", cues: ["invalid"] }
        } else if target.side == model.turn {
            { ..model, message: "Cannot attack friendly unit ${target.id}.", cues: ["invalid"] }
        } else if attacker.attacked {
            { ..model, message: "Unit ${attacker.id} has already attacked this turn.", cues: ["invalid"] }
        } else if !HexRules.legal_attack(attacker.kind, from_t, from, to, target_t) {
            { ..model, message: "Target (${fmt_hex(to)}) is out of range for ${attacker.kind} on ${from_t}.", cues: ["invalid"] }
        } else {
            flanked = HexRules.is_flanking(from, to, ally_hexes(model, attacker.side))
            dmg = HexRules.flank_damage(attacker.kind, target_t, flanked)
            new_hp = if target.hp > dmg { target.hp - dmg } else { 0 }
            updated = List.map(model.units, |u|
                if u.id == attacker.id { { ..u, attacked: Bool.True } }
                else if u.id == target.id { { ..u, hp: new_hp } }
                else { u })
            enemy = rival_side(model.turn)
            outcome = if List.is_empty(side_units(updated, enemy)) { model.turn } else { "in_progress" }
            flank_s = if flanked { " [FLANK +1]" } else { "" }
            slain = if new_hp == 0 { " (eliminated!)" } else { " (${new_hp.to_str()} HP left)" }
            msg = if outcome != "in_progress" {
                "${attacker.id} hits ${target.id} for ${dmg.to_str()}${flank_s}${slain}. Side ${outcome} wins by elimination!"
            } else {
                "${attacker.id} hits ${target.id} for ${dmg.to_str()}${flank_s}${slain}."
            }
            cue1 = if new_hp == 0 { "explosion" } else { "hit" }
            cues1 = add_cue(model.cues, cue1)
            cues2 = if outcome != "in_progress" { add_cue(cues1, if outcome == "A" { "win" } else { "loss" }) } else if flanked { add_cue(cues1, "check") } else { cues1 }
            hist = if record_cmd { List.append(model.history, "attack ${fmt_hex(from)} ${fmt_hex(to)}") } else { model.history }
            flanks = if flanked { model.flanks + 1 } else { model.flanks }
            { ..model, units: updated, outcome, flanks, message: msg, history: hist, cues: cues2 }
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
    if List.is_empty(side_units(refreshed, "B")) {
        { ..model, units: refreshed, outcome: "A", message: "Side A wins by elimination!", history: hist, cues: add_cue(model.cues, "win") }
    } else if List.is_empty(side_units(refreshed, "A")) {
        { ..model, units: refreshed, outcome: "B", message: "Side B wins by elimination!", history: hist, cues: add_cue(model.cues, "loss") }
    } else if model.turn == "A" {
        next = {
            ..model,
            turn: "B",
            selected: "",
            units: refreshed,
            message: "Side B to act (round ${model.round.to_str()}).",
            history: hist,
            cues: add_cue(model.cues, "click"),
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
        cue = if outcome == "draw" {
            "draw"
        } else if outcome == "A" {
            "win"
        } else if outcome == "B" {
            "loss"
        } else if shrine.holder != "" and shrine.hold + 1 >= shrine_target {
            "boss"
        } else if shrine.holder != "" {
            "capture"
        } else {
            "click"
        }
        {
            ..model,
            round: if outcome == "in_progress" { next_round } else { model.round },
            turn: if outcome == "in_progress" { "A" } else { model.turn },
            selected: "",
            shrine_holder: shrine.holder,
            shrine_hold: shrine.hold,
            outcome,
            units: refreshed,
            message: msg,
            history: hist,
            cues: add_cue(model.cues, cue),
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

legal_moves_for : Model, Unit -> List(Hex)
legal_moves_for = |m, u|
    if u.moved or u.hp == 0 {
        []
    } else {
        from = unit_hex(u)
        occ = occupied_hexes(m.units)
        List.keep_if(all_hexes, |h| HexRules.legal_move(u.kind, from, h, occ))
    }

legal_targets_for : Model, Unit -> List(Hex)
legal_targets_for = |m, u|
    if u.attacked or u.hp == 0 {
        []
    } else {
        from = unit_hex(u)
        from_t = terrain_at(m, from)
        enemies = side_units(m.units, rival_side(u.side))
        List.fold(enemies, [], |acc, e| {
            to = unit_hex(e)
            if HexRules.legal_attack(u.kind, from_t, from, to, terrain_at(m, to)) {
                List.append(acc, to)
            } else {
                acc
            }
        })
    }

## Total potential enemy damage threatening `hex` (accounting for hill range, forest defense & flanking).
threat_damage : Model, Str, Hex -> U64
threat_damage = |m, my_side, hex| {
    target_t = terrain_at(m, hex)
    enemy_side = rival_side(my_side)
    enemies = side_units(m.units, enemy_side)
    enemy_hexes = List.map(enemies, unit_hex)
    List.fold(enemies, 0, |acc, e| {
        e_hex = unit_hex(e)
        e_t = terrain_at(m, e_hex)
        if HexRules.legal_attack(e.kind, e_t, e_hex, hex, target_t) {
            flanked = HexRules.is_flanking(e_hex, hex, enemy_hexes)
            acc + HexRules.flank_damage(e.kind, target_t, flanked)
        } else {
            acc
        }
    })
}

best_attack_scored : Model, Unit -> { target : Try(Hex, [None]), score : I64 }
best_attack_scored = |m, attacker| {
    from = unit_hex(attacker)
    from_t = terrain_at(m, from)
    allies = ally_hexes(m, attacker.side)
    enemies = side_units(m.units, rival_side(attacker.side))
    List.fold(enemies, { target: Err(None), score: -1 }, |acc, e| {
        to = unit_hex(e)
        to_t = terrain_at(m, to)
        if !HexRules.legal_attack(attacker.kind, from_t, from, to, to_t) {
            acc
        } else {
            flanked = HexRules.is_flanking(from, to, allies)
            dmg = HexRules.flank_damage(attacker.kind, to_t, flanked)
            lethal = if dmg >= e.hp { 1000.I64 } else { 0.I64 }
            on_shrine = if same_hex(to, shrine_hex) { 260.I64 } else { 0.I64 }
            role_bonus = if e.kind == "archer" { 90.I64 } else if e.kind == "rider" { 60.I64 } else { 30.I64 }
            flank_bonus = if flanked { 75.I64 } else { 0.I64 }
            focus = ((e.max_hp - e.hp) * 45).to_i64_wrap()
            score = lethal + (dmg * 55).to_i64_wrap() + on_shrine + role_bonus + flank_bonus + focus
            if score > acc.score { { target: Ok(to), score } } else { acc }
        }
    })
}

best_attack_for : Model, Unit -> Try(Hex, [None])
best_attack_for = |m, attacker| best_attack_scored(m, attacker).target

move_score : Model, Unit, Hex -> I64
move_score = |m, u, dest| {
    terr = terrain_at(m, dest)
    enemy_side = rival_side(u.side)
    enemies = side_units(m.units, enemy_side)
    other_allies = List.keep_if(side_units(m.units, u.side), |a| a.id != u.id)
    shrine_dist = HexRules.axial_distance(dest, shrine_hex).to_i64_wrap()
    urgent_shrine = m.shrine_holder == enemy_side and m.shrine_hold >= 1
    shrine_bonus = if same_hex(dest, shrine_hex) {
        if urgent_shrine { 750.I64 } else { 520.I64 }
    } else {
        (6 - shrine_dist) * (if urgent_shrine { 30.I64 } else { 20.I64 })
    }
    terr_bonus = if terr == "hill" {
        if u.kind == "archer" { 120.I64 } else { 45.I64 }
    } else if terr == "forest" {
        if u.hp <= 2 { 95.I64 } else { 65.I64 }
    } else {
        0.I64
    }
    incoming = threat_damage(m, u.side, dest).to_i64_wrap()
    lethal_risk = if incoming >= u.hp.to_i64_wrap() { 180.I64 } else { 0.I64 }
    threat_penalty = incoming * (if u.hp <= 2 { 55.I64 } else { 25.I64 }) + lethal_risk
    ## Archer spacing: avoid ending adjacent to melee enemies when possible.
    melee_adj_penalty = if u.kind == "archer" {
        near_melee = List.any(enemies, |e| e.kind != "archer" and HexRules.axial_distance(dest, unit_hex(e)) == 1)
        if near_melee { 140.I64 } else { 0.I64 }
    } else {
        0.I64
    }
    ## Flanking setup: reward moving adjacent to an enemy already engaged by an ally.
    flank_setup = if List.any(enemies, |e| {
        eh = unit_hex(e)
        HexRules.axial_distance(dest, eh) == 1 and List.any(other_allies, |a| HexRules.axial_distance(unit_hex(a), eh) == 1)
    }) { 110.I64 } else { 0.I64 }
    attack_bonus = if u.attacked {
        0.I64
    } else {
        can_hit = List.any(enemies, |e| {
            e_hex = unit_hex(e)
            HexRules.legal_attack(u.kind, terr, dest, e_hex, terrain_at(m, e_hex))
        })
        if can_hit { 130.I64 } else { 0.I64 }
    }
    shrine_bonus + terr_bonus + attack_bonus + flank_setup - threat_penalty - melee_adj_penalty
}

best_move_scored : Model, Unit -> { dest : Try(Hex, [None]), gain : I64 }
best_move_scored = |m, u| {
    from = unit_hex(u)
    occ = occupied_hexes(m.units)
    cur_score = move_score(m, u, from)
    best = List.fold(all_hexes, { dest: Err(None), score: cur_score }, |acc, h| {
        if !HexRules.legal_move(u.kind, from, h, occ) {
            acc
        } else {
            s = move_score(m, u, h)
            if s > acc.score { { dest: Ok(h), score: s } } else { acc }
        }
    })
    { dest: best.dest, gain: best.score - cur_score }
}

best_move_for : Model, Unit -> Try(Hex, [None])
best_move_for = |m, u| best_move_scored(m, u).dest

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

## Order units so melee/flankers set up before ranged focus-fire finishes,
## giving archers safer hill/spacing choices.
bot_unit_order : Model -> List(Str)
bot_unit_order = |model| {
    active = side_units(model.units, model.turn)
    rank = |u| if u.kind == "rider" { 0.U64 } else if u.kind == "infantry" { 1.U64 } else { 2.U64 }
    ordered = List.join([
        List.keep_if(active, |u| rank(u) == 0),
        List.keep_if(active, |u| rank(u) == 1),
        List.keep_if(active, |u| rank(u) == 2),
    ])
    List.map(ordered, |u| u.id)
}

run_bot_turn : Model -> Model
run_bot_turn = |model| {
    ids = bot_unit_order(model)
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

## Hint evaluates all un-acted units and recommends the highest-value action.
hint_command : Model -> Model
hint_command = |model| {
    active = side_units(model.units, model.turn)
    best = List.fold(active, { text: "end", score: 0.I64 }, |acc, u| {
        atk = if u.attacked { { target: Err(None), score: -1.I64 } } else { best_attack_scored(model, u) }
        mv = if u.moved { { dest: Err(None), gain: 0.I64 } } else { best_move_scored(model, u) }
        after_atk = match atk.target {
            Ok(target) =>
                if atk.score + 200 > acc.score {
                    { text: "attack ${fmt_hex(unit_hex(u))} ${fmt_hex(target)}", score: atk.score + 200 }
                } else {
                    acc
                }
            Err(_) => acc
        }
        match mv.dest {
            Ok(dest) =>
                if mv.gain > after_atk.score {
                    { text: "move ${fmt_hex(unit_hex(u))} ${fmt_hex(dest)}", score: mv.gain }
                } else {
                    after_atk
                }
            Err(_) => after_atk
        }
    })
    { ..model, message: "Hint for Side ${model.turn}: ${best.text}", history: List.append(model.history, "hint"), cues: ["click"] }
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
        t = terrain_at(m, h)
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

roster_line : Model, Str -> Str
roster_line = |m, side| {
    items = List.map(List.keep_if(m.units, |u| u.side == side), |u| {
        if u.hp == 0 {
            "${u.id}:KO"
        } else {
            sel = if m.selected == u.id { "*" } else { "" }
            flags = "${if u.moved { "m" } else { "" }}${if u.attacked { "a" } else { "" }}"
            flag_s = if flags == "" { "" } else { "[${flags}]" }
            "${sel}${u.id}@${u.q.to_str()},${u.r.to_str()}:${u.hp.to_str()}hp${flag_s}"
        }
    })
    "${side}: ${Str.join_with(items, "  ")}"
}

selected_unit : Model -> Try(Unit, [None])
selected_unit = |m|
    if m.selected == "" {
        Err(None)
    } else {
        match List.find_first(m.units, |u| u.id == m.selected and u.hp > 0) {
            Ok(u) => Ok(u)
            Err(_) => Err(None)
        }
    }

preview_line : Model -> Str
preview_line = |m| match selected_unit(m) {
    Err(_) => ""
    Ok(u) => {
        hex = unit_hex(u)
        terr = terrain_at(m, hex)
        moves = List.map(legal_moves_for(m, u), fmt_hex)
        tgts = List.map(legal_targets_for(m, u), fmt_hex)
        mv_s = if List.is_empty(moves) { "none" } else { Str.join_with(List.sublist(moves, { start: 0, len: 8 }), " ") }
        tg_s = if List.is_empty(tgts) { "none" } else { Str.join_with(tgts, " ") }
        "Selected ${u.id} (${u.kind} on ${terr}): Move=[${mv_s}]  Attack=[${tg_s}]"
    }
}

help_overlay_lines : List(Str)
help_overlay_lines = [
    "+------------------ HEX TACTICS HELP & LEGEND ------------------+",
    "| Controls: move q1,r1 q2,r2 | attack q1,r1 q2,r2 | preview q,r |",
    "|   end/pass | hint | auto | bot | stage 1-3 | next | reset     |",
    "|   P/pause = Pause | H/?/help = Help | Esc = Close/Pause       |",
    "| Units:                                                        |",
    "|   i Infantry : 4 HP, Move 1, Range 1, Power 2 (shield line)   |",
    "|   a Archer   : 3 HP, Move 1, Range 2, Power 1 (keep spacing)  |",
    "|   r Rider    : 3 HP, Move 2, Range 1, Power 2 (flank/shrine)  |",
    "| Terrain & Tactics:                                            |",
    "|   S Shrine (0,0): hold 3 consecutive rounds to win            |",
    "|   H Hill  : +1 attack range (Archers reach 3 hexes!)          |",
    "|   F Forest: -1 incoming damage (min 1)                        |",
    "|   Flank   : +1 dmg if another living ally is beside target    |",
    "| Stages: 1 Twin Pass | 2 Highland Ridge | 3 Citadel Grove      |",
    "| Press H, ?, or Esc to close this guide and resume play.       |",
    "+---------------------------------------------------------------+",
]

view : Model -> Str
view = |m| {
    shrine_s = if m.shrine_holder == "" {
        "Shrine: open"
    } else {
        "Shrine: ${m.shrine_holder} (${m.shrine_hold.to_str()}/${shrine_target.to_str()})"
    }
    mode_s = if m.bot_enabled { "vs Bot" } else { "Hotseat" }
    rows = List.map([-3, -2, -1, 0, 1, 2, 3], |r| render_row(m, r))
    header = "HEX TACTICS  S${m.stage.to_str()} ${HexRules.stage_label(m.stage)}  seed=${m.seed.to_str()}  round=${m.round.to_str()}/${max_rounds.to_str()}  turn=${m.turn}  ${shrine_s}  [${mode_s}]"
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
    pv = preview_line(m)
    overlay = if m.show_help {
        help_overlay_lines
    } else if m.paused {
        [
            "+------------- PAUSED -------------+",
            "| Match frozen. P or Esc resumes.  |",
            "| H or ? opens tactical help.      |",
            "+----------------------------------+",
        ]
    } else {
        []
    }
    Str.join_with(List.join([
        ["${header}${outcome_s}"],
        ["Goal: eliminate the rival squad or hold the shrine ${shrine_target.to_str()} rounds.  Score A ${score_side(m, "A").to_str()}  B ${score_side(m, "B").to_str()}  Flanks ${m.flanks.to_str()}"],
        rows,
        [roster_line(m, "A"), roster_line(m, "B")],
        ["Legend: S=shrine H=hill F=forest .=plain  i=infantry a=archer r=rider  *=selected"],
        if pv == "" { [] } else { [pv] },
        if danger == "" { [] } else { [danger] },
        overlay,
        [m.message, "[End] [Hint] [Auto] [Bot] [Pause] [Help] [Next] [Reset]", help_text],
    ]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

mix_str : U64, Str -> U64
mix_str = |h, s| List.fold(Str.to_utf8(s), h, |acc, b| Rng.step(U64.bitwise_xor(acc, b.to_u64())))

compute_hash : Model -> U64
compute_hash = |m| {
    flags = (if m.bot_enabled { 1 } else { 0 }) + (if m.paused { 2 } else { 0 }) + (if m.show_help { 4 } else { 0 })
    base = Rng.step(U64.bitwise_xor(m.seed, 11400714819323198485))
    h1 = Rng.step(U64.bitwise_xor(base, m.stage * 53 + m.round * 17 + m.shrine_hold * 31 + m.flanks * 11 + flags))
    h2 = mix_str(mix_str(mix_str(mix_str(h1, m.turn), m.shrine_holder), m.outcome), m.selected)
    List.fold(m.units, h2, |acc, u| {
        s1 = Rng.step(U64.bitwise_xor(acc, (u.q + 16).to_u64_wrap() * 7 + (u.r + 16).to_u64_wrap() * 13))
        s2 = Rng.step(U64.bitwise_xor(s1, u.hp * 29 + (if u.moved { 2 } else { 0 }) + (if u.attacked { 4 } else { 0 })))
        mix_str(s2, u.id)
    })
}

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
id_raw_snapshot = |m| HistorySave.write(m.seed, m.history, compute_hash(m))

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    HistorySave.restore(text, init, |m, line| update(m, 1, line), |m| m.history, compute_hash)

## --- Adaptive MML music & declarative scene-canvas JSON ---

music_mml : Model -> Str
music_mml = |m|
    if m.outcome == "A" {
        "t132 v11 o4 l8 c e g o5 c4 o4 b g o5 c2"
    } else if m.outcome == "B" or m.outcome == "draw" {
        "t92 v9 o3 l4 a g f e2"
    } else if m.shrine_hold >= 2 or m.round >= 20 {
        "t136 v12 o3 l8 d d f d g d a g f d e c d4 r4 d d f d a g f e d2"
    } else if m.stage >= 3 {
        "t124 v11 o3 l8 e g b g o4 c o3 b a g e g b a g f# e4"
    } else if m.stage == 2 {
        "t116 v10 o4 l8 d f a g f e d c o3 a o4 c d f e4 d4"
    } else {
        "t104 v9 o4 l8 d4 e4 f4 a4 g4 f4 e4 d4 c4 d4 e4 c4 d2 r2"
    }

intensity_str : Model -> Str
intensity_str = |m|
    if m.outcome != "in_progress" {
        "0.25"
    } else if m.shrine_hold >= 2 or m.round >= 20 {
        "0.88"
    } else if m.stage >= 3 {
        "0.72"
    } else if m.stage == 2 or m.shrine_hold >= 1 {
        "0.55"
    } else {
        "0.35"
    }

scene_theme : Model -> Str
scene_theme = |m|
    if m.stage >= 3 { "dusk" } else if m.stage == 2 { "copper" } else { "grove" }

scene_bg : Model -> Str
scene_bg = |m|
    if m.stage >= 3 { "#110e30" } else if m.stage == 2 { "#211411" } else { "#15182f" }

terrain_tile_char : Model, U64, U64 -> Str
terrain_tile_char = |m, gx, gy| {
    found = List.fold(all_hexes, " ", |acc, h| {
        if acc != " " {
            acc
        } else {
            p = HexRules.axial_to_grid(h)
            if p.x == gx and p.y == gy {
                t = terrain_at(m, h)
                if t == "shrine" { "S" }
                else if t == "hill" { "H" }
                else if t == "forest" { "F" }
                else { "." }
            } else {
                acc
            }
        }
    })
    found
}

scene_layer_rows : Model -> List(Str)
scene_layer_rows = |m|
    List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14], |gy| {
        row_s = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14], |gx| terrain_tile_char(m, gx, gy))
        Line.json_quote(Str.join_with(row_s, ""))
    })

unit_tint : Unit -> Str
unit_tint = |u|
    if u.side == "A" {
        if u.kind == "archer" { "#35d6bd" } else if u.kind == "rider" { "#c2eaff" } else { "#5bbaf8" }
    } else {
        if u.kind == "archer" { "#ff8837" } else if u.kind == "rider" { "#ff7ca6" } else { "#e44948" }
    }

scene_entity_json : Model, Unit -> Str
scene_entity_json = |m, u| {
    h = unit_hex(u)
    p = HexRules.axial_to_grid(h)
    terr = terrain_at(m, h)
    role = if u.side == "A" { "player" } else { "enemy" }
    dir = if u.side == "A" { "1" } else { "-1" }
    tg = if u.hp == 1 { "1" } else { "0" }
    sh = if terr == "forest" { "true" } else { "false" }
    Str.join_with([
        "{\"id\":${Line.json_quote(u.id)}",
        "\"kind\":${Line.json_quote(u.kind)}",
        "\"role\":${Line.json_quote(role)}",
        "\"x\":${p.x.to_str()}",
        "\"y\":${p.y.to_str()}",
        "\"w\":1.1,\"h\":1.1",
        "\"dir\":${dir}",
        "\"hp\":${u.hp.to_str()}",
        "\"maxHp\":${u.max_hp.to_str()}",
        "\"tint\":${Line.json_quote(unit_tint(u))}",
        "\"telegraph\":${tg}",
        "\"shield\":${sh}}",
    ], ",")
}

beam_json : Hex, Str, Str -> Str
beam_json = |hex, color, alpha| {
    p = HexRules.axial_to_grid(hex)
    "{\"x\":${p.x.to_str()},\"y\":${p.y.to_str()},\"w\":1,\"h\":1,\"color\":${Line.json_quote(color)},\"alpha\":${alpha},\"kind\":\"glow\"}"
}

scene_beams_json : Model -> Str
scene_beams_json = |m| {
    shrine_col = if m.shrine_holder == "A" { "#5bbaf8" } else if m.shrine_holder == "B" { "#ff7ca6" } else { "#ffc94c" }
    base = [beam_json(shrine_hex, shrine_col, "0.42")]
    extra = match selected_unit(m) {
        Err(_) => []
        Ok(u) => {
            mvs = List.map(List.sublist(legal_moves_for(m, u), { start: 0, len: 12 }), |h| beam_json(h, "#35d6bd", "0.28"))
            tgs = List.map(List.sublist(legal_targets_for(m, u), { start: 0, len: 6 }), |h| beam_json(h, "#e44948", "0.48"))
            List.concat(mvs, tgs)
        }
    }
    "[${Str.join_with(List.concat(base, extra), ",")}]"
}

scene_json : Model -> Str
scene_json = |m| {
    rows_j = "[${Str.join_with(scene_layer_rows(m), ",")}]"
    ents_j = "[${Str.join_with(List.map(living_units(m), |u| scene_entity_json(m, u)), ",")}]"
    label = if m.shrine_holder == "" {
        "SHRINE OPEN"
    } else {
        "SHRINE ${m.shrine_holder} ${m.shrine_hold.to_str()}/${shrine_target.to_str()}"
    }
    boss_hp = if m.shrine_holder == "" { "0" } else { m.shrine_hold.to_str() }
    tile_colors = "{\"S\":\"#ffc94c\",\"H\":\"#d8864e\",\"F\":\"#20805b\",\".\":\"#303753\"}"
    Str.join_with([
        "{\"w\":15,\"h\":15",
        "\"theme\":${Line.json_quote(scene_theme(m))}",
        "\"bg\":${Line.json_quote(scene_bg(m))}",
        "\"stage\":${Line.json_quote(m.stage.to_str())}",
        "\"zone\":${Line.json_quote(HexRules.stage_label(m.stage))}",
        "\"layers\":[{\"name\":\"terrain\",\"w\":15,\"h\":15,\"cells\":${rows_j},\"tileColors\":${tile_colors}}]",
        "\"beams\":${scene_beams_json(m)}",
        "\"entities\":${ents_j}",
        "\"hud\":{\"bossHp\":${boss_hp},\"bossMaxHp\":${shrine_target.to_str()},\"bossLabel\":${Line.json_quote(label)}}}",
    ], ",")
}

graph_proposal : Model -> Str
graph_proposal = |m| {
    run_id = "hex-tactics-${m.seed.to_str()}-s${m.stage.to_str()}-r${m.round.to_str()}"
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
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score_a\":", d, "")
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
    gp = graph_proposal(m)
    snap = snapshot(m)
    hash_s = compute_hash(m).to_str()
    mml = music_mml(m)
    is_boss = m.shrine_hold >= 2 or m.round >= 20
    cues_j = "[${Str.join_with(List.map(m.cues, Line.json_quote), ",")}]"
    music_j = Str.join_with([
        "{\"theme\":\"tactics\"",
        "\"boss\":${if is_boss { "true" } else { "false" }}",
        "\"intensity\":${intensity_str(m)}",
        "\"mml\":${Line.json_quote(mml)}}",
    ], ",")
    backup_json = Backup.manifest_json("hex-tactics", "hex-tactics-${m.seed.to_str()}-s${m.stage.to_str()}-r${m.round.to_str()}", [
        Backup.artifact("instances/hex-tactics/graph-proposal.json", "application/json", gp),
        Backup.artifact("instances/hex-tactics/save.json", "application/json", snap),
    ])
    summary = if m.outcome == "in_progress" {
        "Stage ${m.stage.to_str()} Round ${m.round.to_str()}, Side ${m.turn} to act (shrine ${if m.shrine_holder == "" { "open" } else { m.shrine_holder }} ${m.shrine_hold.to_str()}/${shrine_target.to_str()})"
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
        "\"stage\":${m.stage.to_str()}",
        "\"stage_label\":${Line.json_quote(HexRules.stage_label(m.stage))}",
        "\"round\":${m.round.to_str()}",
        "\"turn\":${Line.json_quote(m.turn)}",
        "\"shrine_holder\":${Line.json_quote(m.shrine_holder)}",
        "\"shrine_hold\":${m.shrine_hold.to_str()}",
        "\"bot_enabled\":${if m.bot_enabled { "true" } else { "false" }}",
        "\"paused\":${if m.paused { "true" } else { "false" }}",
        "\"show_help\":${if m.show_help { "true" } else { "false" }}",
        "\"flanks\":${m.flanks.to_str()}",
        "\"outcome\":${Line.json_quote(m.outcome)}",
        "\"hp_a\":${side_hp(m.units, "A").to_str()}",
        "\"score_a\":${score_side(m, "A").to_str()}",
        "\"score_b\":${score_side(m, "B").to_str()}",
        "\"hp_b\":${side_hp(m.units, "B").to_str()}",
        "\"history_length\":${List.len(m.history).to_str()}",
        "\"state_hash\":${Line.json_quote(hash_s)}",
        "\"audio_cues\":${cues_j}",
        "\"mml\":${Line.json_quote(mml)}",
        "\"music\":${music_j}",
        "\"scene\":${scene_json(m)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

play_cmds : U64, List(Str) -> Model
play_cmds = |seed, cmds| List.fold(cmds, init(seed), |m, c| update(m, 1, c))

# --- Expect Suite ---

# Oracle: Initial state and HexRules terrain parity on Stage 1.
expect {
    m = init(4)
    List.len(living_units(m)) == 6
        and side_hp(m.units, "A") == 10
        and side_hp(m.units, "B") == 10
        and m.stage == 1
        and HexRules.terrain(4, { q: 1, r: -1 }) == "hill"
        and HexRules.terrain(5, { q: 1, r: -1 }) == "forest"
        and List.len(all_hexes) == 37
}

# Oracle: Legal move, rider range 2, and illegal move rejection without state mutation.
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

# Oracle: Archer on hill gets range 3; forest cuts infantry damage from 2 to 1 (min 1).
expect {
    hill_archer = {
        ..init(4),
        units: [
            { id: "Aa", side: "A", kind: "archer", q: 1, r: -1, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
            { id: "Bi", side: "B", kind: "infantry", q: -1, r: 1, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
            { id: "Ai", side: "A", kind: "infantry", q: 0, r: 2, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
        ],
    }
    after_arch = update(hill_archer, 1, "attack 1,-1 -1,1")
    moved_inf = update(after_arch, 1, "move 0,2 0,1")
    after_inf = update(moved_inf, 1, "attack 0,1 -1,1")
    arch_hp = match unit_at(after_arch.units, { q: -1, r: 1 }) { Ok(u) => u.hp Err(_) => 99 }
    inf_hp = match unit_at(after_inf.units, { q: -1, r: 1 }) { Ok(u) => u.hp Err(_) => 99 }
    arch_hp == 3 and inf_hp == 2
}

# Oracle: Flanking adds +1 bonus damage when another living ally is adjacent to the target.
expect {
    flank_setup = {
        ..init(4),
        units: [
            { id: "Ai", side: "A", kind: "infantry", q: 0, r: 1, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
            { id: "Ar", side: "A", kind: "rider", q: 1, r: 0, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
            { id: "Bi", side: "B", kind: "infantry", q: 0, r: 0, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
        ],
    }
    hit = update(flank_setup, 1, "attack 0,1 0,0")
    rem = match unit_at(hit.units, shrine_hex) { Ok(u) => u.hp Err(_) => 99 }
    rem == 1 and hit.flanks == 1 and Str.contains(hit.message, "[FLANK +1]")
}

# Oracle: Combat elimination victory.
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

# Oracle: 3-round shrine hold victory (canonical playthroughs.mjs contract).
expect {
    m = play_cmds(4, ["move 1,1 0,0", "end", "end", "end", "end", "end", "end"])
    m.shrine_holder == "A" and m.shrine_hold == 3 and m.outcome == "A"
}

# Oracle: AI bot toggle & deterministic execution (bot captures shrine / finishes lethal attack).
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

# Oracle: Bot shrine preference when no enemy is in attack range.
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

# Oracle: Tactical AI keeps archer out of melee adjacency when attacking from range.
expect {
    s0 = {
        ..init(4),
        turn: "B",
        units: [
            { id: "Ai", side: "A", kind: "infantry", q: 0, r: 0, hp: 4, max_hp: 4, moved: Bool.False, attacked: Bool.False },
            { id: "Ba", side: "B", kind: "archer", q: 0, r: -1, hp: 3, max_hp: 3, moved: Bool.False, attacked: Bool.False },
        ],
    }
    dest = match List.find_first(s0.units, |u| u.id == "Ba") {
        Ok(arch) => best_move_for(s0, arch)
        Err(_) => Err(None)
    }
    match dest {
        Ok(h) => HexRules.axial_distance(h, shrine_hex) >= 2
        Err(_) => Bool.False
    }
}

# Oracle: HistorySave snapshot/restore roundtrip + tamper, negative, and huge overflow rejection.
expect {
    m = play_cmds(4, ["move 1,1 0,0", "end", "move 0,-2 0,-1", "end"])
    saved = snapshot(m)
    restored = restore(saved)
    tampered = restore("{\"version\":1,\"seed\":4,\"history\":[\"move 1,1 0,0\"],\"hash\":\"0\"}")
    neg_seed = restore("{\"version\":1,\"seed\":-1,\"history\":[],\"hash\":\"0\"}")
    huge_seed = restore("{\"version\":1,\"seed\":99999999999999999999,\"history\":[],\"hash\":\"0\"}")
    bad_ver = restore("{\"version\":99999999999999999999,\"seed\":1,\"history\":[],\"hash\":\"0\"}")
    restored == m and tampered == init(0) and neg_seed == init(0) and huge_seed == init(0) and bad_ver == init(0) and restore("garbage") == init(0)
}

# Oracle: Pause, Help, and Esc toggle cleanly, block gameplay, freeze wants(), and never leak ESC bytes.
expect {
    m0 = init(4)
    p1 = update(m0, 1, "p")
    blocked_p = update(p1, 1, "move 1,1 0,0")
    h1 = update(p1, 1, "?")
    esc_close_help = update(h1, 1, "Escape")
    esc_resume = update(esc_close_help, 1, "\u(1b)")
    raw_view = view(h1)
    raw_rec = records(h1)
    p1.paused
        and blocked_p.units == m0.units
        and h1.show_help
        and Str.contains(raw_view, "HEX TACTICS HELP")
        and wants(p1) == "{}"
        and wants(h1) == "{}"
        and !esc_close_help.show_help and esc_close_help.paused
        and !esc_resume.paused
        and !List.any(Str.to_utf8(raw_view), |b| b == 27)
        and !List.any(Str.to_utf8(raw_rec), |b| b == 27)
        and !Str.contains(snapshot(esc_resume), "escape")
        and !Str.contains(snapshot(esc_resume), "Escape")
        and restore(snapshot(h1)) == h1
}

# Oracle: Valid records JSON with RunGraph, Backup id.backup/v2, MML, cues, and declarative scene.
expect {
    pv = records(play_cmds(4, ["preview 1,1"]))
    m = play_cmds(4, ["preview 1,1", "move 1,1 0,0"])
    rec = records(m)
    valid = match RocJson.decode(rec) { Ok(_) => Bool.True Err(_) => Bool.False }
    valid
        and Str.contains(pv, "\"alpha\":0.28")
        and Str.contains(rec, "\"app_id\":\"hex-tactics\"")
        and Str.contains(rec, "\"result_kind\":\"match\"")
        and Str.contains(rec, "\"id.backup/v2\"")
        and Str.contains(rec, "\"theme\":\"tactics\"")
        and Str.contains(rec, "\"mml\":\"")
        and Str.contains(rec, "\"audio_cues\":[\"capture\"]")
        and Str.contains(rec, "\"scene\":{")
        and Str.contains(rec, "\"layers\":[")
        and Str.contains(rec, "\"entities\":[")
        and Str.contains(rec, "instances/hex-tactics/graph-proposal.json")
        and !List.any(Str.to_utf8(view(init(4))), |b| b == 27)
}

# Oracle: Hint/auto/score/buttons/stage/next (with overflow-safe seed wrap).
expect {
    hinted = update(init(4), 1, "hint")
    Str.contains(hinted.message, "Hint for Side A:") and hinted.units == init(4).units
        and restore(snapshot(hinted)) == hinted
}
expect {
    autoed = update(init(4), 1, "auto")
    autoed.turn == "B" and restore(snapshot(autoed)) == autoed
}
expect score_side(init(4), "A") == 175 and Str.contains(view(init(4)), "[Hint]") and Str.contains(view(init(4)), "[Pause]") and Str.contains(view(init(4)), "[Help]")
expect {
    st2 = update(init(4), 1, "stage 2")
    st3 = update(init(4), 1, "stage 3")
    st2.stage == 2 and side_hp(st2.units, "B") == 11 and st3.stage == 3 and side_hp(st3.units, "B") == 12
        and restore(snapshot(st2)) == st2
}
expect {
    won = play_cmds(4, ["move 1,1 0,0", "end", "end", "end", "end", "end", "end"])
    nxt = update(won, 1, "next")
    won_max = { ..init(max_seed), outcome: "A", stage: 3 }
    wrapped = update(won_max, 1, "next")
    won.outcome == "A" and nxt.seed == 5 and nxt.stage == 2 and nxt.outcome == "in_progress" and nxt.round == 1
        and restore(snapshot(nxt)) == nxt
        and wrapped.seed == 0 and wrapped.stage == 1
        and restore(snapshot(wrapped)) == wrapped
}
# Oracle: H1, H2, H3 regressions — reset/next preserve stage & bot in HistorySave, empty preview roundtrips, turn-1 UI allows stage switch, terminal cues survive cap.
expect {
    same_saved = |a, b|
        a.seed == b.seed
            and a.stage == b.stage
            and a.round == b.round
            and a.turn == b.turn
            and a.bot_enabled == b.bot_enabled
            and a.paused == b.paused
            and a.show_help == b.show_help
            and a.selected == b.selected
            and a.flanks == b.flanks
            and a.outcome == b.outcome
            and a.shrine_holder == b.shrine_holder
            and a.shrine_hold == b.shrine_hold
            and a.units == b.units
            and a.history == b.history
            and compute_hash(a) == compute_hash(b)
            and snapshot(a) == snapshot(b)
    s2_reset = update(update(init(4), 1, "stage 2"), 1, "reset")
    bot_reset = update(update(init(4), 1, "bot"), 1, "reset")
    both_reset = update(play_cmds(4, ["stage 2", "bot"]), 1, "reset")
    empty_pv = play_cmds(4, ["move 1,1 0,0", "preview 1,1"])
    empty_pv_idle = update(init(4), 1, "preview 0,0")
    after_help_s2 = play_cmds(4, ["?", "Escape", "stage 2"])
    after_pv_s3 = play_cmds(4, ["preview 1,1", "stage 3"])
    after_hint_s2 = play_cmds(4, ["hint", "stage 2"])
    after_bot_s2 = play_cmds(4, ["bot", "stage 2"])
    blocked_s2 = play_cmds(4, ["move 1,1 0,0", "stage 2"])
    same_saved(restore(snapshot(s2_reset)), s2_reset)
        and same_saved(restore(snapshot(bot_reset)), bot_reset)
        and same_saved(restore(snapshot(both_reset)), both_reset)
        and same_saved(restore(snapshot(empty_pv)), empty_pv)
        and same_saved(restore(snapshot(empty_pv_idle)), empty_pv_idle)
        and after_help_s2.stage == 2 and same_saved(restore(snapshot(after_help_s2)), after_help_s2)
        and after_pv_s3.stage == 3
        and after_hint_s2.stage == 2
        and after_bot_s2.stage == 2 and after_bot_s2.bot_enabled and same_saved(restore(snapshot(after_bot_s2)), after_bot_s2)
        and blocked_s2.stage == 1
        and List.last(add_cue(["a", "b", "c", "d"], "win")) == Ok("win")
        and List.last(add_cue(["a", "b", "c", "d"], "loss")) == Ok("loss")
        and List.last(add_cue(["a", "b", "c", "d"], "draw")) == Ok("draw")
}
expect update(init(4), 1, "solo").bot_enabled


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
    sample = "{\"score_a\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score_a\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score_a\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score_a\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
