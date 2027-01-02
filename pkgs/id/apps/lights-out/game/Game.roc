import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng
import primitives.Cohort

## Lights Out: a 5x5 grid of lights. Pressing a light toggles it and its
## orthogonal neighbours; turn every light off to win.
##
## Cells are row-major indices 0 to 24; text commands use 1-based rows and
## columns. The seed fixes the deal: starting from all lights off, a
## seeded set of 3 to 10 distinct cells is pressed, so every deal can be
## solved. Pressing a set of cells twice cancels it and the order of
## presses never matters, so a deal is solved by pressing a set of cells
## once each. On 5x5 three non-empty press patterns change nothing at all,
## so every deal has exactly four solving sets; par is the size of the
## smallest.
##
## The move counter counts presses. `par` shows or hides the par line in
## the view and is not a press. The solving set never appears in the view
## or the records.
##
## A deal has a press budget of par + 6: reaching it without turning
## every light out loses the deal, and only `retry`/`reset` (the same
## deal again), `new`, or the par toggle still apply. Undo lowers the
## press count, so it can pull a deal back from the edge, but not after
## the budget is spent. The view warns when few presses remain and when
## the smallest remaining solving set no longer fits the budget, which
## is a dead end unless presses are undone. Score grades S/A/B/C/D/F;
## a lost deal is always F.
##
## Every move is a pure transition. An illegal move (out of range,
## malformed, or any press after the win) returns the state unchanged.

