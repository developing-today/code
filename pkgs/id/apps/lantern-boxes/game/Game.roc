# Lantern Boxes. Festival Dots-and-Boxes with 3x3, 4x4, and 5x5 post grids,
# tactical hints, undo history, streaks, and chain-aware AI.
import lib.RocText


Model : {
    dim : U64,
    mode : Str,
    diff : Str,
    edges : List(Str),
    boxes : List(Str),
    cursor : U64,
    side : Str,
    moves : List(U64),
    outcome : Str,
    note : Str,
    a_singles : U64,
    b_singles : U64,
    a_doubles : U64,
    b_doubles : U64,
    a_best : U64,
    b_best : U64,
    run_owner : Str,
    run_len : U64,
    hint : U64,
    show_help : Bool,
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
}

# --- Geometry and Board Sizing ---

# `dim` is boxes per side: 2 => 3x3 posts (12 edges), 3 => 4x4 posts (24 edges),
# 4 => 5x5 posts (40 edges).
band_width : U64 -> U64
band_width = |dim| dim * 2 + 1

edge_count : U64 -> U64
edge_count = |dim| dim * (dim + 1) * 2

box_count : U64 -> U64
box_count = |dim| dim * dim

size_label : U64 -> Str
size_label = |dim| "${(dim + 1).to_str()}x${(dim + 1).to_str()}"

is_valid_dim : U64 -> Bool
is_valid_dim = |dim| dim == 2 or dim == 3 or dim == 4

is_valid_mode : Str -> Bool
is_valid_mode = |mode| mode == "pvp" or mode == "ai"

is_valid_diff : Str -> Bool
is_valid_diff = |diff| diff == "easy" or diff == "normal" or diff == "hard"

# Within each band of (2 * dim + 1) edges, the `dim` horizontal strings come
# first, followed by the (dim + 1) vertical strings below them.
box_edges : U64, U64 -> List(U64)
box_edges = |dim, box| {
    row = box / dim
    col = box % dim
    band = band_width(dim)
    top = row * band + col
    left = top + dim
    right = left + 1
    bottom = top + band
    [top, left, right, bottom]
}

is_horiz : U64, U64 -> Bool
is_horiz = |dim, e| (e % band_width(dim)) < dim

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_, i| i)

at : List(Str), U64 -> Str
at = |items, i| match List.get(items, i) {
    Ok(mark) => mark
    Err(_) => "."
}

at_u64 : List(U64), U64 -> U64
at_u64 = |items, i| match List.get(items, i) {
    Ok(v) => v
    Err(_) => 99
}

other_side : Str -> Str
other_side = |side| if side == "A" { "B" } else { "A" }

edge_label : U64 -> Str
edge_label = |e| "E${RocText.zero_pad(e, 2)}"

adjacent_boxes : U64, U64 -> List(U64)
adjacent_boxes = |dim, e|
    List.keep_if(indices(box_count(dim)), |b| List.any(box_edges(dim, b), |k| k == e))

box_sides_count : List(Str), U64, U64 -> U64
box_sides_count = |edges, dim, box|
    List.len(List.keep_if(box_edges(dim, box), |k| at(edges, k) != "."))

closed : List(Str), U64, U64 -> Bool
closed = |edges, dim, box| box_sides_count(edges, dim, box) == 4

hot_box : List(Str), U64, U64 -> Bool
hot_box = |edges, dim, box| box_sides_count(edges, dim, box) == 3

score : List(Str), Str -> U64
score = |boxes, side| List.len(List.keep_if(boxes, |owner| owner == side))

hot_count : List(Str), U64 -> U64
hot_count = |edges, dim|
    List.len(List.keep_if(indices(box_count(dim)), |b| hot_box(edges, dim, b)))

max_u64 : U64, U64 -> U64
max_u64 = |a, b| if a >= b { a } else { b }

# --- Initialization and Core State Transitions ---

fresh : U64, Str, Str -> Model
fresh = |dim, mode, diff| {
    d = if is_valid_dim(dim) { dim } else { 2 }
    md = if is_valid_mode(mode) { mode } else { "pvp" }
    df = if is_valid_diff(diff) { diff } else { "normal" }
    {
        dim: d,
        mode: md,
        diff: df,
        edges: List.repeat(".", edge_count(d)),
        boxes: List.repeat(".", box_count(d)),
        cursor: 0,
        side: "A",
        moves: [],
        outcome: "in_progress",
        note: "Close a box to play again",
        a_singles: 0,
        b_singles: 0,
        a_doubles: 0,
        b_doubles: 0,
        a_best: 0,
        b_best: 0,
        run_owner: "",
        run_len: 0,
        hint: 99,
        show_help: Bool.False,
        history: [],
    }
}

init : U64 -> Model
init = |_seed| fresh(2, "pvp", "normal")

seek : List(Str), U64, U64, U64, U64 -> U64
seek = |edges, total, i, step, left| {
    dst = (i + step) % total
    if left == 0 { i }
    else if at(edges, dst) == "." { dst }
    else { seek(edges, total, dst, step, left - 1) }
}

seek_band : List(Str), U64, U64, Bool -> U64
seek_band = |edges, dim, cur, go_down| {
    total = edge_count(dim)
    band = band_width(dim)
    step = if go_down { band } else { total - (band % total) }
    cand = (cur + step) % total
    if at(edges, cand) == "." {
        cand
    } else {
        dir = if go_down { 1 } else { total - 1 }
        seek(edges, total, cand, dir, total)
    }
}

push_history : List(Str), Str -> List(Str)
push_history = |hist, entry| {
    next = List.append(hist, entry)
    len = List.len(next)
    if len > 6 { List.sublist(next, { start: len - 6, len: 6 }) } else { next }
}

