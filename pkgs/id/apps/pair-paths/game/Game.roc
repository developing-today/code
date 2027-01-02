import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import lib.RocText
import primitives.Cohort

## Pair Paths: join each pair of same-letter endpoints with a path of
## orthogonal steps so that the paths never cross and together fill every
## cell of the grid exactly once (Numberlink rules).
##
## Cells are row-major indices; text commands use 1-based `row,col`
## coordinates. A deal is grown from the seed alone: a Hamiltonian path
## through the grid is shuffled by backbite moves and cut into segments of
## three or more cells, and each segment's two ends become a pair. So every
## deal has at least one full solution. Grids run from 5x5 to 8x8.
##
## A path always starts at one of its pair's endpoints. Drawing a path over
## another colour's path cuts that path back to just before the crossing.
## The game is won when every pair is connected and every cell is covered.
##
## Every move is a pure transition. An illegal move (a bad colour or cell,
## a step that is not orthogonal, a path through another pair's endpoint, a
## repeated cell, a move that changes nothing, or any move after the game
## ends) leaves the board, history and counters unchanged and sets a free
## explanatory `NOTICE:` line in the view (the notice is transient: it is
## in neither records nor snapshots, so a rejected move's snapshot is
## byte-identical to the one before it).
##
## Arcade layer: a move budget (three moves per cell, tightening past
## level 4) makes losing reachable — spend it without solving and the
## game is lost (grade F). The live score is 10 per filled cell, 150 per
## joined pair and 500 for the win, minus 50 per hint and 25 per undo,
## floored at zero; a win grades S/A/B/C by score against the maximum.
## `hint` (the next step of the first unfinished colour, as a copyable
## `draw` command) and `undo` (drop the last recorded move and replay the
## rest; also after a win or loss, so it can rescue either) are each
## capped (5 per puzzle, 3 from level 6) and costed, and both counters
## survive `reset`, so hinting the solution and resetting cannot launder
## the penalty. `reset` restarts the same seed, size and level; `next`
## after a win deals the next seed one size larger (up to 8x8) at the
## next level — past 8x8 the budget and caps keep tightening instead —
## and after a loss deals the next seed at the same size and level.
## Direction words (`up`, `north`, `arrowup`, `↑`, `w`, and friends)
## extend the active path from its tip, and word aliases (`path`,
## `erase`, `back`, `continue`, `restart`, `?`, the bracketed button
## labels) are canonicalised to `draw`/`clear` before recording, so the
## history tape only ever holds canonical moves and snapshot replay stays
## valid. Commands are case-insensitive. The view carries `GOAL:`,
## `DANGER:` and grade lines and a state-aware `Buttons:` row listing
## only labels that work right now, typed exactly as shown.