Model : {
    difficulty : Str,
    seed : U64,
    count : U64,
    lights : List(Bool),
    start : List(Bool),
    solution : List(U64),
    par : U64,
    show_par : Bool,
    moves : U64,
    history : List(Str),
    won : Bool,
    hints : U64,
    hint_cell : U64,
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
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## ---- seeded randomness ---------------------------------------------------------

## Xorshift64; a zero state is replaced so the sequence never sticks at 0.

## Fisher-Yates shuffle driven by the generator.
shuffle : List(U64), U64 -> List(U64)
shuffle = |items, state| {
    n = List.len(items)
    List.fold(RocList.range(0, n), { items, state }, |acc, k| {
        i = n - 1 - k
        if i == 0 {
            acc
        } else {
            s = Rng.step(acc.state)
            j = s % (i + 1)
            a = List.get(acc.items, i) ?? 0
            b = List.get(acc.items, j) ?? 0
            { items: RocList.replace_at(RocList.replace_at(acc.items, i, b), j, a), state: s }
        }
    }).items
}

## ---- board -----------------------------------------------------------------------

## The cell and its orthogonal neighbours on the board.
reach : U64 -> List(U64)
reach = |i| {
    r = i / 5
    c = i % 5
    up = if r > 0 { [i - 5] } else { [] }
    down = if r < 4 { [i + 5] } else { [] }
    left = if c > 0 { [i - 1] } else { [] }
    right = if c < 4 { [i + 1] } else { [] }
    List.concat(List.concat(List.concat([i], up), List.concat(down, left)), right)
}

press : List(Bool), U64 -> List(Bool)
press = |lights, i| List.fold(reach(i), lights, |acc, j| match List.set(acc, j, !(List.get(acc, j) ?? Bool.False)) {
    Ok(next) => next
    Err(_) => acc
})

press_all : List(Bool), List(U64) -> List(Bool)
press_all = |lights, cells| List.fold(cells, lights, press)

## The three non-empty press patterns that change nothing on 5x5.
quiet : List(List(U64))
quiet = [
    [1, 2, 3, 5, 7, 9, 10, 11, 13, 14, 15, 17, 19, 21, 22, 23],
    [0, 2, 4, 5, 7, 9, 15, 17, 19, 20, 22, 24],
    [0, 1, 3, 4, 10, 11, 13, 14, 20, 21, 23, 24],
]

## Cells in exactly one of the two sets, in increasing order.
sym_diff : List(U64), List(U64) -> List(U64)
sym_diff = |a, b| List.keep_if(RocList.range(0, 25), |i| List.contains(a, i) != List.contains(b, i))

## ---- deal ------------------------------------------------------------------------

## A fresh game: the seed also picks how many presses made the deal.
## `new <seed> <presses>` picks it directly.
init : U64 -> Model
init = |seed| deal(seed, 3 + seed % 8)

deal : U64, U64 -> Model
deal = |seed, count| {
    pressed = List.take_first(shuffle(RocList.range(0, 25), Rng.step(U64.bitwise_xor(seed, 11400714819323198485))), count)
    start = press_all(List.repeat(Bool.False, 25), pressed)
    base = List.keep_if(RocList.range(0, 25), |i| List.contains(pressed, i))
    solution = List.fold(quiet, base, |best, q| {
        other = sym_diff(base, q)
        if List.len(other) < List.len(best) { other } else { best }
    })
    {
        difficulty: "normal",
        seed,
        count,
        lights: start,
        start,
        solution,
        par: List.len(solution),
        show_par: Bool.False,
        moves: 0,
        history: [],
        won: Bool.False,
        hints: 0,
        hint_cell: 25,
    }
}

lit_count : List(Bool) -> U64
lit_count = |lights| List.len(List.keep_if(lights, |on| on))

## Live score: a par solve with no hints pays 1000; every press over par
## costs 50 and every hint 100, floored at 100.
score : Model -> U64
score = |model| {
    over = if model.moves > model.par { model.moves - model.par } else { 0 }
    cost = over * 50 + model.hints * 100
    if cost >= 900 { 100 } else { 1000 - cost }
}

## Press budget for the deal, presses left under it, and the lost state.
## All three are derived from par and the press count, so the version-1
## snapshot schema needs no new field to carry them.
budget : Model -> U64
budget = |model| model.par + 6

presses_left : Model -> U64
presses_left = |model| if model.moves >= budget(model) { 0 } else { budget(model) - model.moves }

lost : Model -> Bool
lost = |model| !model.won and model.moves >= budget(model)

## Grade for the current score pace, or the final grade once won; a
## lost deal grades F whatever the score says.
grade : Model -> Str
grade = |model| {
    if lost(model) {
        "F"
    } else if score(model) >= 1000 {
        "S"
    } else if score(model) >= 900 {
        "A"
    } else if score(model) >= 750 {
        "B"
    } else if score(model) >= 550 {
        "C"
    } else if score(model) >= 350 {
        "D"
    } else {
        "F"
    }
}

## The effective press stack: presses push, undo pops.
press_stack : Model -> List(U64)
press_stack = |model| List.fold(model.history, [], |stack, move| {
    args = Str.split_on(move, " ")
    if List.get(args, 0) == Ok("press") {
        r = coord(List.get(args, 1) ?? "")
        c = coord(List.get(args, 2) ?? "")
        if r < 5 and c < 5 { List.append(stack, r * 5 + c) } else { stack }
    } else if move == "undo" {
        List.drop_last(stack, 1)
    } else {
        stack
    }
})

## Smallest solving set for the board as it stands.
remaining_solution : Model -> List(U64)
remaining_solution = |model| {
    pressed = List.keep_if(RocList.range(0, 25), |i| List.len(List.keep_if(press_stack(model), |j| j == i)) % 2 == 1)
    base = sym_diff(model.solution, pressed)
    List.fold(quiet, base, |best, q| {
        other = sym_diff(base, q)
        if List.len(other) < List.len(best) { other } else { best }
    })
}

## ---- moves -----------------------------------------------------------------------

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
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d }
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
id_raw_update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if (command == "reset" or command == "retry") and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { redeal(model, model.seed, model.count) }
    } else if command == "next" and List.len(args) == 1 {
        if model.won { redeal(model, model.seed + 1, if model.count >= 10 { 10 } else { model.count + 1 }) } else { model }
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "")
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        apply_move(model, canonical_move(List.map(args, RocText.lowercase)))
    }
}

new_game : Model, Str, Str -> Model
new_game = |model, seed_text, count_text| match U64.from_str(seed_text) {
    Ok(seed) =>
        if count_text == "" {
            redeal(model, seed, 3 + seed % 8)
        } else {
            match U64.from_str(count_text) {
                Ok(count) => if count >= 3 and count <= 10 { redeal(model, seed, count) } else { model }
                Err(_) => model
            }
        }
    Err(_) => model
}

