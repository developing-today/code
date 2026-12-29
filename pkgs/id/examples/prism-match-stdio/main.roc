app [program] {
    pf: platform "../roc-stdio/platform.roc",
    prism: "../../packages/id-prism-match/package.roc",
}

import prism.Runs
import prism.Round
import prism.Hint
import prism.Turn
import prism.Shuffle
import prism.Checkpoint

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Seeds deterministic refill/shuffle from the host `U64` argument in `init`, caps
## undo history at 32 snapshots, and emits escape-free plain text from `view`.

Snapshot : { board : List(U8), seed : U64, cleared : U64 }
Model : { board : List(U8), seed : U64, start_seed : U64, cleared : U64, pending : Bool, prior : List(Snapshot), reply : Str }

program = { init, update, view }

bounds : Runs.Bounds
bounds = { columns: 6, rows: 6 }

init : U64 -> Model
init = |seed| {
    board = [
        1, 2, 1, 4, 5, 6,
        3, 1, 5, 6, 1, 2,
        5, 6, 1, 2, 3, 4,
        1, 2, 3, 4, 5, 6,
        3, 4, 5, 6, 1, 2,
        5, 6, 1, 2, 3, 4,
    ]
    { board, seed, start_seed: seed, cleared: 0, pending: Bool.False, prior: [],
        reply: "Try swap 1 7. Type help for commands." }
}

update : Model, Str -> Model
update = |model, raw| {
    fields = List.keep_if(Str.split_on(Str.trim(raw), " "), |field| field != "")
    match fields {
        ["restart"] => init(model.start_seed)
        ["quit"] => { ..model, reply: "BYE prism-match" }
        ["help"] => { ..model, reply: "swap <from> <to>; hint; moves; undo; shuffle; layout <36 digits>; continue; save; load <checkpoint>; restart; quit. Cells 0-35 are row-major." }
        ["layout", raw_layout] => practice(model, raw_layout)
        ["shuffle"] => recover(model)
        ["save"] => save(model)
        ["load", token] => load(model, token)
        ["undo"] => undo(model)
        ["moves"] => { ..model, reply: moves_text(model) }
        ["hint"] => match Hint.first(bounds, model.board) {
            Err(_) => { ..model, reply: "Resolve pending matches first." }
            Ok(Hint.Choice.NoMove) => { ..model, reply: "No legal swaps. Type shuffle or restart." }
            Ok(Hint.Choice.Found(move)) =>
                { ..model, reply: "HINT swap ${U64.to_str(move.from_cell)} ${U64.to_str(move.to_cell)}" }
        }
        ["continue"] =>
            if !model.pending { { ..model, reply: "No pending matches." } }
            else { apply(model, Round.resolve(bounds, model.board, model.seed, 16)) }
        ["swap", a, b] =>
            if model.pending { { ..model, reply: "Type continue before a new swap." } }
            else { match (number(a), number(b)) {
                (Ok(left), Ok(right)) => play(model, left, right)
                _ => { ..model, reply: "ERROR use swap <from> <to>" }
            } }
        [] => model
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}


moves_text : Model -> Str
moves_text = |model| {
    if model.pending { "Resolve pending matches first." }
    else { match Hint.all(bounds, model.board) {
        Err(_) => "Resolve pending matches first."
        Ok([]) => "No legal swaps. Type shuffle or restart."
        Ok(moves) => {
            scored = List.map(moves, |move| {
                case_count = match Turn.swap(bounds, model.board, move.from_cell, move.to_cell) {
                    Ok(step) => List.len(step.cleared)
                    Err(_) => 0
                }
                { move, case_count }
            })
            labels = List.map(scored, |row| Str.join_with([U64.to_str(row.move.from_cell), " ",
                U64.to_str(row.move.to_cell), "=", U64.to_str(row.case_count)], ""))
            best_row = List.fold(scored, { text: "", count: 0.U64 }, |top, row|
                if row.case_count > top.count {
                    { count: row.case_count, text: Str.join_with([U64.to_str(row.move.from_cell), " ",
                        U64.to_str(row.move.to_cell), "=", U64.to_str(row.case_count)], "") }
                } else { top })
            Str.join_with(["MOVES first wave: ", Str.join_with(labels, "; "), " | best ", best_row.text], "")
        }
    } }
}

save : Model -> Model
save = |model| {
    state : Checkpoint.Local
    state = { board: model.board, seed: model.seed, start_seed: model.start_seed, cleared: model.cleared, pending: model.pending }
    match Checkpoint.encode(state) {
        Err(_) => { ..model, reply: "ERROR cannot save board" }
        Ok(token) => { ..model, reply: Str.join_with(["SAVE ", token], "") }
    }
}

load : Model, Str -> Model
load = |model, token| match Checkpoint.decode(token) {
    Err(_) => { ..model, reply: "ERROR invalid checkpoint" }
    Ok(state) => {
        { board: state.board, seed: state.seed, start_seed: state.start_seed, cleared: state.cleared,
            pending: state.pending, prior: [], reply: "RESTORED" }
    }
}

practice : Model, Str -> Model
practice = |model, raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) != 36 or List.any(bytes, |b| b < 49 or b > 54) {
        { ..model, reply: "ERROR layout needs 36 digits from 1 to 6" }
    } else {
        tiles = List.map(bytes, |b| b - 48)
        match Runs.matched(bounds, tiles) {
            Ok(cleared) =>
                if List.len(cleared) != 0 { { ..model, reply: "ERROR layout already has matches" } }
                else { ..model, board: tiles, seed: model.start_seed, cleared: 0, pending: Bool.False, prior: [], reply: "PRACTICE layout loaded" }
            Err(_) => { ..model, reply: "ERROR invalid layout" }
        }
    }
}

