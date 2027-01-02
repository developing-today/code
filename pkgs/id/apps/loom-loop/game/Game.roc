import lib.RocText
import lib.RocJson
import primitives.Cohort

# Loom Loop is a six-level arcade campaign over strand crossings. Each
# level hides its target weave: the view never prints it, and the only
# feedback is how many crossings currently match (with the change from
# the last weave). Every weave costs one move from the level budget,
# clearing a level banks points for the moves left over, and running
# out of moves ends the attempt (retrying keeps the score banked so
# far). A hint names the first wrong crossing for two moves, and
# Next (pressed twice to confirm) skips a level for 30 points and no
# bonus, so a stuck player is never at a dead end; after a win, Next
# starts the next seed's campaign. An odd seed flips every target
# crossing over <-> under, so the same campaign plays mirrored, and
# seed + 1 always flips the parity, so consecutive campaigns mirror.

Model : {
    difficulty : Str,
    seed : U64,
    level : U64,
    loom : Str,
    cursor : U64,
    history : List(Str),
    moves : U64,
    score : U64,
    phase : Str,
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
}

pair_names : List(Str)
pair_names = ["A/B", "A/C", "B/C", "A/D", "B/D", "C/D"]

crossing_counts : List(U64)
crossing_counts = [3, 4, 5, 5, 6, 6]

move_budgets : List(U64)
move_budgets = [10, 12, 14, 13, 16, 15]

base_targets : List(Str)
base_targets = ["OUO", "OUUO", "UOOUO", "OUOUU", "UOUOUO", "OOUUOU"]

champion_notice : Str
champion_notice = "Champion weaver! Campaign complete."

stage_names : List(Str)
stage_names = ["Apprentice", "Journeyman", "Weaver", "Pattern-keeper", "Master", "Grand Loom"]

help_notice : Str
help_notice = "Help: match the hidden OVER/UNDER pattern; the Correct count is your only clue. [Weave] cycles OPEN>OVER>UNDER>OPEN for 1 move. [Hint] names one wrong crossing for 2 moves. [Next] twice skips a level (-30 pts, no bonus); after a win [Next] starts the next seed. [Retry] restarts the level, [Reset] replays the campaign."

button_row : Str
button_row = "Buttons: [Hint] [Weave] [Undo] [Retry] [Next] [Help] [Reset]"

# The lost/won notices are derived from saved fields (level, loom,
# score) so a restored LL2 save shows the same guidance as live play.
lost_notice : U64, U64, U64 -> Str
lost_notice = |level, correct, limit|
    if level >= 6 {
        "Out of moves! Correct: ${correct.to_str()}/${limit.to_str()}. [Retry] level 6 (banked score kept) or [Next] twice for a new campaign."
    } else {
        "Out of moves! Correct: ${correct.to_str()}/${limit.to_str()}. [Retry] this level (banked score kept) or [Next] twice to skip it (-30 pts)."
    }

won_notice : Model -> Str
won_notice = |model|
    "${champion_notice} Score ${model.score.to_str()}. [Next] starts seed ${next_seed(model.seed).to_str()} (mirrored), [Reset]/[Retry] replay seed ${model.seed.to_str()}."

next_seed : U64 -> U64
next_seed = |seed| (seed + 1) % 100

moves_left_of : Model -> U64
moves_left_of = |model| if budget(model.level) >= model.moves { budget(model.level) - model.moves } else { 0 }

danger_suffix : U64 -> Str
danger_suffix = |moves_left|
    if moves_left == 0 {
        " !! OUT OF MOVES"
    } else if moves_left <= 3 {
        " !! DANGER: ${moves_left.to_str()} moves left"
    } else {
        ""
    }

level_index : U64 -> U64
level_index = |level| if level == 0 { 0 } else { level - 1 }

crossings : U64 -> U64
crossings = |level| u64_at(crossing_counts, level_index(level), 3)

budget : U64 -> U64
budget = |level| u64_at(move_budgets, level_index(level), 10)

base_target : U64 -> Str
base_target = |level| str_at(base_targets, level_index(level), "OUO")

target_for : U64, U64 -> Str
target_for = |seed, level|
    if seed % 2 == 1 { flipped(base_target(level)) } else { base_target(level) }

flipped : Str -> Str
flipped = |text|
    List.fold(Str.to_utf8(text), "", |acc, byte| {
        mark = if byte == over_byte { "U" } else if byte == under_byte { "O" } else { "?" }
        "${acc}${mark}"
    })

blank_loom : U64 -> Str
blank_loom = |count| Str.join_with(List.repeat("?", count), "")

correct_count : U64, U64, Str -> U64
correct_count = |seed, level, loom| {
    target_bytes = Str.to_utf8(target_for(seed, level))
    marks = List.map_with_index(Str.to_utf8(loom), |byte, i| if byte == RocText.byte_at(target_bytes, i) { 1 } else { 0 })
    List.fold(marks, 0, |acc, mark| acc + mark)
}

