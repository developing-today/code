import lib.RocJson

# Loom Loop is a six-level arcade campaign over strand crossings. Each
# level hides its target weave: the view never prints it, and the only
# feedback is how many crossings currently match. Every weave costs one
# move from the level budget, clearing a level banks points for the
# moves left over, and running out of moves ends the attempt (retrying
# keeps the score banked so far). An odd seed flips every target
# crossing over <-> under, so the same campaign plays mirrored.

Model : {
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

out_of_moves_notice : Str
out_of_moves_notice = "Out of moves! Press enter to retry this level."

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
    marks = List.map_with_index(Str.to_utf8(loom), |byte, i| if byte == byte_at(target_bytes, i) { 1 } else { 0 })
    List.fold(marks, 0, |acc, mark| acc + mark)
}

feedback_notice : U64, U64, Str -> Str
feedback_notice = |seed, level, loom|
    "Correct: ${correct_count(seed, level, loom).to_str()}/${crossings(level).to_str()} crossings."

init : U64 -> Model
init = |seed| {
    seed: seed % 100,
    level: 1,
    loom: blank_loom(crossings(1)),
    cursor: 0,
    history: [],
    moves: 0,
    score: 0,
    phase: "in_progress",
    notice: "Find the hidden weave.",
}

retry_level : Model -> Model
retry_level = |model| {
    ..model,
    loom: blank_loom(crossings(model.level)),
    cursor: 0,
    history: [],
    moves: 0,
    phase: "in_progress",
    notice: "Level ${model.level.to_str()} restarted. Find the hidden weave.",
}

update : Model, U64, Str -> Model
update = |model, _pid, event| {
    limit = crossings(model.level)
    pointer = click_row(event, limit)
    if event == "reset" or event == "RESET" {
        init(model.seed)
    } else if model.phase == "won" {
        model
    } else if model.phase == "lost" {
        if event == "enter" or event == "space" or event == "r" or event == "R" {
            retry_level(model)
        } else {
            model
        }
    } else if event == "r" or event == "R" {
        retry_level(model)
    } else if pointer < limit {
        rotate(model, pointer)
    } else if event == "undo" or event == "UNDO" or event == "u" or event == "U" {
        undo(model)
    } else if event == "left" or event == "a" {
        { ..model, cursor: if model.cursor == 0 { limit - 1 } else { model.cursor - 1 } }
    } else if event == "right" or event == "d" {
        { ..model, cursor: (model.cursor + 1) % limit }
    } else if event == "flip" or event == "enter" or event == "space" {
        rotate(model, model.cursor)
    } else if event == "tap:0" {
        rotate(model, 0)
    } else if event == "tap:1" {
        rotate(model, 1)
    } else if event == "tap:2" {
        rotate(model, 2)
    } else if event == "tap:3" {
        rotate(model, 3)
    } else if event == "tap:4" {
        rotate(model, 4)
    } else if event == "tap:5" {
        rotate(model, 5)
    } else {
        model
    }
}