Model : {
    difficulty : Str,
    seed : U64,
    size_pref : U64,
    size : U64,
    pairs : U64,
    ends : List(U64),
    routes : List(List(U64)),
    paths : List(List(U64)),
    active : U64,
    history : List(Str),
    won : Bool,
    lost : Bool,
    hints : U64,
    hint : Str,
    undos : U64,
    level : U64,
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
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

letters : List(U8)
letters = Str.to_utf8("ABCDEFGHIJKL")

max_pairs : U64
max_pairs = 12

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(seed, 0)

## Deal a grid of the requested size (0 = 5 to 8, picked by the seed).
deal : U64, U64 -> Model
deal = |seed, pref| {
    n = if pref >= 5 and pref <= 8 { pref } else { 5 + seed % 4 }
    start = Rng.step(U64.bitwise_xor(Rng.step(U64.bitwise_xor(seed, 11400714819323198485)), n))
    shuffled = List.fold(RocList.range(0, 12 * n * n), { path: snake(n), rng: start }, |acc, _| {
        next = Rng.step(acc.rng)
        { path: backbite(n, acc.path, next), rng: next }
    })
    routes = cut(n, shuffled.path, Rng.step(shuffled.rng))
    ends = List.fold(List.map_with_index(routes, |r, i| { r, color: i + 1 }), List.repeat(0, n * n), |grid, e| {
        a = RocList.replace_at(grid, List.first(e.r) ?? 0, e.color)
        RocList.replace_at(a, List.last(e.r) ?? 0, e.color)
    })
    {
        difficulty: "normal",
        seed,
        size_pref: pref,
        size: n,
        pairs: List.len(routes),
        ends,
        routes,
        paths: List.repeat([], List.len(routes)),
        active: 0,
        history: [],
        won: Bool.False,
        lost: Bool.False,
        hints: 0,
        hint: "",
        undos: 0,
        level: 1,
        notice: "",
    }
}

## The boustrophedon path: left to right on even rows, right to left on odd.
snake : U64 -> List(U64)
snake = |n| List.fold(RocList.range(0, n), [], |acc, r| List.concat(acc, List.map(RocList.range(0, n), |c| if r % 2 == 0 { r * n + c } else { r * n + n - 1 - c })))

## One backbite move: join an end of the path to one of its other
## neighbours and reverse the loop that makes, so the path stays
## Hamiltonian.
backbite : U64, List(U64), U64 -> List(U64)
backbite = |n, path, rnd| {
    p = if rnd % 2 == 1 { reverse(path) } else { path }
    head = List.first(p) ?? 0
    second = List.get(p, 1) ?? 0
    options = List.keep_if(neighbors(n, head), |x| x != second)
    count = List.len(options)
    if count == 0 {
        path
    } else {
        x = List.get(options, (rnd / 2) % count) ?? 0
        j = index_in(p, x)
        List.concat(reverse(List.take_first(p, j)), List.drop_first(p, j))
    }
}

## Cut the path into segments of three or more cells, at most twelve.
cut : U64, List(U64), U64 -> List(List(U64))
cut = |n, path, seed| {
    done = List.fold(RocList.range(0, n * n), { rest: path, segs: [], rng: seed }, |acc, _| {
        left = List.len(acc.rest)
        if left == 0 {
            acc
        } else {
            next = Rng.step(acc.rng)
            want = 3 + next % (2 * n - 3)
            take = if left < 6 or List.len(acc.segs) + 1 >= max_pairs { left } else if left < want + 3 { left - 3 } else { want }
            { rest: List.drop_first(acc.rest, take), segs: List.append(acc.segs, List.take_first(acc.rest, take)), rng: next }
        }
    })
    done.segs
}

## ---- grid helpers ----------------------------------------------------------

neighbors : U64, U64 -> List(U64)
neighbors = |n, i| {
    r = i / n
    c = i % n
    up = if r > 0 { [i - n] } else { [] }
    down = if r + 1 < n { [i + n] } else { [] }
    left = if c > 0 { [i - 1] } else { [] }
    right = if c + 1 < n { [i + 1] } else { [] }
    List.concat(List.concat(up, down), List.concat(left, right))
}

adjacent : U64, U64, U64 -> Bool
adjacent = |n, a, b| List.contains(neighbors(n, a), b)

value_at : List(U64), U64 -> U64
value_at = |grid, i| List.get(grid, i) ?? 0

path_of : Model, U64 -> List(U64)
path_of = |model, color| if color == 0 { [] } else { List.get(model.paths, color - 1) ?? [] }

## The two endpoints of a colour.
ends_of : Model, U64 -> List(U64)
ends_of = |model, color| List.keep_if(RocList.range(0, model.size * model.size), |i| value_at(model.ends, i) == color)

## The colour whose path covers each cell, 0 for none.
owners : Model -> List(U64)
owners = |model| List.fold(RocList.range(1, model.pairs + 1), List.repeat(0, model.size * model.size), |grid, color| List.fold(path_of(model, color), grid, |g, i| RocList.replace_at(g, i, color)))

## A path joins its pair when it runs from one endpoint to the other.
connected : Model, U64 -> Bool
connected = |model, color| {
    path = path_of(model, color)
    first = List.first(path) ?? 0
    last = List.last(path) ?? 0
    List.len(path) >= 2 and value_at(model.ends, first) == color and value_at(model.ends, last) == color and first != last
}

connected_count : Model -> U64
connected_count = |model| List.len(List.keep_if(RocList.range(1, model.pairs + 1), |c| connected(model, c)))

filled : Model -> U64
filled = |model| List.len(List.keep_if(owners(model), |v| v > 0))

solved : Model -> Bool
solved = |model| connected_count(model) == model.pairs and filled(model) == model.size * model.size

## The live score: 10 per filled cell, 150 per joined pair and 500 for
## the win, minus 50 per hint and 25 per undo taken, floored at zero.
score : Model -> U64
score = |model| {
    earned = connected_count(model) * 150 + filled(model) * 10 + (if model.won { 500 } else { 0 })
    penalty = model.hints * 50 + model.undos * 25
    if earned > penalty { earned - penalty } else { 0 }
}

## The best score this puzzle can pay: every cell filled, every pair
## joined, the win bonus, and no hints or undos spent.
max_score : Model -> U64
max_score = |model| model.size * model.size * 10 + model.pairs * 150 + 500

## The move budget: three recorded moves per cell (a pointer solve taps
## each cell once, a typed solve draws each path once, so both fit with
## room to redraw), tightening by one row of moves per level past 4 —
## that is the escalation once the grid caps at 8x8 — but never below
## one move per cell plus one per pair. Spending the budget without
## solving loses the game.
budget_for : U64, U64, U64 -> U64
budget_for = |n, pairs, level| {
    base = 3 * n * n
    tighten = if level > 4 { (level - 4) * n } else { 0 }
    floor = n * n + pairs
    if base > tighten {
        if base - tighten > floor { base - tighten } else { floor }
    } else {
        floor
    }
}

move_budget : Model -> U64
move_budget = |model| budget_for(model.size, model.pairs, model.level)

moves_left : Model -> U64
moves_left = |model| if List.len(model.history) >= move_budget(model) { 0 } else { move_budget(model) - List.len(model.history) }

## Hints and undos are capped per puzzle, tighter from level 6. The
## counters survive `reset` (see `cleared_board`), so the caps bind the
## puzzle, not the attempt.
hint_cap : Model -> U64
hint_cap = |model| if model.level >= 6 { 3 } else { 5 }

undo_cap : Model -> U64
undo_cap = |model| if model.level >= 6 { 3 } else { 5 }

## The grade: F for a loss, S/A/B/C for a win by score against the
## maximum, and a dash while the game is still live.
grade : Model -> Str
grade = |model| {
    pct = score(model) * 100 / max_score(model)
    if model.lost {
        "F"
    } else if !(model.won) {
        "-"
    } else if pct >= 95 {
        "S"
    } else if pct >= 85 {
        "A"
    } else if pct >= 70 {
        "B"
    } else {
        "C"
    }
}

is_prefix : List(U64), List(U64) -> Bool
is_prefix = |path, route| List.len(path) <= List.len(route) and List.all(RocList.range(0, List.len(path)), |k| List.get(path, k) == List.get(route, k))

## The next step of the first colour that does not yet match the route
## the deal was cut from, as a canonical `draw` command the player can
## copy. A path already following its route (either way round) grows by
## one cell; a path that has wandered off restarts from its endpoint.
## Empty when every colour matches its route (the game is won).
hint_text : Model -> Str
hint_text = |model| {
    candidates = List.keep_if(RocList.range(1, model.pairs + 1), |c| {
        path = path_of(model, c)
        route = List.get(model.routes, c - 1) ?? []
        !(List.is_empty(route)) and path != route and path != reverse(route)
    })
    color = List.first(candidates) ?? 0
    if color == 0 {
        ""
    } else {
        path = path_of(model, color)
        route = List.get(model.routes, color - 1) ?? []
        back = reverse(route)
        if is_prefix(path, route) {
            draw_move(model.size, color, List.append(path, List.get(route, List.len(path)) ?? 0))
        } else if is_prefix(path, back) {
            draw_move(model.size, color, List.append(path, List.get(back, List.len(path)) ?? 0))
        } else {
            draw_move(model.size, color, List.take_first(route, 2))
        }
    }
}

## Take a hint: charge 50 points (through the hint count) and show it
## until the next recorded move. Asking again while the same hint is
## showing, past the cap, or after the game ends changes nothing (the
## caller explains why). The cap is what stops hints alone from playing
## the whole game: at most five steps of the hidden routes are ever
## revealed per puzzle, and resetting does not refill them.
apply_hint : Model -> Model
apply_hint = |model| {
    text = hint_text(model)
    if model.won or model.lost or text == "" or model.hint == text or model.hints >= hint_cap(model) {
        model
    } else {
        { ..model, hint: text, hints: model.hints + 1 }
    }
}

## The same board with no paths drawn, keeping the seed, size choice,
## level and the hint and undo counters already spent: resetting (or
## undoing) never launders a penalty or refills a cap.
cleared_board : Model -> Model
cleared_board = |model| { ..model, paths: List.repeat([], model.pairs), active: 0, history: [], won: Bool.False, lost: Bool.False, hint: "", notice: "" }

## Undo drops the last recorded move and replays the rest of the tape,
## so it works after a win, and can rescue a loss by freeing budget.
## It is capped and charges 25 points through the undo count; hints
## already paid for stay paid.
undo_move : Model -> Model
undo_move = |model| if List.is_empty(model.history) or model.undos >= undo_cap(model) {
    model
} else {
    replayed = List.fold(List.drop_last(model.history, 1), cleared_board(model), |m, move| apply_move(m, move))
    { ..replayed, undos: model.undos + 1, hint: "", notice: "" }
}

## Reset restarts the same puzzle — same seed, size and level — with the
## paths and history cleared but the spent hint/undo counters kept.
reset_board : Model -> Model
reset_board = |model| cleared_board(model)

next_seed : Model -> U64
next_seed = |model| if model.seed >= 999999 { 0 } else { model.seed + 1 }

## Next after a win: the next seed on a grid one size larger (up to 8x8)
## at the next level, where the tightening budget and caps carry the
## escalation once the size caps. Next after a loss: the next seed at
## the same size and level, a fresh puzzle without the promotion.
next_level : Model -> Model
next_level = |model| if model.won {
    size = if model.size < 8 { model.size + 1 } else { 8 }
    level = if model.level >= 1000 { 1000 } else { model.level + 1 }
    { ..deal(next_seed(model), size), level }
} else if model.lost {
    { ..deal(next_seed(model), model.size), level: model.level }
} else {
    model
}

## ---- moves -------------------------------------------------------------------

## One command from any surface: the text box and the Quake-style
## terminal take exactly the same commands, and the bracketed `Buttons:`
## labels work typed exactly as shown (case-insensitively, like every
## command). A command that changes the game clears any notice; one
## that changes nothing is a rejection and sets a free explanatory
## `NOTICE:` instead of failing silently. `help` only sets the notice.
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
id_raw_update = |model, _player, raw| {
    text = Str.join_with(Str.split_on(raw, "\t"), " ")
    args = List.keep_if(Str.split_on(Str.trim(text), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if (command == "help" or command == "[help]") and List.len(args) == 1 {
        { ..model, notice: "NOTICE: ${help_text}" }
    } else {
        next = dispatch(model, text, args, command)
        if next == model {
            { ..model, notice: rejection(model, text, args, command) }
        } else {
            { ..next, notice: "" }
        }
    }
}

dispatch : Model, Str, List(Str), Str -> Model
dispatch = |model, raw, args, command| {
    if (command == "reset" or command == "restart" or command == "[reset]") and List.len(args) == 1 {
        if List.is_empty(model.history) and model.hint == "" { model } else { reset_board(model) }
    } else if (command == "hint" or command == "?" or command == "[hint]") and List.len(args) == 1 {
        apply_hint(model)
    } else if (command == "undo" or command == "back" or command == "[undo]") and List.len(args) == 1 {
        undo_move(model)
    } else if (command == "next" or command == "continue" or command == "[next]") and List.len(args) == 1 {
        next_level(model)
    } else if command == "new" and (List.len(args) == 2 or List.len(args) == 3) {
        new_game(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "0")
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        apply_move(model, canonical_move(model, List.map(args, RocText.lowercase)))
    }
}

## A genuinely new seed or size deals a fresh puzzle at level 1. Asking
## for the puzzle already on the board is a reset instead — same seed,
## size, level and spent hint/undo counters — so `new` cannot launder
## penalties the way a counter-wiping reset once did.
new_game : Model, Str, Str -> Model
new_game = |model, seed_text, size_text| match U64.from_str(seed_text) {
    Ok(seed) => match U64.from_str(size_text) {
        Ok(pref) => if pref == 0 or (pref >= 5 and pref <= 8) {
            if seed == model.seed and (pref == 0 or pref == model.size) { reset_board(model) } else { deal(seed, pref) }
        } else {
            model
        }
        Err(_) => model
    }
    Err(_) => model
}

help_text : Str
help_text = "controls - draw <letter> <row,col> ... (aliases path/route/line), clear <letter> (erase/remove), up/down/left/right extend the active path (also north/south/east/west, arrows, w/a/s/d), [Hint] -50 capped, [Undo] -25 capped, [Reset] same puzzle keeping spent hints/undos, [Next] after a win or loss, new <seed> [5|6|7|8], [Help]. Solve before the move budget runs out."

## Why a command changed nothing, as a free `NOTICE:` line. Empty only
## for a pointer press that is not a click yet — half of a tap, not a
## rejection. Every other dead control, bad argument and illegal move
## names the problem and the fix.
rejection : Model, Str, List(Str), Str -> Str
rejection = |model, raw, args, command| {
    ended = if model.won { "the game is already won - [Next] for a harder grid, [Undo] to take the win back, or [Reset] to replay it" } else { "the move budget is spent and the game is lost - [Undo] to free budget, [Reset] to retry this puzzle, or [Next] for a fresh seed" }
    if command == "" {
        "NOTICE: empty command - ${help_text}"
    } else if Str.contains(raw, "{") {
        pointer_rejection(model, raw)
    } else if command == "help" or command == "[help]" {
        "NOTICE: help takes no arguments - type [Help] exactly"
    } else if command == "hint" or command == "?" or command == "[hint]" {
        if List.len(args) != 1 {
            "NOTICE: hint takes no arguments - type [Hint] exactly"
        } else if model.won or model.lost {
            "NOTICE: no hint - ${ended}"
        } else if model.hint != "" {
            "NOTICE: that hint is already showing and already paid for - play it or draw something else"
        } else if model.hints >= hint_cap(model) {
            "NOTICE: hint cap reached (${model.hints.to_str()}/${hint_cap(model).to_str()} spent, and reset does not refill them) - solve the rest unaided"
        } else {
            "NOTICE: no hint available on this board"
        }
    } else if command == "undo" or command == "back" or command == "[undo]" {
        if List.len(args) != 1 {
            "NOTICE: undo takes no arguments - type [Undo] exactly"
        } else if List.is_empty(model.history) {
            "NOTICE: nothing to undo - no moves recorded yet"
        } else if model.undos >= undo_cap(model) {
            "NOTICE: undo cap reached (${model.undos.to_str()}/${undo_cap(model).to_str()} spent, and reset does not refill them)"
        } else {
            "NOTICE: that undo changes nothing"
        }
    } else if command == "next" or command == "continue" or command == "[next]" {
        if List.len(args) != 1 {
            "NOTICE: next takes no arguments - type [Next] exactly"
        } else {
            "NOTICE: next unlocks when the game ends - solve it for a bigger grid, or spend the ${move_budget(model).to_str()}-move budget and lose"
        }
    } else if command == "reset" or command == "restart" or command == "[reset]" {
        if List.len(args) != 1 {
            "NOTICE: reset takes no arguments - type [Reset] exactly"
        } else {
            "NOTICE: the board is already fresh - spent hints (${model.hints.to_str()}) and undos (${model.undos.to_str()}) stay spent across a reset"
        }
    } else if command == "new" {
        if List.len(args) != 2 and List.len(args) != 3 {
            "NOTICE: usage is new <seed> [5|6|7|8] - for example new 7 8"
        } else {
            match U64.from_str(List.get(args, 1) ?? "") {
                Err(_) => "NOTICE: '${List.get(args, 1) ?? ""}' is not a seed - usage is new <seed> [5|6|7|8]"
                Ok(seed) => match U64.from_str(List.get(args, 2) ?? "0") {
                    Err(_) => "NOTICE: size must be 5, 6, 7 or 8 (or omitted) - usage is new <seed> [5|6|7|8]"
                    Ok(pref) => if pref != 0 and (pref < 5 or pref > 8) {
                        "NOTICE: size must be 5, 6, 7 or 8 (or omitted) - usage is new <seed> [5|6|7|8]"
                    } else if seed == model.seed {
                        "NOTICE: seed ${seed.to_str()} at this size is already the current puzzle, and the board is fresh - spent hints (${model.hints.to_str()}) and undos (${model.undos.to_str()}) stay spent"
                    } else {
                        "NOTICE: that new game changes nothing - usage is new <seed> [5|6|7|8]"
                    }
                }
            }
        }
    } else if command == "draw" or command == "path" or command == "route" or command == "line" {
        if List.len(args) < 3 {
            "NOTICE: usage is draw <letter> <row,col> ... - for example draw a 1,1 1,2, starting at one of the letter's endpoints"
        } else if model.won or model.lost {
            "NOTICE: no move spent - ${ended}"
        } else {
            draw_problem(model, canonical_move(model, List.map(args, RocText.lowercase)))
        }
    } else if command == "clear" or command == "erase" or command == "remove" {
        color = color_arg(List.get(args, 1) ?? "", model.pairs)
        if List.len(args) != 2 {
            "NOTICE: usage is clear <letter> - for example clear a"
        } else if model.won or model.lost {
            "NOTICE: no move spent - ${ended}"
        } else if color == 0 {
            "NOTICE: no pair '${List.get(args, 1) ?? ""}' - pairs run A to ${letter(model.pairs)}"
        } else {
            "NOTICE: ${letter(color)} has no path to clear"
        }
    } else if direction(command) != "" {
        if List.len(args) != 1 {
            "NOTICE: a direction takes no arguments - type ${command} alone, or extend ${command}"
        } else if model.won or model.lost {
            "NOTICE: no move spent - ${ended}"
        } else if model.active == 0 or List.is_empty(path_of(model, model.active)) {
            "NOTICE: no active path to extend - draw <letter> <row,col> from an endpoint first"
        } else if extend_move(model, direction(command)) == "" {
            "NOTICE: that step leaves the ${model.size.to_str()}x${model.size.to_str()} grid - no move spent"
        } else {
            draw_problem(model, extend_move(model, direction(command)))
        }
    } else if command == "extend" or command == "step" or command == "go" or command == "move" {
        dir = direction(List.get(args, 1) ?? "")
        if List.len(args) != 2 or dir == "" {
            "NOTICE: usage is extend <up|down|left|right> - for example extend right"
        } else if model.won or model.lost {
            "NOTICE: no move spent - ${ended}"
        } else if model.active == 0 or List.is_empty(path_of(model, model.active)) {
            "NOTICE: no active path to extend - draw <letter> <row,col> from an endpoint first"
        } else if extend_move(model, dir) == "" {
            "NOTICE: that step leaves the ${model.size.to_str()}x${model.size.to_str()} grid - no move spent"
        } else {
            draw_problem(model, extend_move(model, dir))
        }
    } else {
        "NOTICE: unknown command '${command}' - ${help_text}"
    }
}

## Why a canonical `draw` was refused, naming the first problem found.
draw_problem : Model, Str -> Str
draw_problem = |model, move| {
    n = model.size
    args = Str.split_on(move, " ")
    color = color_arg(List.get(args, 1) ?? "", model.pairs)
    texts = List.drop_first(args, 2)
    cells = List.map(texts, |text| cell_arg(text, n))
    bad_cell = List.first(List.keep_if(texts, |text| cell_arg(text, n) >= n * n)) ?? ""
    ends = ends_of(model, color)
    if color == 0 {
        "NOTICE: no pair '${List.get(args, 1) ?? ""}' - pairs run A to ${letter(model.pairs)}"
    } else if List.len(texts) > n * n {
        "NOTICE: a path cannot cover more than the ${n.to_str()}x${n.to_str()} grid's ${(n * n).to_str()} cells"
    } else if bad_cell != "" {
        "NOTICE: '${bad_cell}' is not a row,col inside 1..${n.to_str()} - for example draw ${color_name(color)} 1,1 1,2"
    } else if value_at(model.ends, List.first(cells) ?? 0) != color {
        "NOTICE: a ${letter(color)} path must start at one of its endpoints, ${spot(n, List.first(ends) ?? 0)} or ${spot(n, List.last(ends) ?? 0)}"
    } else if !(List.all(RocList.range(0, List.len(cells)), |k| index_in(cells, List.get(cells, k) ?? 0) == k)) {
        "NOTICE: that path repeats a cell - paths never revisit a cell"
    } else if !(List.all(cells, |i| value_at(model.ends, i) == 0 or value_at(model.ends, i) == color)) {
        "NOTICE: that path enters another pair's endpoint - route around it"
    } else if List.any(RocList.range(1, List.len(cells)), |k| value_at(model.ends, List.get(cells, k) ?? 0) == color and k + 1 < List.len(cells)) {
        "NOTICE: that path runs past ${letter(color)}'s far endpoint - stop on it"
    } else if !(List.all(RocList.range(1, List.len(cells)), |k| adjacent(n, List.get(cells, k - 1) ?? 0, List.get(cells, k) ?? 0))) {
        "NOTICE: steps must be orthogonal neighbours - no diagonals or jumps"
    } else {
        "NOTICE: that is already ${letter(color)}'s path - no move spent; draw a different route or clear ${color_name(color)}"
    }
}

pointer_rejection : Model, Str -> Str
pointer_rejection = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        press = Pointer.read(event)
        if !(press.release) or !(press.is_click) {
            ""
        } else if press.button != "primary" and press.button != "secondary" {
            "NOTICE: only primary and secondary taps count - primary draws, secondary clears the path under it"
        } else if press.x >= model.size or press.y >= model.size {
            "NOTICE: that tap is outside the ${model.size.to_str()}x${model.size.to_str()} grid - no move spent"
        } else if model.won {
            "NOTICE: the game is already won - [Next] for a harder grid, [Undo] to take the win back, or [Reset] to replay it"
        } else if model.lost {
            "NOTICE: the move budget is spent and the game is lost - [Undo] to free budget, [Reset] to retry this puzzle, or [Next] for a fresh seed"
        } else {
            "NOTICE: that tap changes nothing - tap an endpoint to start its path, a cell beside the tip to extend, a path cell to cut back, or secondary-tap a path to clear it"
        }
    }
    Err(_) => "NOTICE: that pointer event could not be read - tap a cell, or type draw <letter> <row,col> ..."
}

## Canonicalise a text command before it is recorded: word aliases
## (`path`/`route`/`line` for `draw`, `erase`/`remove` for `clear`) and
## direction words, which extend the active path from its tip, all become
## the canonical `draw`/`clear` form, so the history tape (and snapshot
## replay) only ever holds canonical moves.
canonical_move : Model, List(Str) -> Str
canonical_move = |model, args| {
    head = List.get(args, 0) ?? ""
    rest = List.drop_first(args, 1)
    color = color_arg(List.get(args, 1) ?? "", model.pairs)
    named = if color > 0 { List.concat([color_name(color)], List.drop_first(rest, 1)) } else { rest }
    if (head == "draw" or head == "path" or head == "route" or head == "line") and !(List.is_empty(rest)) {
        "draw ${Str.join_with(named, " ")}"
    } else if (head == "clear" or head == "erase" or head == "remove") and List.len(args) == 2 {
        "clear ${List.get(named, 0) ?? ""}"
    } else if List.len(args) == 1 and direction(head) != "" {
        extend_move(model, direction(head))
    } else if List.len(args) == 2 and (head == "extend" or head == "step" or head == "go" or head == "move") and direction(List.get(args, 1) ?? "") != "" {
        extend_move(model, direction(List.get(args, 1) ?? ""))
    } else {
        Str.join_with(args, " ")
    }
}

## A direction word, compass word, arrow-key name, arrow glyph or WASD
## key as its canonical direction, or empty when it is none of those.
direction : Str -> Str
direction = |word| if word == "up" or word == "north" or word == "arrowup" or word == "↑" or word == "w" or word == "n" {
    "up"
} else if word == "down" or word == "south" or word == "arrowdown" or word == "↓" or word == "s" {
    "down"
} else if word == "left" or word == "west" or word == "arrowleft" or word == "←" or word == "a" {
    "left"
} else if word == "right" or word == "east" or word == "arrowright" or word == "→" or word == "d" or word == "e" {
    "right"
} else {
    ""
}

## The canonical `draw` that extends the active path one step in `dir`
## from its tip, cutting it back instead when the step lands on the path
## itself (as a pointer tap on a path cell does). Empty when there is no
## active path or the step leaves the grid; legality of the step itself
## (another pair's endpoint, running past the far endpoint) is left to
## `legal_path`.
extend_move : Model, Str -> Str
extend_move = |model, dir| {
    n = model.size
    path = path_of(model, model.active)
    tip = List.last(path) ?? (n * n)
    r = tip / n
    c = tip % n
    target = if dir == "up" and r > 0 { tip - n } else if dir == "down" and r + 1 < n { tip + n } else if dir == "left" and c > 0 { tip - 1 } else if dir == "right" and c + 1 < n { tip + 1 } else { n * n }
    if model.active == 0 or List.is_empty(path) or target >= n * n {
        ""
    } else if List.contains(path, target) {
        draw_move(n, model.active, List.take_first(path, index_in(path, target) + 1))
    } else {
        draw_move(n, model.active, List.append(path, target))
    }
}

## Apply one canonical move and record it, or return the model unchanged.
## Recording the move that spends the budget without solving loses the
## game; a solving move on the last budget step still wins.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if model.won or model.lost {
        model
    } else {
        match next_state(model, move) {
            Ok(next) => {
                if next.paths == model.paths {
                    model
                } else {
                    recorded = { ..next, history: List.append(model.history, move), hint: "" }
                    won = solved(recorded)
                    { ..recorded, won, lost: !(won) and List.len(recorded.history) >= move_budget(recorded) }
                }
            }
            Err(_) => model
        }
    }
}