feedback_notice : U64, U64, Str, U64 -> Str
feedback_notice = |seed, level, loom, moves| {
    left = if budget(level) >= moves { budget(level) - moves } else { 0 }
    "Correct: ${correct_count(seed, level, loom).to_str()}/${crossings(level).to_str()} crossings.${danger_suffix(left)}"
}

level_intro : U64 -> Str
level_intro = |level|
    "Level ${level.to_str()} (${str_at(stage_names, level_index(level), "Weaver")}): match all ${crossings(level).to_str()} hidden crossings in ${budget(level).to_str()} moves. [Hint] costs 2 moves."

init : U64 -> Model
init = |seed| {
    difficulty: "normal",
    seed: seed % 100,
    level: 1,
    loom: blank_loom(crossings(1)),
    cursor: 0,
    history: [],
    moves: 0,
    score: 0,
    phase: "in_progress",
    notice: "Find the hidden weave. ${level_intro(1)}",
}

retry_level : Model -> Model
retry_level = |model| {
    ..model,
    loom: blank_loom(crossings(model.level)),
    cursor: 0,
    history: [],
    moves: 0,
    phase: "in_progress",
    notice: "Level ${model.level.to_str()} restarted, banked score ${model.score.to_str()} kept. ${level_intro(model.level)}",
}

# Every declared button label lowercases to a command here, and the
# text box / terminal accepts exactly the same words (plus the short
# key aliases). Nothing is silently ignored: unknown or out-of-place
# input answers with a notice naming the working commands. The only
# silent events are non-release pointer JSON (press/drag host noise).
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
id_raw_update = |model, _pid, event| {
    limit = crossings(model.level)
    pointer = click_row(event, limit)
    tap = tap_index(event)
    is_reset = event == "reset" or event == "Reset" or event == "RESET"
    is_help = event == "help" or event == "Help" or event == "HELP" or event == "?"
    is_next = event == "next" or event == "Next" or event == "NEXT" or event == "n" or event == "N"
    is_hint = event == "hint" or event == "Hint" or event == "HINT" or event == "h" or event == "H"
    is_retry = event == "retry" or event == "Retry" or event == "RETRY" or event == "r" or event == "R"
    is_undo = event == "undo" or event == "Undo" or event == "UNDO" or event == "u" or event == "U"
    is_enter = event == "enter" or event == "Enter" or event == "ENTER" or event == "space" or event == "Space" or event == "SPACE"
    is_weave = is_enter or event == "weave" or event == "Weave" or event == "WEAVE" or event == "flip" or event == "Flip" or event == "FLIP"
    move_prev = event == "left" or event == "Left" or event == "LEFT" or event == "a" or event == "A" or event == "up" or event == "Up" or event == "UP" or event == "w" or event == "W"
    move_next = event == "right" or event == "Right" or event == "RIGHT" or event == "d" or event == "D" or event == "down" or event == "Down" or event == "DOWN" or event == "s" or event == "S"
    if is_reset {
        init(model.seed)
    } else if is_help {
        { ..model, notice: help_notice }
    } else if is_next {
        next_action(model)
    } else if is_hint {
        hint_action(model)
    } else if is_retry {
        if model.phase == "won" {
            base = init(model.seed)
            { ..base, notice: "Campaign replay (seed ${model.seed.to_str()}). ${level_intro(1)}" }
        } else {
            retry_level(model)
        }
    } else if model.phase == "won" {
        if is_enter {
            next_campaign(model)
        } else {
            { ..model, notice: won_notice(model) }
        }
    } else if model.phase == "lost" {
        if is_enter {
            retry_level(model)
        } else {
            { ..model, notice: lost_notice(model.level, correct_count(model.seed, model.level, model.loom), limit) }
        }
    } else if pointer < limit {
        rotate(model, pointer)
    } else if tap != 255 {
        if tap < limit {
            rotate(model, tap)
        } else {
            { ..model, notice: "No crossing [${tap.to_str()}] on level ${model.level.to_str()} (crossings 0-${(limit - 1).to_str()}). ${feedback_notice(model.seed, model.level, model.loom, model.moves)}" }
        }
    } else if is_undo {
        undo(model)
    } else if move_prev {
        select(model, if model.cursor == 0 { limit - 1 } else { model.cursor - 1 })
    } else if move_next {
        select(model, (model.cursor + 1) % limit)
    } else if is_weave {
        rotate(model, model.cursor)
    } else if Str.starts_with(event, "{") {
        if Str.contains(event, "release") {
            { ..model, notice: "Click a crossing row (0-${(limit - 1).to_str()}) to weave it. ${feedback_notice(model.seed, model.level, model.loom, model.moves)}" }
        } else {
            model
        }
    } else {
        { ..model, notice: unknown_notice(event) }
    }
}

