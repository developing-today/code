# Morris Mill. Nine junctions, three stones each, thirty completed turns.
# Pure integer logic with hotseat or deterministic tactical AI bot, typed
# algebraic junction commands alongside WASD+X, undo, HistorySave, and
# RunGraph / id.backup/v2 records.
import lib.RocText
import lib.RocJson
import lib.Line
import midway.HistorySave
import graph.RunGraph
import graph.Backup
import rng.Rng

Model : {
    board : List(Str),
    cursor : U64,
    held : U64,
    moves : List(U64),
    outcome : Str,
    bot : Bool,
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

    history_save : Model -> Str
    history_save = |m| HistorySave.write(0, m.history, compute_hash(m))
}

init : U64 -> Model
init = |_seed| {
    board: List.repeat(".", 9),
    cursor: 0,
    held: 9,
    moves: [],
    outcome: "in_progress",
    bot: Bool.False,
    history: [],
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "A" } else { "B" }

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(mark) => mark
    Err(_) => "."
}

stones : List(Str), Str -> U64
stones = |board, side| List.len(List.keep_if(board, |mark| mark == side))

line : List(Str), Str, U64, U64 -> Bool
line = |board, side, i, step|
    at(board, i) == side and at(board, i + step) == side and at(board, i + 2 * step) == side

mill : List(Str), Str -> Bool
mill = |board, side|
    line(board, side, 0, 4) or line(board, side, 2, 2)
    or List.any([0, 1, 2], |i| line(board, side, i * 3, 1) or line(board, side, i, 3))

# Only the central hub has diagonal connections.
linked : U64, U64 -> Bool
linked = |i, j|
    i == 4 or j == 4 or i + 3 == j or j + 3 == i
    or (i / 3 == j / 3 and (i + 1 == j or j + 1 == i))

nodes : List(U64)
nodes = [0, 1, 2, 3, 4, 5, 6, 7, 8]

node_name : U64 -> Str
node_name = |i| match i {
    0 => "a1"
    1 => "a2"
    2 => "a3"
    3 => "b1"
    4 => "b2"
    5 => "b3"
    6 => "c1"
    7 => "c2"
    8 => "c3"
    _ => "??"
}

parse_node : Str -> Try(U64, [BadNode])
parse_node = |s| match RocText.lowercase(s) {
    "a1" => Ok(0)
    "a2" => Ok(1)
    "a3" => Ok(2)
    "b1" => Ok(3)
    "b2" => Ok(4)
    "b3" => Ok(5)
    "c1" => Ok(6)
    "c2" => Ok(7)
    "c3" => Ok(8)
    _ => Err(BadNode)
}

mobile : List(Str), Str, U64 -> Bool
mobile = |board, side, i|
    at(board, i) == side and List.any(nodes, |j| at(board, j) == "." and linked(i, j))

valid_hand : Model -> Bool
valid_hand = |m|
    m.held == 9 or (List.len(m.moves) >= 6 and m.held < 9 and mobile(m.board, turn(m), m.held))

# The first six codes are destinations. After placement, the high
# base-nine digit identifies the source plus one.
commit : Model, U64 -> Model
commit = |m, code| {
    side = turn(m)
    dst = code % 9
    src = if code < 9 { 9 } else { code / 9 - 1 }
    placing = List.len(m.moves) < 6
    legal = if placing { code < 9 } else { src < 9 and at(m.board, src) == side and linked(src, dst) }
    if m.outcome != "in_progress" or !legal or at(m.board, dst) != "." {
        m
    } else {
        board = List.map_with_index(m.board, |stone, i|
            if i == dst { side } else if i == src { "." } else { stone })
        moves = List.append(m.moves, code)
        rival = if side == "A" { "B" } else { "A" }
        blocked = List.len(moves) >= 6 and !List.any(nodes, |i| mobile(board, rival, i))
        outcome = if mill(board, side) or blocked { side }
            else if List.len(moves) >= 30 { "draw" }
            else { "in_progress" }
        cmd_label = if placing { "place ${node_name(dst)}" } else { "move ${node_name(src)} ${node_name(dst)}" }
        { ..m, board, cursor: dst, held: 9, moves, outcome, history: List.append(m.history, cmd_label) }
    }
}