## `draw <colour> <row,col> ...` replaces a colour's path; `clear <colour>`
## removes it.
next_state : Model, Str -> Try(Model, [Illegal])
next_state = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    color = color_arg(List.get(args, 1) ?? "", model.pairs)
    if color == 0 {
        Err(Illegal)
    } else if command == "clear" and List.len(args) == 2 {
        Ok({ ..model, paths: set_path(model.paths, color, []), active: 0 })
    } else if command == "draw" and List.len(args) >= 3 and List.len(args) <= model.size * model.size + 2 {
        cells = List.map(List.drop_first(args, 2), |text| cell_arg(text, model.size))
        if legal_path(model, color, cells) {
            others = List.map_with_index(model.paths, |path, k| if k + 1 == color { cells } else { cut_at(path, cells) })
            Ok({ ..model, paths: others, active: color })
        } else {
            Err(Illegal)
        }
    } else {
        Err(Illegal)
    }
}

## A legal path starts at one of its colour's endpoints, steps orthogonally,
## never repeats a cell, never enters another pair's endpoint, and stops on
## reaching its own other endpoint.
legal_path : Model, U64, List(U64) -> Bool
legal_path = |model, color, cells| {
    n = model.size
    count = List.len(cells)
    first = List.first(cells) ?? 0
    in_grid = List.all(cells, |i| i < n * n)
    steps = List.all(RocList.range(1, count), |k| adjacent(n, List.get(cells, k - 1) ?? 0, List.get(cells, k) ?? 0))
    unique = List.all(RocList.range(0, count), |k| index_in(cells, List.get(cells, k) ?? 0) == k)
    own_ends = List.all(cells, |i| value_at(model.ends, i) == 0 or value_at(model.ends, i) == color)
    stops = List.all(RocList.range(1, count), |k| {
        i = List.get(cells, k) ?? 0
        value_at(model.ends, i) != color or k + 1 == count
    })
    count >= 1 and in_grid and value_at(model.ends, first) == color and steps and unique and own_ends and stops
}