unknown_notice : Str -> Str
unknown_notice = |event|
    if event == "" {
        "Empty command. Try [Hint], [Weave], [Next] or [Help]."
    } else if List.len(Str.to_utf8(event)) <= 24 {
        "Unknown command '${event}'. Try [Hint], [Weave], [Undo], [Retry], [Next], [Help] or [Reset]."
    } else {
        "Unknown command. Try [Hint], [Weave], [Undo], [Retry], [Next], [Help] or [Reset]."
    }

tap_index : Str -> U64
tap_index = |event|
    if event == "tap:0" or event == "0" {
        0
    } else if event == "tap:1" or event == "1" {
        1
    } else if event == "tap:2" or event == "2" {
        2
    } else if event == "tap:3" or event == "3" {
        3
    } else if event == "tap:4" or event == "4" {
        4
    } else if event == "tap:5" or event == "5" {
        5
    } else {
        255
    }

select : Model, U64 -> Model
select = |model, cursor| {
    pair = str_at(pair_names, cursor, "?/?")
    mark = mark_name(RocText.byte_at(Str.to_utf8(model.loom), cursor))
    { ..model, cursor: cursor, notice: "Selected [${cursor.to_str()}] ${pair}: ${mark}. [Weave] cycles it for 1 move." }
}

# A hint costs two moves from the budget, so the price is already in
# the LL2 snapshot's move count and restoring cannot refund it. It
# is refused when it would leave no move to act on, and it never
# changes the loom itself.
hint_action : Model -> Model
hint_action = |model| {
    left = moves_left_of(model)
    if model.phase == "won" {
        { ..model, notice: "No hint needed: ${won_notice(model)}" }
    } else if model.phase == "lost" {
        { ..model, notice: "Out of moves, so no hint. ${lost_notice(model.level, correct_count(model.seed, model.level, model.loom), crossings(model.level))}" }
    } else if left <= 2 {
        { ..model, notice: "Hint needs 2 spare moves; only ${left.to_str()} left. Weave carefully, [Retry], or [Next] twice to skip (-30 pts)." }
    } else {
        index = first_wrong(model)
        target_byte = RocText.byte_at(Str.to_utf8(target_for(model.seed, model.level)), index)
        pair = str_at(pair_names, index, "?/?")
        {
            ..model,
            cursor: index,
            moves: model.moves + 2,
            notice: "Hint (-2 moves): [${index.to_str()}] ${pair} is ${mark_name(target_byte)}. Moves left: ${(left - 2).to_str()}.${danger_suffix(left - 2)}",
        }
    }
}

first_wrong : Model -> U64
first_wrong = |model| {
    loom_bytes = Str.to_utf8(model.loom)
    target_bytes = Str.to_utf8(target_for(model.seed, model.level))
    limit = crossings(model.level)
    wrong = |i| i < limit and RocText.byte_at(loom_bytes, i) != RocText.byte_at(target_bytes, i)
    if wrong(0) {
        0
    } else if wrong(1) {
        1
    } else if wrong(2) {
        2
    } else if wrong(3) {
        3
    } else if wrong(4) {
        4
    } else {
        5
    }
}

next_campaign : Model -> Model
next_campaign = |model| {
    seed = next_seed(model.seed)
    base = init(seed)
    { ..base, notice: "Next campaign (seed ${seed.to_str()}, mirrored weave)! ${level_intro(1)}" }
}

# Next is the escape hatch, guarded by a confirm press so a stray
# click cannot throw a level away. The pending confirm lives only
# in the notice text, which snapshots do not save, so restoring a
# save always cancels a half-pressed skip. Skipping is priced into
# saved fields: the -30 lands in score, and giving up the final
# level spends the budget, so LL2 restore derives the same phase.
skip_confirm_notice : Model -> Str
skip_confirm_notice = |model|
    if model.level >= 6 and model.phase == "lost" {
        "Start the next campaign (seed ${next_seed(model.seed).to_str()})? Press [Next] again to confirm, or [Retry] level 6."
    } else if model.level >= 6 {
        "Give up level 6 for -30 pts and no bonus? Press [Next] again to confirm, or weave to stay."
    } else {
        "Skip level ${model.level.to_str()} for -30 pts and no bonus? Press [Next] again to confirm, or weave to stay."
    }

next_action : Model -> Model
next_action = |model| {
    docked = if model.score >= 30 { model.score - 30 } else { 0 }
    if model.phase == "won" {
        next_campaign(model)
    } else if model.notice != skip_confirm_notice(model) {
        { ..model, notice: skip_confirm_notice(model) }
    } else if model.level < 6 {
        next_level = model.level + 1
        {
            difficulty: model.difficulty,
            seed: model.seed,
            level: next_level,
            loom: blank_loom(crossings(next_level)),
            cursor: 0,
            history: [],
            moves: 0,
            score: docked,
            phase: "in_progress",
            notice: "Skipped level ${model.level.to_str()} (-30 pts). ${level_intro(next_level)}",
        }
    } else if model.phase == "in_progress" {
        {
            ..model,
            moves: budget(model.level),
            score: docked,
            phase: "lost",
            notice: "Gave up on the final level (-30 pts). ${lost_notice(model.level, correct_count(model.seed, model.level, model.loom), crossings(model.level))}",
        }
    } else {
        next_campaign(model)
    }
}