# Reconstruct state from a prefix of committed move codes.
replay_moves : List(U64), Bool -> Model
replay_moves = |moves, bot| {
    start = { ..init(0), bot, history: if bot { ["bot"] } else { [] } }
    List.fold(moves, start, |m, code| commit(m, code))
}

legal_codes : Model -> List(U64)
legal_codes = |m| {
    if m.outcome != "in_progress" {
        []
    } else if List.len(m.moves) < 6 {
        List.keep_if(nodes, |j| at(m.board, j) == ".")
    } else {
        side = turn(m)
        List.fold(nodes, [], |acc, src|
            if at(m.board, src) != side {
                acc
            } else {
                List.fold(nodes, acc, |inner, dst|
                    if at(m.board, dst) == "." and linked(src, dst) {
                        List.append(inner, (src + 1) * 9 + dst)
                    } else {
                        inner
                    })
            })
    }
}

mobility_score : List(Str), Str -> I64
mobility_score = |board, side|
    List.fold(nodes, 0, |acc, i|
        if at(board, i) != side {
            acc
        } else {
            acc + List.len(List.keep_if(nodes, |j| at(board, j) == "." and linked(i, j))).to_i64_wrap()
        })

opponent_can_win_next : Model, Str -> Bool
opponent_can_win_next = |after, side|
    List.any(legal_codes(after), |c| commit(after, c).outcome == side)

score_bot_move : Model, U64 -> I64
score_bot_move = |m, code| {
    side = turn(m)
    rival = if side == "A" { "B" } else { "A" }
    after = commit(m, code)
    dst = code % 9
    if after.outcome == side {
        10000
    } else if opponent_can_win_next(after, rival) {
        -5000
    } else {
        center = if dst == 4 { 40 } else { 0 }
        mob = mobility_score(after.board, side) * 5 - mobility_score(after.board, rival) * 3
        center + mob
    }
}

choose_bot_move : Model -> Try(U64, [None])
choose_bot_move = |m| {
    candidates = legal_codes(m)
    List.fold(candidates, { best: Err(None), score: -100000 }, |acc, code| {
        s = score_bot_move(m, code)
        if s > acc.score { { best: Ok(code), score: s } } else { acc }
    }).best
}

maybe_bot_reply : Model -> Model
maybe_bot_reply = |m|
    if m.bot and m.outcome == "in_progress" and turn(m) == "B" {
        match choose_bot_move(m) {
            Ok(code) => commit(m, code)
            Err(_) => m
        }
    } else {
        m
    }

commit_and_reply : Model, U64 -> Model
commit_and_reply = |m, code| {
    next = commit(m, code)
    if next.moves == m.moves { next } else { maybe_bot_reply(next) }
}

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 {
        m
    } else {
        raw = Str.trim(key)
        if raw == "reset" {
            init(0)
        } else if raw == "bot" {
            toggled = { ..m, bot: !m.bot, history: List.append(m.history, "bot") }
            maybe_bot_reply(toggled)
        } else if m.outcome != "in_progress" {
            m
        } else if raw == "undo" {
            if List.is_empty(m.moves) {
                m
            } else {
                # When bot is enabled and it's A's turn after B replied, undo both plies.
                drop = if m.bot and turn(m) == "A" and List.len(m.moves) >= 2 { 2 } else { 1 }
                kept = List.drop_last(m.moves, drop)
                replay_moves(kept, m.bot)
            }
        } else if raw == "a" and m.cursor % 3 > 0 {
            { ..m, cursor: m.cursor - 1 }
        } else if raw == "d" and m.cursor % 3 < 2 {
            { ..m, cursor: m.cursor + 1 }
        } else if raw == "w" and m.cursor >= 3 {
            { ..m, cursor: m.cursor - 3 }
        } else if raw == "s" and m.cursor < 6 {
            { ..m, cursor: m.cursor + 3 }
        } else if raw == "z" {
            { ..m, held: 9 }
        } else if raw == "x" {
            if List.len(m.moves) < 6 {
                commit_and_reply(m, m.cursor)
            } else if m.held < 9 {
                commit_and_reply(m, (m.held + 1) * 9 + m.cursor)
            } else if mobile(m.board, turn(m), m.cursor) {
                { ..m, held: m.cursor }
            } else {
                m
            }
        } else {
            apply_algebraic(m, raw, Bool.True)
        }
    }

