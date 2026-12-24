import lib.RocJson
import lib.RocText

# Loom Loop is a pure puzzle over three crossings between four strands.
# Each crossing names a different pair (A/B, A/C, B/C), so no pair of
# strands crosses twice. Arcade campaign: six authored weaves in a
# row, each with a par (fewest taps) and a move budget of par + 2.
# Beat par for bonus points; blow the budget and the level fails.
# Its event log is deterministic and every edit can be undone.

Model : {
    loom : Str,
    cursor : U64,
    history : List(Str),
    level : U64,
    moves : U64,
    score : U64,
    phase : Str,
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

targets : List(Str)
targets = ["OUO", "UOU", "OOU", "UUO", "OUU", "UOO"]

pair_names : List(Str)
pair_names = ["A/B", "A/C", "B/C"]

target : Model -> Str
target = |model| match List.get(targets, model.level) {
    Ok(pattern) => pattern
    Err(_) => "OUO"
}

# Fewest taps from open: OVER costs one tap, UNDER costs two.
par : Model -> U64
par = |model|
    List.fold(Str.to_utf8(target(model)), 0, |acc, byte|
        acc + if byte == over_byte { 1 } else { 2 })

budget : Model -> U64
budget = |model| par(model) + 2

init : U64 -> Model
init = |_seed| {
    loom: "???", cursor: 0, history: [], level: 0, moves: 0, score: 0, phase: "playing",
}

retry_level : Model -> Model
retry_level = |model| { ..model, loom: "???", cursor: 0, history: [], moves: 0, phase: "playing" }

update : Model, U64, Str -> Model
update = |model, _pid, event| {
    pointer = click_row(event)
    if pointer < 3 {
        rotate(model, pointer)
    } else if event == "reset" or event == "RESET" or event == "r" or event == "R" {
        if model.phase == "failed" { retry_level(model) } else { init(0) }
    } else if event == "undo" or event == "UNDO" or event == "u" or event == "U" {
        undo(model)
    } else if event == "left" or event == "a" {
        { ..model, cursor: if model.cursor == 0 { 2 } else { model.cursor - 1 } }
    } else if event == "right" or event == "d" {
        { ..model, cursor: (model.cursor + 1) % 3 }
    } else if event == "flip" or event == "enter" or event == "space" {
        rotate(model, model.cursor)
    } else if event == "tap:0" {
        rotate(model, 0)
    } else if event == "tap:1" {
        rotate(model, 1)
    } else if event == "tap:2" {
        rotate(model, 2)
    } else {
        model
    }
}

rotate : Model, U64 -> Model
rotate = |model, index| {
    if index >= 3 or model.phase != "playing" {
        model
    } else {
        bytes = Str.to_utf8(model.loom)
        current = byte_at(bytes, index)
        next = if current == unknown_byte { over_byte } else if current == over_byte { under_byte } else { unknown_byte }
        match List.set(bytes, index, next) {
            Ok(changed) =>
                match Str.from_utf8(changed) {
                    Ok(loom) => {
                        history = List.append(model.history, model.loom)
                        bounded_history = if List.len(history) > 64 { List.drop_first(history, 1) } else { history }
                        moved = { ..model, loom, cursor: index, history: bounded_history, moves: model.moves + 1 }
                        settle(moved)
                    }
                    Err(_) => model
                }
            Err(_) => model
        }
    }
}

# After every tap: solving banks points and advances the campaign
# (or wins it); running past the budget fails the level.
settle : Model -> Model
settle = |model|
    if model.loom == target(model) {
        bonus = if model.moves <= par(model) { (par(model) - model.moves) * 10 } else { 0 }
        banked = { ..model, score: model.score + 50 + bonus }
        if model.level + 1 >= List.len(targets) {
            { ..banked, phase: "won", history: [], cursor: 0 }
        } else {
            { ..banked, level: model.level + 1, loom: "???", cursor: 0, history: [], moves: 0 }
        }
    } else if model.moves > budget(model) {
        { ..model, phase: "failed" }
    } else {
        model
    }

undo : Model -> Model
undo = |model|
    if model.phase != "playing" {
        model
    } else {
        match List.last(model.history) {
            Ok(previous) => {
                { ..model, loom: previous, history: List.drop_last(model.history, 1), moves: model.moves + 1 }
            }
            Err(_) => model
        }
    }

view : Model -> Str
view = |model| {
    first = mark_name(byte_at(Str.to_utf8(model.loom), 0))
    second = mark_name(byte_at(Str.to_utf8(model.loom), 1))
    third = mark_name(byte_at(Str.to_utf8(model.loom), 2))
    goal = target(model)
    goal_names = "${mark_name(byte_at(Str.to_utf8(goal), 0))} / ${mark_name(byte_at(Str.to_utf8(goal), 1))} / ${mark_name(byte_at(Str.to_utf8(goal), 2))}"
    status = if model.phase == "won" {
            "Campaign complete! Final score ${model.score.to_str()}."
        } else if model.phase == "failed" {
            "Out of moves. Press R to retry this level."
        } else {
            "Goal: ${goal_names} (par ${par(model).to_str()})"
        }
    "[0] A/B: ${first}\n[1] A/C: ${second}\n[2] B/C: ${third}\nLoom Loop level ${(model.level + 1).to_str()}/${List.len(targets).to_str()} — selected crossing ${model.cursor.to_str()}\nMoves ${model.moves.to_str()}/${budget(model).to_str()}   Score ${model.score.to_str()}\n${status}\nControls: A/Left, D/Right, Enter/Space to weave, U to undo, R to reset."
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

# LL2: loom, level, moves, score and phase in fixed widths.
snapshot : Model -> Str
snapshot = |model| {
    phase = if model.phase == "won" { "W" } else if model.phase == "failed" { "F" } else { "P" }
    "LL2${model.loom}${model.level.to_str()}${RocText.zero_pad(model.moves, 2)}${RocText.zero_pad(model.score, 4)}${phase}"
}

restore : Str -> Model
restore = |saved| {
    bytes = Str.to_utf8(saved)
    if List.len(bytes) == 14 and Str.starts_with(saved, "LL2") and valid_loom(bytes, 3) {
        loom = RocText.text_of(List.sublist(bytes, { start: 3, len: 3 }))
        level = digit_at(bytes, 6)
        moves = digit_at(bytes, 7) * 10 + digit_at(bytes, 8)
        score = digit_at(bytes, 9) * 1000 + digit_at(bytes, 10) * 100 + digit_at(bytes, 11) * 10 + digit_at(bytes, 12)
        phase = match byte_at(bytes, 13) {
            87 => "won"
            70 => "failed"
            80 => "playing"
            _ => "bad"
        }
        candidate = { loom, cursor: 0, history: [], level, moves, score, phase }
        if level >= List.len(targets) or phase == "bad" or snapshot(candidate) != saved {
            init(0)
        } else {
            candidate
        }
    } else if List.len(bytes) == 7 and Str.starts_with(saved, "LL1:") and valid_loom(bytes, 4) {
        # Legacy single-puzzle saves resume as level 1 in progress.
        loom = RocText.text_of(List.sublist(bytes, { start: 4, len: 3 }))
        if loom == "OUO" { { ..init(0), level: 1, score: 50 } } else { { ..init(0), loom } }
    } else {
        init(0)
    }
}

digit_at : List(U8), U64 -> U64
digit_at = |bytes, index| {
    byte = byte_at(bytes, index)
    if byte >= 48 and byte <= 57 { (byte - 48).to_u64() } else { 99 }
}

valid_loom : List(U8), U64 -> Bool
valid_loom = |bytes, at|
    (byte_at(bytes, at) == unknown_byte or byte_at(bytes, at) == over_byte or byte_at(bytes, at) == under_byte)
    and (byte_at(bytes, at + 1) == unknown_byte or byte_at(bytes, at + 1) == over_byte or byte_at(bytes, at + 1) == under_byte)
    and (byte_at(bytes, at + 2) == unknown_byte or byte_at(bytes, at + 2) == over_byte or byte_at(bytes, at + 2) == under_byte)

click_row : Str -> U64
click_row = |event| match RocJson.decode(event) {
    Ok(doc) => {
        is_click = RocJson.get_string_or(doc, "type", "") == "pointer"
            and RocJson.get_string_or(doc, "event", "") == "release"
            and RocJson.get_string_or(doc, "button", "") == "primary"
            and RocJson.get_bool_or(doc, "is_click", Bool.False)
        row = RocJson.get_number_u64_or(doc, "y", 255)
        column = RocJson.get_number_u64_or(doc, "x", 255)
        if is_click and row < 3 and column < 28 { row } else { 255 }
    }
    Err(_) => 255
}

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("loom-loop") },
        { key: "save_version", value: RocJson.Number("1") },
        { key: "loom", value: RocJson.String(model.loom) },
        { key: "level", value: RocJson.Number((model.level + 1).to_str()) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "solved", value: RocJson.Bool(model.phase == "won") },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("loom-loop") },
                { key: "result_kind", value: RocJson.String("puzzle") },
                { key: "players", value: RocJson.Array([]) },
                { key: "outcome", value: RocJson.String(if model.phase == "won" { "won" } else if model.phase == "failed" { "failed" } else { "in_progress" }) },
                { key: "score", value: RocJson.Number(model.score.to_str()) },
                { key: "summary", value: RocJson.String(if model.phase == "won" { "Wove all six levels." } else if model.phase == "failed" { "Out of moves on level ${(model.level + 1).to_str()}." } else { "Weaving level ${(model.level + 1).to_str()} of ${List.len(targets).to_str()}." }) },
            ]),
        },
    ])
)

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "loom-loop attempted to encode an invalid result"
}