rotate : Model, U64 -> Model
rotate = |model, index| {
    if model.phase != "in_progress" or index >= crossings(model.level) {
        model
    } else {
        bytes = Str.to_utf8(model.loom)
        current = RocText.byte_at(bytes, index)
        next = if current == unknown_byte { over_byte } else if current == over_byte { under_byte } else { unknown_byte }
        match List.set(bytes, index, next) {
            Ok(changed) => {
                match Str.from_utf8(changed) {
                    Ok(loom) => settle(model, index, loom)
                    Err(_) => model
                }
            }
            Err(_) => model
        }
    }
}

settle : Model, U64, Str -> Model
settle = |model, index, loom| {
    moves = model.moves + 1
    limit = budget(model.level)
    history = List.append(model.history, model.loom)
    bounded_history = if List.len(history) > 64 { List.drop_first(history, 1) } else { history }
    if loom == target_for(model.seed, model.level) {
        remaining = if limit >= moves { limit - moves } else { 0 }
        bonus = Cohort.difficulty_score_bonus(100 + 10 * remaining, model.difficulty)
        score = model.score + bonus
        if model.level >= 6 {
            {
                difficulty: model.difficulty,
                seed: model.seed,
                level: 6,
                loom: loom,
                cursor: index,
                history: bounded_history,
                moves: moves,
                score: score,
                phase: "won",
                notice: won_notice({ ..model, score: score }),
            }
        } else {
            next_level = model.level + 1
            {
                difficulty: model.difficulty,
                seed: model.seed,
                level: next_level,
                loom: blank_loom(crossings(next_level)),
                cursor: 0,
                history: [],
                moves: 0,
                score: score,
                phase: "in_progress",
                notice: "Level ${model.level.to_str()} cleared! +${bonus.to_str()} pts *** ${level_intro(next_level)}",
            }
        }
    } else if moves >= limit {
        {
            ..model,
            loom: loom,
            cursor: index,
            history: bounded_history,
            moves: moves,
            phase: "lost",
            notice: lost_notice(model.level, correct_count(model.seed, model.level, loom), crossings(model.level)),
        }
    } else {
        before = correct_count(model.seed, model.level, model.loom)
        after = correct_count(model.seed, model.level, loom)
        delta = if after > before { " (+1)" } else if after < before { " (-1)" } else { " (no change)" }
        left = limit - moves
        {
            ..model,
            loom: loom,
            cursor: index,
            history: bounded_history,
            moves: moves,
            notice: "Correct: ${after.to_str()}/${crossings(model.level).to_str()} crossings${delta}. Moves left: ${left.to_str()}.${danger_suffix(left)}",
        }
    }
}

undo : Model -> Model
undo = |model|
    match List.last(model.history) {
        Ok(previous) => {
            {
                ..model,
                loom: previous,
                history: List.drop_last(model.history, 1),
                notice: "${feedback_notice(model.seed, model.level, previous, model.moves)} Undone; the move is not refunded.",
            }
        }
        Err(_) => { ..model, notice: "Nothing to undo. ${feedback_notice(model.seed, model.level, model.loom, model.moves)}" }
    }

view : Model -> Str
view = |model| {
    limit = crossings(model.level)
    bytes = Str.to_utf8(model.loom)
    rows = List.map_with_index(List.repeat("", limit), |_slot, i| {
        marker = if i == model.cursor { "> " } else { "  " }
        pair = str_at(pair_names, i, "?/?")
        mark = mark_name(RocText.byte_at(bytes, i))
        "${marker}[${i.to_str()}] ${pair}: ${mark}"
    })
    correct = correct_count(model.seed, model.level, model.loom)
    limit_budget = budget(model.level)
    moves_left = if limit_budget >= model.moves { limit_budget - model.moves } else { 0 }
    header = "LOOM LOOP  Level ${model.level.to_str()}/6  Score ${model.score.to_str()}"
    banner = if model.phase == "won" {
        "  *** CHAMPION ***"
    } else if model.phase == "lost" {
        "  !! OUT OF MOVES"
    } else {
        danger_suffix(moves_left)
    }
    status = "Correct: ${correct.to_str()}/${limit.to_str()}  Moves left: ${moves_left.to_str()}${banner}"
    stage = str_at(stage_names, level_index(model.level), "Weaver")
    goal = "Goal (${stage}): match all ${limit.to_str()} hidden crossings before the ${limit_budget.to_str()}-move budget runs out; the Correct count is your only clue."
    controls = "Controls: a/d/w/s or arrows select, enter/space/weave cycle, 0-5 or tap:N weave directly, h hint (-2 moves), u undo, r retry, n next/skip, ? help, reset replay campaign."
    "${Str.join_with(rows, "\n")}\n${header}\n${status}\n${model.notice}\n${goal}\n${button_row}\n${controls}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| {
    seed_text = if model.seed < 10 { "0${model.seed.to_str()}" } else { model.seed.to_str() }
    base = "LL2:${seed_text}:${model.level.to_str()}:${model.score.to_str()}:${model.moves.to_str()}:${model.loom}"
    if model.difficulty != "normal" { "${base}|diff:${model.difficulty}" } else { base }
}