## A fresh deal that keeps the player's par-display setup. The toggle is
## recorded as a leading `par` history entry, so snapshot replay (which
## stores no show_par field) reproduces it exactly.
redeal : Model, U64, U64 -> Model
redeal = |model, seed, count| {
    fresh = deal(seed, count)
    if model.show_par { { ..fresh, show_par: Bool.True, history: ["par"] } } else { fresh }
}

## Aliases and compact coordinates, canonicalised before recording so
## history and snapshots only ever hold the long forms: `p 2 3`,
## `press 23`, `23` and `2,3` all press row 2 col 3; `h` hints and
## `u` undoes. Anything unrecognised passes through and is rejected by
## next_state as before.
canonical_move : List(Str) -> Str
canonical_move = |args| {
    command = List.get(args, 0) ?? ""
    if (command == "press" or command == "p") and List.len(args) == 3 {
        "press ${List.get(args, 1) ?? ""} ${List.get(args, 2) ?? ""}"
    } else if (command == "press" or command == "p") and List.len(args) == 2 {
        compact_press(List.get(args, 1) ?? "")
    } else if command == "h" and List.len(args) == 1 {
        "hint"
    } else if command == "u" and List.len(args) == 1 {
        "undo"
    } else if List.len(args) == 1 {
        compact = compact_press(command)
        if compact == "" { command } else { compact }
    } else {
        Str.join_with(args, " ")
    }
}

## `23` or `2,3` as a canonical press, or "" when it is neither.
compact_press : Str -> Str
compact_press = |text| {
    parts = Str.split_on(text, ",")
    if List.len(parts) == 2 {
        "press ${List.get(parts, 0) ?? ""} ${List.get(parts, 1) ?? ""}"
    } else {
        match U64.from_str(text) {
            Ok(v) =>
                if v / 10 >= 1 and v / 10 <= 5 and v % 10 >= 1 and v % 10 <= 5 {
                    "press ${(v / 10).to_str()} ${(v % 10).to_str()}"
                } else {
                    ""
                }
            Err(_) => ""
        }
    }
}

## Apply one canonical move and record it, or return the model unchanged.
apply_move : Model, Str -> Model
apply_move = |model, move| apply_move_with(model, move, Bool.True)

## Replay form for restore: snapshots written before the press budget
## existed may hold presses past it (even a win past it), and those
## histories must still restore to the board they recorded instead of
## being dropped. Live play always enforces the budget.
apply_move_replay : Model, Str -> Model
apply_move_replay = |model, move| apply_move_with(model, move, Bool.False)

apply_move_with : Model, Str, Bool -> Model
apply_move_with = |model, move, enforce_budget| match next_state(model, move, enforce_budget) {
    Ok(next) => { ..next, history: List.append(model.history, move) }
    Err(_) => model
}

next_state : Model, Str, Bool -> Try(Model, [Illegal])
next_state = |model, move, enforce_budget| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    if command == "par" and List.len(args) == 1 {
        Ok({ ..model, show_par: !model.show_par })
    } else if command == "hint" and List.len(args) == 1 and !model.won and (!enforce_budget or !lost(model)) {
        remaining = remaining_solution(model)
        match List.first(remaining) {
            Ok(cell) => Ok({ ..model, hints: model.hints + 1, hint_cell: cell })
            Err(_) => Err(Illegal)
        }
    } else if command == "undo" and List.len(args) == 1 and !model.won and (!enforce_budget or !lost(model)) {
        stack = press_stack(model)
        if List.is_empty(stack) {
            Err(Illegal)
        } else {
            rest = List.drop_last(stack, 1)
            lights = press_all(model.start, rest)
            Ok({ ..model, lights, moves: List.len(rest), won: lit_count(lights) == 0, hint_cell: 25 })
        }
    } else if command == "press" and List.len(args) == 3 and !model.won and (!enforce_budget or !lost(model)) {
        r = coord(List.get(args, 1) ?? "")
        c = coord(List.get(args, 2) ?? "")
        if r >= 5 or c >= 5 {
            Err(Illegal)
        } else {
            lights = press(model.lights, r * 5 + c)
            Ok({ ..model, lights, moves: model.moves + 1, won: lit_count(lights) == 0, hint_cell: 25 })
        }
    } else {
        Err(Illegal)
    }
}