## The path cut back to just before its first cell in `cells`.
cut_at : List(U64), List(U64) -> List(U64)
cut_at = |path, cells| {
    hit = List.fold(RocList.range(0, List.len(path)), List.len(path), |found, k| if found == List.len(path) and List.contains(cells, List.get(path, k) ?? 0) { k } else { found })
    List.take_first(path, hit)
}

set_path : List(List(U64)), U64, List(U64) -> List(List(U64))
set_path = |paths, color, cells| List.map_with_index(paths, |path, k| if k + 1 == color { cells } else { path })

## A colour letter (or its number, 1 to 9) as its number 1 to `pairs`,
## or 0 when invalid. Canonical moves always record the letter.
color_arg : Str, U64 -> U64
color_arg = |text, pairs| {
    bytes = Str.to_utf8(upper(text))
    if List.len(bytes) != 1 {
        0
    } else {
        b = List.first(bytes) ?? 0
        k = List.fold(RocList.range(0, List.len(letters)), max_pairs, |found, j| if found == max_pairs and List.get(letters, j) == Ok(b) { j } else { found })
        if k < pairs {
            k + 1
        } else if b >= 49 and b <= 57 and (b - 48).to_u64() <= pairs {
            (b - 48).to_u64()
        } else {
            0
        }
    }
}

## A 1-based `row,col` as a cell index, or `n * n` when invalid.
cell_arg : Str, U64 -> U64
cell_arg = |text, n| {
    parts = Str.split_on(text, ",")
    r = coord(List.get(parts, 0) ?? "", n)
    c = coord(List.get(parts, 1) ?? "", n)
    if List.len(parts) != 2 or r >= n or c >= n { n * n } else { r * n + c }
}

coord : Str, U64 -> U64
coord = |text, n| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= n { v - 1 } else { n }
    Err(_) => n
}

spot : U64, U64 -> Str
spot = |n, i| "${(i / n + 1).to_str()},${(i % n + 1).to_str()}"

draw_move : U64, U64, List(U64) -> Str
draw_move = |n, color, cells| "draw ${color_name(color)} ${Str.join_with(List.map(cells, |i| spot(n, i)), " ")}"

color_name : U64 -> Str
color_name = |color| RocText.lowercase(letter(color))

letter : U64 -> Str
letter = |color| match Str.from_utf8([if color == 0 { 63 } else { List.get(letters, color - 1) ?? 63 }]) {
    Ok(t) => t
    Err(_) => "?"
}

## A primary click on an endpoint starts that colour's path there. With a
## colour active, a primary click on a cell next to the tip of its path
## extends it, and one on a cell of the path cuts it back to that cell. A
## secondary click clears the path that covers the cell. x is the column
## and y the row, both 0-based.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        press = Pointer.read(event)
        button = press.button
        valid = press.release and press.is_click and (button == "primary" or button == "secondary")
        x = press.x
        y = press.y
        n = model.size
        if !valid or x >= n or y >= n {
            model
        } else {
            i = y * n + x
            end_color = value_at(model.ends, i)
            path = path_of(model, model.active)
            tip = List.last(path) ?? (n * n)
            if button == "secondary" {
                owner = value_at(owners(model), i)
                if owner == 0 { model } else { apply_move(model, "clear ${color_name(owner)}") }
            } else if end_color > 0 and model.active == end_color and !(List.contains(path, i)) and adjacent(n, tip, i) {
                apply_move(model, draw_move(n, end_color, List.append(path, i)))
            } else if end_color > 0 {
                apply_move(model, draw_move(n, end_color, [i]))
            } else if model.active > 0 and List.contains(path, i) {
                apply_move(model, draw_move(n, model.active, List.take_first(path, index_in(path, i) + 1)))
            } else if model.active > 0 and !(List.is_empty(path)) {
                apply_move(model, draw_move(n, model.active, List.append(path, i)))
            } else {
                model
            }
        }
    }
    Err(_) => model
}

## ---- views -------------------------------------------------------------------

## Endpoints show as capital letters, path cells as small letters, empty
## cells as dots.
cell_char : Model, List(U64), U64 -> Str
cell_char = |model, own, i| {
    e = value_at(model.ends, i)
    o = value_at(own, i)
    if e > 0 { letter(e) } else if o > 0 { color_name(o) } else { "." }
}

grid_rows : Model -> List(Str)
grid_rows = |model| {
    n = model.size
    own = owners(model)
    List.map(RocList.range(0, n), |r| Str.join_with(List.map(RocList.range(0, n), |c| cell_char(model, own, r * n + c)), ""))
}