mark_name : U8 -> Str
mark_name = |value| if value == over_byte { "OVER" } else if value == under_byte { "UNDER" } else { "OPEN" }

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

# Oracle: every authored target is a legal assignment because all
# three crossing pair labels are distinct. Tapping each crossing
# once per OVER and twice per UNDER solves a level at par.
expect List.len(pair_names) == 3 and pair_names == ["A/B", "A/C", "B/C"]
expect init(0).loom == "???" and init(0).level == 0
expect update(init(0), 1, "tap:0").loom == "O??"
expect update(update(init(0), 1, "tap:0"), 1, "undo").loom == "???"
expect update(init(0), 1, click_release("0", "1")).loom == "?O?"
expect update(init(0), 1, click_release("0", "3")).loom == "???"

play_events : List(Str) -> Model
play_events = |events| List.fold(events, init(0), |model, event| update(model, 1, event))

# Level 1 (OUO) at par banks 50 and advances to level 2.
solution : Model
solution = play_events(["tap:0", "tap:1", "flip", "tap:2"])

expect solution.level == 1 and solution.score == 50 and solution.loom == "???"
expect restore(snapshot(solution)) == solution
expect restore("LL1:bad") == init(0) and restore("LL1:OUO").level == 1
expect update(solution, 1, "reset") == init(0)