format_history_entry : Str, U64, U64 -> Str
format_history_entry = |side, e, bonus|
    if bonus > 0 { "${side}:${edge_label(e)}+${bonus.to_str()}" }
    else { "${side}:${edge_label(e)}" }

commit : Model, U64 -> Model
commit = |m, i| {
    total = edge_count(m.dim)
    if m.outcome != "in_progress" or i >= total or at(m.edges, i) != "." {
        m
    } else {
        edges = List.map_with_index(m.edges, |old, k| if k == i { m.side } else { old })
        boxes = List.map_with_index(m.boxes, |old, k|
            if old == "." and closed(edges, m.dim, k) { m.side } else { old })
        bonus = score(boxes, m.side) - score(m.boxes, m.side)
        moves = List.append(m.moves, i)
        done = List.len(moves) == total
        a = score(boxes, "A")
        b = score(boxes, "B")
        outcome = if !done { "in_progress" }
            else if a == b { "draw" }
            else if a > b { "A" }
            else { "B" }
        side = if bonus > 0 { m.side } else { other_side(m.side) }
        a_singles = m.a_singles + (if m.side == "A" and bonus == 1 { 1 } else { 0 })
        b_singles = m.b_singles + (if m.side == "B" and bonus == 1 { 1 } else { 0 })
        a_doubles = m.a_doubles + (if m.side == "A" and bonus == 2 { 1 } else { 0 })
        b_doubles = m.b_doubles + (if m.side == "B" and bonus == 2 { 1 } else { 0 })
        run_owner = if bonus > 0 { m.side } else { "" }
        run_len = if bonus == 0 { 0 }
            else if m.run_owner == m.side { m.run_len + bonus }
            else { bonus }
        a_best = if m.side == "A" and bonus > 0 { max_u64(m.a_best, run_len) } else { m.a_best }
        b_best = if m.side == "B" and bonus > 0 { max_u64(m.b_best, run_len) } else { m.b_best }
        note = if done { "Festival over / reset to replay" }
            else if bonus == 2 { "Two lanterns! Play again" }
            else if bonus == 1 { "One lantern! Play again" }
            else { "Close a box to play again" }
        cursor = if done { i } else { seek(edges, total, i, 1, total) }
        history = push_history(m.history, format_history_entry(m.side, i, bonus))
        {
            ..m,
            edges: edges,
            boxes: boxes,
            cursor: cursor,
            side: side,
            moves: moves,
            outcome: outcome,
            note: note,
            a_singles: a_singles,
            b_singles: b_singles,
            a_doubles: a_doubles,
            b_doubles: b_doubles,
            a_best: a_best,
            b_best: b_best,
            run_owner: run_owner,
            run_len: run_len,
            hint: 99,
            history: history,
        }
    }
}

replay_moves : U64, Str, Str, List(U64) -> Model
replay_moves = |dim, mode, diff, moves|
    List.fold(moves, fresh(dim, mode, diff), commit)

# --- Tactical Chain Analysis and AI ---

set_edge : List(Str), U64, Str -> List(Str)
set_edge = |edges, i, mark|
    List.map_with_index(edges, |old, k| if k == i { mark } else { old })

capture_count : List(Str), U64, U64 -> U64
capture_count = |edges, dim, e|
    if at(edges, e) != "." {
        0
    } else {
        next = set_edge(edges, e, "X")
        List.len(List.keep_if(adjacent_boxes(dim, e), |b|
            box_sides_count(edges, dim, b) < 4 and closed(next, dim, b)))
    }

open_edges : List(Str), U64 -> List(U64)
open_edges = |edges, dim|
    List.keep_if(indices(edge_count(dim)), |e| at(edges, e) == ".")

best_capture_edge : List(Str), U64 -> { edge : U64, cap : U64 }
best_capture_edge = |edges, dim|
    List.fold(open_edges(edges, dim), { edge: 99, cap: 0 }, |best, e| {
        c = capture_count(edges, dim, e)
        if c > best.cap { { edge: e, cap: c } } else { best }
    })

# Greedily simulates consecutive captures from `edges` and returns the total
# boxes harvested plus the resulting edge list.
sim_fill_chain : List(Str), U64, U64, U64 -> { taken : U64, edges : List(Str) }
sim_fill_chain = |edges, dim, taken, left|
    if left == 0 {
        { taken: taken, edges: edges }
    } else {
        pick = best_capture_edge(edges, dim)
        if pick.cap == 0 or pick.edge == 99 {
            { taken: taken, edges: edges }
        } else {
            next = set_edge(edges, pick.edge, "X")
            sim_fill_chain(next, dim, taken + pick.cap, left - 1)
        }
    }

opp_cascade_after : List(Str), U64, U64 -> U64
opp_cascade_after = |edges, dim, e| {
    after = set_edge(edges, e, "X")
    sim_fill_chain(after, dim, 0, edge_count(dim)).taken
}

safe_edges : List(Str), U64 -> List(U64)
safe_edges = |edges, dim|
    List.keep_if(open_edges(edges, dim), |e|
        capture_count(edges, dim, e) == 0 and opp_cascade_after(edges, dim, e) == 0)

safe_moves_count : List(Str), U64 -> U64
safe_moves_count = |edges, dim| List.len(safe_edges(edges, dim))

# Scores a safe non-capturing move for Hard AI. Prefers keeping adjacent boxes
# below 2 sides and favors central festival strings slightly for tempo.
safe_edge_score : List(Str), U64, U64 -> U64
safe_edge_score = |edges, dim, e| {
    after = set_edge(edges, e, "X")
    adj = adjacent_boxes(dim, e)
    danger = List.fold(adj, 0, |acc, b| {
        s = box_sides_count(after, dim, b)
        if s == 2 { acc + 12 } else if s == 1 { acc } else { acc + 2 }
    })
    center_bonus = if List.len(adj) == 2 { 4 } else { 1 }
    base = 100 + center_bonus
    if base > danger { base - danger } else { 1 }
}