rotate : Model, U64 -> Model
rotate = |model, index| {
    if model.phase != "in_progress" or index >= crossings(model.level) {
        model
    } else {
        bytes = Str.to_utf8(model.loom)
        current = byte_at(bytes, index)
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
        bonus = 100 + 10 * remaining
        score = model.score + bonus
        if model.level >= 6 {
            {
                seed: model.seed,
                level: 6,
                loom: loom,
                cursor: index,
                history: bounded_history,
                moves: moves,
                score: score,
                phase: "won",
                notice: champion_notice,
            }
        } else {
            next_level = model.level + 1
            {
                seed: model.seed,
                level: next_level,
                loom: blank_loom(crossings(next_level)),
                cursor: 0,
                history: [],
                moves: 0,
                score: score,
                phase: "in_progress",
                notice: "Level ${model.level.to_str()} cleared! +${bonus.to_str()} pts",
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
            notice: out_of_moves_notice,
        }
    } else {
        {
            ..model,
            loom: loom,
            cursor: index,
            history: bounded_history,
            moves: moves,
            notice: feedback_notice(model.seed, model.level, loom),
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
                notice: feedback_notice(model.seed, model.level, previous),
            }
        }
        Err(_) => model
    }

view : Model -> Str
view = |model| {
    limit = crossings(model.level)
    bytes = Str.to_utf8(model.loom)
    rows = List.map_with_index(List.repeat("", limit), |_slot, i| {
        marker = if i == model.cursor { "> " } else { "  " }
        pair = str_at(pair_names, i, "?/?")
        mark = mark_name(byte_at(bytes, i))
        "${marker}[${i.to_str()}] ${pair}: ${mark}"
    })
    correct = correct_count(model.seed, model.level, model.loom)
    limit_budget = budget(model.level)
    moves_left = if limit_budget >= model.moves { limit_budget - model.moves } else { 0 }
    header = "LOOM LOOP  Level ${model.level.to_str()}/6  Score ${model.score.to_str()}"
    status = "Correct: ${correct.to_str()}/${limit.to_str()}  Moves left: ${moves_left.to_str()}"
    controls = "Controls: a/d move, enter/space weave, u undo, r retry level, reset restart campaign."
    "${Str.join_with(rows, "\n")}\n${header}\n${status}\n${model.notice}\n${controls}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| {
    seed_text = if model.seed < 10 { "0${model.seed.to_str()}" } else { model.seed.to_str() }
    "LL2:${seed_text}:${model.level.to_str()}:${model.score.to_str()}:${model.moves.to_str()}:${model.loom}"
}

restore : Str -> Model
restore = |saved| {
    if Str.starts_with(saved, "LL1:") {
        restore_legacy(saved)
    } else if Str.starts_with(saved, "LL2:") {
        restore_current(saved)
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
            notice = if phase == "won" { champion_notice } else if phase == "lost" { out_of_moves_notice } else { feedback_notice(seed, level, loom) }
            restored = {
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
                        seed: 0,
                        level: 2,
                        loom: blank_loom(crossings(2)),
                        cursor: 0,
                        history: [],
                        moves: 0,
                        score: 160,
                        phase: "in_progress",
                        notice: "Level 1 cleared! +160 pts",
                    }
                } else {
                    {
                        seed: 0,
                        level: 1,
                        loom: loom,
                        cursor: 0,
                        history: [],
                        moves: 0,
                        score: 0,
                        phase: "in_progress",
                        notice: feedback_notice(0, 1, loom),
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
records = |model| {
    correct = correct_count(model.seed, model.level, model.loom)
    limit = crossings(model.level)
    summary = if model.phase == "won" {
        "Champion weaver: cleared all 6 levels with ${model.score.to_str()} points."
    } else if model.phase == "lost" {
        "Out of moves on level ${model.level.to_str()} with ${model.score.to_str()} points."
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

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| match List.get(bytes, index) {
    Ok(value) => value
    Err(_) => 0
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
expect update(init(0), 1, "tap:0").loom == "O??" and update(init(0), 1, "tap:0").moves == 1 and update(init(0), 1, "tap:0").notice == "Correct: 1/3 crossings."
expect play(init(0), ["tap:0", "undo"]).loom == "???" and play(init(0), ["tap:0", "undo"]).moves == 1
expect update(init(0), 1, click_release("0", "1")).loom == "?O?" and update(init(0), 1, click_release("0", "3")).loom == "???" and update(init(0), 1, click_release("28", "0")).loom == "???"
expect update(init(0), 1, "a").cursor == 2 and play(init(0), ["d", "d", "d"]).cursor == 0 and update(init(0), 1, "tap:5") == init(0)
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
expect update(won_campaign, 1, "r") == won_campaign and update(won_campaign, 1, "enter") == won_campaign and update(won_campaign, 1, "tap:0") == won_campaign and update(won_campaign, 1, "reset") == init(0)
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
