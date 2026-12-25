# Morris Mill. Nine junctions, three stones each, thirty completed turns.
# Pure integer logic with hotseat or deterministic tactical AI bot, typed
# algebraic junction commands alongside WASD+X, live score, paid hints,
# danger warnings, rematch, undo, HistorySave, and RunGraph / id.backup/v2
# records.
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

# Paid hints live on the history tape as "hint A" / "hint B" entries, so
# HistorySave replay recounts them and the M3/M4 snapshot carries the counts.
hints_used : Model, Str -> U64
hints_used = |m, side| List.len(List.keep_if(m.history, |entry| entry == "hint ${side}"))

last_entry : Model -> Str
last_entry = |m| List.fold(m.history, "", |_acc, entry| entry)

hint_showing : Model -> Bool
hint_showing = |m| Str.starts_with(last_entry(m), "hint ")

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

move_label : Model, U64 -> Str
move_label = |m, code|
    if List.len(m.moves) < 6 {
        "place ${node_name(code % 9)}"
    } else {
        "move ${node_name(code / 9 - 1)} ${node_name(code % 9)}"
    }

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
        cmd_label = move_label(m, code)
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

# True when `side` has a winning move on its next turn. For the side not to
# move, a dummy move code flips the turn parity (and placement phase) to
# exactly that next turn; the board itself is untouched. At 29 moves the
# rival never gets another turn, so there is no threat to warn about.
has_winning_move : Model, Str -> Bool
has_winning_move = |m, side|
    if m.outcome != "in_progress" {
        Bool.False
    } else if turn(m) == side {
        opponent_can_win_next(m, side)
    } else if List.len(m.moves) >= 29 {
        Bool.False
    } else {
        opponent_can_win_next({ ..m, moves: List.append(m.moves, 0) }, side)
    }

# Live per-side score: 100 per stone, 5 per mobility link, 60 for a
# mill threat (a winning move next turn), 500 for the win, 50 each for a
# draw, minus 25 per hint that side has bought.
live_score : Model, Str -> I64
live_score = |m, side| {
    threat = if has_winning_move(m, side) { 60 } else { 0 }
    bonus = if m.outcome == side { 500 } else if m.outcome == "draw" { 50 } else { 0 }
    base = stones(m.board, side).to_i64_wrap() * 100 + mobility_score(m.board, side) * 5 + threat + bonus
    base - hints_used(m, side).to_i64_wrap() * 25
}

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

# Best move for whichever side is to move; the bot plays it for B and
# `hint` names it for the side to move.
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

# Buy the bot scorer's best move for the side to move: 25 points, charged
# to that side via the history tape. The cursor (and held stone, when
# sliding) moves onto the hinted move, so X plays it. Capped at 99 hints
# so the M3/M4 snapshot counts stay two digits.
apply_hint : Model -> Model
apply_hint = |m|
    if m.outcome != "in_progress" or hints_used(m, "A") + hints_used(m, "B") >= 99 {
        m
    } else {
        match choose_bot_move(m) {
            Ok(code) => {
                ..m,
                cursor: code % 9,
                held: if code < 9 { 9 } else { code / 9 - 1 },
                history: List.append(m.history, "hint ${turn(m)}"),
            }
            Err(_) => m
        }
    }

# Rematch: fresh board, bot setting preserved (bot stays on B, A moves
# first). `reset` is the one that clears the bot.
rematch : Model -> Model
rematch = |m| { ..init(0), bot: m.bot, history: if m.bot { ["bot"] } else { [] } }

# Button labels, arrow keys, and ^v<> all canonicalise to the plain
# commands; input is case-insensitive.
canonical : Str -> Str
canonical = |key| {
    raw = RocText.lowercase(Str.trim(key))
    if raw == "^" or raw == "↑" or raw == "up" {
        "w"
    } else if raw == "v" or raw == "↓" or raw == "down" {
        "s"
    } else if raw == "<" or raw == "←" or raw == "left" {
        "a"
    } else if raw == ">" or raw == "→" or raw == "right" {
        "d"
    } else if raw == "[hint]" {
        "hint"
    } else if raw == "[undo]" {
        "undo"
    } else if raw == "[bot]" {
        "bot"
    } else if raw == "[next]" {
        "next"
    } else if raw == "[reset]" {
        "reset"
    } else {
        raw
    }
}