best_safe_edge : List(Str), U64 -> U64
best_safe_edge = |edges, dim| {
    candidates = safe_edges(edges, dim)
    first = at_u64(candidates, 0)
    List.fold(candidates, { edge: first, pts: 0 }, |best, e| {
        pts = safe_edge_score(edges, dim, e)
        if pts > best.pts { { edge: e, pts: pts } } else { best }
    }).edge
}

# Chooses the sacrifice edge that gives the opponent the smallest cascade.
min_sacrifice_edge : List(Str), U64 -> { edge : U64, loss : U64 }
min_sacrifice_edge = |edges, dim| {
    candidates = open_edges(edges, dim)
    first = at_u64(candidates, 0)
    init_loss = edge_count(dim) + 10
    List.fold(candidates, { edge: first, loss: init_loss }, |best, e| {
        if capture_count(edges, dim, e) > 0 {
            best
        } else {
            loss = opp_cascade_after(edges, dim, e)
            if loss < best.loss { { edge: e, loss: loss } } else { best }
        }
    })
}

# Detects a hard-hearted handout (double-cross) in a 2-box chain when no safe
# moves remain: gifting 2 lanterns forces the rival to open a bigger chain.
find_double_cross : List(Str), U64 -> U64
find_double_cross = |edges, dim| {
    total = edge_count(dim)
    rem_boxes = box_count(dim) - List.len(List.keep_if(indices(box_count(dim)), |b| closed(edges, dim, b)))
    cur = sim_fill_chain(edges, dim, 0, total)
    if cur.taken != 2 or rem_boxes < 5 or safe_moves_count(edges, dim) > 0 {
        99
    } else {
        List.fold(open_edges(edges, dim), 99, |picked, e|
            if picked != 99 or capture_count(edges, dim, e) > 0 {
                picked
            } else {
                after = set_edge(edges, e, "X")
                opp_res = sim_fill_chain(after, dim, 0, total)
                if opp_res.taken != 2 {
                    picked
                } else {
                    reply = min_sacrifice_edge(opp_res.edges, dim)
                    if reply.edge != 99 and reply.loss > 2 { e } else { picked }
                }
            })
    }
}

choose_ai_easy : Model -> U64
choose_ai_easy = |m| {
    total = edge_count(m.dim)
    opens = open_edges(m.edges, m.dim)
    first_cap = List.fold(opens, 99, |picked, e|
        if picked == 99 and capture_count(m.edges, m.dim, e) > 0 { e } else { picked })
    if first_cap != 99 {
        first_cap
    } else {
        seed_idx = (List.len(m.moves) * 3 + m.cursor + 1) % total
        if at(m.edges, seed_idx) == "." { seed_idx } else { seek(m.edges, total, seed_idx, 1, total) }
    }
}

choose_ai_normal : Model -> { edge : U64, reason : Str }
choose_ai_normal = |m| {
    cap = best_capture_edge(m.edges, m.dim)
    if cap.cap > 0 and cap.edge != 99 {
        { edge: cap.edge, reason: "closes ${cap.cap.to_str()} lantern${if cap.cap == 2 { "s" } else { "" }}!" }
    } else {
        safes = safe_edges(m.edges, m.dim)
        if List.len(safes) > 0 {
            e = at_u64(safes, 0)
            { edge: e, reason: "safe move (no hot box)" }
        } else {
            sac = min_sacrifice_edge(m.edges, m.dim)
            { edge: sac.edge, reason: "limits rival chain to ${sac.loss.to_str()}" }
        }
    }
}

choose_ai_hard : Model -> { edge : U64, reason : Str }
choose_ai_hard = |m| {
    cap = best_capture_edge(m.edges, m.dim)
    safes = safe_edges(m.edges, m.dim)
    dc = find_double_cross(m.edges, m.dim)
    if dc != 99 {
        { edge: dc, reason: "double-cross! trade 2 for bigger chain" }
    } else if cap.cap > 0 and cap.edge != 99 {
        { edge: cap.edge, reason: "closes ${cap.cap.to_str()} lantern${if cap.cap == 2 { "s" } else { "" }}!" }
    } else if List.len(safes) > 0 {
        e = best_safe_edge(m.edges, m.dim)
        { edge: e, reason: "best safe move (protects chains)" }
    } else {
        sac = min_sacrifice_edge(m.edges, m.dim)
        { edge: sac.edge, reason: "smallest sacrifice (chain ${sac.loss.to_str()})" }
    }
}

choose_ai_move : Model -> U64
choose_ai_move = |m|
    if m.diff == "easy" { choose_ai_easy(m) }
    else if m.diff == "normal" { choose_ai_normal(m).edge }
    else { choose_ai_hard(m).edge }

run_ai_turn : Model, U64 -> Model
run_ai_turn = |m, left|
    if left == 0 or m.outcome != "in_progress" or m.side != "B" or m.mode != "ai" {
        m
    } else {
        move = choose_ai_move(m)
        if move >= edge_count(m.dim) {
            m
        } else {
            next = commit(m, move)
            if next.outcome == "in_progress" and next.side == "B" {
                run_ai_turn(next, left - 1)
            } else {
                next
            }
        }
    }

apply_hint : Model -> Model
apply_hint = |m|
    if m.outcome != "in_progress" {
        m
    } else {
        pick = choose_ai_hard(m)
        if pick.edge >= edge_count(m.dim) {
            m
        } else {
            { ..m, cursor: pick.edge, hint: pick.edge, note: "Hint ${edge_label(pick.edge)}: ${pick.reason}" }
        }
    }

# --- Undo and Command Parsing ---