## A 1-based row or column number as a 0-based index, or 5 when invalid.
coord : Str -> U64
coord = |text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= 5 { v - 1 } else { 5 }
    Err(_) => 5
}

## A primary click presses a light; x is the column and y the row, both
## 0-based.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        valid = tap.release and tap.is_click and tap.button == "primary"
        x = tap.x
        y = tap.y
        if !valid or x >= 5 or y >= 5 { model } else { apply_move(model, "press ${(y + 1).to_str()} ${(x + 1).to_str()}") }
    }
    Err(_) => model
}

## ---- views -----------------------------------------------------------------------

light_rows : List(Bool) -> List(Str)
light_rows = |lights| List.map(RocList.range(0, 5), |r| Str.join_with(List.map(List.sublist(lights, { start: r * 5, len: 5 }), |on| if on { "*" } else { "." }), ""))

view : Model -> Str
view = |model| {
    rows = List.map_with_index(List.map(RocList.range(0, 5), |r| List.sublist(model.lights, { start: r * 5, len: 5 })), |row, r| {
        "${(r + 1).to_str()}  ${Str.join_with(List.map(row, |on| if on { "*" } else { "." }), " ")}"
    })
    title = "LIGHTS OUT seed=${model.seed.to_str()}"
    header = "   1 2 3 4 5"
    status =
        if model.won {
            "ALL OUT in ${model.moves.to_str()} presses (par ${model.par.to_str()}) score ${score(model).to_str()} grade ${grade(model)} - Type 'next' for a harder deal"
        } else if lost(model) {
            "OUT OF PRESSES in ${model.moves.to_str()} presses (par ${model.par.to_str()}, budget ${budget(model).to_str()}) score ${score(model).to_str()} grade F - Type 'retry' for the same deal or 'new <seed>'"
        } else {
            "Lit ${lit_count(model.lights).to_str()}/25 - presses ${model.moves.to_str()}/${budget(model).to_str()} - score ${score(model).to_str()} - grade pace ${grade(model)}"
        }
    par_line = if model.show_par and !model.won { ["Par ${model.par.to_str()} presses"] } else { [] }
    hint_line = if model.hint_cell < 25 and !model.won and !lost(model) { ["Hint: press row ${(model.hint_cell / 5 + 1).to_str()} col ${(model.hint_cell % 5 + 1).to_str()}"] } else { [] }
    needed = List.len(remaining_solution(model))
    danger_line =
        if model.won or lost(model) {
            []
        } else if needed > presses_left(model) {
            ["Danger: needs at least ${needed.to_str()} more presses but only ${presses_left(model).to_str()} left - undo or retry"]
        } else if presses_left(model) <= 3 {
            ["Danger: ${presses_left(model).to_str()} presses left before the deal is lost - undo takes a press back"]
        } else {
            []
        }
    help = "press <row> <col> (or p <row> <col>, <row><col>), hint (-100 score), undo, par, retry/reset, new <seed> [3-10]. Budget is par + 6 presses; spend it without winning and the deal is lost."
    Str.join_with(List.concat(List.concat(List.concat([title, header], rows), List.concat(List.concat(List.concat([status], par_line), hint_line), danger_line)), [help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: the lights, the counts and par. The solving set
## is never included.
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
id_raw_records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("lights-out") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "lights", value: RocJson.from_strings(light_rows(model.lights)) },
        { key: "lit", value: RocJson.Number(lit_count(model.lights).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "par", value: RocJson.Number(model.par.to_str()) },
        { key: "show_par", value: RocJson.Bool(model.show_par) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(lost(model)) },
        { key: "budget", value: RocJson.Number(budget(model).to_str()) },
        { key: "presses_left", value: RocJson.Number(presses_left(model).to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("lights-out") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else if lost(model) { "lost" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("${model.moves.to_str()} presses, par ${model.par.to_str()}, budget ${budget(model).to_str()}, score ${score(model).to_str()}, grade ${grade(model)}") },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: seed and press count fix the deal and the
## history replays the moves. Lights, moves and won are kept as checks.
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
id_raw_snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "count", value: RocJson.Number(model.count.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "lights", value: RocJson.from_strings(light_rows(model.lights)) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
    ]),
    "{}",
)

## Re-deal and replay. Any move that does not apply, or a check field that
## disagrees with the replay, restores a fresh seed-zero game. Replay
## does not enforce the press budget, so a pre-budget snapshot that
## pressed past it (won or not) restores to its recorded board; a
## restored over-budget unfinished deal is simply lost, with retry open.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        count = RocJson.get_number_u64_or(doc, "count", 0)
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and count >= 3 and count <= 10
        if !well_formed {
            init(0)
        } else {
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0), count)
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move_replay(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            consistent = replayed.ok and RocJson.get_strings_or(doc, "lights", []) == light_rows(m.lights) and RocJson.has_number_u64(doc, "moves") and RocJson.get_number_u64_or(doc, "moves", 0) == m.moves and RocJson.get_bool_or(doc, "won", Bool.False) == m.won
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

## ---- deterministic test oracle -------------------------------------------------

## One `press` per cell of the smallest solving set.
solving_moves : Model -> List(Str)
solving_moves = |model| List.map(model.solution, |i| "press ${(i / 5 + 1).to_str()} ${(i % 5 + 1).to_str()}")

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Pressing toggles the cell and its neighbours: five in the middle, four
## on an edge and three in a corner.
expect lit_count(press(List.repeat(Bool.False, 25), 12)) == 5 and lit_count(press(List.repeat(Bool.False, 25), 2)) == 4 and lit_count(press(List.repeat(Bool.False, 25), 24)) == 3
expect press(press(List.repeat(Bool.False, 25), 7), 7) == List.repeat(Bool.False, 25)

## The quiet patterns change nothing.
expect List.all(quiet, |q| press_all(List.repeat(Bool.False, 25), q) == List.repeat(Bool.False, 25)) and List.map(quiet, List.len) == [16, 12, 12]
expect sym_diff(List.get(quiet, 0) ?? [], List.get(quiet, 1) ?? []) == (List.get(quiet, 2) ?? [])

## Deal determinism, a lit start, and a smallest solving set that clears
## the board in par presses.
expect deal(11, 6) == deal(11, 6)
expect init(3) == deal(3, 6) and init(10) == deal(10, 5)
expect List.all(RocList.range(0, 16), |s| {
    g = init(s)
    lit_count(g.start) > 0 and g.par <= g.count and g.par == List.len(g.solution) and lit_count(press_all(g.start, g.solution)) == 0
})

## Illegal moves leave the state unchanged.
expect {
    g = deal(1, 5)
    List.all(["press 0 1", "press 6 1", "press 1", "press 1 1 1", "press x 2", "dance", "new x", "new 1 11", "new 1 2", "reset", "par now", Pointer.click("secondary", 0, 0), Pointer.click("primary", 5, 0), "{\"type\":\"pointer\"}"], |bad| update(g, 0, bad) == g)
}

## Presses by text and pointer, the par toggle and the counter.
expect {
    g = deal(4, 7)
    a = update(g, 0, "press 2 3")
    b = update(g, 0, Pointer.click("primary", 2, 1))
    c = update(a, 0, "par")
    d = update(c, 0, "PAR")
    a.lights == press(g.lights, 7) and a == b and a.moves == 1 and c.moves == 1 and c.show_par and !d.show_par and Str.contains(view(c), "Par ${g.par.to_str()} presses") and !(Str.contains(view(a), "Par "))
    and d.history == ["press 2 3", "par", "par"]
}

## Win detection, with no presses after the win; par still toggles.
expect List.all(RocList.range(0, 8), |s| {
    g = init(s)
    moves = solving_moves(g)
    done = play(g, moves)
    done.won and done.moves == g.par and !(play(g, List.drop_last(moves, 1)).won) and update(done, 0, "press 1 1") == done and Str.contains(view(done), "ALL OUT in ${g.par.to_str()} presses")
})

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 9)
    moves = List.concat(["press 1 1", "par", "press 1 1"], solving_moves(g))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s) and (List.last(steps) ?? g).won
}
expect {
    g = deal(21, 10)
    half = play(g, List.take_first(solving_moves(g), 2))
    rest = List.drop_first(solving_moves(g), 2)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2, 4), 0, "press 3 3")
    restore(snapshot({ ..g, won: Bool.True })) == init(0) and restore(snapshot({ ..g, moves: 4 })) == init(0) and restore(snapshot({ ..g, lights: g.start })) == init(0) and restore(snapshot({ ..g, count: 11 })) == init(0)
}
expect {
    g = deal(2, 4)
    update(update(g, 0, "press 1 1"), 0, "reset") == g and update(g, 0, "new 4 8") == deal(4, 8) and update(g, 0, "new 5") == init(5)
}