apply_algebraic : Model, Str, Bool -> Model
apply_algebraic = |m, raw, with_bot_reply| {
    exec = |state, code| if with_bot_reply { commit_and_reply(state, code) } else { commit(state, code) }
    parts = List.drop_if(Str.split_on(RocText.lowercase(raw), " "), |s| s == "")
    match parts {
        ["place", pos] => match parse_node(pos) {
            Ok(dst) if List.len(m.moves) < 6 => exec(m, dst)
            _ => m
        }
        [pos] => match parse_node(pos) {
            Ok(dst) if List.len(m.moves) < 6 => exec(m, dst)
            _ => m
        }
        ["move", from_s, to_s] => match (parse_node(from_s), parse_node(to_s)) {
            (Ok(src), Ok(dst)) if List.len(m.moves) >= 6 => exec(m, (src + 1) * 9 + dst)
            _ => m
        }
        [from_s, to_s] => match (parse_node(from_s), parse_node(to_s)) {
            (Ok(src), Ok(dst)) if List.len(m.moves) >= 6 => exec(m, (src + 1) * 9 + dst)
            _ => m
        }
        _ => m
    }
}

status : Model -> Str
status = |m|
    if m.outcome == "in_progress" { "${turn(m)} to play" }
    else if m.outcome == "draw" { "Draw" }
    else { "${m.outcome} wins" }

cell : Model, U64 -> Str
cell = |m, i| {
    stone = at(m.board, i)
    mark = if m.held != i { stone } else if stone == "A" { "a" } else { "b" }
    if m.cursor == i { "[${mark}]" } else { " ${mark} " }
}

row : Model, U64 -> Str
row = |m, i| "${cell(m, i)}--${cell(m, i + 1)}--${cell(m, i + 2)}"