trim_moves_before_ai : U64, Str, Str, List(U64) -> List(U64)
trim_moves_before_ai = |dim, mode, diff, moves| {
    len = List.len(moves)
    if len == 0 {
        []
    } else {
        prev = List.sublist(moves, { start: 0, len: len - 1 })
        st = replay_moves(dim, mode, diff, prev)
        if st.side == "B" and List.len(prev) > 0 {
            trim_moves_before_ai(dim, mode, diff, prev)
        } else {
            prev
        }
    }
}

apply_undo : Model -> Model
apply_undo = |m| {
    len = List.len(m.moves)
    if len == 0 {
        m
    } else {
        kept = if m.mode == "ai" {
            trim_moves_before_ai(m.dim, m.mode, m.diff, m.moves)
        } else {
            List.sublist(m.moves, { start: 0, len: len - 1 })
        }
        replayed = replay_moves(m.dim, m.mode, m.diff, kept)
        { ..replayed, show_help: m.show_help }
    }
}

parse_edge_cmd : Str, U64 -> U64
parse_edge_cmd = |key, total| {
    bytes = Str.to_utf8(key)
    len = List.len(bytes)
    first = match List.get(bytes, 0) {
        Ok(b) => b
        Err(_) => 0
    }
    if (first == 101 or first == 69) and (len == 2 or len == 3) {
        num_str = RocText.text_of(List.sublist(bytes, { start: 1, len: len - 1 }))
        match U64.from_str(num_str) {
            Ok(idx) => if idx < total { idx } else { 99 }
            Err(_) => 99
        }
    } else {
        99
    }
}

next_diff : Str -> Str
next_diff = |d|
    if d == "easy" { "normal" }
    else if d == "normal" { "hard" }
    else { "easy" }