## Hidden information: no record holds the solving set or the start.
expect {
    g = deal(8, 10)
    steps = List.fold(solving_moves(g), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| !(Str.contains(records(s), "solution")) and !(Str.contains(records(s), "start")))
}
expect {
    g = init(0)
    Str.contains(records(play(g, solving_moves(g))), "\"outcome\":\"won\"") and Str.contains(view(g), "LIGHTS OUT seed=0")
}

## Hint names a press from a smallest remaining solving set and costs
## score; following hints solves the deal. Undo pops the press stack.
expect List.all(RocList.range(0, 8), |s| {
    g = init(s)
    hinted = update(g, 0, "hint")
    hinted.hints == 1 and hinted.hint_cell < 25 and score(hinted) == 900
    and List.contains(remaining_solution(g), hinted.hint_cell)
    and Str.contains(view(hinted), "Hint: press row")
})
expect {
    g = deal(4, 7)
    a = play(g, ["press 2 3", "press 1 1", "undo"])
    a.moves == 1 and a.lights == press(g.lights, 7)
    and play(a, ["undo"]).lights == g.lights
    and update(g, 0, "undo") == g
    and restore(snapshot(play(g, ["press 2 3", "hint", "undo"]))) == play(g, ["press 2 3", "hint", "undo"])
}
## Next after a win deals one press harder; before a win it is refused.
expect {
    g = init(2)
    done = play(g, solving_moves(g))
    nxt = update(done, 0, "next")
    done.won and score(done) == 1000
    and nxt.seed == g.seed + 1 and nxt.count == (if g.count >= 10 { 10 } else { g.count + 1 })
    and update(g, 0, "next") == g
}