restore : Str -> Model
restore = |saved_in| {
    diff_split = Str.split_on(saved_in, "|diff:")
    has_diff = List.len(diff_split) == 2
    diff_parsed = if has_diff { Cohort.parse_difficulty(List.get(diff_split, 1) ?? "") } else { Ok("normal") }
    diff_ok = List.len(diff_split) <= 2 and (match diff_parsed { Ok(d) => !has_diff or d != "normal", Err(_) => Bool.False })
    difficulty = match diff_parsed { Ok(d) => d, Err(_) => "normal" }
    saved = List.get(diff_split, 0) ?? saved_in
    if !diff_ok {
        init(0)
    } else if Str.starts_with(saved, "LL1:") {
        { ..restore_legacy(saved), difficulty: difficulty }
    } else if Str.starts_with(saved, "LL2:") {
        { ..restore_current(saved), difficulty: difficulty }
    } else {
        init(0)
    }
}

restore_current : Str -> Model
restore_current = |saved| {
    parts = Str.split_on(saved, ":")
    if List.len(parts) != 6 {
        init(0)
    } else {
        seed = parse_u64(str_at(parts, 1, ""))
        level = parse_u64(str_at(parts, 2, ""))
        score = parse_u64(str_at(parts, 3, ""))
        moves = parse_u64(str_at(parts, 4, ""))
        loom = str_at(parts, 5, "")
        if seed > 99 or level < 1 or level > 6 or score > 2000 or moves > budget(level) or !valid_loom_bytes(Str.to_utf8(loom), crossings(level)) {
            init(0)
        } else if loom == target_for(seed, level) and level < 6 {
            init(0)
        } else {
            phase = if loom == target_for(seed, level) { "won" } else if moves >= budget(level) { "lost" } else { "in_progress" }
            notice = if phase == "won" {
                won_notice({ difficulty: "normal", seed: seed, level: level, loom: loom, cursor: 0, history: [], moves: moves, score: score, phase: phase, notice: "" })
            } else if phase == "lost" {
                lost_notice(level, correct_count(seed, level, loom), crossings(level))
            } else {
                feedback_notice(seed, level, loom, moves)
            }
            restored = {
                difficulty: "normal",
                seed: seed,
                level: level,
                loom: loom,
                cursor: 0,
                history: [],
                moves: moves,
                score: score,
                phase: phase,
                notice: notice,
            }
            if snapshot(restored) == saved { restored } else { init(0) }
        }
    }
}

restore_legacy : Str -> Model
restore_legacy = |saved| {
    bytes = Str.to_utf8(saved)
    loom_bytes = List.drop_first(bytes, 4)
    if List.len(bytes) != 7 or !valid_loom_bytes(loom_bytes, 3) {
        init(0)
    } else {
        match Str.from_utf8(loom_bytes) {
            Ok(loom) => {
                if loom == target_for(0, 1) {
                    {
                        difficulty: "normal",
                        seed: 0,
                        level: 2,
                        loom: blank_loom(crossings(2)),
                        cursor: 0,
                        history: [],
                        moves: 0,
                        score: 160,
                        phase: "in_progress",
                        notice: "Level 1 cleared! +160 pts *** ${level_intro(2)}",
                    }
                } else {
                    {
                        difficulty: "normal",
                        seed: 0,
                        level: 1,
                        loom: loom,
                        cursor: 0,
                        history: [],
                        moves: 0,
                        score: 0,
                        phase: "in_progress",
                        notice: feedback_notice(0, 1, loom, 0),
                    }
                }
            }
            Err(_) => init(0)
        }
    }
}

valid_loom_bytes : List(U8), U64 -> Bool
valid_loom_bytes = |bytes, expected|
    List.len(bytes) == expected
    and List.all(bytes, |byte| byte == unknown_byte or byte == over_byte or byte == under_byte)

parse_u64 : Str -> U64
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    digits = List.map(bytes, digit_value)
    if List.len(bytes) == 0 or List.len(bytes) > 6 or !List.all(digits, |digit| digit <= 9) {
        999999
    } else {
        List.fold(digits, 0, |acc, digit| acc * 10 + digit)
    }
}

digit_value : U8 -> U64
digit_value = |byte| if byte >= 48 and byte <= 57 { (byte - 48).to_u64() } else { 99 }