## The state-aware button row: only labels that work right now, each
## working typed exactly as shown. `[Next]` appears only once the game
## has ended, `[Undo]` only with a move to take back and undo budget
## left, `[Hint]` only while a hint can still be bought, `[Reset]`
## only once there is something to clear; `[Help]` always works.
buttons : Model -> Str
buttons = |model| {
    hint_label = if !(model.won) and !(model.lost) and model.hint == "" and model.hints < hint_cap(model) and hint_text(model) != "" { ["[Hint]"] } else { [] }
    undo_label = if !(List.is_empty(model.history)) and model.undos < undo_cap(model) { ["[Undo]"] } else { [] }
    reset_label = if !(List.is_empty(model.history)) or model.hint != "" { ["[Reset]"] } else { [] }
    labels = if model.won {
        List.concat(["[Next]"], List.concat(undo_label, List.concat(reset_label, ["[Help]"])))
    } else if model.lost {
        List.concat(undo_label, List.concat(reset_label, ["[Next]", "[Help]"]))
    } else {
        List.concat(hint_label, List.concat(undo_label, List.concat(reset_label, ["[Help]"])))
    }
    "Buttons: ${Str.join_with(labels, " ")}"
}

view : Model -> Str
view = |model| {
    n = model.size
    own = owners(model)
    numbers = "    ${Str.join_with(List.map(RocList.range(0, n), |c| RocText.pad_left((c + 1).to_str(), 2)), "")}"
    row_line = |r| "${RocText.pad_left((r + 1).to_str(), 2)}  ${Str.join_with(List.map(RocList.range(0, n), |c| " ${cell_char(model, own, r * n + c)}"), "")}"
    title = "PAIR PATHS ${n.to_str()}x${n.to_str()} seed=${model.seed.to_str()} pairs=${model.pairs.to_str()} level=${model.level.to_str()}"
    active = if model.active > 0 { " - drawing ${letter(model.active)}" } else { "" }
    goal = "GOAL: join all ${model.pairs.to_str()} pairs and fill all ${(n * n).to_str()} cells before the move budget runs out"
    danger = "DANGER: lose at ${move_budget(model).to_str()} moves (${moves_left(model).to_str()} left) - hints ${model.hints.to_str()}/${hint_cap(model).to_str()} at -50, undos ${model.undos.to_str()}/${undo_cap(model).to_str()} at -25, and reset keeps both spent"
    status = if model.won {
        "SOLVED: every pair joined and every cell filled - score ${score(model).to_str()} - moves ${List.len(model.history).to_str()} - hints ${model.hints.to_str()} - undos ${model.undos.to_str()} - [Next] for a harder grid"
    } else if model.lost {
        "LOST: the ${move_budget(model).to_str()}-move budget is spent with ${connected_count(model).to_str()}/${model.pairs.to_str()} pairs joined - score ${score(model).to_str()} - [Undo] to free budget, [Reset] to retry, [Next] for a fresh seed"
    } else {
        "Score ${score(model).to_str()} - joined ${connected_count(model).to_str()}/${model.pairs.to_str()} - filled ${filled(model).to_str()}/${(n * n).to_str()} - moves ${List.len(model.history).to_str()}/${move_budget(model).to_str()} - hints ${model.hints.to_str()} - undos ${model.undos.to_str()}${active}"
    }
    grade_line = "Grade: ${grade(model)} - score ${score(model).to_str()}/${max_score(model).to_str()} (S/A/B/C on a win, F on a loss)"
    help = "draw <letter> <row,col> ..., clear <letter>, up/down/left/right extend, hint, undo, next (after a win or loss), reset, new <seed> [5|6|7|8], help"
    notice_line = if model.notice == "" { [] } else { [model.notice] }
    hint_line = if model.hint == "" { [] } else { ["Hint (-50): ${model.hint}"] }
    tail = List.concat([goal, danger, status, grade_line], List.concat(notice_line, List.concat(hint_line, [help, buttons(model)])))
    Str.join_with(List.concat(List.concat([title, numbers], List.map(RocList.range(0, n), row_line)), tail), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: endpoints, the player's own paths, progress,
## the live score, budget and grade. The routes the deal was cut from
## never appear, and neither does the current hint text (only how many
## hints were taken) or the transient notice.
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
        { key: "app_id", value: RocJson.String("pair-paths") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "size", value: RocJson.Number(model.size.to_str()) },
        { key: "pairs", value: RocJson.Number(model.pairs.to_str()) },
        { key: "grid", value: RocJson.from_strings(grid_rows(model)) },
        { key: "paths", value: RocJson.from_strings(List.map_with_index(model.paths, |path, k| "${color_name(k + 1)}:${Str.join_with(List.map(path, |i| " ${spot(model.size, i)}"), "")}")) },
        { key: "joined", value: RocJson.Number(connected_count(model).to_str()) },
        { key: "filled", value: RocJson.Number(filled(model).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "budget", value: RocJson.Number(move_budget(model).to_str()) },
        { key: "moves_left", value: RocJson.Number(moves_left(model).to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "max_score", value: RocJson.Number(max_score(model).to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "undos", value: RocJson.Number(model.undos.to_str()) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("pair-paths") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if model.won { "won" } else if model.lost { "lost" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("${model.size.to_str()}x${model.size.to_str()} level ${model.level.to_str()} in ${List.len(model.history).to_str()} moves, score ${score(model).to_str()}, grade ${grade(model)}, ${model.hints.to_str()} hints, ${model.undos.to_str()} undos") },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed and size choice fix the deal, and the
## history replays the moves. The grid is kept as a check on the replay.
## `hints`, `hint_shown` and `level` are optional additions: a legacy
## snapshot without them restores with no hints taken, no hint showing and
## level 1. `undos` and `lost` are newer optional additions, written only
## when non-default, so a snapshot of a game with no undos spent and no
## loss is byte-identical to the older format. The hint text itself is
## never stored; it is a deterministic function of the replayed state, so
## `hint_shown` alone rebuilds it. The transient notice is never stored.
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
id_raw_snapshot = |model| {
    extra = List.concat(
        if model.undos > 0 { [{ key: "undos", value: RocJson.Number(model.undos.to_str()) }] } else { [] },
        if model.lost { [{ key: "lost", value: RocJson.Bool(Bool.True) }] } else { [] },
    )
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "version", value: RocJson.Number("1") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "size_pref", value: RocJson.Number(model.size_pref.to_str()) },
            { key: "history", value: RocJson.from_strings(model.history) },
            { key: "grid", value: RocJson.from_strings(grid_rows(model)) },
            { key: "won", value: RocJson.Bool(model.won) },
            { key: "hints", value: RocJson.Number(model.hints.to_str()) },
            { key: "hint_shown", value: RocJson.Bool(model.hint != "") },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
        ], extra)),
        "{}",
    )
}

## Re-deal and replay; any move that does not apply, or a grid, won or
## lost field that disagrees with the replay, restores a fresh seed-zero
## game. The optional arcade fields are bounded (hints to 64 so a legacy
## snapshot from before the cap still restores, undos to the cap, level
## to 1000), the history may not exceed the move budget, and a shown
## hint must be the hint the replayed state would give. A forged counter
## can only hurt its owner: undos and hints subtract score, and `lost`
## must match the replayed budget exactly.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        pref = RocJson.get_number_u64_or(doc, "size_pref", 0)
        hints = RocJson.get_number_u64_or(doc, "hints", 0)
        shown = RocJson.get_bool_or(doc, "hint_shown", Bool.False)
        undos = RocJson.get_number_u64_or(doc, "undos", 0)
        lost = RocJson.get_bool_or(doc, "lost", Bool.False)
        level = RocJson.get_number_u64_or(doc, "level", 1)
        history = RocJson.get_strings_or(doc, "history", [])
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "size_pref") and (pref == 0 or (pref >= 5 and pref <= 8)) and hints <= 64 and undos <= 5 and level >= 1 and level <= 1000 and (!(shown) or hints >= 1)
        if !well_formed {
            init(0)
        } else {
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0), pref)
            if List.len(history) > budget_for(base.size, base.pairs, level) {
                init(0)
            } else {
                replayed = List.fold(history, { model: { ..base, level }, ok: Bool.True }, |acc, move| {
                    next = apply_move(acc.model, move)
                    canonical = move == canonical_move(acc.model, List.map(Str.split_on(move, " "), RocText.lowercase))
                    { model: next, ok: acc.ok and canonical and List.len(next.history) == List.len(acc.model.history) + 1 }
                })
                replayed_model = replayed.model
                m = { ..replayed_model, hints, undos, level, hint: if shown { hint_text(replayed_model) } else { "" } }
                consistent = replayed.ok and RocJson.get_strings_or(doc, "grid", []) == grid_rows(m) and RocJson.get_bool_or(doc, "won", Bool.False) == m.won and lost == m.lost and (!(shown) or (hint_text(replayed_model) != "" and !(replayed_model.won) and !(replayed_model.lost)))
                if consistent { m } else { init(0) }
            }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

reverse : List(U64) -> List(U64)
reverse = |list| List.fold(list, [], |acc, x| List.prepend(acc, x))

## The index of `x` in the list, or its length when absent.
index_in : List(U64), U64 -> U64
index_in = |list, x| List.fold(RocList.range(0, List.len(list)), List.len(list), |found, k| if found == List.len(list) and List.get(list, k) == Ok(x) { k } else { found })