## Budget, lose and retry: spending par + 6 presses without winning
## loses the deal; press, hint and undo then refuse, retry re-deals the
## same game, and the lost state round-trips through a snapshot. The
## repeated cell never solves the deal on its own (it is not the whole
## solving set), so the budget is what ends the game.
expect List.all(RocList.range(0, 8), |s| {
    g = init(s)
    cell = if g.solution == [0] { List.get(RocList.range(0, 25), 1) ?? 0 } else { List.get(RocList.range(0, 25), 0) ?? 0 }
    move = "press ${(cell / 5 + 1).to_str()} ${(cell % 5 + 1).to_str()}"
    spent = play(g, List.repeat(move, budget(g)))
    budget(g) == g.par + 6 and lost(spent) and !spent.won and spent.moves == budget(g)
    and presses_left(spent) == 0 and grade(spent) == "F"
    and update(spent, 0, move) == spent and update(spent, 0, "hint") == spent and update(spent, 0, "undo") == spent
    and update(spent, 0, "next") == spent and update(spent, 0, "retry") == g and update(spent, 0, "reset") == g
    and Str.contains(view(spent), "OUT OF PRESSES") and Str.contains(view(spent), "retry")
    and Str.contains(records(spent), "\"outcome\":\"lost\"")
    and restore(snapshot(spent)) == spent
    and !(lost(play(g, List.repeat(move, budget(g) - 1))))
})