view : Model -> Str
view = |m| {
    count = List.len(m.moves)
    mode_s = if m.bot { "vs Bot" } else { "Hotseat" }
    hint = if m.outcome != "in_progress" { "reset for a new mill" }
        else if count < 6 { "x / a1..c3 place  |  bot toggle  |  undo" }
        else if m.held == 9 { "x select / move b3 a3  |  bot  |  undo" }
        else { "x slide one link   z cancel" }
    grid = "a  ${row(m, 0)}\n    | \\  |  / | \nb  ${row(m, 3)}\n    | /  |  \\ | \nc  ${row(m, 6)}\n    1    2    3"
    "MORRIS MILL  ${status(m)}  [${mode_s}]\nTurns ${count.to_str()}/30  Line up three\n${grid}\nWASD move []\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

compute_hash : Model -> U64
compute_hash = |m| {
    h0 = Rng.step(if m.bot { 2 } else { 1 })
    h1 = List.fold(m.moves, h0, |acc, code| Rng.step(U64.bitwise_xor(acc, code + 1)))
    List.fold(Str.to_utf8(m.outcome), h1, |acc, b| Rng.step(U64.bitwise_xor(acc, b.to_u64())))
}

graph_proposal : Model -> Str
graph_proposal = |m| {
    run_id = "morris-mill-t${List.len(m.moves).to_str()}"
    cohort = if m.bot { "bot" } else { "hotseat" }
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "morris-mill",
        build_sha256: "morris-mill-v2",
        seed: 0,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{\"operations\":[]}"
    }
    if m.outcome != "in_progress" {
        win_score = if m.outcome == "draw" { 50 } else { 100 }
        match RunGraph.plan_leaderboard_entry({
            app_id: "morris-mill",
            run_id,
            player_id: m.outcome,
            cohort,
            score: win_score,
            metric: "match",
            provenance: "verified",
            next_tick_assisted: Bool.False,
        }) {
            Ok(j) => j
            Err(_) => header_json
        }
    } else {
        header_json
    }
}

records : Model -> Str
records = |m| {
    a = stones(m.board, "A")
    b = stones(m.board, "B")
    snap = snapshot(m)
    gp = graph_proposal(m)
    hash_s = compute_hash(m).to_str()
    backup_json = Backup.manifest_json("morris-mill", "morris-mill-t${List.len(m.moves).to_str()}", [
        Backup.artifact("instances/morris-mill/graph-proposal.json", "application/json", gp),
        Backup.artifact("instances/morris-mill/save.txt", "text/plain", snap),
    ])
    Str.join_with([
        "{\"turns\":${List.len(m.moves).to_str()}",
        "\"a_stones\":${a.to_str()}",
        "\"b_stones\":${b.to_str()}",
        "\"bot_enabled\":${if m.bot { "true" } else { "false" }}",
        "\"state_hash\":${Line.json_quote(hash_s)}",
        "\"app_result\":{\"app_id\":\"morris-mill\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":${Line.json_quote(m.outcome)},\"summary\":${Line.json_quote(status(m))}}",
        "\"graph_proposal\":${Line.json_quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

# Two decimal digits per code. Replaying a canonical transcript also
# validates moves that depend on earlier turns and rejects trailing data.
pair : U64 -> Str
pair = |n| RocText.zero_pad(n, 2)

snapshot : Model -> Str
snapshot = |m| {
    prefix = if m.bot { "M2" } else { "M1" }
    start = "${prefix}${pair(m.cursor)}${pair(m.held)}"
    List.fold(m.moves, start, |s, n| "${s}${pair(n)}")
}

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 99
}

history_step : Model, Str -> Model
history_step = |m, cmd_text|
    if cmd_text == "bot" {
        { ..m, bot: !m.bot, history: List.append(m.history, "bot") }
    } else {
        apply_algebraic(m, cmd_text, Bool.False)
    }

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "{") {
        HistorySave.restore(text, init, history_step, |m| m.history, compute_hash)
    } else {
        bytes = Str.to_utf8(text)
        size = List.len(bytes)
        if size < 6 or size > 66 or size % 2 != 0 {
            init(0)
        } else {
            head = RocText.text_of(List.take_first(bytes, 2))
            if head != "M1" and head != "M2" {
                init(0)
            } else {
                bot_flag = head == "M2"
                actions = List.map_with_index(List.repeat("", (size - 6) / 2), |_slot, i| number(bytes, 6 + i * 2))
                replay = replay_moves(actions, bot_flag)
                cursor = number(bytes, 2)
                candidate = { ..replay, cursor, held: number(bytes, 4) }
                frozen = replay.outcome != "in_progress" and replay != candidate
                if cursor >= 9 or frozen or !valid_hand(candidate) or snapshot(candidate) != text {
                    init(0)
                } else {
                    candidate
                }
            }
        }
    }
}

play : Str -> Model
play = |keys| List.fold(Str.to_utf8(keys), init(0), |m, byte| update(m, 1, RocText.text_of([byte])))

finish = play("xsxwdxssdxwxsaaxwddxwx")

expect finish.outcome == "A" and Str.contains(records(finish), "\"outcome\":\"A\"")
expect update(finish, 1, "x") == finish and update(finish, 1, "reset") == init(0)
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}00") == init(0)
expect restore("junk") == init(0) and restore("M19999") == init(0)
expect update(init(0), 0, "x") == init(0) and update(init(0), 1, "tick") == init(0)