recover : Model -> Model
recover = |model| {
    if model.pending { { ..model, reply: "Resolve pending matches first." } }
    else { match Shuffle.recover(bounds, model.board, model.seed, 16) {
        Err(_) => { ..model, reply: "ERROR no settled replacement found; type restart" }
        Ok(result) =>
            if result.attempts == 0 { { ..model, reply: "Board already has a legal swap." } }
            else { ..model, board: result.tiles, seed: result.seed, prior: [], reply: "SHUFFLED: legal swap available." }
    } }
}

play : Model, U64, U64 -> Model
play = |model, left, right| match Round.play(bounds, model.board, model.seed, 16, left, right) {
    Err(reason) => apply(model, Err(reason))
    Ok(turn) => {
        previous : Snapshot
        previous = { board: model.board, seed: model.seed, cleared: model.cleared }
        prior = List.take_last(List.append(model.prior, previous), 32)
        apply({ ..model, prior }, Ok(turn))
    }
}

undo : Model -> Model
undo = |model| {
    count = List.len(model.prior)
    if count == 0 { { ..model, reply: "No swap to undo." } }
    else { match List.get(model.prior, count - 1) {
        Err(_) => { ..model, reply: "No swap to undo." }
        Ok(previous) => { ..model, board: previous.board, seed: previous.seed, cleared: previous.cleared,
            pending: Bool.False, prior: List.take_first(model.prior, count - 1), reply: "UNDID last swap." }
    } }
}

apply : Model, Try(Round.Result, Round.Failure) -> Model
apply = |model, result| match result {
    Err(_) => { ..model, reply: "ERROR swap refused; choose adjacent tiles that make a match." }
    Ok(turn) => {
        added = List.fold(turn.waves, 0.U64, |sum, cells| sum + List.len(cells))
        total = if added > 18446744073709551615 - model.cleared { 18446744073709551615 } else { model.cleared + added }
        { ..model, board: turn.tiles, seed: turn.seed, cleared: total, pending: turn.pending,
            reply: "CLEARED ${U64.to_str(added)} in ${U64.to_str(List.len(turn.waves))} wave(s)" }
    }
}

view : Model -> Str
view = |model| {
    status = if model.pending { "pending" } else { "ready" }
    title = "PRISM MATCH ${status} cleared=${U64.to_str(model.cleared)}"
    rows = List.map_with_index(List.repeat(0.U8, 6), |_, y| {
        cells = List.map_with_index(List.repeat(0.U8, 6), |_, x| {
            index = y * 6 + x
            tile = List.get(model.board, index) ?? 0
            "${U64.to_str(index)}:${U64.to_str(U8.to_u64(tile))}"
        })
        Str.join_with(cells, " ")
    })
    Str.join_with(List.append(List.prepend(rows, title), model.reply), "\n")
}

number : Str -> Try(U64, [Bad])
number = |text| match Str.to_utf8(text) {
    [a] => if digit(a) { Ok(U8.to_u64(a - 48)) } else { Err(Bad) }
    [a, b] => if digit(a) and digit(b) { Ok(U8.to_u64(a - 48) * 10 + U8.to_u64(b - 48)) } else { Err(Bad) }
    _ => Err(Bad)
}

digit : U8 -> Bool
digit = |b| b >= 48 and b <= 57