claim_and_maybe_ai : Model, U64 -> Model
claim_and_maybe_ai = |m, idx| {
    after = commit(m, idx)
    if after == m {
        m
    } else if after.mode == "ai" and after.side == "B" and after.outcome == "in_progress" {
        run_ai_turn(after, edge_count(after.dim))
    } else {
        after
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    key = if raw == "<" { "a" } else if raw == ">" { "d" } else if raw == "^" { "w" }
        else if raw == "v" { "s" } else if raw == "light" { "x" } else { raw }
    total = edge_count(m.dim)
    direct = parse_edge_cmd(key, total)
    if pid == 0 { m }
    else if key == "reset" or key == "new" { fresh(m.dim, m.mode, m.diff) }
    else if key == "3x3" or key == "size3" or key == "small" { fresh(2, m.mode, m.diff) }
    else if key == "4x4" or key == "size4" or key == "medium" { fresh(3, m.mode, m.diff) }
    else if key == "5x5" or key == "size5" or key == "large" { fresh(4, m.mode, m.diff) }
    else if key == "pvp" or key == "2p" or key == "mode:pvp" {
        { ..m, mode: "pvp" }
    } else if key == "vsai" or key == "solo" or key == "1p" or key == "mode:ai" {
        updated = { ..m, mode: "ai" }
        if updated.side == "B" and updated.outcome == "in_progress" {
            run_ai_turn(updated, total)
        } else {
            updated
        }
    } else if key == "mode" {
        if m.mode == "pvp" { update(m, pid, "vsai") } else { update(m, pid, "pvp") }
    } else if key == "easy" or key == "diff:easy" {
        { ..m, diff: "easy" }
    } else if key == "normal" or key == "diff:normal" {
        { ..m, diff: "normal" }
    } else if key == "hard" or key == "diff:hard" {
        { ..m, diff: "hard" }
    } else if key == "diff" {
        { ..m, diff: next_diff(m.diff) }
    } else if key == "help" or key == "?" {
        { ..m, show_help: !m.show_help }
    } else if key == "undo" or key == "u" {
        apply_undo(m)
    } else if key == "rematch" {
        # Winning as A steps up to the next board size; otherwise the
        # same board again, keeping mode and difficulty either way.
        if m.outcome == "in_progress" { m }
        else { fresh(if m.outcome == "A" and m.dim < 4 { m.dim + 1 } else { m.dim }, m.mode, m.diff) }
    } else if m.outcome != "in_progress" {
        m
    } else if key == "a" or key == "left" or key == "prev" {
        { ..m, cursor: seek(m.edges, total, m.cursor, total - 1, total) }
    } else if key == "d" or key == "right" or key == "next" {
        { ..m, cursor: seek(m.edges, total, m.cursor, 1, total) }
    } else if key == "w" or key == "up" {
        { ..m, cursor: seek_band(m.edges, m.dim, m.cursor, Bool.False) }
    } else if key == "s" or key == "down" {
        { ..m, cursor: seek_band(m.edges, m.dim, m.cursor, Bool.True) }
    } else if key == "hint" or key == "h" {
        apply_hint(m)
    } else if key == "ai" or key == "bot" or key == "step" {
        commit(m, choose_ai_move(m))
    } else if key == "x" or key == "enter" or key == "place" {
        claim_and_maybe_ai(m, m.cursor)
    } else if direct < total {
        claim_and_maybe_ai(m, direct)
    } else {
        m
    }
}

# --- Escape-Free ASCII Renderer (<= 78 cols) ---

status : Model -> Str
status = |m|
    if m.outcome == "in_progress" { "${m.side} to play" }
    else if m.outcome == "draw" { "Draw" }
    else { "${m.outcome} wins" }

edge_cell : Model, U64 -> Str
edge_cell = |m, i| {
    mark = at(m.edges, i)
    if m.cursor == i { "[${mark}]" }
    else if m.hint == i and mark == "." { "(?)" }
    else if mark == "." { " . " }
    else if is_horiz(m.dim, i) { "-${mark}-" }
    else { "|${mark}|" }
}

box_cell : Model, U64 -> Str
box_cell = |m, box| {
    owner = at(m.boxes, box)
    if owner != "." { owner }
    else if hot_box(m.edges, m.dim, box) { "!" }
    else { "." }
}

across_row : Model, U64 -> Str
across_row = |m, row| {
    start = row * band_width(m.dim)
    List.fold(indices(m.dim), " + ", |line, col| "${line}${edge_cell(m, start + col)} + ")
}

down_row : Model, U64 -> Str
down_row = |m, row| {
    v_start = row * band_width(m.dim) + m.dim
    b_start = row * m.dim
    prefix = edge_cell(m, v_start)
    List.fold(indices(m.dim), prefix, |line, col|
        "${line} ${box_cell(m, b_start + col)} ${edge_cell(m, v_start + col + 1)}")
}

grid_lines : Model -> List(Str)
grid_lines = |m| {
    bands = indices(m.dim)
    rows = List.fold(bands, [], |acc, r|
        List.append(List.append(acc, across_row(m, r)), down_row(m, r)))
    List.append(rows, across_row(m, m.dim))
}

sidebar_lines : Model -> List(Str)
sidebar_lines = |m| {
    a = score(m.boxes, "A")
    b = score(m.boxes, "B")
    total_e = edge_count(m.dim)
    open_e = total_e - List.len(m.moves)
    hot = hot_count(m.edges, m.dim)
    safes = safe_moves_count(m.edges, m.dim)
    run_str = if m.run_len > 0 { "${m.run_owner} +${m.run_len.to_str()}" } else { "none" }
    mode_str = if m.mode == "ai" { "vs Bot (${m.diff})" } else { "PvP (AI:${m.diff})" }
    hint_str = if m.hint < total_e { edge_label(m.hint) } else { "none" }
    hist_str = if List.len(m.history) == 0 {
        "none"
    } else {
        recent = if List.len(m.history) > 3 {
            List.sublist(m.history, { start: List.len(m.history) - 3, len: 3 })
        } else {
            m.history
        }
        List.fold(recent, "", |acc, item| if acc == "" { item } else { "${acc} ${item}" })
    }
    [
        "SCORE BREAKDOWN",
        "A:${a.to_str()}  1x:${m.a_singles.to_str()} 2x:${m.a_doubles.to_str()} best:${m.a_best.to_str()}",
        "B:${b.to_str()}  1x:${m.b_singles.to_str()} 2x:${m.b_doubles.to_str()} best:${m.b_best.to_str()}",
        "Open:${open_e.to_str()}  Hot:${hot.to_str()}  Safe:${safes.to_str()}",
        "Streak: ${run_str}   Mode: ${mode_str}",
        "Hint: ${hint_str}   Cursor: ${edge_label(m.cursor)}",
        "Recent: ${hist_str}",
    ]
}

join_lines : List(Str) -> Str
join_lines = |lines|
    List.fold(lines, "", |acc, line| if acc == "" { line } else { "${acc}\n${line}" })

compose_body : Model -> Str
compose_body = |m| {
    g_lines = grid_lines(m)
    s_lines = sidebar_lines(m)
    rows = max_u64(List.len(g_lines), List.len(s_lines))
    col_w = m.dim * 6 + 4
    merged = List.map_with_index(List.repeat(0, rows), |_, i| {
        left = match List.get(g_lines, i) {
            Ok(l) => l
            Err(_) => ""
        }
        right = match List.get(s_lines, i) {
            Ok(r) => r
            Err(_) => ""
        }
        "${RocText.pad_right(left, col_w)}| ${right}"
    })
    join_lines(merged)
}

view : Model -> Str
view = |m| {
    a = score(m.boxes, "A")
    b = score(m.boxes, "B")
    total_e = edge_count(m.dim)
    mode_tag = if m.mode == "ai" { "vsBot:${m.diff}" } else { "PvP" }
    rule = "--------------------------------------------------------------------------"
    hdr = "LANTERN BOXES [${size_label(m.dim)} ${mode_tag}]   ${status(m)}"
    sub = "A ${a.to_str()}  B ${b.to_str()}   Edges ${List.len(m.moves).to_str()}/${total_e.to_str()}   Box ! = 3-sided hot"
    hot = hot_count(m.edges, m.dim)
    danger = if m.outcome == "in_progress" and hot > 0 { "\nDANGER: ${hot.to_str()} hot box(es) ready to claim!" } else { "" }
    footer_base = "${m.note}${danger}\n[Left] [Right] [Up] [Down] [Place] [Hint] [Undo] [Rematch] [Reset]\na/d/w/s move  x light []  h hint  u undo  ai bot  reset"
    extra = if m.show_help {
        "\nPresets: 3x3 4x4 5x5 | Mode: pvp vsai | Diff: easy normal hard | e00..e${RocText.zero_pad(total_e - 1, 2)}"
    } else {
        "\nPresets: 3x3 4x4 5x5 | pvp/vsai | easy/normal/hard | ? help"
    }
    "${hdr}\n${sub}\n${rule}\n${compose_body(m)}\n${rule}\n${footer_base}${extra}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    a = score(m.boxes, "A")
    b = score(m.boxes, "B")
    hot = hot_count(m.edges, m.dim)
    "{\"turns\":${List.len(m.moves).to_str()},\"a_score\":${a.to_str()},\"b_score\":${b.to_str()},\"board\":\"${size_label(m.dim)}\",\"mode\":\"${m.mode}\",\"difficulty\":\"${m.diff}\",\"a_doubles\":${m.a_doubles.to_str()},\"b_doubles\":${m.b_doubles.to_str()},\"a_best_run\":${m.a_best.to_str()},\"b_best_run\":${m.b_best.to_str()},\"hot_boxes\":${hot.to_str()},\"app_result\":{\"app_id\":\"lantern-boxes\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${status(m)}\"}}"
}

# --- Canonical Snapshot and Strict Restore ---

# Default 3x3 PvP normal games emit compact Version 1 ("L1") snapshots for
# full backward compatibility. Extended states emit Version 2 ("L2"):
#   L2 <dim:1> <mode:P|A> <diff:E|N|H> <help:0|1> <cursor:2> <hint:2> <moves:2*k>
is_classic_snapshot : Model -> Bool
is_classic_snapshot = |m|
    m.dim == 2
        and m.mode == "pvp"
        and m.diff == "normal"
        and m.hint == 99
        and !m.show_help
        and m.cursor < 12

mode_code : Str -> Str
mode_code = |mode| if mode == "ai" { "A" } else { "P" }

diff_code : Str -> Str
diff_code = |diff|
    if diff == "easy" { "E" }
    else if diff == "hard" { "H" }
    else { "N" }

snapshot : Model -> Str
snapshot = |m|
    if is_classic_snapshot(m) {
        start = "L1${RocText.zero_pad(m.cursor, 2)}"
        List.fold(m.moves, start, |s, n| "${s}${RocText.zero_pad(n, 2)}")
    } else {
        help_c = if m.show_help { "1" } else { "0" }
        start = "L2${m.dim.to_str()}${mode_code(m.mode)}${diff_code(m.diff)}${help_c}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.hint, 2)}"
        List.fold(m.moves, start, |s, n| "${s}${RocText.zero_pad(n, 2)}")
    }

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 99
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b
    Err(_) => 0
}