upper : Str -> Str
upper = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 97 and b <= 122 { b - 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

## ---- deterministic test oracle -------------------------------------------------

## One `draw` per route the deal was cut from.
solving_moves : Model -> List(Str)
solving_moves = |model| List.map_with_index(model.routes, |route, k| draw_move(model.size, k + 1, route))

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## A hand-made 3x3 board: A joins the top corners, B joins the middle-left
## cell to the bottom-right corner.
##   A . A
##   B . .
##   . . B
tiny : Model
tiny = {
    ..deal(0, 5),
    size: 3,
    pairs: 2,
    ends: [1, 0, 1, 2, 0, 0, 0, 0, 2],
    routes: [[0, 1, 2], [3, 6, 7, 4, 5, 8]],
    paths: [[], []],
}

## Every deal, at every size: the routes cover the grid once, each has at
## least three cells, its ends are the pair's endpoints, and it steps
## orthogonally.
expect List.all([5, 6, 7, 8], |size| List.all(RocList.range(0, 4), |seed| {
    g = deal(seed, size)
    n = g.size
    all = List.fold(g.routes, [], |acc, r| List.concat(acc, r))
    n == size
    and g.pairs >= 2 and g.pairs <= max_pairs
    and List.len(all) == n * n
    and List.all(RocList.range(0, n * n), |i| List.contains(all, i))
    and List.all(List.map_with_index(g.routes, |r, k| { r, color: k + 1 }), |e| {
        List.len(e.r) >= 3
        and ends_of(g, e.color) == List.keep_if(RocList.range(0, n * n), |i| i == (List.first(e.r) ?? 0) or i == (List.last(e.r) ?? 0))
        and List.all(RocList.range(1, List.len(e.r)), |k| adjacent(n, List.get(e.r, k - 1) ?? 0, List.get(e.r, k) ?? 0))
    })
}))

## The backbite move keeps a path Hamiltonian.
expect {
    p = List.fold(RocList.range(0, 200), snake(5), |path, k| backbite(5, path, Rng.step(k + 1)))
    List.len(p) == 25 and List.all(RocList.range(0, 25), |i| List.contains(p, i)) and List.all(RocList.range(1, 25), |k| adjacent(5, List.get(p, k - 1) ?? 0, List.get(p, k) ?? 0))
}

## Deal determinism: same seed, same deal; size choice honored.
expect deal(11, 0) == deal(11, 0)
expect init(3) == deal(3, 0)
expect deal(4, 5).size == 5 and deal(4, 6).size == 6 and deal(4, 7).size == 7 and deal(4, 8).size == 8
expect List.all(RocList.range(0, 4), |s| deal(s, 0).size == 5 + s)
expect deal(1, 6).routes != deal(2, 6).routes

## Colour letters and cells.
expect color_arg("a", 2) == 1 and color_arg("B", 2) == 2 and color_arg("c", 2) == 0 and color_arg("ab", 2) == 0 and color_arg("2", 2) == 2 and color_arg("3", 2) == 0
expect cell_arg("1,1", 3) == 0 and cell_arg("3,2", 3) == 7 and cell_arg("4,1", 3) == 9 and cell_arg("1", 3) == 9 and cell_arg("1,2,3", 3) == 9

## Illegal moves spend nothing and record nothing: board, history and
## counters are unchanged, the snapshot is byte-identical, and a free
## explanatory NOTICE is set instead of failing silently. (A pointer
## press that is not a click yet is half a tap, not a rejection, and
## sets no notice.)
expect List.all(
    [
        "draw a 1,2",
        "draw a 1,1 2,2",
        "draw a 1,1 1,2 1,1",
        "draw a 1,1 2,1",
        "draw a 1,1 1,2 1,3 2,3",
        "draw c 1,1",
        "draw a 0,1",
        "draw a",
        "clear a",
        "clear z",
        "fly",
        "new x",
        "new 1 9",
        "reset",
        "",
        "hint please",
        "undo 2",
        "next now",
        "extend sideways",
        "right now",
    ],
    |bad| {
        refused = update(tiny, 0, bad)
        refused.paths == tiny.paths and List.is_empty(refused.history) and refused.hints == 0 and refused.undos == 0 and snapshot(refused) == snapshot(tiny) and Str.contains(refused.notice, "NOTICE:") and Str.contains(view(refused), refused.notice)
    },
)
expect update(tiny, 0, "{\"type\":\"pointer\"}").notice == ""

## Drawing, redrawing and the cut where paths cross.
expect {
    a = update(tiny, 0, "draw a 1,1 1,2 1,3")
    b = update(a, 0, "draw b 2,1 2,2 1,2")
    a.paths == [[0, 1, 2], []]
    and connected(a, 1)
    and a.active == 1
    and update(a, 0, "draw a 1,1 1,2 1,3").paths == a.paths
    and Str.contains(update(a, 0, "draw a 1,1 1,2 1,3").notice, "already A's path")
    and b.paths == [[0], [3, 4, 1]]
    and !(connected(b, 1))
    and update(a, 0, "draw a 1,3 1,2").paths == [[2, 1], []]
    and update(a, 0, "clear a").paths == [[], []]
}

## Win: both pairs joined and every cell filled; a full join that leaves a
## cell empty is not a win; no moves after the win.
expect {
    done = play(tiny, solving_moves(tiny))
    gap = play(tiny, ["draw a 1,1 1,2 1,3", "draw b 2,1 2,2 2,3 3,3"])
    done.won
    and connected_count(gap) == 2
    and !(gap.won)
    and update(done, 0, "clear a").paths == done.paths
    and Str.contains(update(done, 0, "clear a").notice, "already won")
    and Str.contains(view(done), "SOLVED")
}

## Pointer: tap an endpoint to start, tap next to the tip to extend, tap a
## path cell to cut back, tap the far endpoint to finish, and a secondary
## tap clears.
expect {
    a = update(tiny, 0, Pointer.click("primary", 0, 0))
    b = update(a, 0, Pointer.click("primary", 1, 0))
    c = update(b, 0, Pointer.click("primary", 2, 0))
    d = update(c, 0, Pointer.click("primary", 1, 0))
    e = update(d, 0, Pointer.click("secondary", 1, 0))
    f = update(b, 0, Pointer.click("primary", 1, 1))
    a.history == ["draw a 1,1"]
    and b.paths == [[0, 1], []]
    and c.paths == [[0, 1, 2], []]
    and connected(c, 1)
    and d.paths == [[0, 1], []]
    and e.paths == [[], []]
    and List.last(e.history) == Ok("clear a")
    and f.paths == [[0, 1, 4], []]
    and update(tiny, 0, Pointer.click("primary", 1, 1)).paths == tiny.paths
    and Str.contains(update(tiny, 0, Pointer.click("primary", 1, 1)).notice, "that tap changes nothing")
    and Str.contains(update(tiny, 0, Pointer.click("middle", 0, 0)).notice, "only primary and secondary")
    and Str.contains(update(tiny, 0, Pointer.click("primary", 3, 0)).notice, "outside the 3x3 grid")
}

## Every size is winnable by its routes, and one route short is not a win.
expect List.all([5, 6, 7, 8], |size| {
    g = deal(9, size)
    moves = solving_moves(g)
    play(g, moves).won and !(play(g, List.drop_last(moves, 1)).won)
})

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(13, 6)
    moves = List.concat(["draw a ${spot(6, List.first(List.get(g.routes, 0) ?? []) ?? 0)}", "clear a"], solving_moves(g))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s) and (List.last(steps) ?? g).won
}
expect {
    g = deal(21, 7)
    half = play(g, List.take_first(solving_moves(g), 2))
    rest = List.drop_first(solving_moves(g), 2)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2, 5), 0, List.first(solving_moves(deal(2, 5))) ?? "")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"won\":false"), "\"won\":true")
    List.len(g.history) == 1 and restore(tampered) == init(0)
}
expect update(update(deal(2, 5), 0, List.first(solving_moves(deal(2, 5))) ?? ""), 0, "reset") == deal(2, 5)
expect update(deal(2, 5), 0, "new 7 8") == deal(7, 8)