click_row : Str, U64 -> U64
click_row = |event, limit| match RocJson.decode(event) {
    Ok(doc) => {
        is_click = RocJson.get_string_or(doc, "type", "") == "pointer"
            and RocJson.get_string_or(doc, "event", "") == "release"
            and RocJson.get_string_or(doc, "button", "") == "primary"
            and RocJson.get_bool_or(doc, "is_click", Bool.False)
        row = RocJson.get_number_u64_or(doc, "y", 255)
        column = RocJson.get_number_u64_or(doc, "x", 255)
        if is_click and row < limit and column < 28 { row } else { 255 }
    }
    Err(_) => 255
}

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| {
    correct = correct_count(model.seed, model.level, model.loom)
    limit = crossings(model.level)
    summary = if model.phase == "won" {
        "Champion weaver: cleared all 6 levels with ${model.score.to_str()} points. Next starts seed ${next_seed(model.seed).to_str()}."
    } else if model.phase == "lost" {
        "Out of moves on level ${model.level.to_str()} with ${model.score.to_str()} points; retry keeps the banked score."
    } else {
        "Level ${model.level.to_str()} of 6, ${model.score.to_str()} points, ${correct.to_str()}/${limit.to_str()} crossings correct."
    }
    encode_or_crash(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("loom-loop") },
            { key: "save_version", value: RocJson.Number("2") },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "moves", value: RocJson.Number(model.moves.to_str()) },
            { key: "loom", value: RocJson.String(model.loom) },
            { key: "solved", value: RocJson.Bool(model.phase == "won") },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("loom-loop") },
                    { key: "result_kind", value: RocJson.String("puzzle") },
                    { key: "players", value: RocJson.Array([]) },
                    { key: "outcome", value: RocJson.String(model.phase) },
                    { key: "score", value: RocJson.Number(model.score.to_str()) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "loom-loop attempted to encode an invalid result"
}

mark_name : U8 -> Str
mark_name = |value| if value == over_byte { "OVER" } else if value == under_byte { "UNDER" } else { "OPEN" }

str_at : List(Str), U64, Str -> Str
str_at = |list, index, fallback| match List.get(list, index) {
    Ok(value) => value
    Err(_) => fallback
}

u64_at : List(U64), U64, U64 -> U64
u64_at = |list, index, fallback| match List.get(list, index) {
    Ok(value) => value
    Err(_) => fallback
}

unknown_byte : U8
unknown_byte = 63

over_byte : U8
over_byte = 79

under_byte : U8
under_byte = 85

play : Model, List(Str) -> Model
play = |start, events| List.fold(events, start, |model, event| update(model, 1, event))

click_release = |x, y| "{\"button\":\"primary\",\"event\":\"release\",\"is_click\":true,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"

# Golden path: level 1 falls in four weaves (budget 10, so the clear
# banks 100 + 10 * 6 = 160 points) and the campaign advances to a
# fresh four-crossing loom on level 2.
solution : Model
solution = play(init(0), ["tap:0", "tap:1", "flip", "tap:2"])

failed : Model
failed = play(init(0), List.repeat("tap:0", 10))

mid_level : Model
mid_level = play(init(0), ["tap:0", "tap:1"])

# Perfect campaign, one tap per over and two per under, level by
# level: bonuses 160 + 160 + 170 + 150 + 170 + 160 = 970.
campaign_moves : List(Str)
campaign_moves = [
    "tap:0", "tap:1", "tap:1", "tap:2",
    "tap:0", "tap:1", "tap:1", "tap:2", "tap:2", "tap:3",
    "tap:0", "tap:0", "tap:1", "tap:2", "tap:3", "tap:3", "tap:4",
    "tap:0", "tap:1", "tap:1", "tap:2", "tap:3", "tap:3", "tap:4", "tap:4",
    "tap:0", "tap:0", "tap:1", "tap:2", "tap:2", "tap:3", "tap:4", "tap:4", "tap:5",
    "tap:0", "tap:1", "tap:2", "tap:2", "tap:3", "tap:3", "tap:4", "tap:5", "tap:5",
]

won_campaign : Model
won_campaign = play(init(0), campaign_moves)