# Full campaign playthrough: every level at par, 6 * 50 points,
# and the endgame is a clean win (no crash past the last level).
campaign : Model
campaign = play_events([
    "tap:0", "tap:1", "tap:1", "tap:2",
    "tap:0", "tap:0", "tap:1", "tap:2", "tap:2",
    "tap:0", "tap:1", "tap:2", "tap:2",
    "tap:0", "tap:0", "tap:1", "tap:1", "tap:2",
    "tap:0", "tap:1", "tap:1", "tap:2", "tap:2",
    "tap:0", "tap:0", "tap:1", "tap:2",
])

expect campaign.phase == "won" and campaign.score == 300
expect restore(snapshot(campaign)) == campaign
expect update(campaign, 1, "tap:0") == campaign
expect Str.contains(records(campaign), "\"solved\":true")
expect Str.contains(view(campaign), "Campaign complete!")

# Blowing the budget fails the level; R retries it, score kept.
expect {
    failed = play_events(["tap:0", "tap:0", "tap:0", "tap:0", "tap:0", "tap:0", "tap:0"])
    failed.phase == "failed" and update(failed, 1, "r").phase == "playing"
        and update(failed, 1, "tap:1") == failed
}

click_release = |x, y| "{\"button\":\"primary\",\"event\":\"release\",\"is_click\":true,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