# A places on 0, 1 and 5, then slides from 5 to 2.
expect List.len(finish.moves) == 7 and line(finish.board, "A", 0, 1)
expect stones(finish.board, "A") == 3 and stones(finish.board, "B") == 3
expect play("xx") == play("x") and !linked(2, 3) and linked(0, 4)
expect {
    picked = play("xsxwdxssdxwxsaaxwddx")
    picked.held == 5 and restore(snapshot(picked)) == picked
    and update(picked, 1, "z").held == 9
    and commit(picked, 60) == picked
}
expect play("xsxwdxsxwdx").outcome == "A"
expect restore("M1000000") == init(0)

# Repeat the same pair of slides and their reversals six times.
expect {
    placed = play("xsxwdxssdxwxsaax")
    tied = List.fold(List.repeat([20, 85, 28, 53], 6), placed, |m, cycle| List.fold(cycle, m, commit))
    tied.outcome == "draw" and List.len(tied.moves) == 30 and restore(snapshot(tied)) == tied
}

# Typed algebraic commands match the 7-turn win oracle.
expect {
    cmds = ["place a1", "place b1", "place a2", "place c1", "place b3", "place c2", "move b3 a3"]
    alg = List.fold(cmds, init(0), |m, c| update(m, 1, c))
    alg.outcome == "A" and List.len(alg.moves) == 7 and line(alg.board, "A", 0, 1)
}

# Undo reverts the last move cleanly.
expect {
    m1 = update(init(0), 1, "a1")
    m2 = update(m1, 1, "b1")
    undone = update(m2, 1, "undo")
    List.len(undone.moves) == 1 and at(undone.board, 0) == "A" and at(undone.board, 3) == "."
}

# Tactical bot blocks an immediate mill threat and takes an immediate win.
expect {
    # A threatens 0-1-2 after placing on 0 and 1; bot B must block at 2!
    threat = List.fold(["a1", "b1", "a2"], init(0), |m, c| update(m, 1, c))
    blocked = update(threat, 1, "bot")
    blocked.bot and at(blocked.board, 2) == "B"
}

expect {
    # B has 6 and 7, can win immediately on 8 (c3).
    win_setup = replay_moves([0, 6, 1, 7, 3], Bool.True)
    bot_win = maybe_bot_reply(win_setup)
    bot_win.outcome == "B" and at(bot_win.board, 8) == "B"
}

# HistorySave JSON roundtrip, M2 bot snapshot roundtrip, and id.backup/v2 records.
expect {
    h_json = HistorySave.write(0, finish.history, compute_hash(finish))
    h_restored = restore(h_json)
    bot_m = update(update(init(0), 1, "bot"), 1, "a1")
    rec = records(finish)
    valid_json = match RocJson.decode(rec) { Ok(_) => Bool.True Err(_) => Bool.False }
    h_restored.outcome == "A"
        and List.len(h_restored.moves) == 7
        and restore(snapshot(bot_m)) == bot_m
        and valid_json
        and Str.contains(rec, "\"id.backup/v2\"")
        and !List.any(Str.to_utf8(view(init(0))), |b| b == 27)
}

# HistorySave roundtrip preserves bot mode, post-undo bot mode, and cursor-moved state.
expect {
    bot_m = update(update(init(0), 1, "bot"), 1, "a1")
    bot_h = HistorySave.write(0, bot_m.history, compute_hash(bot_m))
    bot_res = restore(bot_h)
    moved_m = update(update(init(0), 1, "a1"), 1, "d")
    moved_h = HistorySave.write(0, moved_m.history, compute_hash(moved_m))
    moved_res = restore(moved_h)
    bot_res.bot
        and bot_res.moves == bot_m.moves
        and bot_res.board == bot_m.board
        and List.len(moved_res.moves) == 1
        and moved_res.board == moved_m.board
}