expect List.len(pair_names) == 6 and pair_names == ["A/B", "A/C", "B/C", "A/D", "B/D", "C/D"]
expect init(0).loom == "???" and init(0).level == 1 and init(0).score == 0 and init(0).moves == 0 and init(0).phase == "in_progress"
expect init(101).seed == 1 and init(100).seed == 0 and snapshot(init(1)) == "LL2:01:1:0:0:???"
expect update(init(0), 1, "tap:0").loom == "O??" and update(init(0), 1, "tap:0").moves == 1 and update(init(0), 1, "tap:0").notice == "Correct: 1/3 crossings (+1). Moves left: 9."
expect play(init(0), ["tap:0", "undo"]).loom == "???" and play(init(0), ["tap:0", "undo"]).moves == 1
expect update(init(0), 1, click_release("0", "1")).loom == "?O?" and update(init(0), 1, click_release("0", "3")).loom == "???" and update(init(0), 1, click_release("28", "0")).loom == "???"
expect update(init(0), 1, "a").cursor == 2 and play(init(0), ["d", "d", "d"]).cursor == 0 and update(init(0), 1, "tap:5").loom == "???" and update(init(0), 1, "tap:5").moves == 0 and Str.contains(update(init(0), 1, "tap:5").notice, "No crossing [5]")
expect solution.level == 2 and solution.score == 160 and solution.loom == "????" and solution.moves == 0 and solution.phase == "in_progress"
expect {
    cleared = play(init(1), ["tap:0", "tap:0", "tap:1", "tap:2", "tap:2"])
    cleared.level == 2 and cleared.score == 150 and cleared.loom == "????"
}
expect {
    retried = update(failed, 1, "enter")
    failed.phase == "lost" and failed.moves == 10 and failed.level == 1
    and retried.phase == "in_progress" and retried.moves == 0 and retried.loom == "???" and retried.level == 1 and retried.score == 0
}
expect {
    retried = update(play(solution, ["tap:0"]), 1, "r")
    retried.level == 2 and retried.score == 160 and retried.moves == 0 and retried.loom == "????"
}
expect won_campaign.phase == "won" and won_campaign.score == 970 and won_campaign.level == 6 and won_campaign.loom == "OOUUOU"
expect update(won_campaign, 1, "reset") == init(0) and update(won_campaign, 1, "tap:0").phase == "won" and update(won_campaign, 1, "tap:0").loom == won_campaign.loom and Str.contains(update(won_campaign, 1, "tap:0").notice, "[Next]")
expect update(solution, 1, "reset") == init(0) and update(play(init(5), ["tap:0"]), 1, "reset") == init(5)
expect {
    restored = restore(snapshot(mid_level))
    snapshot(mid_level) == "LL2:00:1:0:2:OO?" and restored.loom == "OO?" and restored.moves == 2
    and restored.level == 1 and restored.phase == "in_progress" and snapshot(restored) == snapshot(mid_level)
}
expect snapshot(won_campaign) == "LL2:00:6:970:9:OOUUOU" and restore(snapshot(won_campaign)).phase == "won" and restore(snapshot(won_campaign)).score == 970 and snapshot(restore(snapshot(won_campaign))) == snapshot(won_campaign)
expect snapshot(failed) == "LL2:00:1:0:10:O??" and restore(snapshot(failed)).phase == "lost"
expect {
    legacy = restore("LL1:OUO")
    legacy.level == 2 and legacy.score == 160 and legacy.loom == "????" and legacy.moves == 0
}
expect restore("LL1:O??").loom == "O??" and restore("LL1:O??").level == 1 and restore("LL1:bad") == init(0) and restore("nonsense") == init(0)
expect restore("LL2:00:1:0:4:OUO") == init(0) and restore("LL2:0:1:0:0:???") == init(0) and restore("LL2:00:7:0:0:??????") == init(0) and restore("LL2:00:1:0:11:???") == init(0) and restore("LL2:00:1:2001:0:???") == init(0)
expect Str.contains(records(won_campaign), "\"score\":970") and Str.contains(records(won_campaign), "\"solved\":true") and Str.contains(records(won_campaign), "\"outcome\":\"won\"")
expect Str.contains(records(init(0)), "\"score\":0") and Str.contains(records(init(0)), "\"solved\":false") and Str.contains(records(init(0)), "\"outcome\":\"in_progress\"")
expect !Str.contains(view(init(0)), "OUO") and Str.contains(view(init(0)), "Level 1/6") and Str.contains(view(init(0)), "Correct: 0/3")
expect Str.starts_with(view(init(0)), "> [0] A/B: OPEN\n  [1] A/C: OPEN\n  [2] B/C: OPEN\nLOOM LOOP  Level 1/6  Score 0")
expect Str.contains(view(solution), "[3] A/D: OPEN") and Str.contains(view(solution), "Level 2/6  Score 160") and Str.contains(view(solution), "Correct: 0/4") and Str.contains(view(solution), "Level 1 cleared! +160 pts")
expect wants(init(0)) == "{}"