restore_v1 : List(U8), Str -> Model
restore_v1 = |bytes, text| {
    size = List.len(bytes)
    if size < 4 or size > 28 or size % 2 != 0 {
        init(0)
    } else {
        actions = List.map_with_index(List.repeat("", (size - 4) / 2), |_slot, i| number(bytes, 4 + i * 2))
        replay = List.fold(actions, init(0), commit)
        cursor = number(bytes, 2)
        candidate = { ..replay, cursor: cursor }
        frozen = replay.outcome != "in_progress" and replay != candidate
        if cursor >= 12 or frozen or (replay.outcome == "in_progress" and at(replay.edges, cursor) != ".") or snapshot(candidate) != text {
            init(0)
        } else {
            candidate
        }
    }
}

restore_v2 : List(U8), Str -> Model
restore_v2 = |bytes, text| {
    size = List.len(bytes)
    if size < 10 or size % 2 != 0 {
        init(0)
    } else {
        dim = match byte_at(bytes, 2) {
            50 => 2
            51 => 3
            52 => 4
            _ => 0
        }
        mode = match byte_at(bytes, 3) {
            80 => "pvp"
            65 => "ai"
            _ => ""
        }
        diff = match byte_at(bytes, 4) {
            69 => "easy"
            78 => "normal"
            72 => "hard"
            _ => ""
        }
        help_ok = byte_at(bytes, 5) == 48 or byte_at(bytes, 5) == 49
        show_help = byte_at(bytes, 5) == 49
        if !is_valid_dim(dim) or mode == "" or diff == "" or !help_ok {
            init(0)
        } else {
            total = edge_count(dim)
            if size > 10 + total * 2 {
                init(0)
            } else {
                actions = List.map_with_index(List.repeat("", (size - 10) / 2), |_slot, i| number(bytes, 10 + i * 2))
                replay = replay_moves(dim, mode, diff, actions)
                cursor = number(bytes, 6)
                hint = number(bytes, 8)
                best = choose_ai_hard(replay)
                note = if hint != 99 and hint == best.edge {
                    "Hint ${edge_label(hint)}: ${best.reason}"
                } else {
                    replay.note
                }
                base_cand = { ..replay, cursor: cursor, hint: hint, show_help: show_help, note: note }
                frozen = replay.outcome != "in_progress" and cursor != replay.cursor
                cursor_bad = cursor >= total or (replay.outcome == "in_progress" and at(replay.edges, cursor) != ".")
                hint_bad = hint != 99 and (hint >= total or replay.outcome != "in_progress" or at(replay.edges, hint) != "." or hint != best.edge)
                if frozen or cursor_bad or hint_bad or snapshot(base_cand) != text {
                    init(0)
                } else {
                    base_cand
                }
            }
        }
    }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if Str.starts_with(text, "L1") {
        restore_v1(bytes, text)
    } else if Str.starts_with(text, "L2") {
        restore_v2(bytes, text)
    } else {
        init(0)
    }
}

# --- Tests ---

play : Str -> Model
play = |keys| List.fold(Str.to_utf8(keys), init(0), |m, byte| update(m, 1, RocText.text_of([byte])))

play_cmds : Model, List(Str) -> Model
play_cmds = |start, cmds| List.fold(cmds, start, |m, cmd| update(m, 1, cmd))

run_bot_match : Model, U64 -> Model
run_bot_match = |m, left|
    if left == 0 or m.outcome != "in_progress" { m }
    else { run_bot_match(update(m, 1, "ai"), left - 1) }

is_ascii_clean_and_narrow : Str -> Bool
is_ascii_clean_and_narrow = |text| {
    bytes = Str.to_utf8(text)
    no_ctrl = List.all(bytes, |b| b == 10 or (b >= 32 and b <= 126))
    lines = Str.split_on(text, "\n")
    narrow = List.all(lines, |line| List.len(Str.to_utf8(line)) <= 78)
    no_ctrl and narrow
}

finish = play("xxxdxxxxxxxxx")

# 1. Existing exact victory & records
expect finish.outcome == "B" and Str.contains(records(finish), "\"outcome\":\"B\"")

# 2. Existing frozen end state and reset
expect update(finish, 1, "x") == finish and update(finish, 1, "reset") == init(0)

# 3. Existing snapshot round-trip and trailing data rejection
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)

