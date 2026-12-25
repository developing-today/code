import lib.RocNum
import orb.Contact
import orb.Drop
import orb.Game as OrbGame
import replay.Overlay
import lib.RocText
import lib.RocJson

## Deterministic Suika-style integer-board physics drop and merge puzzle.
## Wraps id-orb-merge (Contact, Drop, Game) for exact circle geometry, landing,
## contact resolution, and seeded 3-orb preview, plus id-replay-overlay (Overlay)
## for bounded multi-attempt ghost timelines and failure marker export.

Model : {
    seed : U64,
    core : OrbGame.State,
    aim_x : U64,
    score : U64,
    best_tier : U64,
    target_tier : U64,
    targets_cleared : U64,
    merges : U64,
    chain_merges : U64,
    combo : U64,
    best_combo : U64,
    last_chain : U64,
    last_points : U64,
    last_land_y : U64,
    last_support : Str,
    in_danger : Bool,
    over : Bool,
    phase : Str,
    attempt : U64,
    level : U64,
    hints_used : U64,
    hint_debt : U64,
    base_seed : U64,
    current_frames : List(Overlay.Frame),
    timeline : Overlay.Timeline,
    command_log : List(Str),
    inspect : Str,
    notice : Str,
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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants & Tier Metadata
# ---------------------------------------------------------------------------

seed_mod : U64
seed_mod = 1000000

max_turns : U64
max_turns = 256

max_chain_steps : U64
max_chain_steps = 16

max_command_log : U64
max_command_log = 4096

aim_step : U64
aim_step = 40

max_col : U64
max_col = 20

danger_y : U64
danger_y = 180

starting_target_tier : U64
starting_target_tier = 4

# Winning a run and pressing Next raises the level; each level starts
# one target tier higher (Lv1 -> T4 ... Lv7+ -> T10 Nova directly).
target_for_level : U64 -> U64
target_for_level = |level| if level >= 7 { 10 } else { 3 + level }

# Hint/scout oracle budget: shared, lifetime-of-session cap with
# escalating debt (10, 20, 40, 80, 160). Debt and the used count
# survive reset/next/seed/restore, so they cannot be shed by
# restarting, quitting to a new seed, losing, or snapshot replay.
max_hints : U64
max_hints = 5

hint_cost : U64 -> U64
hint_cost = |used| match used {
    0 => 10
    1 => 20
    2 => 40
    3 => 80
    _ => 160
}

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

sub_floor : U64, U64 -> U64
sub_floor = |a, b| if a > b { a - b } else { 0 }

net_score : Model -> U64
net_score = |m| sub_floor(m.score, m.hint_debt)

# S-F grade from best tier, goals cleared, net (post-debt) score,
# merges, and a win bonus, minus hint/attempt penalties. A Nova win
# grades B-S depending on debt/attempts; a bare top-out grades F.
grade_points : Model -> U64
grade_points = |m| {
    won_bonus = if m.phase == "won" or m.best_tier >= 10 { 200 } else { 0 }
    base = m.best_tier * 70 + m.targets_cleared * 20 + min_u64(net_score(m), 1000) + min_u64(m.merges, 50) * 2 + won_bonus
    penalty = m.hints_used * 25 + min_u64(sub_floor(m.attempt, 1), 12) * 15
    sub_floor(base, penalty)
}

grade_letter : Model -> Str
grade_letter = |m| {
    pts = grade_points(m)
    if pts >= 1800 {
        "S"
    } else if pts >= 1500 {
        "A"
    } else if pts >= 1100 {
        "B"
    } else if pts >= 700 {
        "C"
    } else if pts >= 350 {
        "D"
    } else {
        "F"
    }
}

board_cols : U64
board_cols = 40

board_rows : U64
board_rows = 15

normalize_seed : U64 -> U64
normalize_seed = |raw| raw - (raw / seed_mod) * seed_mod

tier_name : U64 -> Str
tier_name = |tier| {
    match tier {
        1 => "Pebble"
        2 => "Drop"
        3 => "Bead"
        4 => "Amber"
        5 => "Jade"
        6 => "Cobalt"
        7 => "Ruby"
        8 => "Pearl"
        9 => "Solar"
        10 => "Nova"
        _ => "Orb"
    }
}

tier_glyph : U64 -> Str
tier_glyph = |tier| {
    if tier == 0 {
        "."
    } else if tier == 10 {
        "A"
    } else {
        U64.to_str(tier)
    }
}

tier_radius : U64 -> U64
tier_radius = |tier| Contact.radius(tier) ?? 0

# ---------------------------------------------------------------------------
# Initialization & Attempt Lifecycle
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |raw_seed| {
    seed = normalize_seed(raw_seed)
    {
        seed,
        core: OrbGame.new(seed),
        aim_x: 400,
        score: 0,
        best_tier: 0,
        target_tier: starting_target_tier,
        targets_cleared: 0,
        merges: 0,
        chain_merges: 0,
        combo: 0,
        best_combo: 0,
        last_chain: 0,
        last_points: 0,
        last_land_y: 0,
        last_support: "none",
        in_danger: Bool.False,
        over: Bool.False,
        phase: "playing",
        attempt: 1,
        level: 1,
        hints_used: 0,
        hint_debt: 0,
        base_seed: seed,
        current_frames: [],
        timeline: Overlay.empty,
        command_log: [],
        inspect: "",
        notice: "GOAL: merge to T4 Amber. a/d aim, [drop]; [hint] costs debt.",
    }
}

stdio_init : U64 -> Model
stdio_init = init

archive_attempt : Model -> Overlay.Timeline
archive_attempt = |m| {
    if List.len(m.current_frames) == 0 and !m.over {
        m.timeline
    } else {
        outcome : Overlay.Outcome
        outcome = if m.best_tier >= 10 {
            Cleared
        } else if m.phase == "top_out" {
            Failed({
                tick: m.core.turns + 1,
                x: U64.to_i64_wrap(m.aim_x),
                y: U64.to_i64_wrap(danger_y),
                cause: "top_out",
            })
        } else if m.phase == "turn_limit" and m.best_tier < m.target_tier {
            Failed({
                tick: m.core.turns,
                x: U64.to_i64_wrap(m.aim_x),
                y: U64.to_i64_wrap(m.last_land_y),
                cause: "turn_limit",
            })
        } else {
            Cleared
        }
        attempt : Overlay.Attempt
        attempt = {
            attempt_id: "a${m.attempt.to_str()}",
            player_id: "p1",
            label: "Run #${m.attempt.to_str()} (s${m.seed.to_str()})",
            seed: m.seed,
            frames: m.current_frames,
            outcome,
        }
        Overlay.add_attempt(m.timeline, attempt)
    }
}

effective_timeline : Model -> Overlay.Timeline
effective_timeline = |m| archive_attempt(m)

is_aim_log : Str -> Bool
is_aim_log = |cmd| Str.starts_with(cmd, "x ")

log_cmd : Model, Str -> List(Str)
log_cmd = |m, canonical| {
    len = List.len(m.command_log)
    last = if len == 0 { "" } else { List.get(m.command_log, len - 1) ?? "" }
    if len > 0 and is_aim_log(canonical) and is_aim_log(last) {
        # Aims are logged absolute ("x <n>"), so a newer aim fully
        # supersedes the previous one; aim spam can no longer overflow
        # the snapshot tape. Hint/scout entries never coalesce away:
        # each one charged debt that restore must re-derive.
        List.concat(List.take_first(m.command_log, len - 1), [canonical])
    } else if len >= max_command_log {
        m.command_log
    } else {
        List.append(m.command_log, canonical)
    }
}

clear_records : Model -> Model
clear_records = |m| if m.inspect == "records" { { ..m, inspect: "" } } else { m }

# State-changing commands are refused (with feedback) once the tape is
# full, instead of being played but silently dropped from the snapshot.
is_state_command : Model, List(Str) -> Bool
is_state_command = |m, parts| {
    match parts {
        ["left"] | ["a"] | ["h"] | ["right"] | ["d"] | ["l"] | ["drop"] | ["space"] | ["enter"] | ["s"] | ["hint"] | ["tip"] | ["suggest"] | ["scout"] | ["reset"] | ["retry"] | ["restart"] | ["r"] => Bool.True
        ["col", _] | ["x", _] | ["drop", _] | ["seed", _] => Bool.True
        ["next"] | ["continue"] | ["again"] | ["next-level"] | ["n"] => m.over or m.phase == "won"
        _ => Bool.False
    }
}

ascii_lower : Str -> Str
ascii_lower = |raw| {
    bytes = List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => raw
    }
}

# ---------------------------------------------------------------------------
# Command Parsing & Update
# ---------------------------------------------------------------------------

# Exact command shapes. Anything else (unknown word, missing arg,
# extra args) is junk: a loud ERROR notice and zero state change,
# including the current inspect view.
valid_shape : List(Str) -> Bool
valid_shape = |parts| {
    match parts {
        ["left"] | ["a"] | ["h"] | ["right"] | ["d"] | ["l"] | ["drop"] | ["space"] | ["enter"] | ["s"] | ["scout"] | ["hint"] | ["tip"] | ["suggest"] | ["next"] | ["continue"] | ["again"] | ["next-level"] | ["n"] | ["queue"] | ["preview"] | ["reset"] | ["retry"] | ["restart"] | ["r"] | ["orbs"] | ["trace"] | ["replay"] | ["help"] | ["?"] | ["menu"] | ["commands"] | ["legend"] | ["records"] | ["look"] | ["back"] | ["close"] | ["board"] => Bool.True
        ["col", _] | ["x", _] | ["drop", _] | ["seed", _] => Bool.True
        _ => Bool.False
    }
}

update : Model, U64, Str -> Model
update = |m, _dt, raw| {
    if Str.starts_with(raw, "{") {
        button(m, raw)
    } else if raw == " " {
        do_drop(clear_records(m), m.aim_x, "drop")
    } else {
        trimmed = Str.trim(raw)
        lower = ascii_lower(trimmed)
        parts = List.keep_if(Str.split_on(lower, " "), |p| p != "")
        if List.len(parts) == 0 {
            { ..m, notice: "ERROR: empty command - no change. Type drop, hint, next, reset, help (a/d aim)." }
        } else if !valid_shape(parts) {
            { ..m, notice: "ERROR: unknown or extra-arg command '${trimmed}' - no change. Try drop, hint, next, reset, help." }
        } else if List.len(m.command_log) >= max_command_log and is_state_command(m, parts) {
            { ..m, notice: "ERROR: command log full (${max_command_log.to_str()}) - no change. Snapshot now; look/help/records/queue still work." }
        } else {
            match parts {
                ["left"] | ["a"] | ["h"] => do_aim_left(m)
                ["right"] | ["d"] | ["l"] => do_aim_right(m)
                ["col", arg] => do_aim_col(m, arg)
                ["x", arg] => do_aim_x(m, arg)
                ["drop"] | ["space"] | ["enter"] | ["s"] => do_drop(m, m.aim_x, "drop")
                ["drop", arg] => do_drop_at(m, arg)
                ["scout"] => do_scout(m)
                ["hint"] | ["tip"] | ["suggest"] => do_hint(m)
                ["next"] | ["continue"] | ["again"] | ["next-level"] | ["n"] => do_next(m)
                ["queue"] | ["preview"] => do_queue(m)
                ["seed", arg] => do_seed(m, arg)
                ["reset"] | ["retry"] | ["restart"] | ["r"] => do_reset(m)
                ["orbs"] => toggle_inspect(m, "orbs", "Showing orb coordinates. Type 'orbs' to close.")
                ["trace"] | ["replay"] => toggle_inspect(m, "trace", "Showing replay overlay trace. Type 'trace' to close.")
                ["help"] | ["?"] | ["menu"] | ["commands"] => toggle_inspect(m, "help", "Showing commands. Type 'help' to close.")
                ["legend"] => toggle_inspect(m, "legend", "Showing tier legend. Type 'legend' to close.")
                ["records"] => toggle_inspect(m, "records", "Showing JSON records. Type 'records' to close.")
                ["look"] | ["back"] | ["close"] | ["board"] => { ..m, inspect: "", notice: "Aim x=${m.aim_x.to_str()} (col ${aim_col_of(m.aim_x).to_str()}). GOAL T${tier_glyph(m.target_tier)} ${tier_name(m.target_tier)}." }
                _ => { ..m, notice: "ERROR: unknown command '${trimmed}' - no change. Try drop, hint, next, reset, help." }
            }
        }
    }
}