# --- Arcade loop: goal, hint, next/skip, danger, no silent input ---
expect Str.contains(view(init(0)), "[Hint] [Weave] [Undo] [Retry] [Next] [Help] [Reset]") and Str.contains(view(init(0)), "Goal (Apprentice): match all 3 hidden crossings") and Str.contains(view(won_campaign), "*** CHAMPION ***") and Str.contains(view(failed), "!! OUT OF MOVES")
expect {
    hinted = update(init(0), 1, "hint")
    hinted.moves == 2 and hinted.loom == "???" and hinted.cursor == 0
    and Str.contains(hinted.notice, "Hint (-2 moves): [0] A/B is OVER")
    and snapshot(hinted) == "LL2:00:1:0:2:???" and restore(snapshot(hinted)).moves == 2
}
expect {
    hinted = play(init(0), ["tap:0", "h"])
    hinted.moves == 3 and hinted.cursor == 1 and Str.contains(hinted.notice, "[1] A/C is UNDER")
}
expect {
    low = play(init(0), List.repeat("tap:0", 8))
    refused = update(low, 1, "hint")
    low.moves == 8 and refused.moves == 8 and refused.loom == low.loom
    and Str.contains(refused.notice, "Hint needs 2 spare moves; only 2 left")
    and Str.contains(view(play(init(0), List.repeat("tap:0", 7))), "!! DANGER: 3 moves left")
}
expect {
    asking = update(solution, 1, "next")
    skipped = play(solution, ["next", "next"])
    asking.level == 2 and asking.score == 160 and Str.contains(asking.notice, "Press [Next] again")
    and skipped.level == 3 and skipped.score == 130 and skipped.loom == "?????" and skipped.moves == 0
    and restore(snapshot(skipped)).level == 3 and restore(snapshot(skipped)).score == 130
    and play(init(0), ["next", "next"]).level == 2 and play(init(0), ["next", "next"]).score == 0
    and play(init(0), ["next", "tap:0", "next"]).level == 1
}
expect Str.contains(update(init(0), 1, "bogus").notice, "Unknown command 'bogus'") and update(init(0), 1, "bogus").moves == 0 and Str.contains(update(init(0), 1, "").notice, "Empty command") and Str.contains(update(init(0), 1, "undo").notice, "Nothing to undo") and Str.contains(play(init(0), ["tap:0", "undo"]).notice, "not refunded")
expect Str.contains(update(init(0), 1, click_release("0", "3")).notice, "Click a crossing row") and update(init(0), 1, "{\"event\":\"press\",\"type\":\"pointer\"}") == init(0)
expect update(init(0), 1, "A").cursor == 2 and update(init(0), 1, "D").cursor == 1 and update(init(0), 1, "W").cursor == 2 and update(init(0), 1, "S").cursor == 1 and Str.contains(update(init(0), 1, "D").notice, "Selected [1] A/C: OPEN")
expect update(init(0), 1, "1").loom == "?O?" and update(init(0), 1, "Weave").loom == "O??" and Str.contains(update(init(0), 1, "?").notice, "Help:") and Str.contains(update(init(0), 1, "HELP").notice, "[Hint] names one wrong crossing")
expect {
    retried = play(solution, ["tap:0", "Retry"])
    retried.level == 2 and retried.score == 160 and retried.moves == 0 and retried.loom == "????"
}

# Win to completion with a paid hint, then Next into the mirrored
# seed-1 campaign; Retry/enter from a win are live, not dead ends.
expect {
    hinted_win = play(init(0), List.append(["hint"], "tap:0"))
    hinted_win.moves == 3 and hinted_win.loom == "O??"
}
expect {
    full = play(play(init(0), ["hint"]), campaign_moves)
    full.phase == "won" and full.score == 950 and full.level == 6
    and update(full, 1, "next").seed == 1 and update(full, 1, "next").level == 1
    and update(full, 1, "next").score == 0 and update(full, 1, "next").loom == "???"
    and update(full, 1, "enter").seed == 1
    and update(full, 1, "r").seed == 0 and update(full, 1, "r").level == 1 and update(full, 1, "r").score == 0
    and update(full, 1, "hint").moves == full.moves and Str.contains(update(full, 1, "help").notice, "Help:")
}
expect update(won_campaign, 1, "next").seed == 1 and Str.contains(update(won_campaign, 1, "next").notice, "mirrored")

# Lose to completion: burn level 1, retry and clear it; skip out of
# a loss; and burn the final level, then move on to a new campaign.
expect {
    recovered = play(update(failed, 1, "Retry"), ["tap:0", "tap:1", "flip", "tap:2"])
    recovered.level == 2 and recovered.score == 160 and recovered.phase == "in_progress"
    and update(failed, 1, "weave").phase == "lost" and update(failed, 1, "weave").moves == 10
    and Str.contains(update(failed, 1, "weave").notice, "[Retry]")
    and update(failed, 1, "hint").moves == 10
    and play(failed, ["next", "next"]).level == 2 and play(failed, ["next", "next"]).score == 0
}
expect {
    level6 = play(init(0), List.drop_last(campaign_moves, 9))
    burned = play(level6, List.repeat("tap:0", 15))
    level6.level == 6 and level6.score == 810 and level6.moves == 0
    and burned.phase == "lost" and burned.moves == 15 and burned.score == 810
    and restore(snapshot(burned)).phase == "lost"
    and play(burned, ["next", "next"]).seed == 1 and play(burned, ["next", "next"]).level == 1
    and update(burned, 1, "retry").level == 6 and update(burned, 1, "retry").score == 810
}
expect {
    level6 = play(init(0), List.drop_last(campaign_moves, 9))
    gave_up = play(level6, ["next", "next"])
    gave_up.phase == "lost" and gave_up.moves == 15 and gave_up.score == 780
    and snapshot(gave_up) == "LL2:00:6:780:15:??????"
    and restore(snapshot(gave_up)).phase == "lost" and restore(snapshot(gave_up)).score == 780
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