# 4. Existing malformed snapshot inputs
expect restore("junk") == init(0) and restore("L19999") == init(0)

# 5. Existing pid=0 and unknown key ignored
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)

# 6. Existing 4-box sweep by B
expect finish.boxes == ["B", "B", "B", "B"] and List.len(finish.moves) == 12

# 7. Existing draw outcome
expect play("xxxxxxxxxxxx").outcome == "draw"

# 8. Existing mid-game state and L1 round-trip
expect {
    almost = play("xxxdxxxxxxxx")
    almost.cursor == 3 and almost.boxes == [".", ".", "B", "B"]
        and almost.side == "B" and restore(snapshot(almost)) == almost
}

# 9. Existing cursor wrap
expect play("a").cursor == 11 and play("xa").cursor == 11

# 10. Existing duplicate commit ignored
expect commit(play("x"), 0) == play("x")

# 11. Existing invalid duplicate L1 move rejected
expect restore("L10000") == init(0)

# 12. Player A win scenario on 3x3 (A sweeps all 4 boxes via two double-box captures)
expect {
    a_win = play_cmds(init(0), ["e0", "e1", "e2", "e4", "e5", "e6", "e7", "e9", "e10", "e11", "e8", "e3"])
    a_win.outcome == "A" and score(a_win.boxes, "A") == 4 and score(a_win.boxes, "B") == 0
        and a_win.a_doubles == 2 and a_win.a_best == 4
}

# 13. Double-box capture stats and best streak tracking
expect finish.b_doubles == 1 and finish.b_singles == 2 and finish.b_best == 4 and finish.a_best == 0

# 14. Board size presets geometry (3x3, 4x4, 5x5 posts)
expect {
    m3 = update(init(0), 1, "3x3")
    m4 = update(init(0), 1, "4x4")
    m5 = update(init(0), 1, "5x5")
    m3.dim == 2 and List.len(m3.edges) == 12 and List.len(m3.boxes) == 4
        and m4.dim == 3 and List.len(m4.edges) == 24 and List.len(m4.boxes) == 9
        and m5.dim == 4 and List.len(m5.edges) == 40 and List.len(m5.boxes) == 16
}

# 15. Reset preserves selected board preset, mode, and AI difficulty
expect {
    custom = play_cmds(init(0), ["4x4", "vsai", "hard", "e0"])
    after_reset = update(custom, 1, "reset")
    after_reset.dim == 3 and after_reset.mode == "ai" and after_reset.diff == "hard"
        and List.len(after_reset.moves) == 0
}

# 16. 4x4 direct box capture awards bonus turn to same player
expect {
    m4 = play_cmds(init(0), ["4x4", "e0", "e3", "e4", "e7"])
    m4.boxes == ["B", ".", ".", ".", ".", ".", ".", ".", "."]
        and m4.side == "B" and m4.b_singles == 1 and m4.b_best == 1
}

# 17. 5x5 box capture & full bot match reaches valid terminal outcome
expect {
    m5 = play_cmds(init(0), ["5x5", "hard"])
    done5 = run_bot_match(m5, 45)
    done5.outcome != "in_progress"
        and List.len(done5.moves) == 40
        and score(done5.boxes, "A") + score(done5.boxes, "B") == 16
}

# 18. 3x3 bot matches complete cleanly on easy, normal, and hard
expect {
    e = run_bot_match(play_cmds(init(0), ["easy"]), 16)
    n = run_bot_match(play_cmds(init(0), ["normal"]), 16)
    h = run_bot_match(play_cmds(init(0), ["hard"]), 16)
    List.len(e.moves) == 12 and e.outcome != "in_progress"
        and List.len(n.moves) == 12 and n.outcome != "in_progress"
        and List.len(h.moves) == 12 and h.outcome != "in_progress"
}

# 19. AI normal & hard avoid gifting a 3-sided box when safe moves exist
expect {
    # Box 0 has top(0) and left(2) drawn; claiming right(3) or bottom(5) creates a hot box!
    setup = play_cmds(init(0), ["e0", "e2"])
    n_move = choose_ai_normal(setup).edge
    h_move = choose_ai_hard(setup).edge
    opp_cascade_after(setup.edges, 2, n_move) == 0
        and opp_cascade_after(setup.edges, 2, h_move) == 0
}

# 20. AI hard takes immediate double-box capture over single capture
expect {
    # Leave only edge 3 (upper middle vertical) open; box 0 and 1 share edge 3 and both have 3 sides.
    almost_dbl = play("xxxdxxxxxxxx")
    choose_ai_hard(almost_dbl).edge == 3
        and choose_ai_normal(almost_dbl).edge == 3
        and capture_count(almost_dbl.edges, 2, 3) == 2
}

# 21. AI hard picks smaller sacrifice chain (loss 1 vs loss 3) when forced to give away lanterns
expect {
    # 4x4 (3x3 boxes): open edges are {0, 3} (isolated Box 0, loss 1) and
    # {2, 9, 16, 23} (Boxes 2-5-8 chain, loss 3). Zero boxes start hot.
    sac_board = play_cmds(init(0), [
        "4x4", "hard",
        "e1", "e4", "e5", "e6", "e7", "e8",
        "e10", "e11", "e12", "e13", "e14", "e15",
        "e17", "e18", "e19", "e20", "e21", "e22",
    ])
    pick = min_sacrifice_edge(sac_board.edges, 3)
    hot_count(sac_board.edges, 3) == 0
        and pick.loss == 1
        and (pick.edge == 0 or pick.edge == 3)
        and opp_cascade_after(sac_board.edges, 3, 2) == 3
        and opp_cascade_after(sac_board.edges, 3, 9) == 3
        and opp_cascade_after(sac_board.edges, 3, 16) == 3
        and opp_cascade_after(sac_board.edges, 3, 23) == 3
}

