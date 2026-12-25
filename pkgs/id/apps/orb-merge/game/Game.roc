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
max_command_log = 512

aim_step : U64
aim_step = 40

max_col : U64
max_col = 20

danger_y : U64
danger_y = 180

starting_target_tier : U64
starting_target_tier = 4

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
        current_frames: [],
        timeline: Overlay.empty,
        command_log: [],
        inspect: "",
        notice: "Aim (a/d/col) and drop (space/drop). Type help for commands.",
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
        outcome = if m.phase == "top_out" {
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

log_cmd : Model, Str -> List(Str)
log_cmd = |m, canonical| {
    if List.len(m.command_log) >= max_command_log {
        m.command_log
    } else {
        List.append(m.command_log, canonical)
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

update : Model, U64, Str -> Model
update = |m, _dt, raw| {
    if Str.starts_with(raw, "{") {
        button(m, raw)
    } else if raw == " " {
        do_drop(m, m.aim_x, "drop")
    } else {
        trimmed = Str.trim(raw)
        lower = ascii_lower(trimmed)
        parts = List.keep_if(Str.split_on(lower, " "), |p| p != "")
        match parts {
            [] => m
            ["left"] | ["a"] | ["h"] => do_aim_left(m)
            ["right"] | ["d"] | ["l"] => do_aim_right(m)
            ["col", arg] => do_aim_col(m, arg)
            ["x", arg] => do_aim_x(m, arg)
            ["drop"] | ["space"] | ["enter"] | ["s"] => do_drop(m, m.aim_x, "drop")
            ["drop", arg] => do_drop_at(m, arg)
            ["scout"] => do_scout(m)
            ["next"] => do_next(m)
            ["seed", arg] => do_seed(m, arg)
            ["reset"] | ["retry"] => do_reset(m)
            ["orbs"] => toggle_inspect(m, "orbs", "Showing orb coordinates. Type 'orbs' to close.")
            ["trace"] | ["replay"] => toggle_inspect(m, "trace", "Showing replay overlay trace. Type 'trace' to close.")
            ["help"] => toggle_inspect(m, "help", "Showing commands. Type 'help' to close.")
            ["legend"] => toggle_inspect(m, "legend", "Showing tier legend. Type 'legend' to close.")
            ["records"] => toggle_inspect(m, "records", "Showing JSON records. Type 'records' to close.")
            ["look"] => { ..m, inspect: "", notice: "Aim x=${m.aim_x.to_str()} (col ${aim_col_of(m.aim_x).to_str()})." }
            _ => { ..m, notice: "Unknown command. Type 'help' for controls." }
        }
    }
}

# On-screen buttons: clicking the board/aim row aims at that column;
# the bottom row maps to the same commands as typing, so button play
# logs (and replays) identically. Inspect views end with a [back]
# button so pointer-only players are never trapped in help/legend.
button : Model, Str -> Model
button = |m, raw| {
    match RocJson.decode(raw) {
        Ok(doc) => {
            is_click = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
            x = RocJson.get_number_u64_or(doc, "x", 255)
            y = RocJson.get_number_u64_or(doc, "y", 255)
            if !is_click {
                m
            } else if m.inspect != "" and m.inspect != "records" {
                last = List.len(Str.split_on(view(m), "\n")) - 1
                if y == last and x < 8 { { ..m, inspect: "", notice: "Returned to board." } } else { m }
            } else if y >= 2 and y <= 17 and x >= 1 and x <= 40 {
                update(m, 1, "x ${((x - 1) * 20).to_str()}")
            } else if y == 21 {
                cmd = if x < 8 { "left" }
                    else if x < 16 { "right" }
                    else if x < 25 { "drop" }
                    else if x < 34 { "scout" }
                    else if x < 42 { "next" }
                    else if x < 50 { "help" }
                    else if x < 59 { "reset" }
                    else { "" }
                if cmd == "" { m } else { update(m, 1, cmd) }
            } else { m }
        }
        Err(_) => m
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

do_aim_left : Model -> Model
do_aim_left = |m| {
    next_x = if m.aim_x >= aim_step { m.aim_x - aim_step } else { 0 }
    col = aim_col_of(next_x)
    {
        ..m,
        aim_x: next_x,
        inspect: "",
        command_log: log_cmd(m, "left"),
        notice: "Aimed left at x=${next_x.to_str()} (col ${col.to_str()}).",
    }
}

do_aim_right : Model -> Model
do_aim_right = |m| {
    raw_next = m.aim_x + aim_step
    next_x = if raw_next > OrbGame.arena.width { OrbGame.arena.width } else { raw_next }
    col = aim_col_of(next_x)
    {
        ..m,
        aim_x: next_x,
        inspect: "",
        command_log: log_cmd(m, "right"),
        notice: "Aimed right at x=${next_x.to_str()} (col ${col.to_str()}).",
    }
}

do_aim_col : Model, Str -> Model
do_aim_col = |m, arg| {
    match parse_canonical_u64(arg) {
        Ok(col) => {
            if col <= max_col {
                next_x = col * aim_step
                {
                    ..m,
                    aim_x: next_x,
                    inspect: "",
                    command_log: log_cmd(m, "col ${col.to_str()}"),
                    notice: "Aimed at col ${col.to_str()} (x=${next_x.to_str()}).",
                }
            } else {
                { ..m, notice: "Usage: col <0-${max_col.to_str()}>" }
            }
        }
        Err(_) => { ..m, notice: "Usage: col <0-${max_col.to_str()}>" }
    }
}

do_aim_x : Model, Str -> Model
do_aim_x = |m, arg| {
    match parse_canonical_u64(arg) {
        Ok(x) => {
            if x <= OrbGame.arena.width {
                {
                    ..m,
                    aim_x: x,
                    inspect: "",
                    command_log: log_cmd(m, "x ${x.to_str()}"),
                    notice: "Aimed at x=${x.to_str()} (col ${aim_col_of(x).to_str()}).",
                }
            } else {
                { ..m, notice: "Usage: x <0-${OrbGame.arena.width.to_str()}>" }
            }
        }
        Err(_) => { ..m, notice: "Usage: x <0-${OrbGame.arena.width.to_str()}>" }
    }
}

do_drop_at : Model, Str -> Model
do_drop_at = |m, arg| {
    match parse_canonical_u64(arg) {
        Ok(x) => {
            if x <= OrbGame.arena.width {
                do_drop({ ..m, aim_x: x }, x, "drop ${x.to_str()}")
            } else {
                { ..m, notice: "Usage: drop <0-${OrbGame.arena.width.to_str()}>" }
            }
        }
        Err(_) => { ..m, notice: "Usage: drop <0-${OrbGame.arena.width.to_str()}>" }
    }
}

do_seed : Model, Str -> Model
do_seed = |m, arg| {
    match parse_canonical_u64(arg) {
        Ok(raw) => {
            fresh = init(raw)
            { ..fresh, notice: "Started new game with seed ${fresh.seed.to_str()}." }
        }
        Err(_) => { ..m, notice: "Usage: seed <non-negative integer>" }
    }
}

do_reset : Model -> Model
do_reset = |m| {
    archived = archive_attempt(m)
    fresh = init(m.seed)
    {
        ..fresh,
        attempt: m.attempt + 1,
        timeline: archived,
        command_log: log_cmd(m, "reset"),
        notice: "Archived run #${m.attempt.to_str()} to replay. Started run #${(m.attempt + 1).to_str()} (seed ${m.seed.to_str()}).",
    }
}

do_next : Model -> Model
do_next = |m| {
    tiers = OrbGame.preview(m.core)
    if List.len(tiers) == 0 {
        { ..m, notice: "Next queue unavailable (run ended)." }
    } else {
        labels = List.map(tiers, |t| "T${t.to_str()} ${tier_name(t)}")
        { ..m, notice: "Next: ${Str.join_with(labels, " -> ")}" }
    }
}

do_scout : Model -> Model
do_scout = |m| {
    match predict_drop(m, m.aim_x) {
        Err(msg) => { ..m, notice: "Scout: ${msg}" }
        Ok(pred) => {
            outcome_str = if pred.top_out {
                "TOP OUT!"
            } else if pred.merges > 0 {
                "merge x${pred.merges.to_str()} -> T${pred.top_tier.to_str()}"
            } else {
                "settle"
            }
            {
                ..m,
                notice: "Scout x=${pred.x.to_str()}: y=${pred.y.to_str()} [${pred.support}] -> ${outcome_str}",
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
    if is_over {
        if turns >= max_turns { "turn_limit" } else { "top_out" }
    } else if best >= 10 {
        "won"
    } else {
        "playing"
    }
}

do_drop : Model, U64, Str -> Model
do_drop = |m, drop_x, canonical_cmd| {
    if m.over {
        { ..m, notice: "Run ended (${m.phase}). Use 'reset' or 'seed <n>'." }
    } else if m.core.turns >= max_turns {
        { ..m, over: Bool.True, phase: "turn_limit", notice: "Turn limit (256) reached! Use 'reset' or 'seed <n>'." }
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
                { ..m, over: Bool.True, phase: "top_out", notice: "Run ended (top_out). Use 'reset' or 'seed <n>'." }
            }
            Err(OrbGame.Failure.TurnLimit) => {
                { ..m, over: Bool.True, phase: "turn_limit", notice: "Turn limit (256) reached! Use 'reset' or 'seed <n>'." }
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
                            notice: "TOP OUT at x=${drop_x.to_str()}! Final score ${m.score.to_str()}. Use 'reset' or 'seed <n>'.",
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
                        danger_tag = if danger { " [DANGER]" } else { "" }
                        limit_tag = if turn_done { " Turn limit reached!" } else { "" }
                        {
                            ..m,
                            core: turn.state,
                            best_tier: new_best,
                            combo: 0,
                            last_chain: 0,
                            last_points: 0,
                            last_land_y: land_y,
                            last_support: sup,
                            in_danger: danger,
                            over: turn_done,
                            phase,
                            current_frames: List.append(m.current_frames, frame),
                            command_log: log_cmd(m, canonical_cmd),
                            inspect: "",
                            notice: "Dropped T${next_tier.to_str()} ${tier_name(next_tier)} at (${land_x.to_str()},${land_y.to_str()}) [${sup}].${danger_tag}${limit_tag}",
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
                        prog = apply_target_progression(new_best, m.target_tier, m.targets_cleared)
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
                        danger_tag = if danger { " [DANGER]" } else { "" }
                        win_tag = if phase == "won" { " NOVA! You win - keep merging for score or reset." } else { "" }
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
                            notice: "MERGE${chain_txt} -> T${extra.highest_merged_tier.to_str()} +${drop_points.to_str()}${combo_txt}.${target_txt}${danger_tag}${win_tag}",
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
        records(m)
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
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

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

gap_u64 : U64, U64 -> U64
gap_u64 = |a, b| if a > b { a - b } else { b - a }

glyph_at : List(Contact.Orb), U64, U64, U64 -> Str
glyph_at = |orbs, x, y, row| {
    tier = List.fold(orbs, 0.U64, |highest, body| {
        dx = gap_u64(x, body.x)
        dy = gap_u64(y, body.y)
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
    drop_line = match predict_drop(m, m.aim_x) {
        Ok(pred) => {
            if pred.top_out {
                "Drop: TOP OUT!"
            } else if pred.merges > 0 {
                "Drop: y=${pred.y.to_str()} MERGE!"
            } else {
                "Drop: y=${pred.y.to_str()} [${pred.support}]"
            }
        }
        Err(_) => "Drop: unavailable"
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
        "Target: T${tier_glyph(m.target_tier)} ${tier_name(m.target_tier)}",
        "Cleared: ${m.targets_cleared.to_str()} goals",
        "Status: ${m.phase}",
    ]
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
    hint = "Cmd: a/d | col <0-20> | drop | scout | next | orbs | trace | reset | help"
    buttons = "[< aim]  [aim >]  [DROP]  [scout]  [next]  [help]  [reset]"
    all_lines = List.concat(
        [header, border, aim_full],
        List.concat(board_rows_list, [border, notice_line, hint, buttons]),
    )
    Str.join_with(all_lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    lines = [
        header_line(m),
        "--- COMMANDS ---",
        "  left | a | h          Aim left by 40 units (1 column)",
        "  right | d | l         Aim right by 40 units (1 column)",
        "  col <0-20>            Aim directly at column n (x = n * 40)",
        "  x <0-800>             Aim directly at board coordinate x",
        "  drop | space | \" \"    Drop next orb at aimed coordinate",
        "  drop <0-800>          Aim at x and drop immediately",
        "  scout                 Preview landing y, support, and merge",
        "  next                  Show upcoming 3-orb preview queue",
        "  orbs                  Toggle integer orb list inspector",
        "  trace | replay        Toggle id-replay-overlay trace view",
        "  seed <n>              Start new game with normalized seed",
        "  reset | retry         Archive run to replay & restart seed",
        "  records | legend      Toggle JSON export or tier legend",
        "  help | look           Toggle help or return to board",
        "[back]",
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    lines = [
        header_line(m),
        "--- ORB TIERS (id-orb-merge radii) ---",
        "  1: Pebble (r40)   6: Cobalt (r150)",
        "  2: Drop   (r55)   7: Ruby   (r188)",
        "  3: Bead   (r72)   8: Pearl  (r235)",
        "  4: Amber  (r94)   9: Solar  (r292)",
        "  5: Jade   (r120)  A: Nova   (r360, tier 10 cap)",
        "Scoring: chain step k merging to T adds T*T*k * combo.",
        "Danger:  dashed line at y<=180; blocked drop ends run.",
        "Target:  reaches T4 -> T10, +target*25 bonus per goal.",
        "Type 'legend' to close.",
        "[back]",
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
        [header_line(m), "--- ORBS (${List.len(m.core.orbs).to_str()}/64) ---"],
        List.concat(orb_lines, ["Type 'orbs' to close.", "[back]"]),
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
        [header_line(m), "--- REPLAY OVERLAY TRACE (dur=${dur.to_str()}) ---"],
        List.concat(att_lines, List.concat(marker_lines, ["Type 'trace' to close; 'records' for JSON.", "[back]"])),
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
    summary = "Orb Merge seed ${m.seed.to_str()}, turns ${m.core.turns.to_str()}, score ${m.score.to_str()}, best T${tier_glyph(m.best_tier)}, merges ${m.merges.to_str()} (${m.phase})"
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
        "\"turns\":${m.core.turns.to_str()}",
        "\"score\":${m.score.to_str()}",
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

snapshot : Model -> Str
snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "OM1:${m.seed.to_str()}:${count.to_str()}:${tape}"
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
                        if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, init(seed), |acc, cmd| update(acc, 1, cmd))
                            if snapshot(replayed) == raw { replayed } else { init(0) }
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
        a.phase == b.phase
}

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests (36 tests)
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
        Str.contains(wants(s), "\"v\":1")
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

# 37. On-screen buttons: board click aims, bottom row drops/resets
# exactly like typing, help opens and [back] returns; other clicks
# do nothing. Button play snapshots/restores identically.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"

expect update(init(0), 1, click_at("11", "5")).aim_x == 200
expect same_model(update(init(0), 1, click_at("20", "21")), update(init(0), 1, "drop"))
expect {
    helped = update(init(0), 1, click_at("45", "21"))
    last = List.len(Str.split_on(view(helped), "\n")) - 1
    helped.inspect == "help" and update(helped, 1, click_at("2", last.to_str())).inspect == ""
}
expect same_model(update(init(0), 1, click_at("2", "0")), init(0))
expect Str.contains(view(init(0)), "[DROP]")
expect {
    clicked = update(update(init(0), 1, click_at("11", "5")), 1, click_at("20", "21"))
    same_model(restore(snapshot(clicked)), clicked)
}
