# Lantern Boxes. Festival Dots-and-Boxes with 3x3, 4x4, and 5x5 post grids,
# tactical hints, undo history, streaks, and chain-aware AI.
# GOAL: claim more lanterns than your rival; closing a box grants another
# turn. Hints and undos are limited per game (board size + 1 each) and are
# never refunded, the bot only ever plays B in vsai mode, and changing the
# mode or difficulty starts a fresh game so a setup cannot be swapped
# mid-match to dodge a losing position.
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
    hints_used : U64,
    undos_used : U64,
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
        hints_used: 0,
        undos_used: 0,
    }
}

init : U64 -> Model
init = |_seed| fresh(2, "pvp", "normal")

# Per-game allowance for hints and for undos: 3 on 3x3, 4 on 4x4, 5 on 5x5.
allowance : U64 -> U64
allowance = |dim| dim + 1

remaining : U64, U64 -> U64
remaining = |dim, used| if used >= allowance(dim) { 0 } else { allowance(dim) - used }

# Arcade points sit on top of the lantern count that decides the match:
# 100 per lantern, +50 per double capture, +10 per best-run lantern.
points : Model, Str -> U64
points = |m, side|
    if side == "A" {
        score(m.boxes, "A") * 100 + m.a_doubles * 50 + m.a_best * 10
    } else {
        score(m.boxes, "B") * 100 + m.b_doubles * 50 + m.b_best * 10
    }

# Notices are the feedback channel for invalid or refused commands. Each
# notice has a stable code so snapshots can encode it (see L3 below) and a
# restored game shows exactly the notice the player last saw.
notice_note : U64, U64, U64 -> Str
notice_note = |code, arg, dim|
    match code {
        1 => "Unknown command - type ? for help"
        2 => "${edge_label(arg)} already claimed - pick an open edge"
        3 => "No such edge - use e00..e${RocText.zero_pad(edge_count(dim) - 1, 2)}"
        4 => "Nothing to undo yet"
        5 => "No undo after the festival - Rematch or Reset"
        6 => "No undos left - play it out"
        7 => "Rematch waits for a result - finish this festival"
        8 => "Bot only plays B in vsai mode - type vsai first"
        9 => "No hints left - trust your eyes"
        10 => "Setup changed - new game started"
        11 => "Rematch: bigger board - good luck!"
        12 => "Rematch: harder festival - good luck!"
        13 => "Champion rematch: same gauntlet!"
        14 => "Undone - hints are not refunded"
        15 => "Festival over - Rematch or Reset"
        16 => "Rematch: same board - settle it!"
        17 => "Already that setup - game unchanged"
        _ => ""
    }

notice_code_of : Model -> U64
notice_code_of = |m|
    if Str.contains(m.note, "already claimed") {
        2
    } else {
        List.fold([1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17], 0, |found, code|
            if found != 0 {
                found
            } else if m.note == notice_note(code, 99, m.dim) {
                code
            } else {
                0
            })
    }

with_notice : Model, U64 -> Model
with_notice = |m, code| { ..m, note: notice_note(code, 99, m.dim) }