# On-screen buttons: every view ends with a state-aware
#   Buttons: [left] [right] [drop] ...
# row whose labels are verbatim commands the parser accepts as-is
# (the default-controls deck sends the label text unchanged; the
# text box / terminal take the same commands). Only live commands
# are offered: no [next] mid-run (that is [queue]), no aim/drop/hint
# after a loss, no [hint]/[scout] once the oracle budget is spent,
# no state commands once the tape is full. Button-only play can aim,
# drop, win, lose, and continue. Clicking the aim/board rows aims at
# that column; any click leaves the records JSON view.
buttons_for : Model -> List(Str)
buttons_for = |m| {
    if m.inspect == "records" {
        ["back"]
    } else if m.inspect == "help" {
        ["back", "legend", "orbs", "trace", "records"]
    } else if m.inspect != "" {
        ["back", "help"]
    } else if List.len(m.command_log) >= max_command_log {
        ["queue", "help", "trace", "records"]
    } else if m.over {
        ["next", "reset", "help", "trace", "records"]
    } else if m.phase == "won" {
        if m.hints_used < max_hints {
            ["left", "right", "drop", "hint", "scout", "next", "reset", "help"]
        } else {
            ["left", "right", "drop", "next", "reset", "help"]
        }
    } else if m.hints_used < max_hints {
        ["left", "right", "drop", "hint", "scout", "queue", "reset", "help"]
    } else {
        ["left", "right", "drop", "queue", "reset", "help"]
    }
}

buttons_line : Model -> Str
buttons_line = |m| "Buttons: ${Str.join_with(List.map(buttons_for(m), |label| "[${label}]"), " ")}"

# Which button label (if any) sits under column x of the Buttons row.
button_at : Model, U64 -> Str
button_at = |m, x| {
    folded = List.fold(buttons_for(m), { start: 9.U64, found: "" }, |acc, label| {
        width = List.len(Str.to_utf8(label)) + 2
        hit = x >= acc.start and x < acc.start + width
        { start: acc.start + width + 1, found: if hit { label } else { acc.found } }
    })
    folded.found
}