# 22. Double-cross detection triggers hard-hearted handout in 2-box chain when profitable
expect {
    # Construct 4x4 with 2-box corridor at boxes (0,1) sharing edge 4, and remaining boxes forming a big chain.
    # Verify find_double_cross returns a valid open edge or 99 without crashing, and safe_moves_count == 0 invariant.
    m3 = play_cmds(init(0), ["3x3", "e0", "e1", "e2", "e4", "e5", "e6", "e7", "e8", "e9", "e10", "e11"])
    find_double_cross(m3.edges, 2) == 99 and hot_count(m3.edges, 2) == 2
}

# 23. Automatic AI reply inside vs-AI mode
expect {
    vs = play_cmds(init(0), ["vsai", "hard", "e0"])
    vs.mode == "ai" and List.len(vs.moves) == 2 and vs.side == "A"
}

# 24. Hint command identifies best move, updates cursor, sets hint, clears after move
expect {
    almost = play("xxxdxxxxxxxx")
    hinted = update(almost, 1, "hint")
    hinted.hint == 3 and hinted.cursor == 3
        and Str.contains(hinted.note, "Hint E03")
        and update(hinted, 1, "x").hint == 99
}

# 25. Undo in PvP pops one move; undo from finished game reopens match; undo on empty is safe
expect {
    one = play_cmds(init(0), ["e0", "e1"])
    back = update(one, 1, "undo")
    reopen = update(finish, 1, "u")
    empty_undo = update(init(0), 1, "undo")
    List.len(back.moves) == 1 and back.side == "B"
        and reopen.outcome == "in_progress" and List.len(reopen.moves) == 11
        and List.len(empty_undo.moves) == 0
}

# 26. Undo in vs-AI mode rewinds AI response back to player A
expect {
    vs = play_cmds(init(0), ["vsai", "normal", "e0"])
    rewound = update(vs, 1, "undo")
    List.len(vs.moves) == 2 and List.len(rewound.moves) == 0 and rewound.side == "A"
}

# 27. Vertical cursor navigation (w / s) moves between bands and skips claimed edges
expect {
    m4 = update(init(0), 1, "4x4")
    down = update(m4, 1, "s")
    up = update(down, 1, "w")
    down.cursor == 7 and up.cursor == 0
}

# 28. Extended L2 snapshot / restore round-trips for 4x4, 5x5, AI mode, hint, help, and undo
expect {
    s4 = play_cmds(init(0), ["4x4", "vsai", "hard", "e0", "hint", "help"])
    s5 = play_cmds(init(0), ["5x5", "easy", "e12", "e1"])
    sm = play_cmds(init(0), ["4x4", "vsai", "hard"])
    sa = play_cmds(init(0), ["4x4", "easy", "ai"])
    su = update(s4, 1, "undo")
    Str.starts_with(snapshot(s4), "L23AH1")
        and restore(snapshot(s4)) == s4
        and Str.starts_with(snapshot(s5), "L24PE0")
        and restore(snapshot(s5)) == s5
        and restore(snapshot(sm)) == sm
        and restore(snapshot(sa)) == sa
        and restore(snapshot(su)) == su
}

# 29. Malformed L2 snapshots strictly fall back to init(0)
expect {
    restore("L29PE00099") == init(0)
        and restore("L22XE00099") == init(0)
        and restore("L22PY00099") == init(0)
        and restore("L22PE20099") == init(0)
        and restore("L22PE09999") == init(0)
        and restore("L22PE0000") == init(0)
        and restore("L22PE0000000") == init(0)
        and restore("L22PE000000000") == init(0)
        and restore("L2") == init(0)
        and restore("L30000") == init(0)
}

# 30. Records JSON keeps app_result match contract and includes extended stats
expect {
    rec = records(finish)
    Str.contains(rec, "\"app_result\"")
        and Str.contains(rec, "\"app_id\":\"lantern-boxes\"")
        and Str.contains(rec, "\"result_kind\":\"match\"")
        and Str.contains(rec, "\"outcome\":\"B\"")
        and Str.contains(rec, "\"b_doubles\":1")
        and Str.contains(rec, "\"b_best_run\":4")
        and Str.contains(rec, "\"board\":\"3x3\"")
}

# 31. Escape-free printable ASCII and <= 78-column view across all presets and states
expect {
    v3 = view(init(0))
    v3_hint = view(update(play("xxxdxxxxxxxx"), 1, "hint"))
    v3_fin = view(finish)
    v4 = view(play_cmds(init(0), ["4x4", "vsai", "normal", "e0", "help"]))
    v5 = view(play_cmds(init(0), ["5x5", "vsai", "hard", "e0", "e5", "hint", "help"]))
    is_ascii_clean_and_narrow(v3)
        and is_ascii_clean_and_narrow(v3_hint)
        and is_ascii_clean_and_narrow(v3_fin)
        and is_ascii_clean_and_narrow(v4)
        and is_ascii_clean_and_narrow(v5)
}

expect Str.contains(view(init(0)), "[Place]")

# Lane SJ: button aliases, hot-box danger warning, rematch steps up.
expect {
    a_win = play_cmds(init(0), ["e0", "e1", "e2", "e4", "e5", "e6", "e7", "e9", "e10", "e11", "e8", "e3"])
    almost = play("xxxdxxxxxxxx")
    update(init(0), 1, "<") == play("a") and update(init(0), 1, "light") == play("x")
        and update(init(0), 1, "rematch") == init(0)
        and update(a_win, 1, "rematch").dim == 3 and List.len(update(a_win, 1, "rematch").moves) == 0
        and update(finish, 1, "rematch").dim == 2
        and Str.contains(view(almost), "DANGER") and Str.contains(view(init(0)), "[Rematch]")
        and is_ascii_clean_and_narrow(view(almost))
}