## Hidden information: the records show the endpoints and the player's
## paths, never the routes the deal was cut from.
expect {
    g = deal(8, 6)
    steps = List.fold(List.drop_last(solving_moves(g), 1), [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    fresh = records(g)
    List.all(steps, |s| !(Str.contains(records(s), "route")) and Str.contains(records(s), "\"won\":false"))
    and !(List.any(List.drop_first(grid_rows(g), 0), |row| List.any(Str.to_utf8(row), |b| b >= 97 and b <= 122)))
    and Str.contains(fresh, "\"joined\":0")
}
expect Str.contains(records(play(deal(8, 6), solving_moves(deal(8, 6)))), "\"outcome\":\"won\"")
expect Str.contains(view(deal(0, 5)), "PAIR PATHS 5x5 seed=0")

## Live score and hints: 10 per filled cell, 150 per joined pair, 500 for
## the win, minus 50 per hint (floored at zero). A hint names the next
## step of the first unfinished colour as a copyable draw command, is
## charged once while it is showing, clears on the next move, and never
## appears in records. The view carries the button row.
expect {
    a = update(tiny, 0, "draw a 1,1 1,2 1,3")
    h = update(a, 0, "hint")
    diverged = play(tiny, ["draw a 1,1 1,2 1,3", "draw b 2,1 2,2 2,3"])
    done = play(tiny, solving_moves(tiny))
    score(tiny) == 0
    and score(a) == 180
    and h.hint == "draw b 2,1"
    and h.hints == 1
    and score(h) == 130
    and update(h, 0, "hint").hints == 1
    and Str.contains(update(h, 0, "hint").notice, "already showing")
    and update(a, 0, "?") == h
    and update(a, 0, "[Hint]") == h
    and Str.contains(view(h), "Hint (-50): draw b 2,1")
    and Str.contains(view(h), "Score 130")
    and Str.contains(view(h), "Buttons: [Undo] [Reset] [Help]")
    and Str.contains(records(h), "\"score\":130")
    and Str.contains(records(h), "\"hints\":1")
    and Str.contains(records(h), "\"level\":1")
    and !(Str.contains(records(h), h.hint))
    and update(h, 0, h.hint).hint == ""
    and update(h, 0, h.hint).hints == 1
    and update(h, 0, h.hint).paths == [[0, 1, 2], [3]]
    and update(tiny, 0, "hint").hint == "draw a 1,1"
    and score(update(tiny, 0, "hint")) == 0
    and update(diverged, 0, "hint").hint == "draw b 2,1 3,1"
    and update(done, 0, "hint").hints == 0
    and Str.contains(update(done, 0, "hint").notice, "already won")
}

## Hints alone cannot play a game to completion any more: the cap stops
## the oracle after five revealed steps, the next ask is refused with a
## notice, and the player must finish unaided. (Before the cap this
## walk won both boards, 9 and 25 hints deep.)
expect {
    walk = |start, steps| List.fold(RocList.range(0, steps), start, |m, _| if m.won or m.lost { m } else {
        hinted = update(m, 0, "hint")
        if hinted.hint == "" { hinted } else { update(hinted, 0, hinted.hint) }
    })
    tiny_walk = walk(tiny, 20)
    dealt_walk = walk(deal(3, 5), 25)
    !(tiny_walk.won)
    and tiny_walk.hints == 5
    and List.len(tiny_walk.history) == 5
    and Str.contains(tiny_walk.notice, "hint cap reached")
    and !(dealt_walk.won)
    and dealt_walk.hints == 5
    and Str.contains(update(dealt_walk, 0, "hint").notice, "hint cap reached")
    and play(tiny_walk, solving_moves(tiny)).won
}

## Undo drops the last recorded move and replays the rest, including
## after a win; it charges 25 through the undo count, and hints already
## paid for stay paid.
expect {
    a = update(tiny, 0, "draw a 1,1 1,2 1,3")
    b = update(a, 0, "draw b 2,1 3,1")
    done = play(tiny, solving_moves(tiny))
    back_one = update(done, 0, "undo")
    hinted = update(a, 0, "hint")
    undone = update(update(hinted, 0, hinted.hint), 0, "undo")
    update(b, 0, "undo").paths == a.paths
    and update(b, 0, "undo").history == a.history
    and update(b, 0, "undo").undos == 1
    and score(update(b, 0, "undo")) == 155
    and update(b, 0, "back") == update(b, 0, "undo")
    and update(b, 0, "[Undo]") == update(b, 0, "undo")
    and update(a, 0, "undo").paths == tiny.paths
    and update(a, 0, "undo").undos == 1
    and Str.contains(update(tiny, 0, "undo").notice, "nothing to undo")
    and !(back_one.won)
    and back_one.paths == [[0, 1, 2], []]
    and back_one.undos == 1
    and update(back_one, 0, "draw b 2,1 3,1 3,2 2,2 2,3 3,3").won
    and undone.hints == 1
    and undone.undos == 1
    and undone.hint == ""
    and undone.paths == [[0, 1, 2], []]
    and score(undone) == 105
}

## Next is gated on a win, then deals the next seed one size larger (up
## to 8x8) at the next level, and that game plays to a win too. Reset
## restarts the same puzzle at the same level.
expect {
    g = deal(2, 5)
    nxt = update(play(g, solving_moves(g)), 0, "next")
    nxt_done = play(nxt, solving_moves(nxt))
    nxt2 = update(nxt_done, 0, "continue")
    capped = update(play(deal(0, 8), solving_moves(deal(0, 8))), 0, "next")
    Str.contains(update(g, 0, "next").notice, "next unlocks")
    and update(g, 0, "next").seed == g.seed
    and nxt.size == 6
    and nxt.seed == 3
    and nxt.size_pref == 6
    and nxt.level == 2
    and List.is_empty(nxt.history)
    and nxt.hints == 0
    and !(nxt.won)
    and List.all(nxt.paths, |p| List.is_empty(p))
    and Str.contains(view(nxt), "level=2")
    and Str.contains(records(nxt), "\"level\":2")
    and nxt_done.won
    and nxt2.size == 7
    and nxt2.seed == 4
    and nxt2.level == 3
    and capped.size == 8
    and capped.seed == 1
    and capped.level == 2
    and update(update(nxt, 0, List.first(solving_moves(nxt)) ?? ""), 0, "reset") == nxt
    and update(update(tiny, 0, "hint"), 0, "restart").paths == tiny.paths
    and update(update(tiny, 0, "hint"), 0, "restart").hints == 1
    and update(update(tiny, 0, "hint"), 0, "restart").hint == ""
}

## Word and arrow aliases canonicalise to draw/clear before recording, so
## the history tape only ever holds canonical moves. Direction words
## extend the active path from its tip (or cut it back onto itself).
expect {
    base = update(tiny, 0, "path A 1,1")
    right = update(base, 0, "right")
    b_path = update(tiny, 0, "draw b 2,1 2,2")
    edge = update(tiny, 0, "draw a 1,3")
    g = deal(2, 5)
    solving_first = List.first(solving_moves(g)) ?? ""
    aliased = update(g, 0, Str.join_with(Str.split_on(solving_first, "draw"), "path"))
    base.history == ["draw a 1,1"]
    and update(tiny, 0, "route a 1,1") == base
    and right.history == ["draw a 1,1", "draw a 1,1 1,2"]
    and right.paths == [[0, 1], []]
    and List.all(["east", "d", "→", "ArrowRight", "extend right", "go east"], |cmd| update(base, 0, cmd) == right)
    and update(right, 0, "down").paths == [[0, 1, 4], []]
    and update(right, 0, "s") == update(right, 0, "down")
    and update(right, 0, "left").paths == [[0], []]
    and update(right, 0, "a") == update(right, 0, "left")
    and update(b_path, 0, "w").paths == [[], [3, 4, 1]]
    and List.last(update(right, 0, "erase a").history) == Ok("clear a")
    and update(right, 0, "erase a").paths == [[], []]
    and update(right, 0, "remove a") == update(right, 0, "erase a")
    and Str.contains(update(tiny, 0, "right").notice, "no active path")
    and update(tiny, 0, "right").paths == tiny.paths
    and Str.contains(update(edge, 0, "up").notice, "leaves the 3x3 grid")
    and update(edge, 0, "north").paths == edge.paths
    and aliased.history == [solving_first]
    and restore(snapshot(aliased)) == aliased
}

## Snapshot: legacy snapshots without the arcade keys restore with the
## defaults, hinted and next-level states round-trip, and tampered
## arcade fields fall back to a fresh seed-zero game.
expect {
    g = deal(2, 5)
    legacy = Str.join_with(Str.split_on(snapshot(g), ",\"hints\":0,\"hint_shown\":false,\"level\":1"), "")
    hinted = update(update(g, 0, List.first(solving_moves(g)) ?? ""), 0, "hint")
    nxt = update(play(g, solving_moves(g)), 0, "next")
    bad_hints = Str.join_with(Str.split_on(snapshot(hinted), "\"hints\":1"), "\"hints\":0")
    bad_level = Str.join_with(Str.split_on(snapshot(g), "\"level\":1"), "\"level\":0")
    legacy != snapshot(g)
    and restore(legacy) == g
    and hinted.hint != ""
    and restore(snapshot(hinted)) == hinted
    and restore(snapshot(nxt)) == nxt
    and restore(bad_hints) == init(0)
    and restore(bad_level) == init(0)
}

## Lose to completion: alternating draw/clear spends the 27-move budget
## of the 3x3 board (three moves per cell) without solving. The loss is
## graded F, further moves are refused with a notice, and undo, reset
## and next all still work from the lost state.
expect {
    moves = List.map(RocList.range(0, 27), |k| if k % 2 == 0 { "draw a 1,1" } else { "clear a" })
    before_last = play(tiny, List.take_first(moves, 26))
    lost = play(tiny, moves)
    move_budget(tiny) == 27
    and !(before_last.lost)
    and List.len(before_last.history) == 26
    and lost.lost
    and !(lost.won)
    and List.len(lost.history) == 27
    and lost.paths == [[0], []]
    and moves_left(lost) == 0
    and grade(lost) == "F"
    and Str.contains(view(lost), "LOST: the 27-move budget is spent")
    and Str.contains(view(lost), "Grade: F")
    and Str.contains(view(lost), "Buttons: [Undo] [Reset] [Next] [Help]")
    and Str.contains(records(lost), "\"outcome\":\"lost\"")
    and Str.contains(update(lost, 0, "draw b 2,1").notice, "budget is spent")
    and update(lost, 0, "draw b 2,1").paths == lost.paths
    and !(update(lost, 0, "[Undo]").lost)
    and List.len(update(lost, 0, "[Undo]").history) == 26
    and update(lost, 0, "[Undo]").undos == 1
    and update(lost, 0, "[Reset]") == tiny
    and update(lost, 0, "[Next]").seed == 1
    and update(lost, 0, "[Next]").level == 1
    and List.is_empty(update(lost, 0, "[Next]").history)
}

## Win to completion with grade and state-aware buttons: a clean tiny
## win scores the 890 maximum (90 filled + 300 joined + 500) for an S;
## spent hints/undos drop the grade. Every declared label works typed
## exactly, in fresh, playing, hinted, capped and won states alike.
expect {
    done = play(tiny, solving_moves(tiny))
    a = update(tiny, 0, "draw a 1,1 1,2 1,3")
    score(done) == 890
    and max_score(done) == 890
    and grade(done) == "S"
    and grade({ ..done, hints: 2, undos: 1 }) == "A"
    and score({ ..done, hints: 2, undos: 1 }) == 765
    and grade({ ..done, hints: 5, undos: 5 }) == "C"
    and grade(tiny) == "-"
    and Str.contains(view(tiny), "GOAL: join all 2 pairs and fill all 9 cells")
    and Str.contains(view(tiny), "DANGER: lose at 27 moves (27 left)")
    and Str.contains(view(tiny), "Grade: -")
    and Str.contains(view(tiny), "Buttons: [Hint] [Help]")
    and Str.contains(view(a), "Buttons: [Hint] [Undo] [Reset] [Help]")
    and Str.contains(view(done), "Buttons: [Next] [Undo] [Reset] [Help]")
    and Str.contains(view({ ..a, hints: 5 }), "Buttons: [Undo] [Reset] [Help]")
    and Str.contains(view({ ..a, undos: 5 }), "Buttons: [Hint] [Reset] [Help]")
    and update(tiny, 0, "[Hint]").hints == 1
    and Str.contains(update(tiny, 0, "[Help]").notice, "controls")
    and update(a, 0, "[Hint]").hints == 1
    and update(a, 0, "[Undo]").undos == 1
    and update(a, 0, "[Reset]").paths == tiny.paths
    and update(done, 0, "[Next]").level == 2
    and !(update(done, 0, "[Undo]").won)
    and update(done, 0, "[Reset]").paths == tiny.paths
    and Str.contains(update(done, 0, "[Help]").notice, "controls")
    and update(done, 0, "[Help]").paths == done.paths
}

## Rejection notices name the actual problem, not just the refusal.
expect List.all(
    [
        { cmd: "draw a 1,2", want: "must start at one of its endpoints, 1,1 or 1,3" },
        { cmd: "draw a 1,1 2,2", want: "steps must be orthogonal" },
        { cmd: "draw a 1,1 1,2 1,1", want: "repeats a cell" },
        { cmd: "draw a 1,1 2,1", want: "another pair's endpoint" },
        { cmd: "draw a 1,1 1,2 1,3 2,3", want: "runs past A's far endpoint" },
        { cmd: "draw c 1,1", want: "no pair 'c' - pairs run A to B" },
        { cmd: "draw a 0,1", want: "'0,1' is not a row,col inside 1..3" },
        { cmd: "clear a", want: "A has no path to clear" },
        { cmd: "fly", want: "unknown command 'fly'" },
        { cmd: "new x", want: "'x' is not a seed" },
        { cmd: "new 1 9", want: "size must be 5, 6, 7 or 8" },
        { cmd: "extend sideways", want: "usage is extend" },
        { cmd: "draw a", want: "usage is draw" },
        { cmd: "clear", want: "usage is clear" },
    ],
    |case| Str.contains(update(tiny, 0, case.cmd).notice, case.want),
)

## Caps and costs survive reset: hinting, undoing and resetting cannot
## launder the penalty or refill either cap.
expect {
    a = update(tiny, 0, "draw a 1,1 1,2 1,3")
    hinted = update(a, 0, "hint")
    undone = update(update(hinted, 0, hinted.hint), 0, "undo")
    reset = update(undone, 0, "reset")
    capped_hints = update(update({ ..tiny, hints: 5 }, 0, "draw a 1,1"), 0, "reset")
    capped_undos = { ..a, undos: 5 }
    reset.paths == tiny.paths
    and List.is_empty(reset.history)
    and reset.hints == 1
    and reset.undos == 1
    and score(update(reset, 0, "draw a 1,1 1,2 1,3")) == 105
    and Str.contains(update(capped_hints, 0, "hint").notice, "hint cap reached")
    and capped_hints.hints == 5
    and Str.contains(update(capped_undos, 0, "undo").notice, "undo cap reached")
    and update(capped_undos, 0, "undo").paths == a.paths
    and update(update(deal(2, 5), 0, "hint"), 0, "new 2 5").hints == 1
    and List.is_empty(update(update(deal(2, 5), 0, "hint"), 0, "new 2 5").history)
    and Str.contains(update(deal(2, 5), 0, "new 2 5").notice, "already the current puzzle")
}

## Case and alias canonicalisation: shouting, tabs, numeric colours and
## compass initials all land on the same canonical tape entries, and
## the bracketed labels work in any case.
expect {
    a = update(tiny, 0, "draw a 1,1 1,2 1,3")
    base = update(tiny, 0, "draw a 1,1")
    update(tiny, 0, "DRAW A 1,1") == base
    and update(tiny, 0, "DRAW\tA\t1,1") == base
    and update(tiny, 0, "draw 1 1,1").history == ["draw a 1,1"]
    and update(base, 0, "clear 1") == update(base, 0, "clear a")
    and update(a, 0, "[HINT]") == update(a, 0, "hint")
    and update(a, 0, "HiNt") == update(a, 0, "hint")
    and update(a, 0, "UNDO").paths == tiny.paths
    and update(a, 0, "ReSeT").paths == tiny.paths
    and update(base, 0, "e") == update(base, 0, "right")
    and update(update(tiny, 0, "draw b 2,1 2,2"), 0, "n").paths == [[], [3, 4, 1]]
    and snapshot(update(tiny, 0, "[Help]")) == snapshot(tiny)
}

## Escalation past the size cap, and next after a dealt loss: an 8x8
## win at level 5 promotes to level 6 at the same size with a tighter
## budget (192 to 176) and tighter caps, while a loss deals the next
## seed at the same size and level. A dealt loss round-trips through
## its snapshot, `lost` key and all.
expect {
    g = deal(2, 5)
    endpoint = spot(5, List.first(List.get(g.routes, 0) ?? []) ?? 0)
    lost_g = play(g, List.map(RocList.range(0, 75), |k| if k % 2 == 0 { "draw a ${endpoint}" } else { "clear a" }))
    next_lost = update(lost_g, 0, "[Next]")
    big = { ..play(deal(0, 8), solving_moves(deal(0, 8))), level: 5 }
    promoted = update(big, 0, "next")
    budget_for(5, 5, 1) == 75
    and budget_for(8, 10, 4) == 192
    and budget_for(8, 10, 6) == 176
    and budget_for(8, 10, 100) == 74
    and lost_g.lost
    and List.len(lost_g.history) == 75
    and restore(snapshot(lost_g)) == lost_g
    and Str.contains(snapshot(lost_g), "\"lost\":true")
    and next_lost.seed == 3
    and next_lost.size == 5
    and next_lost.size_pref == 5
    and next_lost.level == 1
    and !(next_lost.lost)
    and move_budget(big) == 184
    and promoted.size == 8
    and promoted.seed == 1
    and promoted.level == 6
    and move_budget(promoted) == 176
    and hint_cap(promoted) == 3
    and undo_cap(promoted) == 3
    and Str.contains(view(promoted), "DANGER: lose at 176 moves")
}

## Forged snapshots are bounded or rejected, legacy ones preserved: a
## fresh snapshot carries no `undos`/`lost` keys (byte-identical to the
## older format), an undone game round-trips with its counter, a legacy
## hint count above the new cap restores but buys no more hints, and
## out-of-range or replay-inconsistent fields fall back to seed zero.
expect {
    g = deal(2, 5)
    undone = update(update(g, 0, List.first(solving_moves(g)) ?? ""), 0, "undo")
    hinted = update(update(g, 0, List.first(solving_moves(g)) ?? ""), 0, "hint")
    legacy_hints = restore(Str.join_with(Str.split_on(snapshot(hinted), "\"hints\":1"), "\"hints\":9"))
    bad_undos = Str.join_with(Str.split_on(snapshot(g), "\"level\":1}"), "\"level\":1,\"undos\":6}")
    bad_lost = Str.join_with(Str.split_on(snapshot(g), "\"level\":1}"), "\"level\":1,\"lost\":true}")
    bad_hints = Str.join_with(Str.split_on(snapshot(g), "\"hints\":0"), "\"hints\":65")
    bad_level = Str.join_with(Str.split_on(snapshot(g), "\"level\":1"), "\"level\":1001")
    !(Str.contains(snapshot(g), "\"undos\""))
    and !(Str.contains(snapshot(g), "\"lost\""))
    and Str.contains(snapshot(undone), "\"undos\":1")
    and restore(snapshot(undone)) == undone
    and legacy_hints.hints == 9
    and legacy_hints.hint == hinted.hint
    and Str.contains(update(update(legacy_hints, 0, legacy_hints.hint), 0, "hint").notice, "hint cap reached")
    and restore(bad_undos) == init(0)
    and restore(bad_lost) == init(0)
    and restore(bad_hints) == init(0)
    and restore(bad_level) == init(0)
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