update : Model, U64, Str -> Model
update = |m, pid, key|
    if pid == 0 {
        m
    } else {
        raw = canonical(key)
        if raw == "reset" {
            init(0)
        } else if raw == "next" {
            if m.outcome != "in_progress" {
                rematch(m)
            } else if last_entry(m) == "next" {
                m
            } else {
                # Notice only: the tape entry shows in view until the next
                # recorded action; replaying it moves nothing.
                { ..m, history: List.append(m.history, "next") }
            }
        } else if raw == "bot" {
            toggled = { ..m, bot: !m.bot, history: List.append(m.history, "bot") }
            maybe_bot_reply(toggled)
        } else if m.outcome != "in_progress" {
            m
        } else if raw == "hint" {
            apply_hint(m)
        } else if raw == "undo" {
            if List.is_empty(m.moves) {
                m
            } else {
                # When bot is enabled and it's A's turn after B replied, undo both plies.
                # Replay is from move codes, so hint entries (and their cost) drop too.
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
    help = if m.outcome != "in_progress" { "next for a rematch  |  reset for a new mill" }
        else if count < 6 { "x / a1..c3 place  |  hint (-25)  |  bot toggle  |  undo" }
        else if m.held == 9 { "x select / move b3 a3  |  hint (-25)  |  bot  |  undo" }
        else { "x slide one link   z cancel" }
    rival = if turn(m) == "A" { "B" } else { "A" }
    danger = if has_winning_move(m, rival) {
        "\nDanger: ${rival} can win next - block the mill!"
    } else {
        ""
    }
    hint_line = if hint_showing(m) and m.outcome == "in_progress" {
        match choose_bot_move(m) {
            Ok(code) => "\nHint: ${move_label(m, code)} (-25 pts, x plays it)"
            Err(_) => ""
        }
    } else {
        ""
    }
    notice = if last_entry(m) == "next" and m.outcome == "in_progress" {
        "\nNext: finish this match first - the rematch opens at the end (reset starts over now)"
    } else {
        ""
    }
    grid = "a  ${row(m, 0)}\n    | \\  |  / | \nb  ${row(m, 3)}\n    | /  |  \\ | \nc  ${row(m, 6)}\n    1    2    3"
    score_s = "Score A ${live_score(m, "A").to_str()}  B ${live_score(m, "B").to_str()}  Hints ${(hints_used(m, "A") + hints_used(m, "B")).to_str()}"
    "MORRIS MILL  ${status(m)}  [${mode_s}]\nTurns ${count.to_str()}/30  ${score_s}\n${grid}\nWASD move []${danger}${hint_line}${notice}\n${help}\n[Hint] [Undo] [Bot] [Next] [Reset]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

compute_hash : Model -> U64
compute_hash = |m| {
    h0 = Rng.step(if m.bot { 2 } else { 1 })
    h1 = List.fold(m.moves, h0, |acc, code| Rng.step(U64.bitwise_xor(acc, code + 1)))
    h2 = List.fold(Str.to_utf8(m.outcome), h1, |acc, b| Rng.step(U64.bitwise_xor(acc, b.to_u64())))
    # Hint counts join the hash only once a hint is bought, so hashes of
    # hint-free games are unchanged from before hints existed.
    if hints_used(m, "A") + hints_used(m, "B") == 0 {
        h2
    } else {
        Rng.step(U64.bitwise_xor(Rng.step(U64.bitwise_xor(h2, hints_used(m, "A") + 1)), hints_used(m, "B") + 1))
    }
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
        "\"score_a\":${live_score(m, "A").to_str()}",
        "\"score_b\":${live_score(m, "B").to_str()}",
        "\"hints_used\":${(hints_used(m, "A") + hints_used(m, "B")).to_str()}",
        "\"state_hash\":${Line.json_quote(hash_s)}",
        "\"app_result\":{\"app_id\":\"morris-mill\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":${Line.json_quote(m.outcome)},\"summary\":${Line.json_quote(status(m))}}",
        "\"graph_proposal\":${Line.json_quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

# Two decimal digits per code. Replaying a canonical transcript also
# validates moves that depend on earlier turns and rejects trailing data.
# Hint-free games keep the original M1 (hotseat) / M2 (bot) form byte for
# byte. Once a hint is bought the prefix becomes M3 / M4 and the header
# gains hints_a, hints_b, and whether the hint line is showing, so the
# hint cost survives the snapshot as well as HistorySave replay.
snapshot : Model -> Str
snapshot = |m| {
    hinted = hints_used(m, "A") + hints_used(m, "B") > 0
    prefix = if hinted and m.bot { "M4" }
        else if hinted { "M3" }
        else if m.bot { "M2" }
        else { "M1" }
    start = if hinted {
        "${prefix}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.held, 2)}${RocText.zero_pad(hints_used(m, "A"), 2)}${RocText.zero_pad(hints_used(m, "B"), 2)}${RocText.zero_pad(if hint_showing(m) { 1 } else { 0 }, 2)}"
    } else {
        "${prefix}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.held, 2)}"
    }
    List.fold(m.moves, start, |s, n| "${s}${RocText.zero_pad(n, 2)}")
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
    } else if cmd_text == "next" {
        { ..m, history: List.append(m.history, "next") }
    } else if Str.starts_with(cmd_text, "hint ") {
        # Recompute the hint at this exact position: same cursor, same
        # held stone, same canonical tape entry, no move made.
        apply_hint(m)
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
        head = RocText.text_of(List.take_first(bytes, 2))
        hinted = head == "M3" or head == "M4"
        header = if hinted { 12 } else { 6 }
        if size < header or size > header + 60 or size % 2 != 0 {
            init(0)
        } else if head != "M1" and head != "M2" and !hinted {
            init(0)
        } else {
            bot_flag = head == "M2" or head == "M4"
            actions = List.map_with_index(List.repeat("", (size - header) / 2), |_slot, i| number(bytes, header + i * 2))
            replay = replay_moves(actions, bot_flag)
            cursor = number(bytes, 2)
            # Hint entries are rebuilt around the move tape: at the end
            # when the hint line is showing, before it otherwise. Counts
            # per side (hence score) and the showing flag are exact; the
            # original interleaving is not, same fidelity as bot toggles.
            hint_entries = if hinted {
                List.concat(List.repeat("hint A", number(bytes, 6)), List.repeat("hint B", number(bytes, 8)))
            } else {
                []
            }
            history = if !hinted {
                replay.history
            } else if number(bytes, 10) == 1 {
                List.concat(replay.history, hint_entries)
            } else {
                List.concat(hint_entries, replay.history)
            }
            candidate = { ..replay, cursor, held: number(bytes, 4), history }
            frozen = replay.outcome != "in_progress"
                and (candidate.cursor != replay.cursor or candidate.held != replay.held)
            if cursor >= 9 or frozen or !valid_hand(candidate) or snapshot(candidate) != text
                or (hinted and number(bytes, 6) + number(bytes, 8) > 99) {
                init(0)
            } else {
                candidate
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

# Live score and the button row show in view; score and hints in records.
expect {
    placed = update(init(0), 1, "a1")
    Str.contains(view(init(0)), "Score A 0  B 0  Hints 0")
        and Str.contains(view(init(0)), "[Hint] [Undo] [Bot] [Next] [Reset]")
        and !Str.contains(view(init(0)), "Danger")
        and live_score(placed, "A") == 115
        and Str.contains(view(placed), "Score A 115  B 0")
        and Str.contains(records(placed), "\"score_a\":115")
        and Str.contains(records(placed), "\"hints_used\":0")
}

# A hint names a legal move, moves the cursor onto it, and costs 25 points
# charged to the side that bought it; X then plays the hinted move.
expect {
    hinted = update(init(0), 1, "hint")
    played = update(hinted, 1, "x")
    List.any(legal_codes(init(0)), |code| code == 4)
        and hinted.cursor == 4
        and hints_used(hinted, "A") == 1
        and live_score(hinted, "A") == live_score(init(0), "A") - 25
        and Str.contains(view(hinted), "Hint: place b2")
        and played.moves == [4]
        and live_score(played, "A") == 115
        and !Str.contains(view(played), "Hint:")
}

# Danger warning: A threatens the top row, B is warned and B's hint blocks.
expect {
    threat = List.fold(["a1", "b1", "a2"], init(0), |m, c| update(m, 1, c))
    hinted = update(threat, 1, "hint")
    has_winning_move(threat, "A")
        and Str.contains(view(threat), "Danger: A can win next")
        and hinted.cursor == 2
        and hints_used(hinted, "B") == 1
        and Str.contains(view(hinted), "Hint: place a3")
}

# A sliding hint holds the stone to move, so X completes the mill.
expect {
    placed = replay_moves([0, 3, 1, 8, 5, 6], Bool.False)
    hinted = update(placed, 1, "hint")
    hinted.cursor == 2
        and hinted.held == 5
        and Str.contains(view(hinted), "Hint: move b3 a3")
        and update(hinted, 1, "x").outcome == "A"
}

# Next before the end is a notice; after a win it rematches with the bot
# setting preserved (bot stays on B), while reset still clears it.
expect {
    early = update(init(0), 1, "next")
    bot_finish = update(finish, 1, "bot")
    rematched = update(bot_finish, 1, "next")
    List.is_empty(early.moves)
        and Str.contains(view(early), "finish this match first")
        and update(early, 1, "next") == early
        and update(finish, 1, "next") == init(0)
        and rematched.bot
        and List.is_empty(rematched.moves)
        and rematched.outcome == "in_progress"
        and rematched.history == ["bot"]
        and snapshot(rematched) == "M20009"
}

# Old M1/M2 snapshots restore exactly as before.
expect {
    bot_m = update(update(init(0), 1, "bot"), 1, "a1")
    restore("M1020900030108050656") == finish
        and snapshot(bot_m) == "M204090004"
        and restore("M204090004") == bot_m
        and restore("M10009") == init(0)
}

# Hinted games snapshot as M3/M4 and restore with counts, cursor, score,
# and showing flag intact; the hint tape entry also replays via HistorySave.
expect {
    hinted = update(init(0), 1, "hint")
    played = update(hinted, 1, "x")
    bot_hinted = update(update(update(init(0), 1, "bot"), 1, "a1"), 1, "hint")
    tape = restore(HistorySave.write(0, hinted.history, compute_hash(hinted)))
    snapshot(hinted) == "M30409010001"
        and restore(snapshot(hinted)) == hinted
        and restore(snapshot(played)) == played
        and Str.starts_with(snapshot(bot_hinted), "M4")
        and restore(snapshot(bot_hinted)) == bot_hinted
        and hints_used(tape, "A") == 1
        and tape.cursor == 4
        and tape.board == hinted.board
}

# Arrow, ^v<>, button-label, and uppercase aliases canonicalise.
expect {
    m = play("sd")
    update(m, 1, "^") == update(m, 1, "w")
        and update(m, 1, "v") == update(m, 1, "s")
        and update(m, 1, "<") == update(m, 1, "a")
        and update(m, 1, ">") == update(m, 1, "d")
        and update(m, 1, "UP") == update(m, 1, "w")
        and update(m, 1, "←") == update(m, 1, "a")
        and update(init(0), 1, "[Hint]") == update(init(0), 1, "hint")
        and update(init(0), 1, "[Next]") == update(init(0), 1, "next")
        and update(update(init(0), 1, "a1"), 1, "[Undo]") == init(0)
}