## Winning inside the budget grades against par: a clean par solve is
## S, a hinted par solve is A, and four wasted presses drop it to B.
## The danger warning appears once three or fewer presses remain.
expect List.all(RocList.range(0, 8), |s| {
    g = init(s)
    clean = play(g, solving_moves(g))
    hinted = play(g, List.concat(["hint"], solving_moves(g)))
    cell = if g.solution == [0] { List.get(RocList.range(0, 25), 1) ?? 0 } else { List.get(RocList.range(0, 25), 0) ?? 0 }
    move = "press ${(cell / 5 + 1).to_str()} ${(cell % 5 + 1).to_str()}"
    wasted = play(g, List.concat(List.repeat(move, 4), solving_moves(g)))
    near = play(g, List.repeat(move, budget(g) - 3))
    clean.won and grade(clean) == "S" and clean.moves <= budget(g)
    and hinted.won and score(hinted) == 900 and grade(hinted) == "A"
    and wasted.won and score(wasted) == 800 and grade(wasted) == "B"
    and presses_left(near) == 3 and Str.contains(view(near), "Danger:")
    and Str.contains(view(g), "grade pace")
})

## Aliases and compact coordinates canonicalise to the long forms in
## history; retry keeps the par-display setup and still round-trips.
expect {
    g = deal(4, 7)
    pressed = update(g, 0, "press 2 3")
    retried = play(g, ["par", "press 1 1", "retry"])
    List.all(["p 2 3", "press 23", "p 23", "23", "2,3"], |alias| update(g, 0, alias) == pressed)
    and pressed.history == ["press 2 3"]
    and update(g, 0, "h") == update(g, 0, "hint")
    and update(pressed, 0, "u") == update(pressed, 0, "undo")
    and update(g, 0, "99") == g and update(g, 0, "press 26") == g
    and retried.show_par and retried.moves == 0 and retried.lights == g.lights and retried.history == ["par"]
    and restore(snapshot(retried)) == retried
}

## Pre-budget snapshot compatibility: a version-1 history that pressed
## past the budget and still won restores as that win (not seed zero),
## and one left unfinished past the budget restores as lost on its
## recorded board, with retry open.
expect {
    g = init(2)
    cell = if g.solution == [0] { 1 } else { 0 }
    move = "press ${(cell / 5 + 1).to_str()} ${(cell % 5 + 1).to_str()}"
    even_over = if budget(g) % 2 == 0 { budget(g) + 2 } else { budget(g) + 3 }
    legacy_moves = List.concat(List.repeat(move, even_over), solving_moves(g))
    legacy = { ..g, history: legacy_moves, lights: List.repeat(Bool.False, 25), moves: List.len(legacy_moves), won: Bool.True }
    restored = restore(snapshot(legacy))
    unfinished_moves = List.repeat(move, budget(g) + 1)
    unfinished_lights = if (budget(g) + 1) % 2 == 1 { press(g.start, cell) } else { g.start }
    unfinished = { ..g, history: unfinished_moves, lights: unfinished_lights, moves: List.len(unfinished_moves), won: Bool.False }
    restored_unfinished = restore(snapshot(unfinished))
    restored.won and restored.moves == List.len(legacy_moves) and restored.history == legacy_moves
    and lost(restored_unfinished) and restored_unfinished.history == unfinished_moves
    and restored_unfinished.lights == unfinished_lights
    and update(restored_unfinished, 0, "retry") == g
}

## Pin the seed-zero shuffle and its row-major solution independently
## of the general replay checks above.
expect {
    g = init(0)
    g.solution == [1, 9, 15] and lit_count(press_all(g.start, [1, 9, 15])) == 0
}

expect {
    g = init(0)
    g.par == 3 and budget(g) == 9 and presses_left(g) == 9
}

expect {
    g = init(0)
    moves = ["press 1 2", "press 2 5", "press 4 1"]
    solved = play(g, moves)
    solving_moves(g) == moves and solved.won and solved.moves == 3 and solved.history == moves
}

## Nine unhelpful corner presses exhaust the budget. Eight leave the
## original board with one legal press left.
expect {
    g = init(0)
    near = play(g, List.repeat("press 1 1", 8))
    spent = update(near, 0, "press 1 1")
    near.moves == 8 and near.lights == g.start and !lost(near) and presses_left(near) == 1
    and spent.moves == 9 and spent.history == List.repeat("press 1 1", 9)
    and spent.lights == press(g.start, 0) and lost(spent) and presses_left(spent) == 0
    and Str.contains(view(spent), "OUT OF PRESSES")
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