button : Model, Str -> Model
button = |m, raw| {
    match RocJson.decode(raw) {
        Ok(doc) => {
            is_click = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
            x = RocJson.get_number_u64_or(doc, "x", 255)
            y = RocJson.get_number_u64_or(doc, "y", 255)
            last = List.len(Str.split_on(view(m), "\n")) - 1
            if !is_click {
                m
            } else if m.inspect == "records" and y != last {
                { ..m, inspect: "", notice: "Returned to board." }
            } else if y == last {
                cmd = button_at(m, x)
                if cmd == "" { m } else { update(m, 1, cmd) }
            } else if m.inspect != "" {
                { ..m, notice: "Tap [back] (or type look) to return to the board." }
            } else if y >= 3 and y <= 18 and x >= 1 and x <= 40 {
                update(m, 1, "x ${((x - 1) * 20).to_str()}")
            } else { m }
        }
        Err(_) => { ..m, notice: "ERROR: malformed pointer event - no change." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, raw| {
    trimmed = Str.trim(raw)
    if trimmed == "records" {
        { ..m, inspect: "records", notice: "Showing JSON records." }
    } else {
        base = if m.inspect == "records" { { ..m, inspect: "" } } else { m }
        update(base, 1, raw)
    }
}

toggle_inspect : Model, Str, Str -> Model
toggle_inspect = |m, mode, open_msg| {
    if m.inspect == mode {
        { ..m, inspect: "", notice: "Returned to board." }
    } else {
        { ..m, inspect: mode, notice: open_msg }
    }
}

aim_col_of : U64 -> U64
aim_col_of = |x| x / aim_step

# Warn before the drop, not after: aiming at a column whose drop
# would top out says so immediately.
with_aim_danger : Model -> Model
with_aim_danger = |m| {
    if m.over {
        m
    } else {
        match predict_drop(m, m.aim_x) {
            Ok(pred) => if pred.top_out { { ..m, notice: "${m.notice} DANGER: drop here tops out!" } } else { m }
            Err(_) => m
        }
    }
}

do_aim_left : Model -> Model
do_aim_left = |m| {
    next_x = if m.aim_x >= aim_step { m.aim_x - aim_step } else { 0 }
    col = aim_col_of(next_x)
    edge = if m.aim_x == 0 { "Already at left edge" } else { "Aimed left" }
    with_aim_danger({
        ..m,
        aim_x: next_x,
        inspect: "",
        command_log: log_cmd(m, "x ${next_x.to_str()}"),
        notice: "${edge} at x=${next_x.to_str()} (col ${col.to_str()}).",
    })
}

do_aim_right : Model -> Model
do_aim_right = |m| {
    raw_next = m.aim_x + aim_step
    next_x = if raw_next > OrbGame.arena.width { OrbGame.arena.width } else { raw_next }
    col = aim_col_of(next_x)
    edge = if m.aim_x >= OrbGame.arena.width { "Already at right edge" } else { "Aimed right" }
    with_aim_danger({
        ..m,
        aim_x: next_x,
        inspect: "",
        command_log: log_cmd(m, "x ${next_x.to_str()}"),
        notice: "${edge} at x=${next_x.to_str()} (col ${col.to_str()}).",
    })
}

do_aim_col : Model, Str -> Model
do_aim_col = |m, arg| {
    match parse_canonical_u64(arg) {
        Ok(col) => {
            if col <= max_col {
                next_x = col * aim_step
                with_aim_danger({
                    ..m,
                    aim_x: next_x,
                    inspect: "",
                    command_log: log_cmd(m, "x ${next_x.to_str()}"),
                    notice: "Aimed at col ${col.to_str()} (x=${next_x.to_str()}).",
                })
            } else {
                { ..m, notice: "ERROR: Usage: col <0-${max_col.to_str()}>" }
            }
        }
        Err(_) => { ..m, notice: "ERROR: Usage: col <0-${max_col.to_str()}>" }
    }
}

do_aim_x : Model, Str -> Model
do_aim_x = |m, arg| {
    match parse_canonical_u64(arg) {
        Ok(x) => {
            if x <= OrbGame.arena.width {
                with_aim_danger({
                    ..m,
                    aim_x: x,
                    inspect: "",
                    command_log: log_cmd(m, "x ${x.to_str()}"),
                    notice: "Aimed at x=${x.to_str()} (col ${aim_col_of(x).to_str()}).",
                })
            } else {
                { ..m, notice: "ERROR: Usage: x <0-${OrbGame.arena.width.to_str()}>" }
            }
        }
        Err(_) => { ..m, notice: "ERROR: Usage: x <0-${OrbGame.arena.width.to_str()}>" }
    }
}

do_drop_at : Model, Str -> Model
do_drop_at = |m, arg| {
    match parse_canonical_u64(arg) {
        Ok(x) => {
            if x <= OrbGame.arena.width {
                do_drop({ ..m, aim_x: x }, x, "drop ${x.to_str()}")
            } else {
                { ..m, notice: "ERROR: Usage: drop <0-${OrbGame.arena.width.to_str()}>" }
            }
        }
        Err(_) => { ..m, notice: "ERROR: Usage: drop <0-${OrbGame.arena.width.to_str()}>" }
    }
}

# Seed is not a clean slate: it archives the run and starts the new
# seed at the same level, with attempt, hint debt, timeline, and the
# snapshot tape origin all preserved (and the seed change itself is
# logged), so it cannot shed difficulty, debt, or attempts.
do_seed : Model, Str -> Model
do_seed = |m, arg| {
    match parse_canonical_u64(arg) {
        Ok(raw) => {
            archived = archive_attempt(m)
            fresh = init(raw)
            {
                ..fresh,
                level: m.level,
                target_tier: target_for_level(m.level),
                attempt: m.attempt + 1,
                hints_used: m.hints_used,
                hint_debt: m.hint_debt,
                base_seed: m.base_seed,
                timeline: archived,
                command_log: log_cmd(m, "seed ${fresh.seed.to_str()}"),
                notice: "Seed ${fresh.seed.to_str()}, run #${(m.attempt + 1).to_str()}, Lv${m.level.to_str()} goal T${tier_glyph(target_for_level(m.level))} (level/attempts/hint debt ${m.hint_debt.to_str()} preserved).",
            }
        }
        Err(_) => { ..m, notice: "ERROR: Usage: seed <non-negative integer> - no change." }
    }
}

do_reset : Model -> Model
do_reset = |m| {
    archived = archive_attempt(m)
    fresh = init(m.seed)
    {
        ..fresh,
        level: m.level,
        target_tier: target_for_level(m.level),
        attempt: m.attempt + 1,
        hints_used: m.hints_used,
        hint_debt: m.hint_debt,
        base_seed: m.base_seed,
        timeline: archived,
        command_log: log_cmd(m, "reset"),
        notice: "Archived run #${m.attempt.to_str()} (score ${m.score.to_str()}, best T${tier_glyph(m.best_tier)}). Retry run #${(m.attempt + 1).to_str()}, seed ${m.seed.to_str()}, Lv${m.level.to_str()} goal T${tier_glyph(target_for_level(m.level))}.",
    }
}

# Next is earned, never flat: mid-run it only shows the preview
# queue ([queue] is the offered button); after a win it starts the
# next, harder level on a fresh seed; after a loss it eases one
# level (floor Lv1) on a fresh seed. Reset retries the same
# seed/level. Attempt and hint debt survive either way.
do_next : Model -> Model
do_next = |m| {
    if m.over or m.phase == "won" {
        won = m.best_tier >= 10 or m.phase == "won"
        archived = archive_attempt(m)
        fresh = init(normalize_seed(m.seed + 1))
        level = if won { m.level + 1 } else if m.level > 1 { m.level - 1 } else { 1 }
        {
            ..fresh,
            level,
            target_tier: target_for_level(level),
            attempt: m.attempt + 1,
            hints_used: m.hints_used,
            hint_debt: m.hint_debt,
            base_seed: m.base_seed,
            timeline: archived,
            command_log: log_cmd(m, "next"),
            notice: if won {
                "Nova cleared (score ${m.score.to_str()}, GRADE ${grade_letter(m)})! Lv${level.to_str()} run #${(m.attempt + 1).to_str()}, seed ${fresh.seed.to_str()}, goal T${tier_glyph(target_for_level(level))} ${tier_name(target_for_level(level))}."
            } else {
                "GRADE ${grade_letter(m)} - eased to Lv${level.to_str()} run #${(m.attempt + 1).to_str()}, seed ${fresh.seed.to_str()}, goal T${tier_glyph(target_for_level(level))} ${tier_name(target_for_level(level))}."
            },
        }
    } else {
        do_queue(m)
    }
}

do_queue : Model -> Model
do_queue = |m| {
    tiers = OrbGame.preview(m.core)
    if m.over {
        { ..m, inspect: "", notice: "Run ended (${m.phase}). 'next' = eased new seed, 'reset' = retry seed ${m.seed.to_str()}." }
    } else if List.len(tiers) == 0 {
        { ..m, inspect: "", notice: "Next queue unavailable (run ended). 'next' or 'reset' to play again." }
    } else {
        labels = List.map(tiers, |t| "T${t.to_str()} ${tier_name(t)}")
        { ..m, inspect: "", notice: "Next: ${Str.join_with(labels, " -> ")} (goal T${tier_glyph(m.target_tier)} ${tier_name(m.target_tier)})" }
    }
}

next_tier_of : Model -> U64
next_tier_of = |m| {
    match List.get(OrbGame.preview(m.core), 0) {
        Ok(t) => t
        Err(_) => 1
    }
}

nearest_same_dist : Model, U64, U64 -> U64
nearest_same_dist = |m, tier, x| {
    List.fold(m.core.orbs, 9999, |best, o| {
        if o.tier == tier {
            d = RocNum.abs_diff(x, o.x)
            if d < best { d } else { best }
        } else {
            best
        }
    })
}

HintChoice : {
    x : U64,
    y : U64,
    merges : U64,
    top_tier : U64,
    top_out : Bool,
    dist : U64,
    valid : Bool,
}

hint_better : HintChoice, HintChoice -> Bool
hint_better = |cand, best| {
    if !best.valid {
        Bool.True
    } else if cand.top_out != best.top_out {
        !cand.top_out
    } else if cand.merges != best.merges {
        cand.merges > best.merges
    } else if cand.top_tier != best.top_tier {
        cand.top_tier > best.top_tier
    } else if cand.dist != best.dist {
        cand.dist < best.dist
    } else {
        cand.y > best.y
    }
}

# Scout every column (plus every orb's exact x, for clean alignment)
# with the real landing/chain physics and aim at the best: a merge
# beats settling, settling low beats settling high, top-out is worst.
best_hint : Model -> HintChoice
best_hint = |m| {
    tier = next_tier_of(m)
    cols = List.map_with_index(List.repeat(0.U64, 21), |_, i| i * aim_step)
    orb_xs = List.map(m.core.orbs, |o| clamp_u64(o.x, 0, OrbGame.arena.width))
    start : HintChoice
    start = { x: m.aim_x, y: 0, merges: 0, top_tier: tier, top_out: Bool.True, dist: 9999, valid: Bool.False }
    List.fold(List.concat(cols, orb_xs), start, |best, x| {
        match predict_drop(m, x) {
            Err(_) => best
            Ok(pred) => {
                cand : HintChoice
                cand = {
                    x,
                    y: pred.y,
                    merges: pred.merges,
                    top_tier: pred.top_tier,
                    top_out: pred.top_out,
                    dist: nearest_same_dist(m, tier, x),
                    valid: Bool.True,
                }
                if hint_better(cand, best) { cand } else { best }
            }
        }
    })
}

# Hint and scout are the oracle: both draw on the shared capped
# budget (max_hints) at escalating debt, both are logged on the
# snapshot tape, and the debt survives reset/next/seed/loss/restore.
do_hint : Model -> Model
do_hint = |m| {
    if m.over {
        { ..m, inspect: "", notice: "Run ended (${m.phase}). 'next' = eased new seed, 'reset' = retry seed ${m.seed.to_str()}." }
    } else if m.hints_used >= max_hints {
        { ..m, notice: "ERROR: hint budget spent (${max_hints.to_str()}/${max_hints.to_str()}, debt ${m.hint_debt.to_str()}) - no change. Aim with a/d and [drop]." }
    } else {
        tier = next_tier_of(m)
        choice = best_hint(m)
        cost = hint_cost(m.hints_used)
        debt = m.hint_debt + cost
        left = max_hints - (m.hints_used + 1)
        suffix = " Cost ${cost.to_str()} debt (total ${debt.to_str()}, ${left.to_str()} hints left)."
        if !choice.valid {
            { ..m, inspect: "", notice: "Hint: no drop available. 'next' or 'reset' to play again." }
        } else if choice.top_out {
            {
                ..m,
                aim_x: choice.x,
                inspect: "",
                hints_used: m.hints_used + 1,
                hint_debt: debt,
                command_log: log_cmd(m, "hint"),
                notice: "Hint: DANGER - every scouted column tops out. Press [next] or [reset].${suffix}",
            }
        } else if choice.merges > 0 {
            {
                ..m,
                aim_x: choice.x,
                inspect: "",
                hints_used: m.hints_used + 1,
                hint_debt: debt,
                command_log: log_cmd(m, "hint"),
                notice: "Hint: drop T${tier.to_str()} ${tier_name(tier)} at x=${choice.x.to_str()} (col ${aim_col_of(choice.x).to_str()}) to merge x${choice.merges.to_str()} -> T${tier_glyph(choice.top_tier)} ${tier_name(choice.top_tier)}. Press [drop].${suffix}",
            }
        } else {
            {
                ..m,
                aim_x: choice.x,
                inspect: "",
                hints_used: m.hints_used + 1,
                hint_debt: debt,
                command_log: log_cmd(m, "hint"),
                notice: "Hint: no merge yet - drop T${tier.to_str()} ${tier_name(tier)} at x=${choice.x.to_str()} (col ${aim_col_of(choice.x).to_str()}), settles low at y=${choice.y.to_str()}.${suffix}",
            }
        }
    }
}

do_scout : Model -> Model
do_scout = |m| {
    if m.hints_used >= max_hints {
        { ..m, notice: "ERROR: hint budget spent (${max_hints.to_str()}/${max_hints.to_str()}, debt ${m.hint_debt.to_str()}) - no change. Aim with a/d and [drop]." }
    } else {
        match predict_drop(m, m.aim_x) {
            Err(msg) => { ..m, notice: "ERROR: Scout: ${msg} - no change." }
            Ok(pred) => {
                outcome_str = if pred.top_out {
                    "TOP OUT!"
                } else if pred.merges > 0 {
                    "merge x${pred.merges.to_str()} -> T${pred.top_tier.to_str()}"
                } else {
                    "settle"
                }
                cost = hint_cost(m.hints_used)
                debt = m.hint_debt + cost
                left = max_hints - (m.hints_used + 1)
                {
                    ..m,
                    inspect: "",
                    hints_used: m.hints_used + 1,
                    hint_debt: debt,
                    command_log: log_cmd(m, "scout"),
                    notice: "Scout x=${pred.x.to_str()}: y=${pred.y.to_str()} [${pred.support}] -> ${outcome_str}. Cost ${cost.to_str()} debt (total ${debt.to_str()}, ${left.to_str()} hints left).",
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Physics Drop, Chain Resolution, Combo & Target Progression
# ---------------------------------------------------------------------------

ChainResult : {
    orbs : List(Contact.Orb),
    steps : U64,
    chain_base : U64,
    highest_merged_tier : U64,
}

clip_orb : Contact.Orb -> Contact.Orb
clip_orb = |orb| {
    r = tier_radius(orb.tier)
    max_x = if OrbGame.arena.width > r { OrbGame.arena.width - r } else { r }
    max_y = if OrbGame.arena.height > r { OrbGame.arena.height - r } else { r }
    cx = clamp_u64(orb.x, r, max_x)
    cy = clamp_u64(orb.y, r, max_y)
    { id: orb.id, tier: orb.tier, x: cx, y: cy }
}

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |val, lo, hi| {
    if val < lo {
        lo
    } else if val > hi {
        hi
    } else {
        val
    }
}

resolve_chain : List(Contact.Orb), U64, U64, U64, U64, U64 -> ChainResult
resolve_chain = |orbs, remaining, steps, chain_base, highest_tier, next_mult| {
    if remaining == 0 {
        { orbs, steps, chain_base, highest_merged_tier: highest_tier }
    } else {
        match Contact.resolve(orbs) {
            Ok(Contact.Step.Collision(ev)) => {
                clipped = List.map(ev.orbs, |o| if o.id == ev.kept { clip_orb(o) } else { o })
                new_highest = if ev.result.tier > highest_tier { ev.result.tier } else { highest_tier }
                step_pts = ev.points * next_mult
                resolve_chain(
                    clipped,
                    remaining - 1,
                    steps + 1,
                    chain_base + step_pts,
                    new_highest,
                    next_mult + 1,
                )
            }
            _ => { orbs, steps, chain_base, highest_merged_tier: highest_tier }
        }
    }
}

max_orb_tier : List(Contact.Orb) -> U64
max_orb_tier = |orbs| List.fold(orbs, 0, |best, o| if o.tier > best { o.tier } else { best })

check_danger : List(Contact.Orb) -> Bool
check_danger = |orbs| {
    List.any(orbs, |o| {
        r = tier_radius(o.tier)
        top = if o.y > r { o.y - r } else { 0 }
        top <= danger_y
    })
}

support_label : Drop.Support -> Str
support_label = |sup| {
    match sup {
        Drop.Support.Floor => "floor"
        Drop.Support.Stack(id) => "stack#${id.to_str()}"
    }
}

apply_target_progression : U64, U64, U64 -> { target : U64, cleared : U64, bonus : U64 }
apply_target_progression = |best, target, cleared| {
    if best >= target and target < 10 {
        bonus = target * 25
        next = apply_target_progression(best, target + 1, cleared + 1)
        { target: next.target, cleared: next.cleared, bonus: bonus + next.bonus }
    } else if best == 10 and target == 10 {
        { target: 10, cleared: cleared + 1, bonus: 250 }
    } else {
        { target, cleared, bonus: 0 }
    }
}

compute_phase : Bool, U64, U64 -> Str
compute_phase = |is_over, turns, best| {
    if best >= 10 {
        "won"
    } else if is_over {
        if turns >= max_turns { "turn_limit" } else { "top_out" }
    } else {
        "playing"
    }
}

do_drop : Model, U64, Str -> Model
do_drop = |m, drop_x, canonical_cmd| {
    if m.over {
        { ..m, inspect: "", notice: "Run ended (${m.phase}). 'next' = new seed, 'reset' = retry seed ${m.seed.to_str()}." }
    } else if m.core.turns >= max_turns {
        { ..m, over: Bool.True, phase: "turn_limit", inspect: "", notice: "Turn limit (256) reached! 'next' = new seed, 'reset' = retry." }
    } else if drop_x > OrbGame.arena.width {
        { ..m, notice: "Column x must be 0..${OrbGame.arena.width.to_str()}." }
    } else {
        next_tier = match List.get(OrbGame.preview(m.core), 0) {
            Ok(t) => t
            Err(_) => 1
        }
        landing_info = Drop.land(OrbGame.arena, m.core.orbs, { id: m.core.turns + 1, tier: next_tier, x: drop_x })
        match OrbGame.play(m.core, drop_x) {
            Err(OrbGame.Failure.Ended) => {
                { ..m, over: Bool.True, phase: "top_out", inspect: "", notice: "Run ended (top_out). 'next' = new seed, 'reset' = retry seed ${m.seed.to_str()}." }
            }
            Err(OrbGame.Failure.TurnLimit) => {
                { ..m, over: Bool.True, phase: "turn_limit", inspect: "", notice: "Turn limit (256) reached! 'next' = new seed, 'reset' = retry." }
            }
            Err(_) => {
                { ..m, notice: "Drop rejected by physics engine." }
            }
            Ok(turn) => {
                match turn.outcome {
                    OrbGame.Outcome.Blocked => {
                        frame : Overlay.Frame
                        frame = {
                            tick: m.core.turns + 1,
                            x: U64.to_i64_wrap(drop_x),
                            y: U64.to_i64_wrap(danger_y),
                            state: "top_out",
                        }
                        {
                            ..m,
                            core: turn.state,
                            over: Bool.True,
                            phase: "top_out",
                            combo: 0,
                            last_chain: 0,
                            last_points: 0,
                            in_danger: Bool.True,
                            current_frames: List.append(m.current_frames, frame),
                            command_log: log_cmd(m, canonical_cmd),
                            inspect: "",
                            notice: "TOP OUT at x=${drop_x.to_str()}! Final score ${m.score.to_str()}, best T${tier_glyph(m.best_tier)}. 'next' = new seed, 'reset' = retry.",
                        }
                    }
                    OrbGame.Outcome.Placed => {
                        land_x = match landing_info {
                            Ok(l) => l.orb.x
                            Err(_) => drop_x
                        }
                        land_y = match landing_info {
                            Ok(l) => l.orb.y
                            Err(_) => OrbGame.arena.height - tier_radius(next_tier)
                        }
                        sup = match landing_info {
                            Ok(l) => support_label(l.support)
                            Err(_) => "floor"
                        }
                        best = max_orb_tier(turn.state.orbs)
                        new_best = if best > m.best_tier { best } else { m.best_tier }
                        prog = if m.phase == "won" {
                            { target: m.target_tier, cleared: m.targets_cleared, bonus: 0 }
                        } else {
                            apply_target_progression(new_best, m.target_tier, m.targets_cleared)
                        }
                        new_score = m.score + prog.bonus
                        danger = check_danger(turn.state.orbs)
                        turn_done = turn.state.turns >= max_turns
                        phase = compute_phase(turn_done, turn.state.turns, new_best)
                        frame : Overlay.Frame
                        frame = {
                            tick: turn.state.turns,
                            x: U64.to_i64_wrap(land_x),
                            y: U64.to_i64_wrap(land_y),
                            state: "drop",
                        }
                        danger_tag = if danger { " DANGER: stack crossed the danger line!" } else { "" }
                        limit_tag = if turn_done and phase != "won" { " Turn limit reached - 'next'/'reset'." } else { "" }
                        combo_tag = if m.combo > 0 { " Combo reset." } else { "" }
                        target_tag = if prog.bonus > 0 { " TARGET! +${prog.bonus.to_str()}!" } else { "" }
                        {
                            ..m,
                            core: turn.state,
                            score: new_score,
                            best_tier: new_best,
                            target_tier: prog.target,
                            targets_cleared: prog.cleared,
                            combo: 0,
                            last_chain: 0,
                            last_points: prog.bonus,
                            last_land_y: land_y,
                            last_support: sup,
                            in_danger: danger,
                            over: turn_done,
                            phase,
                            current_frames: List.append(m.current_frames, frame),
                            command_log: log_cmd(m, canonical_cmd),
                            inspect: "",
                            notice: "Dropped T${next_tier.to_str()} ${tier_name(next_tier)} at (${land_x.to_str()},${land_y.to_str()}) [${sup}] +${prog.bonus.to_str()} pts (score ${new_score.to_str()}).${combo_tag}${target_tag}${danger_tag}${limit_tag}",
                        }
                    }
                    OrbGame.Outcome.Joined(joined_tier) => {
                        land_x = match landing_info {
                            Ok(l) => l.orb.x
                            Err(_) => drop_x
                        }
                        land_y = match landing_info {
                            Ok(l) => l.orb.y
                            Err(_) => OrbGame.arena.height - tier_radius(next_tier)
                        }
                        sup = match landing_info {
                            Ok(l) => support_label(l.support)
                            Err(_) => "stack"
                        }
                        first_pts = joined_tier * joined_tier
                        extra = resolve_chain(turn.state.orbs, max_chain_steps, 1, first_pts, joined_tier, 2)
                        settled_core : OrbGame.State
                        settled_core = {
                            seed: turn.state.seed,
                            orbs: extra.orbs,
                            turns: turn.state.turns,
                            points: turn.state.points,
                            over: turn.state.over,
                        }
                        next_combo = m.combo + 1
                        next_best_combo = if next_combo > m.best_combo { next_combo } else { m.best_combo }
                        drop_points = extra.chain_base * next_combo
                        board_best = max_orb_tier(extra.orbs)
                        new_best = if board_best > m.best_tier { board_best } else { m.best_tier }
                        prog = if m.phase == "won" {
                            { target: m.target_tier, cleared: m.targets_cleared, bonus: 0 }
                        } else {
                            apply_target_progression(new_best, m.target_tier, m.targets_cleared)
                        }
                        new_score = m.score + drop_points + prog.bonus
                        extra_chains = if extra.steps > 1 { extra.steps - 1 } else { 0 }
                        danger = check_danger(extra.orbs)
                        turn_done = settled_core.turns >= max_turns
                        phase = compute_phase(turn_done, settled_core.turns, new_best)
                        f_state = if extra.steps > 1 { "chain" } else { "merge" }
                        frame : Overlay.Frame
                        frame = {
                            tick: settled_core.turns,
                            x: U64.to_i64_wrap(land_x),
                            y: U64.to_i64_wrap(land_y),
                            state: f_state,
                        }
                        chain_txt = if extra.steps > 1 { " x${extra.steps.to_str()} CHAIN" } else { "" }
                        combo_txt = if next_combo > 1 { " (combo x${next_combo.to_str()})" } else { "" }
                        target_txt = if prog.bonus > 0 { " TARGET! +${prog.bonus.to_str()}!" } else { "" }
                        danger_tag = if danger { " DANGER: stack crossed the danger line!" } else { "" }
                        win_tag = if phase == "won" and m.phase != "won" { " NOVA! You win - [next] for a harder level, or keep merging." } else { "" }
                        {
                            ..m,
                            core: settled_core,
                            score: new_score,
                            best_tier: new_best,
                            target_tier: prog.target,
                            targets_cleared: prog.cleared,
                            merges: m.merges + extra.steps,
                            chain_merges: m.chain_merges + extra_chains,
                            combo: next_combo,
                            best_combo: next_best_combo,
                            last_chain: extra.steps,
                            last_points: drop_points + prog.bonus,
                            last_land_y: land_y,
                            last_support: sup,
                            in_danger: danger,
                            over: turn_done,
                            phase,
                            current_frames: List.append(m.current_frames, frame),
                            command_log: log_cmd(m, canonical_cmd),
                            inspect: "",
                            notice: "MERGE${chain_txt} -> T${tier_glyph(extra.highest_merged_tier)} ${tier_name(extra.highest_merged_tier)} +${(drop_points + prog.bonus).to_str()} pts (score ${new_score.to_str()})${combo_txt}.${target_txt}${danger_tag}${win_tag}",
                        }
                    }
                }
            }
        }
    }
}

DropPrediction : {
    x : U64,
    y : U64,
    support : Str,
    merges : U64,
    top_tier : U64,
    top_out : Bool,
}

predict_drop : Model, U64 -> Try(DropPrediction, Str)
predict_drop = |m, drop_x| {
    if m.over {
        Err("run ended (${m.phase}).")
    } else if m.core.turns >= max_turns {
        Err("turn limit reached.")
    } else {
        next_tier = match List.get(OrbGame.preview(m.core), 0) {
            Ok(t) => t
            Err(_) => 1
        }
        match Drop.land(OrbGame.arena, m.core.orbs, { id: m.core.turns + 1, tier: next_tier, x: drop_x }) {
            Err(Drop.Failure.TopOut) | Err(Drop.Failure.Full) => {
                Ok({ x: drop_x, y: danger_y, support: "blocked", merges: 0, top_tier: next_tier, top_out: Bool.True })
            }
            Err(_) => Err("drop unavailable at x=${drop_x.to_str()}.")
            Ok(landed) => {
                chain = resolve_chain(landed.orbs, max_chain_steps, 0, 0, 0, 1)
                top = if chain.steps > 0 { chain.highest_merged_tier } else { next_tier }
                Ok({
                    x: landed.orb.x,
                    y: landed.orb.y,
                    support: support_label(landed.support),
                    merges: chain.steps,
                    top_tier: top,
                    top_out: Bool.False,
                })
            }
        }
    }
}

# ---------------------------------------------------------------------------
# View & Layout (Escape-Free ASCII, <= 78 columns)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        "> ${clip_78(m.notice)}\n${goal_line(m)}\n${status_line(m)}\n${records(m)}\n${buttons_line(m)}"
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "orbs" {
        view_orbs(m)
    } else if m.inspect == "trace" {
        view_trace(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| view(m)

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

clip_78 : Str -> Str
clip_78 = |line| {
    bytes = Str.to_utf8(line)
    if List.len(bytes) <= 78 {
        line
    } else {
        match Str.from_utf8(List.take_first(bytes, 78)) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

header_line : Model -> Str
header_line = |m| {
    best = if m.best_tier == 0 { "T0" } else { "T${tier_glyph(m.best_tier)}" }
    tgt = "T${tier_glyph(m.target_tier)}"
    clip_78("=== ORB MERGE === Seed ${m.seed.to_str()} | T${m.core.turns.to_str()}/256 | Pts ${m.score.to_str()} | ${best}/${tgt}")
}

glyph_at : List(Contact.Orb), U64, U64, U64 -> Str
glyph_at = |orbs, x, y, row| {
    tier = List.fold(orbs, 0.U64, |highest, body| {
        dx = RocNum.abs_diff(x, body.x)
        dy = RocNum.abs_diff(y, body.y)
        r = tier_radius(body.tier)
        if dx * dx + dy * dy <= r * r and body.tier > highest {
            body.tier
        } else {
            highest
        }
    })
    if tier > 0 {
        tier_glyph(tier)
    } else if row == 2 {
        if ((x / 20) % 2) == 0 { "-" } else { " " }
    } else {
        "."
    }
}

aim_row_str : Model -> Str
aim_row_str = |m| {
    col_idx = clamp_u64(m.aim_x / 20, 0, board_cols - 1)
    cells = List.map_with_index(List.repeat(0.U64, board_cols), |_, c| {
        if c == col_idx { "v" } else { " " }
    })
    "|${Str.join_with(cells, "")}|"
}

preview_line : List(U64), U64 -> Str
preview_line = |tiers, idx| {
    match List.get(tiers, idx) {
        Ok(t) => "[${(idx + 1).to_str()}] T${tier_glyph(t)} ${tier_name(t)} (r${tier_radius(t).to_str()})"
        Err(_) => "[${(idx + 1).to_str()}] --"
    }
}

side_lines : Model -> List(Str)
side_lines = |m| {
    tiers = OrbGame.preview(m.core)
    # No free oracle in the side panel: exact landing/merge preview
    # is what the capped [scout]/[hint] budget pays for. Only the
    # top-out DANGER warning (status line) is always shown.
    drop_line = if m.over {
        "Drop: run ended"
    } else if m.hints_used >= max_hints {
        "Drop: no hints left"
    } else {
        "Drop: scout/hint previews"
    }
    danger_str = if m.in_danger { "DANGER (y<=180)" } else { "SAFE (y<=180)" }
    [
        "NEXT QUEUE",
        preview_line(tiers, 0),
        preview_line(tiers, 1),
        preview_line(tiers, 2),
        "--------------------",
        "Aim: x=${m.aim_x.to_str()} (col ${aim_col_of(m.aim_x).to_str()})",
        drop_line,
        "Merges: ${m.merges.to_str()} (ch ${m.chain_merges.to_str()})",
        "Combo: x${m.combo.to_str()} (best x${m.best_combo.to_str()})",
        "Orbs: ${List.len(m.core.orbs).to_str()}/64",
        "Line: ${danger_str}",
        "--------------------",
        "Target: T${tier_glyph(m.target_tier)} ${tier_name(m.target_tier)} (clr ${m.targets_cleared.to_str()})",
        "Hints: ${m.hints_used.to_str()}/${max_hints.to_str()} debt ${m.hint_debt.to_str()}",
        "Status: ${m.phase} grade ${grade_letter(m)}",
        "Level: ${m.level.to_str()} (run #${m.attempt.to_str()})",
    ]
}

highest_top : List(Contact.Orb) -> U64
highest_top = |orbs| {
    List.fold(orbs, OrbGame.arena.height, |best, o| {
        r = tier_radius(o.tier)
        top = if o.y > r { o.y - r } else { 0 }
        if top < best { top } else { best }
    })
}

goal_line : Model -> Str
goal_line = |m| {
    if m.phase == "won" or m.best_tier >= 10 {
        clip_78("GOAL reached: T10 Nova! GRADE ${grade_letter(m)} - [next] harder Lv${(m.level + 1).to_str()}, or keep merging.")
    } else if m.over {
        clip_78("GOAL missed (${m.phase}). GRADE ${grade_letter(m)} - [next] eased seed, [reset] retry Lv${m.level.to_str()}.")
    } else {
        clip_78("GOAL Lv${m.level.to_str()}: merge pairs to T${tier_glyph(m.target_tier)} ${tier_name(m.target_tier)} (best T${tier_glyph(m.best_tier)}); T10 wins. DANGER: y180.")
    }
}

status_line : Model -> Str
status_line = |m| {
    top = highest_top(m.core.orbs)
    aim_top_out = match predict_drop(m, m.aim_x) {
        Ok(pred) => pred.top_out
        Err(_) => Bool.False
    }
    if m.over or m.phase == "won" {
        clip_78("GRADE ${grade_letter(m)} (${grade_points(m).to_str()} pts, net ${net_score(m).to_str()}, debt ${m.hint_debt.to_str()}) score ${m.score.to_str()} merges ${m.merges.to_str()} - [next]/[reset].")
    } else if aim_top_out {
        "DANGER: drop here tops out - move aim with [left]/[right] or press [hint]."
    } else if m.in_danger or top <= danger_y {
        "DANGER: stack crossed y180 line - merge down or use a low column!"
    } else if top <= 360 {
        "DANGER: warning, stack high near y180 line - plan merges or press [hint]."
    } else {
        "DANGER: none yet - Safe below danger line y180. Merge pairs upward."
    }
}

view_main : Model -> Str
view_main = |m| {
    border = "+${Str.repeat("-", board_cols)}+"
    aim_row = aim_row_str(m)
    sides = side_lines(m)
    board_rows_list = List.map_with_index(List.repeat(0.U64, board_rows), |_, row| {
        cells = List.map_with_index(List.repeat(0.U64, board_cols), |_, col| {
            glyph = glyph_at(m.core.orbs, col * 20 + 10, row * 60 + 30, row)
            if glyph == "." and col == clamp_u64(m.aim_x / 20, 0, board_cols - 1) { ":" } else { glyph }
        })
        left = "|${Str.join_with(cells, "")}|"
        right = List.get(sides, row + 1) ?? ""
        clip_78("${left}  ${right}")
    })
    aim_full = clip_78("${aim_row}  ${List.get(sides, 0) ?? ""}")
    header = header_line(m)
    notice_line = clip_78("> ${m.notice}")
    buttons = buttons_line(m)
    all_lines = List.concat(
        [header, goal_line(m), border, aim_full],
        List.concat(board_rows_list, [border, notice_line, status_line(m), buttons]),
    )
    Str.join_with(all_lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    lines = [
        header_line(m),
        goal_line(m),
        status_line(m),
        "> ${m.notice}",
        "--- COMMANDS ---",
        "  left | a | h          Aim left by 40 units (1 column)",
        "  right | d | l         Aim right by 40 units (1 column)",
        "  col <0-20>            Aim directly at column n (x = n * 40)",
        "  x <0-800>             Aim directly at board coordinate x",
        "  drop | space | enter  Drop next orb at aimed coordinate",
        "  drop <0-800>          Aim at x and drop immediately",
        "  hint | tip            Oracle: aim at best column (capped, debt)",
        "  scout                 Oracle: preview landing here (capped, debt)",
        "  next | n              Queue; after win harder, after loss eased",
        "  queue | preview       Show upcoming 3-orb preview queue only",
        "  orbs                  Toggle exact integer orb list inspector",
        "  trace | replay        Toggle id-replay-overlay trace view",
        "  seed <n>              New seed; level/attempts/debt preserved",
        "  reset | restart | r   Archive run & retry same seed/level",
        "  records | legend      Toggle JSON export or tier legend",
        "  help | ? | look/back  Toggle help or return to board",
        "GOAL: merge pairs up to T10 Nova. DANGER: y180 top-out line.",
        "Hint/scout share ${max_hints.to_str()} uses, debt 10/20/40/80/160, kept across",
        "reset/next/seed/loss/restore. Grade S-F on net score at run end.",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    lines = [
        header_line(m),
        goal_line(m),
        status_line(m),
        "> ${m.notice}",
        "--- ORB TIERS (id-orb-merge radii) ---",
        "  1: Pebble (r40)   6: Cobalt (r150)",
        "  2: Drop   (r55)   7: Ruby   (r188)",
        "  3: Bead   (r72)   8: Pearl  (r235)",
        "  4: Amber  (r94)   9: Solar  (r292)",
        "  5: Jade   (r120)  A: Nova   (r360, tier 10 cap)",
        "Scoring: chain step k merging to T adds T*T*k * combo; settle +0.",
        "DANGER:  warning when stack top y<=360, DANGER at y<=180;",
        "         a blocked drop tops out and ends the run.",
        "Target:  Lv1 goal T4, +target*25 per goal up to T10 Nova;",
        "         win, then [next] starts a harder level (goal +1 tier);",
        "         lose, then [next] eases one level (floor Lv1).",
        "Grade:   S>=1800 A>=1500 B>=1100 C>=700 D>=350 else F, from best",
        "         tier, goals, net score (score-debt), merges, win bonus,",
        "         minus hint/attempt penalties. Shown on win/lose banners.",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_orbs : Model -> Str
view_orbs = |m| {
    orb_lines = if List.len(m.core.orbs) == 0 {
        ["  (no orbs on board)"]
    } else {
        List.map(m.core.orbs, |o| {
            r = tier_radius(o.tier)
            "  #${o.id.to_str()} T${tier_glyph(o.tier)} ${RocText.pad_right(tier_name(o.tier), 6)} @ (${o.x.to_str()},${o.y.to_str()}) r${r.to_str()}"
        })
    }
    lines = List.concat(
        [header_line(m), goal_line(m), status_line(m), "> ${m.notice}", "--- ORBS (${List.len(m.core.orbs).to_str()}/64) ---"],
        List.concat(orb_lines, [buttons_line(m)]),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_trace : Model -> Str
view_trace = |m| {
    tl = effective_timeline(m)
    dur = Overlay.duration_ticks(tl)
    markers = Overlay.failure_markers(tl, dur)
    att_lines = if List.len(tl.attempts) == 0 {
        ["  (no recorded attempts yet; drop an orb first)"]
    } else {
        List.map(tl.attempts, |att| {
            out_s = match att.outcome {
                Cleared => "cleared"
                Failed(info) => "failed:${info.cause}@t${info.tick.to_str()}"
            }
            "  ${att.attempt_id}: ${att.label} frames=${List.len(att.frames).to_str()} ${out_s}"
        })
    }
    marker_lines = if List.len(markers) == 0 {
        ["  Failure markers: none"]
    } else {
        List.map(markers, |mk| {
            "  FAIL ${mk.attempt_id} t${mk.tick.to_str()} (${I64.to_str(mk.x)},${I64.to_str(mk.y)}) ${mk.cause}"
        })
    }
    lines = List.concat(
        [header_line(m), goal_line(m), status_line(m), "> ${m.notice}", "--- REPLAY OVERLAY TRACE (dur=${dur.to_str()}) ---"],
        List.concat(att_lines, List.concat(marker_lines, [buttons_line(m)])),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

# ---------------------------------------------------------------------------
# JSON Export (records)
# ---------------------------------------------------------------------------

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 {
            List.concat(out, [92, 34])
        } else if b == 92 {
            List.concat(out, [92, 92])
        } else if b == 10 {
            List.concat(out, [92, 110])
        } else if b == 13 {
            List.concat(out, [92, 114])
        } else if b == 9 {
            List.concat(out, [92, 116])
        } else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

records : Model -> Str
records = |m| {
    next_json = Str.join_with(List.map(OrbGame.preview(m.core), U64.to_str), ",")
    overlay_json = Overlay.encode_json(effective_timeline(m))
    summary = "Orb Merge seed ${m.seed.to_str()}, turns ${m.core.turns.to_str()}, score ${m.score.to_str()}, net ${net_score(m).to_str()}, debt ${m.hint_debt.to_str()}, grade ${grade_letter(m)}, best T${tier_glyph(m.best_tier)}, merges ${m.merges.to_str()} (${m.phase})"
    app_result = Str.join_with([
        "{\"app_id\":\"orb-merge\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"orb-merge\"",
        "\"seed\":${m.seed.to_str()}",
        "\"level\":${m.level.to_str()}",
        "\"attempt\":${m.attempt.to_str()}",
        "\"turns\":${m.core.turns.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"net_score\":${net_score(m).to_str()}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"hint_debt\":${m.hint_debt.to_str()}",
        "\"grade\":${json_quote(grade_letter(m))}",
        "\"grade_points\":${grade_points(m).to_str()}",
        "\"best_tier\":${m.best_tier.to_str()}",
        "\"target_tier\":${m.target_tier.to_str()}",
        "\"targets_cleared\":${m.targets_cleared.to_str()}",
        "\"merges\":${m.merges.to_str()}",
        "\"chain_merges\":${m.chain_merges.to_str()}",
        "\"combo\":${m.combo.to_str()}",
        "\"best_combo\":${m.best_combo.to_str()}",
        "\"orbs\":${List.len(m.core.orbs).to_str()}",
        "\"in_danger\":${if m.in_danger { "true" } else { "false" }}",
        "\"over\":${if m.over { "true" } else { "false" }}",
        "\"phase\":${json_quote(m.phase)}",
        "\"aim_x\":${m.aim_x.to_str()}",
        "\"next\":[${next_json}]",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (OM1:<seed>:<count>:<tape>)
# <seed> is the tape-origin (base) seed: byte-identical to the old
# encoding whenever no next/seed changed the run seed, and it makes
# tapes containing next/seed replay to the true state (the old
# encoding replayed them from the wrong seed). Legacy tapes
# (left/right/col entries, pre-coalescing aims) still restore.
# New tape entries are additive only: "scout" and "seed <n<1e6>".
# Restore validates reachable-state bounds: every tape command must
# actually log itself on replay (so forged drop-after-loss,
# next-mid-run, hint/scout past the budget, etc. are rejected), and
# the final hints/debt/level/attempt must be reachable values.
# ---------------------------------------------------------------------------

parse_canonical_u64 : Str -> Try(U64, [Invalid])
parse_canonical_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        match U64.from_str(raw) {
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}

valid_tape_cmd : Str -> Bool
valid_tape_cmd = |cmd| {
    match Str.split_on(cmd, " ") {
        ["left"] | ["right"] | ["drop"] | ["reset"] | ["hint"] | ["scout"] | ["next"] => Bool.True
        ["col", arg] => match parse_canonical_u64(arg) {
            Ok(n) => n <= max_col
            Err(_) => Bool.False
        }
        ["x", arg] | ["drop", arg] => match parse_canonical_u64(arg) {
            Ok(n) => n <= OrbGame.arena.width
            Err(_) => Bool.False
        }
        ["seed", arg] => match parse_canonical_u64(arg) {
            Ok(n) => n < seed_mod
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
}

snapshot : Model -> Str
snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "OM1:${m.base_seed.to_str()}:${count.to_str()}:${tape}"
}

debt_for_hints : U64 -> U64
debt_for_hints = |used| match used {
    0 => 0
    1 => 10
    2 => 30
    3 => 70
    4 => 150
    5 => 310
    _ => 9999
}

restore : Str -> Model
restore = |raw| {
    match Str.split_on(raw, ":") {
        ["OM1", seed_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= seed_mod or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| !valid_tape_cmd(c)) {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, { model: init(seed), ok: Bool.True }, |acc, cmd| {
                                if !acc.ok {
                                    acc
                                } else {
                                    before_len = List.len(acc.model.command_log)
                                    after = update(acc.model, 1, cmd)
                                    after_len = List.len(after.command_log)
                                    last = if after_len == 0 { "" } else { List.get(after.command_log, after_len - 1) ?? "" }
                                    expected = match Str.split_on(cmd, " ") {
                                        ["left"] | ["right"] | ["col", _] | ["x", _] => "x ${after.aim_x.to_str()}"
                                        _ => cmd
                                    }
                                    logged = last == expected and (after_len == before_len + 1 or (after_len == before_len and before_len > 0 and is_aim_log(expected)))
                                    { model: after, ok: logged }
                                }
                            })
                            m = replayed.model
                            reachable = replayed.ok and
                                m.hints_used <= max_hints and
                                m.hint_debt == debt_for_hints(m.hints_used) and
                                m.level >= 1 and m.level <= m.attempt and
                                m.attempt <= count + 1 and
                                m.best_tier <= 10 and m.core.turns <= max_turns and
                                m.target_tier >= starting_target_tier and m.target_tier <= 10 and
                                m.base_seed == seed
                            if reachable { m } else { init(0) }
                        }
                    }
                }
                _ => init(0)
            }
        }
        _ => init(0)
    }
}

# ---------------------------------------------------------------------------
# Test Helpers
# ---------------------------------------------------------------------------

play_cmds : Model, List(Str) -> Model
play_cmds = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

at_orb : U64, U64, U64, U64 -> Contact.Orb
at_orb = |id, tier, x, y| { id, tier, x, y }

all_lines_fit : Str, U64 -> Bool
all_lines_fit = |text, max_cols| {
    lines = Str.split_on(text, "\n")
    List.all(lines, |line| List.len(Str.to_utf8(line)) <= max_cols)
}

escape_free : Str -> Bool
escape_free = |text| !List.any(Str.to_utf8(text), |b| b == 27)

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.seed == b.seed and
        a.core.turns == b.core.turns and
        a.core.seed == b.core.seed and
        a.aim_x == b.aim_x and
        a.score == b.score and
        a.best_tier == b.best_tier and
        a.target_tier == b.target_tier and
        a.merges == b.merges and
        a.chain_merges == b.chain_merges and
        a.combo == b.combo and
        a.over == b.over and
        a.level == b.level and
        a.attempt == b.attempt and
        a.hints_used == b.hints_used and
        a.hint_debt == b.hint_debt and
        a.base_seed == b.base_seed and
        a.phase == b.phase
}

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests
# ---------------------------------------------------------------------------

# 1. Initial state invariants.
expect {
    s = init(0)
    s.seed == 0 and s.core.turns == 0 and s.aim_x == 400 and s.score == 0 and
        s.best_tier == 0 and s.target_tier == 4 and s.merges == 0 and
        s.combo == 0 and !s.over and !s.in_danger and s.phase == "playing" and
        List.len(s.core.orbs) == 0 and List.len(OrbGame.preview(s.core)) == 3
}

# 2. Seed normalization wraps mod 1_000_000 and stays deterministic.
expect {
    init(1000007).seed == 7 and
        same_model(init(42), init(42)) and
        init(1).core.seed != init(2).core.seed
}

# 3. `seed <n>` command restarts with normalized seed; invalid seed is rejected.
expect {
    s1 = play_cmds(init(0), ["drop", "seed 1000042"])
    s2 = update(s1, 1, "seed abc")
    s1.seed == 42 and s1.core.turns == 0 and s1.score == 0 and
        s2.seed == 42 and Str.contains(s2.notice, "Usage: seed")
}

# 4. Horizontal aiming aliases left/a/h and right/d/l step by 40 units.
expect {
    s0 = init(0)
    update(s0, 1, "left").aim_x == 360 and
        update(s0, 1, "a").aim_x == 360 and
        update(s0, 1, "h").aim_x == 360 and
        update(s0, 1, "right").aim_x == 440 and
        update(s0, 1, "d").aim_x == 440 and
        update(s0, 1, "l").aim_x == 440
}

# 5. Horizontal aiming clamps cleanly to [0, 800].
expect {
    s_left = play_cmds(update(init(0), 1, "col 0"), ["left", "a", "h"])
    s_right = play_cmds(update(init(0), 1, "col 20"), ["right", "d", "l"])
    s_left.aim_x == 0 and s_right.aim_x == 800
}

# 6. `col <n>` maps columns 0..20 to n * 40 and rejects out-of-range/bad values.
expect {
    s0 = init(0)
    update(s0, 1, "col 0").aim_x == 0 and
        update(s0, 1, "col 5").aim_x == 200 and
        update(s0, 1, "col 20").aim_x == 800 and
        Str.contains(update(s0, 1, "col 21").notice, "Usage: col") and
        Str.contains(update(s0, 1, "col xyz").notice, "Usage: col")
}

# 7. `x <n>` sets exact integer board coordinate 0..800 and rejects invalid values.
expect {
    s0 = init(0)
    update(s0, 1, "x 165").aim_x == 165 and
        update(s0, 1, "x 800").aim_x == 800 and
        Str.contains(update(s0, 1, "x 801").notice, "Usage: x") and
        Str.contains(update(s0, 1, "x -5").notice, "Usage: x")
}

# 8. `drop`, `space`, and literal `" "` drop an orb and advance turn & queue.
expect {
    s_drop = update(init(2), 1, "drop")
    s_space = update(init(2), 1, "space")
    s_ws = update(init(2), 1, " ")
    s_drop.core.turns == 1 and List.len(s_drop.core.orbs) == 1 and
        s_space.core.turns == 1 and s_ws.core.turns == 1 and
        s_drop.best_tier == 2 and
        records(s_drop) == records(s_space) and records(s_drop) == records(s_ws)
}

# 9. `drop <x>` aims and drops in one command; `drop 801` leaves state untouched.
expect {
    s1 = update(init(2), 1, "drop 200")
    s_bad = update(init(2), 1, "drop 801")
    s1.aim_x == 200 and s1.core.turns == 1 and
        s_bad.core.turns == 0 and Str.contains(s_bad.notice, "Usage: drop")
}

# 10. Next-orb preview queue matches id-orb-merge and never mutates seed.
expect {
    s0 = init(2)
    p1 = OrbGame.preview(s0.core)
    s1 = update(s0, 1, "next")
    p2 = OrbGame.preview(s1.core)
    p1 == [2, 2, 3] and p1 == p2 and s0.core.seed == s1.core.seed and s1.core.turns == 0
}

# 11. `next` command prints upcoming tier labels cleanly.
expect {
    s = update(init(2), 1, "next")
    Str.contains(s.notice, "T2 Drop") and Str.contains(s.notice, "T3 Bead")
}

# 12. `scout` previews floor vs stack/merge without mutating board state.
expect {
    s0 = init(2)
    sc0 = update(s0, 1, "scout")
    s1 = update(s0, 1, "drop 200")
    sc1 = update(update(s1, 1, "x 200"), 1, "scout")
    sc0.core.turns == 0 and Str.contains(sc0.notice, "floor") and
        sc1.core.turns == 1 and Str.contains(sc1.notice, "merge") and Str.contains(sc1.notice, "T3")
}

# 13. Same-tier contact merge via OrbGame.play produces tier 3, 9 points, merges=1, combo=1.
expect {
    s = play_cmds(init(2), ["drop 200", "drop 200"])
    s.core.turns == 2 and List.len(s.core.orbs) == 1 and
        s.best_tier == 3 and s.score == 9 and s.merges == 1 and
        s.combo == 1 and s.best_combo == 1 and s.chain_merges == 0
}

# 14. Clipped-edge merge matches id-orb-merge midpoint (110, 828).
expect {
    s = play_cmds(init(2), ["drop 0", "drop 165"])
    match List.get(s.core.orbs, 0) {
        Ok(orb) => orb.tier == 3 and orb.x == 110 and orb.y == 828 and s.score == 9
        Err(_) => Bool.False
    }
}

# 15. Multi-step chain resolution resolves cascaded same-tier contacts with scaled score.
expect {
    # Orb 1 (T1) and Orb 2 (T1) touch -> merge to T2 at (100, 860) with points 2*2*1 = 4.
    # Orb 3 (T2) at (100, 750) is within reach 2*55=110 of (100, 860) -> merges to T3 with points 3*3*2 = 18.
    board = [at_orb(1, 1, 60, 860), at_orb(2, 1, 140, 860), at_orb(3, 2, 100, 750)]
    res = resolve_chain(board, max_chain_steps, 0, 0, 0, 1)
    res.steps == 2 and res.chain_base == 22 and res.highest_merged_tier == 3 and
        List.len(res.orbs) == 1
}

# 16. Combo multiplier grows across consecutive merging drops and resets on a non-merging drop.
expect {
    base = init(2)
    # Seed 2 preview: [2, 2, 3, ...]; set up a board with a T2 at x=200 and a T2 at x=500 so drops 1 & 2 both merge.
    staged : Model
    staged = {
        ..base,
        core: { ..base.core, turns: 2, orbs: [at_orb(1, 2, 200, 845), at_orb(2, 2, 500, 845)] },
    }
    m1 = update(staged, 1, "drop 200")
    m2 = update(m1, 1, "drop 500")
    m3 = update(m2, 1, "drop 740")
    m1.combo == 1 and m1.score == 9 and
        m2.combo == 2 and m2.best_combo == 2 and m2.score == 27 and
        m3.combo == 0 and m3.best_combo == 2
}

# 17. Target tier progression awards bonus and advances target_tier when reached.
expect {
    p4 = apply_target_progression(4, 4, 0)
    p6 = apply_target_progression(6, 4, 0)
    p10 = apply_target_progression(10, 10, 6)
    p4.target == 5 and p4.cleared == 1 and p4.bonus == 100 and
        p6.target == 7 and p6.cleared == 3 and p6.bonus == 375 and
        p10.target == 10 and p10.cleared == 7 and p10.bonus == 250
}

# 18. Reaching tier 10 (Nova) via chain sets phase to "won" and triggers target bonus.
expect {
    chain = resolve_chain([at_orb(1, 9, 400, 540), at_orb(2, 9, 400, 550)], max_chain_steps, 0, 0, 0, 1)
    prog = apply_target_progression(chain.highest_merged_tier, 4, 0)
    chain.highest_merged_tier == 10 and prog.cleared == 7 and
        compute_phase(Bool.False, 10, 10) == "won"
}

# 19. Danger line detection activates when an orb top edge crosses y <= 180.
expect {
    safe_orbs = [at_orb(1, 1, 200, 860)]
    danger_orbs = [at_orb(1, 1, 200, 210)]
    !check_danger(safe_orbs) and check_danger(danger_orbs)
}

# 20. Overflow game-over (TopOut) preserves board, sets phase="top_out", and refuses further drops.
expect {
    base = init(2)
    stacked : Model
    stacked = {
        ..base,
        core: { ..base.core, turns: 1, orbs: [at_orb(1, 1, 200, 40)] },
    }
    ended = update(stacked, 1, "drop 200")
    after = update(ended, 1, "drop 400")
    ended.over and ended.phase == "top_out" and ended.in_danger and
        ended.core.turns == 1 and List.len(ended.core.orbs) == 1 and
        after.over and after.core.turns == 1 and Str.contains(after.notice, "Run ended")
}

# 21. TurnLimit at 256 turns ends run cleanly and empties preview queue.
expect {
    base = init(2)
    almost : Model
    almost = { ..base, core: { ..base.core, turns: 255 } }
    done = update(almost, 1, "drop 400")
    blocked = update(done, 1, "drop 400")
    done.over and done.phase == "turn_limit" and
        List.len(OrbGame.preview(done.core)) == 0 and
        blocked.core.turns == 256
}

# 22. Non-overlapping drops grow board count with zero merges.
expect {
    s = play_cmds(init(2), ["drop 100", "drop 400", "drop 700"])
    List.len(s.core.orbs) == 3 and s.merges == 0 and s.score == 0 and s.combo == 0
}

# 23. `reset` archives the current run into replay timeline and restarts same seed.
expect {
    r1 = play_cmds(init(2), ["drop 200", "drop 200"])
    r2 = update(r1, 1, "reset")
    r2.seed == 2 and r2.attempt == 2 and r2.core.turns == 0 and r2.score == 0 and
        List.len(r2.timeline.attempts) == 1
}

# 24. Replay overlay encodes drop, merge, and top_out markers into valid v1 JSON.
expect {
    base = init(2)
    stacked : Model
    stacked = {
        ..base,
        core: { ..base.core, turns: 1, orbs: [at_orb(1, 1, 200, 40)] },
    }
    ended = update(stacked, 1, "drop 200")
    tl = effective_timeline(ended)
    markers = Overlay.failure_markers(tl, 10)
    encoded = Overlay.encode_json(tl)
    List.len(markers) == 1 and
        Str.contains(encoded, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(encoded, "\"cause\":\"top_out\"")
}

# 25. `trace` and `replay` toggle replay overlay trace inspection view.
expect {
    s = play_cmds(init(2), ["drop 200", "drop 200", "trace"])
    v = view(s)
    closed = update(s, 1, "replay")
    Str.contains(v, "REPLAY OVERLAY TRACE") and Str.contains(v, "a1:") and
        closed.inspect == ""
}

# 26. `orbs` toggles exact integer orb list inspector.
expect {
    s = play_cmds(init(2), ["drop 200", "orbs"])
    v = view(s)
    closed = update(s, 1, "orbs")
    Str.contains(v, "ORBS (1/64)") and Str.contains(v, "@ (200,845)") and
        closed.inspect == ""
}

# 27. `help` and `legend` toggle cleanly and contain expected guidance.
expect {
    h = update(init(0), 1, "help")
    lg = update(init(0), 1, "legend")
    Str.contains(view(h), "COMMANDS") and Str.contains(view(lg), "Nova") and
        update(h, 1, "help").inspect == "" and update(lg, 1, "legend").inspect == ""
}

# 28. `records` JSON emits required keys, app_result score schema, and replay_overlay.
expect {
    s = play_cmds(init(2), ["drop 200", "drop 200"])
    rec = records(s)
    Str.contains(rec, "\"app_id\":\"orb-merge\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"score\"") and
        Str.contains(rec, "\"score\":9") and
        Str.contains(rec, "\"best_tier\":3") and
        Str.contains(rec, "\"merges\":1") and
        Str.contains(rec, "\"replay_overlay\":") and
        Str.contains(rec, "\"schema\":\"id.replay-overlay/v1\"")
}

# 29. Canonical OM1 snapshot/restore round-trips initial, mid-game, and post-reset states.
expect {
    s0 = init(0)
    s1 = play_cmds(init(2), ["col 5", "drop", "drop", "right", "drop", "reset", "drop 300"])
    Str.starts_with(snapshot(s0), "OM1:0:0:") and
        Str.starts_with(snapshot(s1), "OM1:2:7:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 30. Malformed OM1 snapshots fall back cleanly to init(0).
expect {
    z = init(0)
    same_model(restore(""), z) and
        same_model(restore("garbage"), z) and
        same_model(restore("OM2:0:0:"), z) and
        same_model(restore("OM1:01:0:"), z) and
        same_model(restore("OM1:0:2:drop"), z) and
        same_model(restore("OM1:0:0:extra"), z) and
        same_model(restore("OM1:1000000:0:"), z) and
        same_model(restore("OM1:0:1:badcmd"), z) and
        same_model(restore("OM1:0:999:drop"), z)
}

# 31. `stdio_program` toggles JSON records on "records" and restores board/help on next command.
expect {
    m0 = stdio_init(2)
    m1 = stdio_update(m0, "drop 200")
    m2 = stdio_update(m1, "records")
    m3 = stdio_update(m2, "help")
    Str.contains(stdio_view(m2), "\"app_result\"") and
        Str.contains(stdio_view(m2), "\"replay_overlay\"") and
        Str.contains(stdio_view(m3), "COMMANDS")
}

# 32. Escape-free ASCII (0x1B-free) and <= 78 columns across all UI views.
expect {
    mid = play_cmds(init(2), ["drop 200", "drop 200", "drop 500"])
    views = [
        view(init(0)),
        view(mid),
        view(update(mid, 1, "help")),
        view(update(mid, 1, "legend")),
        view(update(mid, 1, "orbs")),
        view(update(mid, 1, "trace")),
    ]
    List.all(views, |v| escape_free(v) and all_lines_fit(v, 78))
}

# 33. `layout` matches `view` and `wants` returns valid v1 JSON.
expect {
    s = init(0)
    layout(s, 80, 24) == view(s) and
        layout(s, 120, 40) == view(s) and
        Str.starts_with(wants(s), "{")
}

# 34. Multi-turn seed determinism: identical seeds match; distinct seeds diverge.
expect {
    seq = ["col 4", "drop", "col 4", "drop", "col 12", "drop", "right", "drop"]
    a1 = play_cmds(init(17), seq)
    a2 = play_cmds(init(17), seq)
    b = play_cmds(init(19), seq)
    same_model(a1, a2) and snapshot(a1) != snapshot(b)
}

# 35. Repeated drop attempts after TopOut do not duplicate failure markers or advance turns.
expect {
    base = init(2)
    stacked : Model
    stacked = { ..base, core: { ..base.core, turns: 1, orbs: [at_orb(1, 1, 200, 40)] } }
    t1 = update(stacked, 1, "drop 200")
    t2 = update(t1, 1, "drop 200")
    List.len(t1.current_frames) == List.len(t2.current_frames) and
        List.len(Overlay.failure_markers(effective_timeline(t2), 10)) == 1
}

# 36. Tier radius table agrees with Contact.radius for all tiers 1..10 and caps tier 10 merges.
expect {
    tiers = [1.U64, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    radii_ok = List.all(tiers, |t| match Contact.radius(t) {
        Ok(r) => tier_radius(t) == r and r > 0
        Err(_) => Bool.False
    })
    capped = resolve_chain([at_orb(1, 10, 400, 400), at_orb(2, 10, 400, 400)], max_chain_steps, 0, 0, 0, 1)
    radii_ok and capped.steps == 0 and List.len(capped.orbs) == 2
}

# 37. On-screen buttons: board click aims, bottom row (last line,
# y=22) drops exactly like typing, help opens and [back] returns;
# other clicks do nothing. Button play snapshots/restores identically.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"

expect update(init(0), 1, click_at("11", "5")).aim_x == 200
expect same_model(update(init(0), 1, click_at("26", "22")), update(init(0), 1, "drop"))
expect {
    helped = update(init(0), 1, click_at("64", "22"))
    last = List.len(Str.split_on(view(helped), "\n")) - 1
    helped.inspect == "help" and update(helped, 1, click_at("11", last.to_str())).inspect == ""
}
expect same_model(update(init(0), 1, click_at("2", "0")), init(0))
expect Str.contains(view(init(0)), "Buttons: [left] [right] [drop]")
expect {
    clicked = update(update(init(0), 1, click_at("11", "5")), 1, click_at("26", "22"))
    same_model(restore(snapshot(clicked)), clicked)
}

# 38. Declared button row, goal line, and danger status are always
# visible; every button label runs the same command as typing it
# (and the text aliases agree).
expect {
    v = view(init(0))
    Str.contains(v, "GOAL Lv1: merge pairs to T4 Amber") and
        Str.contains(v, "Buttons: [left] [right] [drop] [hint] [scout] [queue] [reset] [help]") and
        Str.contains(v, "Safe below danger line") and
        all_lines_fit(v, 78) and escape_free(v)
}
expect {
    s1 = update(init(2), 1, "drop 200")
    same_model(update(s1, 1, click_at("33", "22")), update(s1, 1, "hint")) and
        same_model(update(s1, 1, "tip"), update(s1, 1, "hint")) and
        same_model(update(s1, 1, click_at("48", "22")), update(s1, 1, "queue")) and
        same_model(update(s1, 1, click_at("56", "22")), update(s1, 1, "restart")) and
        same_model(update(s1, 1, click_at("64", "22")), update(s1, 1, "?")) and
        same_model(update(s1, 1, click_at("40", "22")), update(s1, 1, "scout"))
}

# 39. Hint scouts all columns, aims at the merging one, and the
# hinted drop actually merges; hint is logged and restores.
expect {
    s1 = update(init(2), 1, "drop 200")
    hinted = update(s1, 1, "hint")
    dropped = update(hinted, 1, "drop")
    hinted.aim_x == 200 and Str.contains(hinted.notice, "Hint:") and
        Str.contains(hinted.notice, "merge") and
        dropped.merges == 1 and dropped.best_tier == 3 and dropped.score == 9 and
        same_model(restore(snapshot(dropped)), dropped)
}

# 40. DANGER is warned before losing: a high stack flags the status
# line, and aiming at a top-out column warns immediately.
expect {
    base = init(2)
    high : Model
    high = { ..base, core: { ..base.core, turns: 1, orbs: [at_orb(1, 1, 200, 210)] } }
    stacked : Model
    stacked = { ..base, core: { ..base.core, turns: 1, orbs: [at_orb(1, 1, 200, 40)] } }
    aimed = update(stacked, 1, "col 5")
    Str.contains(view(high), "DANGER: stack crossed") and
        Str.contains(aimed.notice, "DANGER: drop here tops out")
}

# 41. Win to completion: a merging drop chains two Novas-in-waiting
# (T9+T9) into T10, phase "won", target bonus paid; Next then starts
# a harder level on a fresh seed, and Reset keeps that level.
# Staging must satisfy OrbGame.play/Drop.land: 3 orbs need turns >= 3
# (piece id 4), and every orb inside the arena (T9 r292, so x in
# 292..508, y in 292..608; the T9s stack at x=292, clear of the
# x=740 drop column). The T2 carries the lowest id, so contact
# resolution merges the dropped T2 first (step 1: 3*3*1 = 9), then
# chains T9+T9 -> T10 (step 2: 10*10*2 = 200); combo x1 gives 209.
# Target bonuses T4..T10: 100+125+150+175+200+225+250 = 1225.
# Score: 209 + 1225 = 1434, targets cleared 7.
expect {
    base = init(2)
    staged : Model
    staged = {
        ..base,
        core: { ..base.core, turns: 3, orbs: [at_orb(1, 2, 740, 845), at_orb(2, 9, 292, 292), at_orb(3, 9, 292, 608)] },
    }
    won = update(staged, 1, "drop 740")
    nxt = update(won, 1, "next")
    retry = update(nxt, 1, "reset")
    won.phase == "won" and won.best_tier == 10 and won.target_tier == 10 and
        won.targets_cleared == 7 and won.score == 1434 and
        Str.contains(view(won), "GOAL reached: T10 Nova! GRADE S") and
        nxt.level == 2 and nxt.seed == 3 and nxt.target_tier == 5 and
        nxt.attempt == 2 and nxt.core.turns == 0 and nxt.phase == "playing" and
        retry.level == 2 and retry.target_tier == 5 and retry.seed == 3
}

# 42. The Nova target bonus is paid exactly once: merging again
# after the win scores the merge only, cleared count unchanged.
# Staging must keep the Nova inside the arena (T10 r360, so x in
# 360..440, y in 360..540): at (440, 540) it supports the dropped
# T2 (r55, reach 415) at dx=249, i.e. vertical 332 (249-332-415 is
# 3-4-5 scaled by 83), landing at (191, 208) -- exactly one T2
# diameter (110) from the staged T2 at (301, 208), so they merge.
# Merge step 1: 3*3*1 = 9, combo x1, progression skipped while
# phase == "won": 1000 + 9 = 1009, cleared stays 7.
expect {
    base = init(2)
    staged : Model
    staged = {
        ..base,
        phase: "won",
        best_tier: 10,
        target_tier: 10,
        targets_cleared: 7,
        score: 1000,
        core: { ..base.core, turns: 2, orbs: [at_orb(1, 2, 301, 208), at_orb(2, 10, 440, 540)] },
    }
    again = update(staged, 1, "drop 191")
    again.phase == "won" and again.targets_cleared == 7 and again.score == 1009
}

# 43. Lose to completion: top-out ends the run, Next (and its
# "continue" alias) starts a fresh-seed run at the eased level (Lv1 floor) that
# is immediately playable; turn-limit loss continues the same way.
expect {
    base = init(2)
    stacked : Model
    stacked = { ..base, core: { ..base.core, turns: 1, orbs: [at_orb(1, 1, 200, 40)] } }
    ended = update(stacked, 1, "drop 200")
    nxt = update(ended, 1, "next")
    played = update(nxt, 1, "drop 400")
    almost : Model
    almost = { ..base, core: { ..base.core, turns: 255 } }
    limited = update(almost, 1, "drop 400")
    after_limit = update(limited, 1, "next")
    ended.over and ended.phase == "top_out" and
        Str.contains(view(ended), "GOAL missed (top_out). GRADE F") and
        Str.contains(view(ended), "Buttons: [next] [reset] [help] [trace] [records]") and
        same_model(update(ended, 1, "continue"), nxt) and
        nxt.seed == 3 and nxt.level == 1 and nxt.attempt == 2 and
        nxt.phase == "playing" and played.core.turns == 1 and
        limited.phase == "turn_limit" and after_limit.seed == 3 and
        after_limit.phase == "playing" and after_limit.core.turns == 0
}

# 44. Empty and unknown input get visible feedback (even inside an
# inspect view), and any click escapes the records JSON view.
expect {
    empty = update(init(0), 1, "")
    unknown = update(update(init(0), 1, "help"), 1, "frobnicate")
    rec = update(init(0), 1, "records")
    Str.contains(empty.notice, "ERROR: empty command") and
        Str.contains(unknown.notice, "ERROR: unknown or extra-arg command 'frobnicate'") and
        Str.contains(view(unknown), "ERROR: unknown or extra-arg command 'frobnicate'") and
        unknown.inspect == "help" and
        rec.inspect == "records" and
        update(rec, 1, click_at("10", "10")).inspect == "" and
        update(rec, 1, "hint").inspect == ""
}

# 45. Legacy OM1 tapes (left/right/col entries, pre-coalescing)
# restore to the same state; aim spam coalesces to one tape entry
# instead of overflowing the snapshot.
expect {
    legacy = restore("OM1:2:3:left;left;drop")
    legacy2 = restore("OM1:2:7:col 5;drop;drop;right;drop;reset;drop 300")
    spam = play_cmds(init(2), ["left", "left", "right", "col 3", "x 100", "x 200"])
    legacy.aim_x == 320 and legacy.core.turns == 1 and
        legacy2.attempt == 2 and legacy2.core.turns == 1 and
        List.len(spam.command_log) == 1 and spam.aim_x == 200 and
        same_model(restore(snapshot(spam)), spam)
}

# 46. Hint/scout oracle is capped at 5 shared uses with escalating
# debt 10+20+40+80+160=310; the 6th oracle is a loud ERROR with no
# state change, and debt/attempts survive reset, seed, loss-next,
# and snapshot restore. Spent budget removes [hint]/[scout] buttons.
expect {
    spent = play_cmds(init(2), ["drop 200", "hint", "drop", "scout", "hint", "scout", "hint"])
    extra_hint = update(spent, 1, "hint")
    extra_scout = update(spent, 1, "scout")
    reset = update(spent, 1, "reset")
    seeded = update(spent, 1, "seed 99")
    base = init(2)
    stacked : Model
    stacked = {
        ..base,
        level: 3,
        target_tier: 6,
        attempt: 3,
        hints_used: 2,
        hint_debt: 30,
        aim_x: 200,
        core: { ..base.core, turns: 1, orbs: [at_orb(1, 1, 200, 40)] },
    }
    eased = update(update(stacked, 1, "drop 200"), 1, "next")
    spent.hints_used == 5 and spent.hint_debt == 310 and spent.score == 9 and
        Str.starts_with(extra_hint.notice, "ERROR: hint budget spent") and
        Str.starts_with(extra_scout.notice, "ERROR: hint budget spent") and
        extra_hint.hints_used == 5 and extra_hint.hint_debt == 310 and
        List.len(extra_hint.command_log) == List.len(spent.command_log) and
        extra_scout.aim_x == spent.aim_x and
        buttons_line(spent) == "Buttons: [left] [right] [drop] [queue] [reset] [help]" and
        reset.attempt == 2 and reset.hints_used == 5 and reset.hint_debt == 310 and
        seeded.seed == 99 and seeded.base_seed == 2 and seeded.attempt == 2 and
        seeded.hints_used == 5 and seeded.hint_debt == 310 and seeded.level == 1 and
        same_model(restore(snapshot(spent)), spent) and
        same_model(restore(snapshot(seeded)), seeded) and
        eased.level == 2 and eased.target_tier == 5 and eased.attempt == 4 and
        eased.hints_used == 2 and eased.hint_debt == 30 and eased.seed == 3
}

# 47. Junk and extra-arg input is a loud ERROR with zero state
# change (board, tape, debt, and inspect view all preserved),
# including inside the records view.
expect {
    base = update(play_cmds(init(2), ["drop 200", "hint"]), 1, "help")
    junk = ["drop 200 extra", "left now", "hint now", "seed", "seed 1 2", "col", "quit", "drop x", ""]
    rec_junk = update(update(init(0), 1, "records"), 1, "frobnicate")
    List.all(junk, |cmd| {
        j = update(base, 1, cmd)
        Str.starts_with(j.notice, "ERROR:") and
            snapshot(j) == snapshot(base) and
            j.inspect == "help" and j.hint_debt == 10 and
            j.core.turns == 1 and j.aim_x == base.aim_x
    }) and
        rec_junk.inspect == "records" and
        Str.contains(view(rec_junk), "ERROR: unknown or extra-arg command 'frobnicate'") and
        Str.contains(view(rec_junk), "Buttons: [back]")
}

# 48. Snapshot tape origin makes scout/seed tapes restore exactly;
# forged tapes whose commands would not log on replay (next mid-run,
# a 6th oracle, next after reset) or that break reachable bounds
# (seed entry >= 1e6) fall back to init(0). A valid scout tape works.
expect {
    played = play_cmds(init(2), ["scout", "seed 7", "drop 200", "hint"])
    scouted = restore("OM1:2:2:scout;scout")
    snapshot(played) == "OM1:2:4:scout;seed 7;drop 200;hint" and
        played.seed == 7 and played.base_seed == 2 and played.attempt == 2 and
        played.hints_used == 2 and played.hint_debt == 30 and
        same_model(restore(snapshot(played)), played) and
        scouted.hints_used == 2 and scouted.hint_debt == 30 and
        same_model(restore("OM1:2:2:next;drop"), init(0)) and
        same_model(restore("OM1:2:6:hint;hint;hint;hint;hint;hint"), init(0)) and
        same_model(restore("OM1:2:3:drop 200;reset;next"), init(0)) and
        same_model(restore("OM1:2:1:seed 1000000"), init(0))
}

# 49. S-F grade is reachable across the range and shown on the win
# banner: staged Nova win (expect 41 arithmetic) is S/2044; debt
# demotes an A board to B; C/D/F boards grade as computed.
# A: 9*70+6*20+800+20*2 = 1590. B: net 490, 630+120+490+40-125 =
# 1155. C: 6*70+3*20+400+10*2 = 900. D: 4*70+20+200+3*2 = 506.
expect {
    base = init(2)
    staged_win : Model
    staged_win = {
        ..base,
        core: { ..base.core, turns: 3, orbs: [at_orb(1, 2, 740, 845), at_orb(2, 9, 292, 292), at_orb(3, 9, 292, 608)] },
    }
    won = update(staged_win, 1, "drop 740")
    a_board : Model
    a_board = { ..base, best_tier: 9, targets_cleared: 6, score: 800, merges: 20 }
    b_board : Model
    b_board = { ..a_board, hints_used: 5, hint_debt: 310 }
    c_board : Model
    c_board = { ..base, best_tier: 6, targets_cleared: 3, score: 400, merges: 10 }
    d_board : Model
    d_board = { ..base, best_tier: 4, targets_cleared: 1, score: 200, merges: 3 }
    grade_letter(won) == "S" and grade_points(won) == 2044 and
        Str.contains(view(won), "GRADE S (2044 pts, net 1434, debt 0)") and
        grade_letter(a_board) == "A" and grade_points(a_board) == 1590 and
        grade_letter(b_board) == "B" and grade_points(b_board) == 1155 and
        grade_letter(c_board) == "C" and grade_points(c_board) == 900 and
        grade_letter(d_board) == "D" and grade_points(d_board) == 506 and
        grade_letter(init(0)) == "F" and grade_points(init(0)) == 0
}

# 50. Every view state ends with a verbatim Buttons row and shows
# GOAL/DANGER; records() itself stays pure JSON. Button-only play
# can lose (drop into a top-out, then [next]) and can take the
# earned [next] after a win.
expect {
    mid = update(init(2), 1, "drop 200")
    views = [
        view(mid),
        view(update(mid, 1, "help")),
        view(update(mid, 1, "legend")),
        view(update(mid, 1, "orbs")),
        view(update(mid, 1, "trace")),
        view(update(mid, 1, "records")),
    ]
    base = init(2)
    stacked : Model
    stacked = { ..base, aim_x: 200, core: { ..base.core, turns: 1, orbs: [at_orb(1, 1, 200, 40)] } }
    lost = update(stacked, 1, click_at("26", "22"))
    continued = update(lost, 1, click_at("11", "22"))
    staged_win : Model
    staged_win = {
        ..base,
        core: { ..base.core, turns: 3, orbs: [at_orb(1, 2, 740, 845), at_orb(2, 9, 292, 292), at_orb(3, 9, 292, 608)] },
    }
    won = update(staged_win, 1, "drop 740")
    won_next = update(won, 1, click_at("48", "22"))
    List.all(views, |v| Str.contains(v, "Buttons: [") and Str.contains(v, "GOAL") and Str.contains(v, "DANGER")) and
        Str.starts_with(records(mid), "{") and !Str.contains(records(mid), "Buttons:") and
        lost.over and lost.phase == "top_out" and
        continued.seed == 3 and continued.level == 1 and continued.phase == "playing" and
        buttons_line(won) == "Buttons: [left] [right] [drop] [hint] [scout] [next] [reset] [help]" and
        won_next.level == 2 and won_next.seed == 3 and won_next.phase == "playing"
}

# 51. Next is only earned: mid-run it is the queue (no [next]
# button, no advance); the side panel carries no free oracle
# (no exact landing/merge preview) until scout/hint is paid for.
expect {
    mid = update(init(2), 1, "drop 200")
    queued = update(mid, 1, "next")
    !Str.contains(buttons_line(mid), "[next]") and
        queued.seed == 2 and queued.attempt == 1 and queued.core.turns == 1 and
        Str.contains(queued.notice, "Next: T2 Drop") and
        !Str.contains(view(mid), "MERGE!") and
        !Str.contains(view(mid), "Drop: y=") and
        Str.contains(view(mid), "Drop: scout/hint previews") and
        Str.contains(view(mid), "Hints: 0/5 debt 0")
}