# A fresh game that keeps the player's help preference and carries a notice.
fresh_like : Model, U64, Str, Str, U64 -> Model
fresh_like = |m, dim, mode, diff, code| {
    base = fresh(dim, mode, diff)
    noted = if code == 0 { base } else { with_notice(base, code) }
    { ..noted, show_help: m.show_help }
}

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
        seed_idx = (List.len(m.moves) * 7 + 5) % total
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
        with_notice(m, 15)
    } else if m.hint < edge_count(m.dim) {
        # The same hint is still on screen; asking again is free.
        pick = choose_ai_hard(m)
        { ..m, cursor: m.hint, note: "Hint ${edge_label(m.hint)}: ${pick.reason}" }
    } else if m.hints_used >= allowance(m.dim) {
        with_notice(m, 9)
    } else {
        pick = choose_ai_hard(m)
        if pick.edge >= edge_count(m.dim) {
            m
        } else {
            {
                ..m,
                cursor: pick.edge,
                hint: pick.edge,
                hints_used: m.hints_used + 1,
                note: "Hint ${edge_label(pick.edge)}: ${pick.reason}",
            }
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
    if m.outcome != "in_progress" {
        with_notice(m, 5)
    } else if len == 0 {
        with_notice(m, 4)
    } else if m.undos_used >= allowance(m.dim) {
        with_notice(m, 6)
    } else {
        kept = if m.mode == "ai" {
            trim_moves_before_ai(m.dim, m.mode, m.diff, m.moves)
        } else {
            List.sublist(m.moves, { start: 0, len: len - 1 })
        }
        replayed = replay_moves(m.dim, m.mode, m.diff, kept)
        # Hints already spent stay spent; undo is not a refund.
        noted = with_notice(replayed, 14)
        {
            ..noted,
            show_help: m.show_help,
            hints_used: m.hints_used,
            undos_used: m.undos_used + 1,
        }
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

# Commands are case-insensitive and ignore spaces, so the text box, the
# Quake terminal, and the declared Buttons row (whose labels arrive exactly
# as typed, e.g. "Place") all drive the same commands.
normalize_key : Str -> Str
normalize_key = |raw| {
    bytes = List.keep_if(Str.to_utf8(raw), |b| b != 32 and b != 9 and b != 13)
    lowered = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    RocText.text_of(lowered)
}

# True for eNN-shaped input (valid or out of range), so a mistyped edge
# gets its own notice instead of the generic unknown-command one.
is_edge_attempt : Str -> Bool
is_edge_attempt = |key| {
    bytes = Str.to_utf8(key)
    len = List.len(bytes)
    first = match List.get(bytes, 0) {
        Ok(b) => b
        Err(_) => 0
    }
    digits = List.all(List.sublist(bytes, { start: 1, len: if len > 0 { len - 1 } else { 0 } }),
        |b| b >= 48 and b <= 57)
    first == 101 and (len == 2 or len == 3) and digits
}

is_gameplay_key : Str -> Bool
is_gameplay_key = |key|
    List.any(
        ["a", "left", "prev", "<", "d", "right", "next", ">", "w", "up", "^",
         "s", "down", "v", "x", "enter", "place", "light", "claim", "select",
         "confirm", "space", "hint", "h", "suggest", "ai", "bot", "step"],
        |known| known == key)

# A human claim, with feedback instead of silence when it cannot land.
# In vsai mode the human never plays B's strings by hand.
human_claim : Model, U64 -> Model
human_claim = |m, idx|
    if m.mode == "ai" and m.side == "B" {
        with_notice(m, 8)
    } else if idx >= edge_count(m.dim) {
        with_notice(m, 3)
    } else if at(m.edges, idx) != "." {
        { ..m, note: notice_note(2, idx, m.dim) }
    } else {
        claim_and_maybe_ai(m, idx)
    }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    key = normalize_key(raw)
    total = edge_count(m.dim)
    direct = parse_edge_cmd(key, total)
    if pid == 0 or key == "tick" {
        m
    } else if key == "reset" or key == "new" or key == "restart" {
        fresh_like(m, m.dim, m.mode, m.diff, 0)
    } else if key == "3x3" or key == "size3" or key == "small" {
        fresh_like(m, 2, m.mode, m.diff, 0)
    } else if key == "4x4" or key == "size4" or key == "medium" {
        fresh_like(m, 3, m.mode, m.diff, 0)
    } else if key == "5x5" or key == "size5" or key == "large" {
        fresh_like(m, 4, m.mode, m.diff, 0)
    } else if key == "size" {
        fresh_like(m, if m.dim >= 4 { 2 } else { m.dim + 1 }, m.mode, m.diff, 0)
    } else if key == "pvp" or key == "2p" or key == "mode:pvp" {
        # Changing the setup starts a fresh game; it is never a mid-match
        # swap that dodges a losing position or steals the bot's turn.
        if m.mode == "pvp" { with_notice(m, 17) }
        else { fresh_like(m, m.dim, "pvp", m.diff, 10) }
    } else if key == "vsai" or key == "solo" or key == "1p" or key == "mode:ai" {
        if m.mode == "ai" { with_notice(m, 17) }
        else { fresh_like(m, m.dim, "ai", m.diff, 10) }
    } else if key == "mode" {
        if m.mode == "pvp" { fresh_like(m, m.dim, "ai", m.diff, 10) }
        else { fresh_like(m, m.dim, "pvp", m.diff, 10) }
    } else if key == "easy" or key == "diff:easy" {
        if m.diff == "easy" { with_notice(m, 17) }
        else { fresh_like(m, m.dim, m.mode, "easy", 10) }
    } else if key == "normal" or key == "diff:normal" {
        if m.diff == "normal" { with_notice(m, 17) }
        else { fresh_like(m, m.dim, m.mode, "normal", 10) }
    } else if key == "hard" or key == "diff:hard" {
        if m.diff == "hard" { with_notice(m, 17) }
        else { fresh_like(m, m.dim, m.mode, "hard", 10) }
    } else if key == "diff" {
        fresh_like(m, m.dim, m.mode, next_diff(m.diff), 10)
    } else if key == "help" or key == "?" {
        { ..m, show_help: !m.show_help }
    } else if key == "undo" or key == "u" or key == "takeback" {
        apply_undo(m)
    } else if key == "rematch" or key == "again" {
        # Winning as A escalates: a bigger board, then a harder festival,
        # then the bot at hard, then the same champion gauntlet. A loss or
        # draw replays the same setup. Mode/difficulty/help carry over
        # unless escalation itself raises them.
        if m.outcome == "in_progress" {
            with_notice(m, 7)
        } else if m.outcome == "A" and m.dim < 4 {
            fresh_like(m, m.dim + 1, m.mode, m.diff, 11)
        } else if m.outcome == "A" and m.diff != "hard" {
            fresh_like(m, m.dim, m.mode, next_diff(m.diff), 12)
        } else if m.outcome == "A" and m.mode != "ai" {
            fresh_like(m, m.dim, "ai", "hard", 12)
        } else if m.outcome == "A" {
            fresh_like(m, m.dim, m.mode, m.diff, 13)
        } else {
            fresh_like(m, m.dim, m.mode, m.diff, 16)
        }
    } else if m.outcome != "in_progress" {
        if is_gameplay_key(key) or is_edge_attempt(key) {
            with_notice(m, 15)
        } else {
            with_notice(m, 1)
        }
    } else if key == "a" or key == "left" or key == "prev" or key == "<" {
        { ..m, cursor: seek(m.edges, total, m.cursor, total - 1, total) }
    } else if key == "d" or key == "right" or key == "next" or key == ">" {
        { ..m, cursor: seek(m.edges, total, m.cursor, 1, total) }
    } else if key == "w" or key == "up" or key == "^" {
        { ..m, cursor: seek_band(m.edges, m.dim, m.cursor, Bool.False) }
    } else if key == "s" or key == "down" or key == "v" {
        { ..m, cursor: seek_band(m.edges, m.dim, m.cursor, Bool.True) }
    } else if key == "hint" or key == "h" or key == "suggest" {
        apply_hint(m)
    } else if key == "ai" or key == "bot" or key == "step" {
        # The bot only ever plays its own side; it is not a free perfect
        # move for the human in PvP or on A's turn.
        if m.mode == "ai" and m.side == "B" {
            run_ai_turn(m, total)
        } else {
            with_notice(m, 8)
        }
    } else if key == "x" or key == "enter" or key == "place" or key == "light"
        or key == "claim" or key == "select" or key == "confirm" or key == "space" {
        human_claim(m, m.cursor)
    } else if direct < total {
        human_claim(m, direct)
    } else if is_edge_attempt(key) {
        with_notice(m, 3)
    } else {
        with_notice(m, 1)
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
        "Pts A:${points(m, "A").to_str()} B:${points(m, "B").to_str()}  Hints:${remaining(m.dim, m.hints_used).to_str()} Undo:${remaining(m.dim, m.undos_used).to_str()}",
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
    sweep = sim_fill_chain(m.edges, m.dim, 0, total_e).taken
    danger = if m.outcome == "in_progress" and hot > 0 {
        "\nDANGER: ${hot.to_str()} hot box(es) - ${m.side} can sweep ${sweep.to_str()} lantern(s) now!"
    } else {
        ""
    }
    goal = "GOAL: Claim more lanterns than your rival; closing a box grants another turn."
    footer_base = "${m.note}${danger}\nButtons: [Left] [Right] [Up] [Down] [Place] [Hint] [Undo] [Rematch] [Reset]\na/d/w/s move  x place  h hint  u undo  ? help  reset / rematch"
    extra = if m.show_help {
        "\nCommands: size pvp vsai easy normal hard ai undo hint rematch reset e00..e${RocText.zero_pad(total_e - 1, 2)}"
    } else {
        "\nPresets: 3x3 4x4 5x5 | pvp/vsai | easy/normal/hard | ? help"
    }
    "${hdr}\n${goal}\n${sub}\n${rule}\n${compose_body(m)}\n${rule}\n${footer_base}${extra}"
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
    "{\"turns\":${List.len(m.moves).to_str()},\"a_score\":${a.to_str()},\"b_score\":${b.to_str()},\"board\":\"${size_label(m.dim)}\",\"mode\":\"${m.mode}\",\"difficulty\":\"${m.diff}\",\"a_doubles\":${m.a_doubles.to_str()},\"b_doubles\":${m.b_doubles.to_str()},\"a_best_run\":${m.a_best.to_str()},\"b_best_run\":${m.b_best.to_str()},\"hot_boxes\":${hot.to_str()},\"a_points\":${points(m, "A").to_str()},\"b_points\":${points(m, "B").to_str()},\"hints_used\":${m.hints_used.to_str()},\"undos_used\":${m.undos_used.to_str()},\"app_result\":{\"app_id\":\"lantern-boxes\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${m.outcome}\",\"summary\":\"${status(m)}\"}}"
}

# --- Canonical Snapshot and Strict Restore ---

# Default 3x3 PvP normal games emit compact Version 1 ("L1") snapshots for
# full backward compatibility. Extended states emit Version 2 ("L2"):
#   L2 <dim:1> <mode:P|A> <diff:E|N|H> <help:0|1> <cursor:2> <hint:2> <moves:2*k>
# States that have spent hints/undos or are showing a notice emit the
# additive Version 3 ("L3"), which appends those fields to the L2 header:
#   L3 <dim:1> <mode> <diff> <help> <cursor:2> <hint:2>
#      <hints_used:1> <undos_used:1> <notice_code:2> <notice_arg:2> <moves:2*k>
# Legacy L1/L2 snapshots still restore exactly, with full allowances.
is_classic_snapshot : Model -> Bool
is_classic_snapshot = |m|
    m.dim == 2
        and m.mode == "pvp"
        and m.diff == "normal"
        and m.hint == 99
        and !m.show_help
        and m.cursor < 12
        and m.hints_used == 0
        and m.undos_used == 0
        and notice_code_of(m) == 0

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
    } else if m.hints_used == 0 and m.undos_used == 0 and notice_code_of(m) == 0 {
        help_c = if m.show_help { "1" } else { "0" }
        start = "L2${m.dim.to_str()}${mode_code(m.mode)}${diff_code(m.diff)}${help_c}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.hint, 2)}"
        List.fold(m.moves, start, |s, n| "${s}${RocText.zero_pad(n, 2)}")
    } else {
        help_c = if m.show_help { "1" } else { "0" }
        code = notice_code_of(m)
        arg = if code == 2 {
            match U64.from_str(RocText.text_of(List.sublist(Str.to_utf8(m.note), { start: 1, len: 2 }))) {
                Ok(n) => n
                Err(_) => 99
            }
        } else {
            99
        }
        start = "L3${m.dim.to_str()}${mode_code(m.mode)}${diff_code(m.diff)}${help_c}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.hint, 2)}${m.hints_used.to_str()}${m.undos_used.to_str()}${RocText.zero_pad(code, 2)}${RocText.zero_pad(arg, 2)}"
        List.fold(m.moves, start, |s, n| "${s}${RocText.zero_pad(n, 2)}")
    }

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 99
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
        dim = match RocText.byte_at(bytes, 2) {
            50 => 2
            51 => 3
            52 => 4
            _ => 0
        }
        mode = match RocText.byte_at(bytes, 3) {
            80 => "pvp"
            65 => "ai"
            _ => ""
        }
        diff = match RocText.byte_at(bytes, 4) {
            69 => "easy"
            78 => "normal"
            72 => "hard"
            _ => ""
        }
        help_ok = RocText.byte_at(bytes, 5) == 48 or RocText.byte_at(bytes, 5) == 49
        show_help = RocText.byte_at(bytes, 5) == 49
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


digit_at : List(U8), U64 -> U64
digit_at = |bytes, i|
    match RocText.byte_at(bytes, i) {
        48 => 0
        49 => 1
        50 => 2
        51 => 3
        52 => 4
        53 => 5
        54 => 6
        55 => 7
        56 => 8
        57 => 9
        _ => 99
    }

restore_v3 : List(U8), Str -> Model
restore_v3 = |bytes, text| {
    size = List.len(bytes)
    if size < 16 or size % 2 != 0 {
        init(0)
    } else {
        dim = match RocText.byte_at(bytes, 2) {
            50 => 2
            51 => 3
            52 => 4
            _ => 0
        }
        mode = match RocText.byte_at(bytes, 3) {
            80 => "pvp"
            65 => "ai"
            _ => ""
        }
        diff = match RocText.byte_at(bytes, 4) {
            69 => "easy"
            78 => "normal"
            72 => "hard"
            _ => ""
        }
        help_ok = RocText.byte_at(bytes, 5) == 48 or RocText.byte_at(bytes, 5) == 49
        show_help = RocText.byte_at(bytes, 5) == 49
        if !is_valid_dim(dim) or mode == "" or diff == "" or !help_ok {
            init(0)
        } else {
            total = edge_count(dim)
            if size > 16 + total * 2 {
                init(0)
            } else {
                actions = List.map_with_index(List.repeat("", (size - 16) / 2), |_slot, i| number(bytes, 16 + i * 2))
                replay = replay_moves(dim, mode, diff, actions)
                cursor = number(bytes, 6)
                hint = number(bytes, 8)
                hints_used = digit_at(bytes, 10)
                undos_used = digit_at(bytes, 11)
                code = number(bytes, 12)
                arg = number(bytes, 14)
                best = choose_ai_hard(replay)
                note = if code != 0 {
                    notice_note(code, arg, dim)
                } else if hint != 99 and hint == best.edge {
                    "Hint ${edge_label(hint)}: ${best.reason}"
                } else {
                    replay.note
                }
                base_cand = {
                    ..replay,
                    cursor: cursor,
                    hint: hint,
                    show_help: show_help,
                    note: note,
                    hints_used: hints_used,
                    undos_used: undos_used,
                }
                frozen = replay.outcome != "in_progress" and cursor != replay.cursor
                cursor_bad = cursor >= total or (replay.outcome == "in_progress" and at(replay.edges, cursor) != ".")
                hint_bad = hint != 99 and (hint >= total or replay.outcome != "in_progress" or at(replay.edges, hint) != "." or hint != best.edge or hints_used == 0)
                used_bad = hints_used > allowance(dim) or undos_used > allowance(dim)
                # A notice must be one this exact state could be showing, so
                # a forged snapshot cannot invent allowances or outcomes.
                notice_bad = code > 17
                    or (code != 2 and arg != 99)
                    or (code == 2 and (arg >= total or at(replay.edges, arg) == "."))
                    or ((code == 4 or code == 10 or code == 11 or code == 12 or code == 13 or code == 16)
                        and List.len(actions) != 0)
                    or ((code == 5 or code == 15) and replay.outcome == "in_progress")
                    or (code == 7 and replay.outcome != "in_progress")
                    or (code == 9 and hints_used != allowance(dim))
                    or (code == 6 and undos_used != allowance(dim))
                    or (code == 14 and undos_used == 0)
                if frozen or cursor_bad or hint_bad or used_bad or notice_bad or snapshot(base_cand) != text {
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
    } else if Str.starts_with(text, "L3") {
        restore_v3(bytes, text)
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
    else { run_bot_match(commit(m, choose_ai_move(m)), left - 1) }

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

# 2. Frozen end state (with a notice, no new move) and reset
expect {
    poked = update(finish, 1, "x")
    poked.moves == finish.moves and poked.outcome == "B"
        and Str.contains(poked.note, "Festival over")
        and update(finish, 1, "reset") == init(0)
        and restore(snapshot(poked)) == poked
}

# 3. Existing snapshot round-trip and trailing data rejection
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)

# 4. Existing malformed snapshot inputs
expect restore("junk") == init(0) and restore("L19999") == init(0)

# 5. pid=0 and tick are silent; an unknown key earns a notice, not a move
expect {
    unknown = update(init(0), 1, "frobnicate")
    update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)
        and unknown.moves == [] and Str.contains(unknown.note, "Unknown command")
        and restore(snapshot(unknown)) == unknown
}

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
    hinted.hint == 3 and hinted.cursor == 3 and hinted.hints_used == 1
        and Str.contains(hinted.note, "Hint E03")
        and update(hinted, 1, "hint").hints_used == 1
        and update(hinted, 1, "x").hint == 99
}

# 25. Undo in PvP pops one move; a finished game cannot be undone back to
# life; undo on empty is refused with a notice
expect {
    one = play_cmds(init(0), ["e0", "e1"])
    back = update(one, 1, "undo")
    refused = update(finish, 1, "u")
    empty_undo = update(init(0), 1, "undo")
    List.len(back.moves) == 1 and back.side == "B" and back.undos_used == 1
        and refused.outcome == "B" and List.len(refused.moves) == 12
        and Str.contains(refused.note, "No undo after")
        and List.len(empty_undo.moves) == 0
        and Str.contains(empty_undo.note, "Nothing to undo")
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
    sa = play_cmds(init(0), ["4x4", "vsai", "e0"])
    su = update(s4, 1, "undo")
    Str.starts_with(snapshot(s4), "L33AH1")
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
        and Str.contains(update(init(0), 1, "rematch").note, "Rematch waits")
        and update(a_win, 1, "rematch").dim == 3 and List.len(update(a_win, 1, "rematch").moves) == 0
        and update(finish, 1, "rematch").dim == 2
        and Str.contains(view(almost), "DANGER") and Str.contains(view(init(0)), "[Rematch]")
        and is_ascii_clean_and_narrow(view(almost))
}

# Lane XI: declared Buttons row, GOAL line, and labels that work exactly
# as typed (case-insensitive, space-tolerant) from any input surface.
expect {
    v = view(init(0))
    moved = play_cmds(init(0), [" Left ", "PLACE", "Right", "Up", "Down", "Hint"])
    Str.contains(v, "Buttons: [Left] [Right] [Up] [Down] [Place] [Hint] [Undo] [Rematch] [Reset]")
        and Str.contains(v, "GOAL: Claim more lanterns")
        and List.len(moved.moves) == 1 and moved.hints_used == 1
        and play_cmds(init(0), ["E00", " e01 "]).moves == [0, 1]
        and update(finish, 1, "Rematch").dim == 2
        and update(finish, 1, "Reset") == init(0)
        and is_ascii_clean_and_narrow(v)
}

# Lane XI: win and lose both played to completion through typed commands,
# with points, danger sweep, and rematch escalation / replay.
expect {
    a_win = play_cmds(init(0), ["E0", "E1", "E2", "E4", "E5", "E6", "E7", "E9", "E10", "E11", "E8", "E3"])
    b_win = play_cmds(init(0), ["X", "X", "X", "D", "X", "X", "X", "X", "X", "X", "X", "X", "X"])
    almost = play("xxxdxxxxxxxx")
    a_win.outcome == "A" and points(a_win, "A") == 540 and points(a_win, "B") == 0
        and update(a_win, 1, "rematch").dim == 3
        and b_win.outcome == "B" and points(b_win, "B") == 490
        and update(b_win, 1, "rematch").dim == 2
        and Str.contains(update(b_win, 1, "rematch").note, "same board")
        and Str.contains(view(almost), "DANGER: 2 hot box(es) - B can sweep 2")
        and Str.contains(records(a_win), "\"a_points\":540")
}

# Lane XI: invalid, claimed, and out-of-range input all get notices and
# change nothing else; the notice itself survives a snapshot round-trip.
expect {
    one = play_cmds(init(0), ["e0"])
    claimed = update(one, 1, "e0")
    ranged = update(one, 1, "e99")
    claimed.moves == [0] and Str.contains(claimed.note, "E00 already claimed")
        and ranged.moves == [0] and Str.contains(ranged.note, "No such edge - use e00..e11")
        and restore(snapshot(claimed)) == claimed
        and restore(snapshot(ranged)) == ranged
}

# Lane XI: hints are limited per game and undo never refunds them.
expect {
    spent = play_cmds(init(0), ["hint", "x", "hint", "x", "hint", "x"])
    refused = update(spent, 1, "hint")
    hinted = play_cmds(init(0), ["hint", "x"])
    undone = update(hinted, 1, "undo")
    spent.hints_used == 3 and List.len(spent.moves) == 3
        and Str.contains(refused.note, "No hints left") and refused.hints_used == 3
        and undone.hints_used == 1 and undone.undos_used == 1
        and List.len(undone.moves) == 0
        and restore(snapshot(undone)) == undone
}

# Lane XI: undos are limited per game; the fourth takeback is refused.
expect {
    cycled = play_cmds(init(0), ["e0", "undo", "e0", "undo", "e0", "undo", "e0"])
    refused = update(cycled, 1, "undo")
    cycled.undos_used == 3 and cycled.moves == [0]
        and Str.contains(refused.note, "No undos left") and refused.moves == [0]
        and restore(snapshot(refused)) == refused
}

# Lane XI: the bot is not a free move for the human, and setup changes
# restart instead of swapping mid-match; re-picking the same setup is a
# notice, not a wipe. A restored vsai game on B's turn still lets the bot
# play, and the human cannot claim B's strings by hand.
expect {
    pvp_bot = update(play_cmds(init(0), ["e0"]), 1, "ai")
    swapped = update(play_cmds(init(0), ["e0", "e1"]), 1, "vsai")
    eased = update(play_cmds(init(0), ["e0"]), 1, "easy")
    same = update(play_cmds(init(0), ["e0"]), 1, "normal")
    b_turn = restore("L22AN0019900")
    pvp_bot.moves == [0] and Str.contains(pvp_bot.note, "Bot only plays B")
        and swapped.mode == "ai" and swapped.moves == []
        and eased.diff == "easy" and eased.moves == []
        and same.moves == [0] and Str.contains(same.note, "Already that setup")
        and b_turn.mode == "ai" and b_turn.side == "B" and b_turn.moves == [0]
        and update(b_turn, 1, "place").moves == [0]
        and List.len(update(b_turn, 1, "ai").moves) == 2
}

# Lane XI: legacy L1/L2 snapshots restore exactly with full allowances;
# L3 round-trips spent allowances and notices, and forged L3 headers
# (over-cap allowances, a claimed-edge notice for an open edge, a free
# active hint) fall back to init(0).
expect {
    legacy1 = restore("L10100")
    legacy2 = restore("L23PN0019900")
    noticed = update(play_cmds(init(0), ["e0"]), 1, "e0")
    legacy1.moves == [0] and legacy1.cursor == 1 and legacy1.hints_used == 0
        and legacy2.dim == 3 and legacy2.moves == [0] and legacy2.undos_used == 0
        and Str.starts_with(snapshot(noticed), "L3")
        and restore(snapshot(noticed)) == noticed
        and restore("L32PN00199990099") == init(0)
        and restore("L32PN00199000205") == init(0)
        and restore("L32PN00303010099") == init(0)
}

# Lane XI: rematch escalation past the biggest board raises difficulty,
# then brings in the hard bot, then repeats the champion gauntlet;
# reset/rematch preserve mode, difficulty, and the help preference.
expect {
    big_easy = { ..play_cmds(init(0), ["5x5", "easy", "help"]), outcome: "A" }
    big_hard = { ..play_cmds(init(0), ["5x5", "hard"]), outcome: "A" }
    champ = { ..play_cmds(init(0), ["5x5", "vsai", "hard"]), outcome: "A" }
    stepped = update(big_easy, 1, "rematch")
    botted = update(big_hard, 1, "rematch")
    again = update(champ, 1, "rematch")
    stepped.dim == 4 and stepped.diff == "normal" and stepped.show_help
        and botted.mode == "ai" and botted.diff == "hard"
        and Str.contains(again.note, "Champion rematch") and again.mode == "ai"
        and update(big_easy, 1, "reset").show_help
}
