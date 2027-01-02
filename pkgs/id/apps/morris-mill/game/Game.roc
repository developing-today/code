# Morris Mill. Nine junctions, three stones each, thirty completed turns.
# Pure integer logic with hotseat or a seeded two-ply tactical AI bot,
# typed algebraic junction commands alongside WASD+X, live score, paid
# capped hints, paid capped undo, danger warnings, escalating rematches,
# grades, HistorySave, and RunGraph / id.backup/v2 records.
import lib.RocText
import lib.RocJson
import lib.Line
import midway.HistorySave
import graph.RunGraph
import graph.Backup
import rng.Rng
import primitives.Cohort

Model : {
    difficulty : Str,
    board : List(Str),
    cursor : U64,
    held : U64,
    moves : List(U64),
    outcome : Str,
    bot : Bool,
    history : List(Str),
    seed : U64,
    level : U64,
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
    history_save = |m| HistorySave.write(m.seed, m.history, compute_hash(m))
}

# The seed is normalised to two digits so snapshots carry it exactly. It
# varies the bot's choice among near-equal moves (never its wins or
# blocks), so a memorised line does not replay identically every match.
# Level is the rematch escalation tier, 0 at a fresh match.
init : U64 -> Model
init = |seed| {
    difficulty: "normal",
    board: List.repeat(".", 9),
    cursor: 0,
    held: 9,
    moves: [],
    outcome: "in_progress",
    bot: Bool.False,
    history: [],
    seed: seed % 100,
    level: 0,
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

# Paid hints and undos live on the history tape as "hint A" / "undo B"
# entries, so HistorySave replay recounts them and snapshots carry the
# counts. Undo replays from move codes but re-attaches these entries:
# taking a move back never refunds a hint or an earlier undo.
hints_used : Model, Str -> U64
hints_used = |m, side| List.len(List.keep_if(m.history, |entry| entry == "hint ${side}"))

undos_used : Model, Str -> U64
undos_used = |m, side| List.len(List.keep_if(m.history, |entry| entry == "undo ${side}"))

charge_entries : Model -> List(Str)
charge_entries = |m|
    List.keep_if(m.history, |entry| Str.starts_with(entry, "hint ") or Str.starts_with(entry, "undo "))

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
replay_moves : List(U64), Bool, U64, U64 -> Model
replay_moves = |moves, bot, seed, level| {
    start = { ..init(seed), bot, level, history: if bot { ["bot"] } else { [] } }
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

# How many distinct winning moves `side` has on its next turn. For the
# side not to move, a dummy move code flips the turn parity (and
# placement phase) to exactly that next turn; the board is untouched.
# At 29 moves the rival never gets another turn, so the count is zero.
winning_move_count : Model, Str -> U64
winning_move_count = |m, side|
    if m.outcome != "in_progress" {
        0
    } else if turn(m) == side {
        List.len(List.keep_if(legal_codes(m), |c| commit(m, c).outcome == side))
    } else if List.len(m.moves) >= 29 {
        0
    } else {
        dummy = { ..m, moves: List.append(m.moves, 0) }
        List.len(List.keep_if(legal_codes(dummy), |c| commit(dummy, c).outcome == side))
    }

has_winning_move : Model, Str -> Bool
has_winning_move = |m, side| winning_move_count(m, side) > 0

# Board-only evaluation from `side`'s perspective: stones, mobility and
# the centre hub. No outcome or threat terms, so grades can use it on a
# finished board without the win bonus swamping the margin.
board_eval : Model, Str -> I64
board_eval = |m, side| {
    rival = if side == "A" { "B" } else { "A" }
    center = if at(m.board, 4) == side { 40 } else if at(m.board, 4) == rival { -40 } else { 0 }
    stone_diff = stones(m.board, side).to_i64_wrap() - stones(m.board, rival).to_i64_wrap()
    mob_diff = mobility_score(m.board, side) - mobility_score(m.board, rival)
    stone_diff * 100 + mob_diff * 5 + center
}

position_eval : Model, Str -> I64
position_eval = |m, side| {
    rival = if side == "A" { "B" } else { "A" }
    outcome_bonus = if m.outcome == side { 5000 } else if m.outcome == rival { -5000 } else { 0 }
    threat_diff = winning_move_count(m, side).to_i64_wrap() - winning_move_count(m, rival).to_i64_wrap()
    board_eval(m, side) + threat_diff * 60 + outcome_bonus
}

# Hint price rises with the escalation level; undo is a flat 25.
hint_cost : Model -> I64
hint_cost = |m| 25 + m.level.to_i64_wrap() * 5

# Live per-side score: 100 per stone, 5 per mobility link, 60 for a
# mill threat (a winning move next turn), 500 for the win, 50 each for
# a draw, minus the hint price per hint and 25 per undo that side bought.
live_score : Model, Str -> I64
live_score = |m, side| {
    threat = if has_winning_move(m, side) { 60 } else { 0 }
    bonus = if m.outcome == side { 500 } else if m.outcome == "draw" { 50 } else { 0 }
    base = stones(m.board, side).to_i64_wrap() * 100 + mobility_score(m.board, side) * 5 + threat + bonus
    base - hints_used(m, side).to_i64_wrap() * hint_cost(m) - undos_used(m, side).to_i64_wrap() * 25
}

# Two-ply move scoring: take the win, refuse a move that lets the rival
# win next, otherwise value the position after the rival's best reply
# (minimax), with a bonus for a fork - two winning moves next turn,
# only one of which can be blocked. The old one-ply scorer was blind
# to forks and to every reply except an immediate mill.
score_bot_move : Model, U64 -> I64
score_bot_move = |m, code| {
    side = turn(m)
    rival = if side == "A" { "B" } else { "A" }
    after = commit(m, code)
    if after.outcome == side {
        10000
    } else if opponent_can_win_next(after, rival) {
        -5000 + board_eval(after, side)
    } else {
        worst_reply = List.fold(legal_codes(after), position_eval(after, side), |acc, reply| {
            value = position_eval(commit(after, reply), side)
            if value < acc { value } else { acc }
        })
        fork = if winning_move_count(after, side) >= 2 { 300 } else { 0 }
        worst_reply + fork
    }
}

# Seeded jitter among near-equal moves, shrinking as the level rises:
# level 0 varies by up to 6 points, level 1 by up to 2, level 2+ plays
# the scorer's best move exactly. Wins and blocks outscore jitter by
# thousands, so the bot never blunders a mill for variety.
bot_jitter : Model, U64 -> I64
bot_jitter = |m, code| {
    range = if m.level == 0 { 7 } else if m.level == 1 { 3 } else { 1 }
    (Rng.step(m.seed * 131 + List.len(m.moves) * 37 + code * 17 + 11) % range).to_i64_wrap()
}

# Best move for whichever side is to move. The bot plays it for B with
# jitter; `hint` names the unjittered best move for the side to move.
choose_move : Model, Bool -> Try(U64, [None])
choose_move = |m, jitter| {
    candidates = legal_codes(m)
    List.fold(candidates, { best: Err(None), score: -100000 }, |acc, code| {
        s = score_bot_move(m, code) + (if jitter { bot_jitter(m, code) } else { 0 })
        if s > acc.score { { best: Ok(code), score: s } } else { acc }
    }).best
}

maybe_bot_reply : Model -> Model
maybe_bot_reply = |m|
    if m.bot and m.outcome == "in_progress" and turn(m) == "B" {
        match choose_move(m, Bool.True) {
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

hint_available : Model -> Bool
hint_available = |m|
    m.outcome == "in_progress" and !hint_showing(m) and hints_used(m, turn(m)) < 3

# Buy the scorer's best move for the side to move, charged to that side
# via the history tape. One hint per turn (repeating it while it shows
# is a no-op, not another charge) and at most three per side per match.
# The cursor (and held stone, when sliding) moves onto the hinted move,
# so X plays it. `force` is only for replaying legacy HistorySave tapes
# recorded before the caps existed.
apply_hint : Model, Bool -> Model
apply_hint = |m, force|
    if m.outcome != "in_progress"
        or (!force and !hint_available(m))
        or (force and hints_used(m, "A") + hints_used(m, "B") >= 99) {
        m
    } else {
        match choose_move(m, Bool.False) {
            Ok(code) => {
                ..m,
                cursor: code % 9,
                held: if code < 9 { 9 } else { code / 9 - 1 },
                history: List.append(m.history, "hint ${turn(m)}"),
            }
            Err(_) => m
        }
    }

undo_available : Model -> Bool
undo_available = |m|
    m.outcome == "in_progress" and !List.is_empty(m.moves)
    and undos_used(m, "A") + undos_used(m, "B") < 3

# Undo costs 25 points, at most three undos per match, charged to the
# side whose move comes back - or to A against the bot, where both
# plies come back when it is A's turn after B replied. Hint and undo
# charges already on the tape are preserved, so undo is a paid
# takeback, never a refund.
undo_model : Model -> Model
undo_model = |m|
    if !undo_available(m) {
        m
    } else {
        drop = if m.bot and turn(m) == "A" and List.len(m.moves) >= 2 { 2 } else { 1 }
        charged = if m.bot or turn(m) == "B" { "A" } else { "B" }
        kept = List.drop_last(m.moves, drop)
        base = replay_moves(kept, m.bot, m.seed, m.level)
        history = List.concat(base.history, List.append(charge_entries(m), "undo ${charged}"))
        { ..base, history }
    }

# Toggling the bot normalises its tape entry instead of appending one
# per toggle, so toggling twice returns the exact original model.
toggle_bot : Model -> Model
toggle_bot = |m| {
    bot = !m.bot
    kept = List.keep_if(m.history, |entry| entry != "bot")
    { ..m, bot, history: if bot { List.append(kept, "bot") } else { kept } }
}

# Rematch after a finished match: fresh board, bot setting preserved,
# seed advanced so the bot's near-equal choices vary, and the level
# escalates (bot jitter shrinks, hints cost more) unless B won, in
# which case the same level is retried on the new seed. Level caps at 5.
rematch : Model -> Model
rematch = |m| {
    level = if m.outcome == "B" or m.level >= 5 { m.level } else { m.level + 1 }
    { ..init(m.seed + 1), bot: m.bot, level, history: if m.bot { ["bot"] } else { [] } }
}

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

# Junk input never mutates: unknown commands, algebraic slips, cursor
# moves into the edge, early `next`, mid-match `bot`, repeat `hint`,
# capped `undo`, and anything but next/bot/reset after the finish all
# return the model unchanged. The bot setting locks once stones are
# down (it can still be set before the first move or after the finish,
# for the rematch), so nobody can hand B's move to the bot mid-match
# and take the seat back. `reset` restarts the same seed at level 0
# with the bot cleared; abandoning a match earns no grade.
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
id_raw_update = |m, pid, key|
    if pid == 0 {
        m
    } else {
        raw = canonical(key)
        if raw == "reset" {
            init(m.seed)
        } else if raw == "next" {
            if m.outcome != "in_progress" { rematch(m) } else { m }
        } else if raw == "bot" {
            if List.is_empty(m.moves) or m.outcome != "in_progress" {
                maybe_bot_reply(toggle_bot(m))
            } else {
                m
            }
        } else if m.outcome != "in_progress" {
            m
        } else if raw == "hint" {
            apply_hint(m, Bool.False)
        } else if raw == "undo" {
            undo_model(m)
        } else if raw == "a" and m.cursor % 3 > 0 {
            { ..m, cursor: m.cursor - 1 }
        } else if raw == "d" and m.cursor % 3 < 2 {
            { ..m, cursor: m.cursor + 1 }
        } else if raw == "w" and m.cursor >= 3 {
            { ..m, cursor: m.cursor - 3 }
        } else if raw == "s" and m.cursor < 6 {
            { ..m, cursor: m.cursor + 3 }
        } else if raw == "z" {
            if m.held < 9 { { ..m, held: 9 } } else { m }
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

# Match grade for A (the human seat against the bot), S to F, only once
# the match finishes. Points: 100 for a win, 50 for a draw, a speed
# bonus for a fast win, the final board margin clamped to +-20, minus
# 15 per hint or undo A bought. Every band is reachable: a fast clean
# win is S, a clean draw C, a close loss D, a rout F.
grade_points : Model -> I64
grade_points = |m| {
    outcome_points = if m.outcome == "A" { 100 } else if m.outcome == "draw" { 50 } else { 0 }
    speed = if m.outcome == "A" { 30 - List.len(m.moves).to_i64_wrap() } else { 0 }
    margin_raw = board_eval(m, "A")
    margin = if margin_raw > 20 { 20 } else if margin_raw < -20 { -20 } else { margin_raw }
    charges = (hints_used(m, "A") + undos_used(m, "A")).to_i64_wrap() * 15
    outcome_points + speed + margin - charges
}

grade : Model -> Str
grade = |m|
    if m.outcome == "in_progress" {
        "-"
    } else {
        points = grade_points(m)
        if points >= 110 { "S" }
        else if points >= 85 { "A" }
        else if points >= 60 { "B" }
        else if points >= 35 { "C" }
        else if points >= 10 { "D" }
        else { "F" }
    }

cell : Model, U64 -> Str
cell = |m, i| {
    stone = at(m.board, i)
    mark = if m.held != i { stone } else if stone == "A" { "a" } else { "b" }
    if m.cursor == i { "[${mark}]" } else { " ${mark} " }
}

row : Model, U64 -> Str
row = |m, i| "${cell(m, i)}--${cell(m, i + 1)}--${cell(m, i + 2)}"

x_live : Model -> Bool
x_live = |m|
    if List.len(m.moves) < 6 {
        at(m.board, m.cursor) == "."
    } else if m.held < 9 {
        at(m.board, m.cursor) == "." and linked(m.held, m.cursor)
    } else {
        mobile(m.board, turn(m), m.cursor)
    }

# State-aware button row for the default-controls deck: verbatim
# commands `update` accepts in exactly this state, and nothing dead -
# no `next` before the finish, no `bot` once stones are down, no `z`
# with empty hands, no cursor direction into the edge, no `x` on a
# junction where it would do nothing.
buttons : Model -> Str
buttons = |m|
    if m.outcome != "in_progress" {
        "Buttons: next bot reset"
    } else {
        live = List.keep_if(["w", "a", "s", "d", "x", "z", "hint", "undo", "bot", "reset"], |cmd|
            match cmd {
                "w" => m.cursor >= 3
                "a" => m.cursor % 3 > 0
                "s" => m.cursor < 6
                "d" => m.cursor % 3 < 2
                "x" => x_live(m)
                "z" => m.held < 9
                "hint" => hint_available(m)
                "undo" => undo_available(m)
                "bot" => List.is_empty(m.moves)
                _ => Bool.True
            })
        "Buttons: ${Str.join_with(live, " ")}"
    }

view : Model -> Str
view = |m| {
    count = List.len(m.moves)
    mode_s = if m.bot { "vs Bot" } else { "Hotseat" }
    grade_s = if m.outcome == "in_progress" { "" } else { "  Grade ${grade(m)}" }
    help = if m.outcome != "in_progress" { "next for a rematch  |  bot toggle  |  reset for a new mill" }
        else if count < 6 { "place: x or a1..c3  |  hint (-${hint_cost(m).to_str()})  |  undo (-25)" }
        else if m.held == 9 { "slide: x select, or move <from> <to>  |  hint (-${hint_cost(m).to_str()})  |  undo (-25)" }
        else { "x slide one link   z cancel   hint (-${hint_cost(m).to_str()})   undo (-25)" }
    rival = if turn(m) == "A" { "B" } else { "A" }
    danger = if has_winning_move(m, rival) {
        "\nDanger: ${rival} can win next - block the mill!"
    } else {
        ""
    }
    hint_line = if hint_showing(m) and m.outcome == "in_progress" {
        match choose_move(m, Bool.False) {
            Ok(code) => "\nHint: ${move_label(m, code)} (-${hint_cost(m).to_str()} pts, x plays it)"
            Err(_) => ""
        }
    } else {
        ""
    }
    # Legacy HistorySave tapes could record an early `next`; live play
    # no longer mutates for it, but a restored tape still explains itself.
    notice = if last_entry(m) == "next" and m.outcome == "in_progress" {
        "\nNext: finish this match first - the rematch opens at the end (reset starts over now)"
    } else {
        ""
    }
    grid = "a  ${row(m, 0)}\n    | \\  |  / | \nb  ${row(m, 3)}\n    | /  |  \\ | \nc  ${row(m, 6)}\n    1    2    3"
    score_s = "Score A ${live_score(m, "A").to_str()}  B ${live_score(m, "B").to_str()}  Hints ${(hints_used(m, "A") + hints_used(m, "B")).to_str()}  Undos ${(undos_used(m, "A") + undos_used(m, "B")).to_str()}  Level ${m.level.to_str()}  Seed ${m.seed.to_str()}"
    "MORRIS MILL  ${status(m)}  [${mode_s}]${grade_s}\nTurns ${count.to_str()}/30  ${score_s}\n${grid}\nWASD move []${danger}${hint_line}${notice}\n${help}\n${buttons(m)}"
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
    # hint-free games are unchanged from before hints existed. Undo
    # counts, seed and level join the same way, only when nonzero.
    h3 = if hints_used(m, "A") + hints_used(m, "B") == 0 {
        h2
    } else {
        Rng.step(U64.bitwise_xor(Rng.step(U64.bitwise_xor(h2, hints_used(m, "A") + 1)), hints_used(m, "B") + 1))
    }
    h4 = if undos_used(m, "A") + undos_used(m, "B") == 0 {
        h3
    } else {
        Rng.step(U64.bitwise_xor(Rng.step(U64.bitwise_xor(h3, undos_used(m, "A") + 101)), undos_used(m, "B") + 101))
    }
    if m.seed == 0 and m.level == 0 {
        h4
    } else {
        Rng.step(U64.bitwise_xor(Rng.step(U64.bitwise_xor(h4, m.seed + 201)), m.level + 301))
    }
}

graph_proposal : Model -> Str
graph_proposal = |m| {
    run_id = "morris-mill-s${m.seed.to_str()}-l${m.level.to_str()}-t${List.len(m.moves).to_str()}"
    cohort = if m.bot { "bot" } else { "hotseat" }
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "morris-mill",
        build_sha256: "morris-mill-v2",
        seed: m.seed,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{\"operations\":[]}"
    }
    if m.outcome != "in_progress" {
        # Leaderboard score is net of the winner's (or A's, for a draw)
        # hint and undo charges, plus a level bonus, floored at zero:
        # buying the win does not post the same score as earning it.
        charged_side = if m.outcome == "B" { "B" } else { "A" }
        base_score = (if m.outcome == "draw" { 50 } else { 100 }) + m.level * 10
        deductions = (hints_used(m, charged_side) + undos_used(m, charged_side)) * 15
        win_score = if deductions >= base_score { 0 } else { base_score - deductions }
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
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score_a\":", d, "")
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
id_raw_records = |m| {
    a = stones(m.board, "A")
    b = stones(m.board, "B")
    snap = snapshot(m)
    gp = graph_proposal(m)
    hash_s = compute_hash(m).to_str()
    backup_json = Backup.manifest_json("morris-mill", "morris-mill-s${m.seed.to_str()}-l${m.level.to_str()}-t${List.len(m.moves).to_str()}", [
        Backup.artifact("instances/morris-mill/graph-proposal.json", "application/json", gp),
        Backup.artifact("instances/morris-mill/save.txt", "text/plain", snap),
    ])
    Str.join_with([
        "{\"turns\":${List.len(m.moves).to_str()}",
        "\"a_stones\":${a.to_str()}",
        "\"b_stones\":${b.to_str()}",
        "\"bot_enabled\":${if m.bot { "true" } else { "false" }}",
        "\"seed\":${m.seed.to_str()}",
        "\"level\":${m.level.to_str()}",
        "\"score_a\":${live_score(m, "A").to_str()}",
        "\"score_b\":${live_score(m, "B").to_str()}",
        "\"hints_used\":${(hints_used(m, "A") + hints_used(m, "B")).to_str()}",
        "\"undos_used\":${(undos_used(m, "A") + undos_used(m, "B")).to_str()}",
        "\"grade\":${Line.json_quote(grade(m))}",
        "\"state_hash\":${Line.json_quote(hash_s)}",
        "\"app_result\":{\"app_id\":\"morris-mill\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":${Line.json_quote(m.outcome)},\"summary\":${Line.json_quote(status(m))}}",
        "\"graph_proposal\":${Line.json_quote(gp)}",
        "\"backup_manifest\":${backup_json}}",
    ], ",")
}

# Snapshot checksum over every header field and move code. It is a
# tamper-evident seal, not a signature: casual edits to hint counts,
# level or seed fail it, and restore additionally validates that the
# claimed state is reachable under the current rules.
snapshot_checksum : Model -> U64
snapshot_checksum = |m| {
    showing = if hint_showing(m) { 1 } else { 0 }
    bot_flag = if m.bot { 1 } else { 0 }
    fields = [
        m.cursor,
        m.held,
        hints_used(m, "A"),
        hints_used(m, "B"),
        undos_used(m, "A"),
        undos_used(m, "B"),
        showing,
        m.seed,
        m.level,
        bot_flag,
    ]
    List.fold(List.concat(fields, m.moves), 7, |acc, n| (acc * 31 + n + 11) % 97)
}

# Two decimal digits per code. New snapshots are M5 (hotseat) / M6
# (bot): cursor, held, hints per side, undos per side, hint showing,
# seed, level, checksum, then up to thirty move codes. Legacy M1-M4
# snapshots still restore (see restore); they are never written again,
# because their header cannot carry undo charges, seed or level.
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
id_raw_snapshot = |m| {
    prefix = if m.bot { "M6" } else { "M5" }
    start = "${prefix}${RocText.zero_pad(m.cursor, 2)}${RocText.zero_pad(m.held, 2)}${RocText.zero_pad(hints_used(m, "A"), 2)}${RocText.zero_pad(hints_used(m, "B"), 2)}${RocText.zero_pad(undos_used(m, "A"), 2)}${RocText.zero_pad(undos_used(m, "B"), 2)}${RocText.zero_pad(if hint_showing(m) { 1 } else { 0 }, 2)}${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.level, 2)}${RocText.zero_pad(snapshot_checksum(m), 2)}"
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
        toggle_bot(m)
    } else if cmd_text == "next" {
        # Legacy tapes only: live early `next` no longer records.
        { ..m, history: List.append(m.history, "next") }
    } else if Str.starts_with(cmd_text, "hint ") {
        # Recompute the hint at this exact position: same cursor, same
        # held stone, same canonical tape entry, no move made. Forced,
        # so legacy tapes with repeat hints still replay their charges.
        apply_hint(m, Bool.True)
    } else if cmd_text == "undo A" or cmd_text == "undo B" {
        # A canonical charge tape (hint, undo) replays the charge even
        # when the undone move is no longer on the board to take back.
        if undo_available(m) { undo_model(m) } else { { ..m, history: List.append(m.history, cmd_text) } }
    } else {
        apply_algebraic(m, cmd_text, Bool.False)
    }

# Restore validates reachable state, not just shape: every move code
# must replay legally in sequence (no trailing codes after the finish),
# the cursor and held stone must be playable, a showing hint must
# belong to the side to move in an unfinished match, and modern M5/M6
# headers must respect the hint/undo caps, the level cap and the
# checksum. Legacy M1 (hotseat) / M2 (bot) / M3 / M4 (hinted) headers
# restore with seed and level zero and their original hint allowance;
# charge interleaving on the tape is reconstructed canonically (counts,
# score and showing flag exact), the same fidelity as before.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    if Str.starts_with(text, "{") {
        HistorySave.restore(text, init, history_step, |m| m.history, compute_hash)
    } else {
        bytes = Str.to_utf8(text)
        size = List.len(bytes)
        head = RocText.text_of(List.take_first(bytes, 2))
        modern = head == "M5" or head == "M6"
        legacy_hinted = head == "M3" or head == "M4"
        legacy = head == "M1" or head == "M2"
        header = if modern { 22 } else if legacy_hinted { 12 } else { 6 }
        if size < header or size > header + 60 or size % 2 != 0 {
            init(0)
        } else if !modern and !legacy_hinted and !legacy {
            init(0)
        } else {
            bot_flag = head == "M2" or head == "M4" or head == "M6"
            actions = List.map_with_index(List.repeat("", (size - header) / 2), |_slot, i| number(bytes, header + i * 2))
            seed = if modern { number(bytes, 16) } else { 0 }
            level = if modern { number(bytes, 18) } else { 0 }
            replay = replay_moves(actions, bot_flag, seed, level)
            cursor = number(bytes, 2)
            hints_a = if legacy { 0 } else { number(bytes, 6) }
            hints_b = if legacy { 0 } else { number(bytes, 8) }
            undos_a = if modern { number(bytes, 10) } else { 0 }
            undos_b = if modern { number(bytes, 12) } else { 0 }
            showing = if modern { number(bytes, 14) } else if legacy_hinted { number(bytes, 10) } else { 0 }
            hint_entries = List.concat(List.repeat("hint A", hints_a), List.repeat("hint B", hints_b))
            # A showing hint is the last tape entry and belongs to the
            # side to move, so that side's entries go last.
            showing_hints = if turn(replay) == "A" {
                List.concat(List.repeat("hint B", hints_b), List.repeat("hint A", hints_a))
            } else {
                List.concat(List.repeat("hint A", hints_a), List.repeat("hint B", hints_b))
            }
            undo_entries = List.concat(List.repeat("undo A", undos_a), List.repeat("undo B", undos_b))
            history = if showing == 1 {
                List.concat(replay.history, List.concat(undo_entries, showing_hints))
            } else {
                List.concat(List.concat(hint_entries, undo_entries), replay.history)
            }
            candidate = { ..replay, cursor, held: number(bytes, 4), history }
            frozen = replay.outcome != "in_progress"
                and (candidate.cursor != replay.cursor or candidate.held != replay.held)
            showing_bad = showing > 1
                or (showing == 1 and (replay.outcome != "in_progress"
                    or (if turn(replay) == "A" { hints_a } else { hints_b }) == 0))
            modern_bad = modern and (hints_a > 3 or hints_b > 3 or undos_a + undos_b > 3
                or level > 5 or number(bytes, 20) != snapshot_checksum(candidate)
                or snapshot(candidate) != text)
            legacy_bad = legacy_hinted and hints_a + hints_b > 99
            if cursor >= 9 or frozen or showing_bad or modern_bad or legacy_bad
                or replay.moves != actions or !valid_hand(candidate) {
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
    and buttons(picked) == "Buttons: w a s z hint undo reset"
}
expect play("xsxwdxsxwdx").outcome == "A"
expect restore("M1000000") == init(0)

# Repeat the same pair of slides and their reversals six times: a draw
# at the thirty-turn limit, graded C clean.
expect {
    placed = play("xsxwdxssdxwxsaax")
    tied = List.fold(List.repeat([20, 85, 28, 53], 6), placed, |m, cycle| List.fold(cycle, m, commit))
    tied.outcome == "draw" and List.len(tied.moves) == 30 and restore(snapshot(tied)) == tied
    and grade(tied) == "C"
    and grade({ ..tied, history: List.concat(tied.history, ["hint A", "undo A"]) }) == "D"
}

# Typed algebraic commands match the 7-turn win oracle.
expect {
    cmds = ["place a1", "place b1", "place a2", "place c1", "place b3", "place c2", "move b3 a3"]
    alg = List.fold(cmds, init(0), |m, c| update(m, 1, c))
    alg.outcome == "A" and List.len(alg.moves) == 7 and line(alg.board, "A", 0, 1)
}

# Undo reverts the last move cleanly, at a 25-point charge to B, the
# side whose move came back.
expect {
    m1 = update(init(0), 1, "a1")
    m2 = update(m1, 1, "b1")
    undone = update(m2, 1, "undo")
    List.len(undone.moves) == 1 and at(undone.board, 0) == "A" and at(undone.board, 3) == "."
    and undos_used(undone, "B") == 1
}

# The bot blocks an immediate mill threat and takes an immediate win.
expect {
    # A takes a1, bot takes the hub, A threatens the top row, bot blocks.
    blocked = List.fold(["bot", "a1", "a2"], init(0), |m, c| update(m, 1, c))
    blocked.bot and at(blocked.board, 4) == "B" and at(blocked.board, 2) == "B"
}

expect {
    # B has 6 and 7, can win immediately on 8 (c3).
    win_setup = replay_moves([0, 6, 1, 7, 3], Bool.True, 0, 0)
    bot_win = maybe_bot_reply(win_setup)
    bot_win.outcome == "B" and at(bot_win.board, 8) == "B"
}

# Lose to completion against the bot: A ignores the diagonal threat
# and B completes it on turn six. Grade F, dead buttons gone, and the
# rematch retries the same level on the next seed.
expect {
    lost = List.fold(["bot", "a1", "a2", "b1"], init(0), |m, c| update(m, 1, c))
    rematched = update(lost, 1, "next")
    lost.outcome == "B" and List.len(lost.moves) == 6
    and grade(lost) == "F"
    and buttons(lost) == "Buttons: next bot reset"
    and Str.contains(view(lost), "Grade F")
    and rematched.bot and rematched.level == 0 and rematched.seed == 1
    and List.is_empty(rematched.moves) and rematched.outcome == "in_progress"
}

# Grade bands: fast clean win S, the same win with bought help A then
# B, a close loss D. C and F are covered by the draw and bot-loss
# expects above.
expect {
    close_loss = List.fold(
        ["place b2", "place a1", "place c1", "place a2", "place c3", "place a3"],
        init(0),
        |m, c| update(m, 1, c),
    )
    one_charge = { ..finish, history: List.append(finish.history, "hint A") }
    three_charges = { ..finish, history: List.concat(finish.history, ["hint A", "hint A", "undo A"]) }
    grade(finish) == "S"
    and grade(one_charge) == "A"
    and grade(three_charges) == "B"
    and close_loss.outcome == "B" and grade(close_loss) == "D"
    and grade(init(0)) == "-"
}

# HistorySave JSON roundtrip, M6 bot snapshot roundtrip, and id.backup/v2 records.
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
        and Str.contains(rec, "\"grade\":\"S\"")
        and !List.any(Str.to_utf8(view(init(0))), |b| b == 27)
}

# HistorySave roundtrip preserves bot mode and cursor-moved board state.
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

# Live score and the state-aware button row show in view; score,
# charges, seed and level show in records. No dead commands at start:
# no undo with no moves, no next before the finish, no z empty-handed.
expect {
    placed = update(init(0), 1, "a1")
    Str.contains(view(init(0)), "Score A 0  B 0  Hints 0")
        and buttons(init(0)) == "Buttons: s d x hint bot reset"
        and !Str.contains(view(init(0)), "Danger")
        and live_score(placed, "A") == 115
        and Str.contains(view(placed), "Score A 115  B 0")
        and Str.contains(records(placed), "\"score_a\":115")
        and Str.contains(records(placed), "\"hints_used\":0")
        and Str.contains(records(placed), "\"undos_used\":0")
        and Str.contains(records(placed), "\"seed\":0")
        and Str.contains(records(placed), "\"level\":0")
}

# A hint names a legal move, moves the cursor onto it, and costs 25
# points charged to the side that bought it; X then plays the hinted
# move. Repeating the hint while it shows charges nothing more.
expect {
    hinted = update(init(0), 1, "hint")
    played = update(hinted, 1, "x")
    List.any(legal_codes(init(0)), |code| code == 4)
        and hinted.cursor == 4
        and hints_used(hinted, "A") == 1
        and live_score(hinted, "A") == live_score(init(0), "A") - 25
        and Str.contains(view(hinted), "Hint: place b2")
        and update(hinted, 1, "hint") == hinted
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
    placed = replay_moves([0, 3, 1, 8, 5, 6], Bool.False, 0, 0)
    hinted = update(placed, 1, "hint")
    hinted.cursor == 2
        and hinted.held == 5
        and Str.contains(view(hinted), "Hint: move b3 a3")
        and update(hinted, 1, "x").outcome == "A"
}

# Next before the end and mid-match bot toggles are no-ops; after a win
# next rematches with the bot preserved, the seed advanced and the
# level escalated, while reset restarts the same seed at level 0.
expect {
    bot_finish = update(finish, 1, "bot")
    rematched = update(bot_finish, 1, "next")
    placed = update(init(0), 1, "a1")
    update(init(0), 1, "next") == init(0)
        and update(placed, 1, "bot") == placed
        and update(update(init(0), 1, "bot"), 1, "bot") == init(0)
        and update(finish, 1, "next").level == 1
        and update(finish, 1, "next").seed == 1
        and rematched.bot
        and rematched.level == 1
        and rematched.seed == 1
        and List.is_empty(rematched.moves)
        and rematched.outcome == "in_progress"
        and rematched.history == ["bot"]
        and snapshot(rematched) == "M600090000000000010117"
        and update({ ..finish, level: 5 }, 1, "next").level == 5
}

# Undo never refunds: a hint bought, played and taken back still costs
# its 25, and the undo itself costs 25 more. The tape replays the same
# charges through HistorySave.
expect {
    undone = List.fold(["hint", "x", "undo"], init(0), |m, c| update(m, 1, c))
    tape = restore(HistorySave.write(0, undone.history, compute_hash(undone)))
    List.is_empty(undone.moves)
        and hints_used(undone, "A") == 1
        and undos_used(undone, "A") == 1
        and live_score(undone, "A") == -50
        and List.is_empty(tape.moves)
        and hints_used(tape, "A") == 1
        and undos_used(tape, "A") == 1
        and live_score(tape, "A") == -50
}

# Hint and undo caps: three of each per match, then both refuse, even
# across takebacks that rewind the board to the same position.
expect {
    cycle = ["hint", "x", "undo", "hint", "x", "undo", "hint", "x", "undo"]
    spent = List.fold(cycle, init(0), |m, c| update(m, 1, c))
    placed = update(spent, 1, "x")
    hints_used(spent, "A") == 3
        and undos_used(spent, "A") == 3
        and live_score(spent, "A") == -150
        and update(spent, 1, "hint") == spent
        and placed.moves == [0]
        and update(placed, 1, "undo") == placed
}

# Junk never mutates: unknown words, bad junctions, wrong-phase
# algebraic commands, cursor moves into the edge, and z empty-handed.
expect {
    update(init(0), 1, "garbage") == init(0)
    and update(init(0), 1, "place z9") == init(0)
    and update(init(0), 1, "move a1 a2") == init(0)
    and update(init(0), 1, "w") == init(0)
    and update(init(0), 1, "a") == init(0)
    and update(init(0), 1, "z") == init(0)
    and update(finish, 1, "hint") == finish
    and update(finish, 1, "undo") == finish
}

# The seed is real state: it survives snapshots and reset, and init
# normalises it to the two digits snapshots carry.
expect {
    seeded = update(init(7), 1, "a1")
    init(107).seed == 7
    and restore(snapshot(init(7))) == init(7)
    and restore(snapshot(seeded)) == seeded
    and update(seeded, 1, "reset") == init(7)
    and Str.contains(view(init(7)), "Seed 7")
}

# Old M1/M2/M3/M4 snapshots restore exactly as before.
expect {
    bot_m = update(update(init(0), 1, "bot"), 1, "a1")
    hinted = update(init(0), 1, "hint")
    bot_hinted_start = update(update(init(0), 1, "bot"), 1, "hint")
    restore("M1020900030108050656") == finish
        and restore("M204090004") == bot_m
        and restore("M10009") == init(0)
        and restore("M30409010001") == hinted
        and restore("M40409010001") == bot_hinted_start
}

# New M5/M6 snapshots carry charges, seed and level with a checksum:
# editing a hint count breaks the seal, and even a correctly sealed
# header is rejected when its charges or level are unreachable.
expect {
    hinted = update(init(0), 1, "hint")
    played = update(hinted, 1, "x")
    bot_m = update(update(init(0), 1, "bot"), 1, "a1")
    bot_hinted = update(bot_m, 1, "hint")
    tape = restore(HistorySave.write(0, hinted.history, compute_hash(hinted)))
    snapshot(init(0)) == "M500090000000000000091"
        and snapshot(hinted) == "M504090100000001000033"
        and snapshot(bot_m) == "M6040900000000000000790004"
        and restore(snapshot(hinted)) == hinted
        and restore(snapshot(played)) == played
        and Str.starts_with(snapshot(bot_hinted), "M6")
        and restore(snapshot(bot_hinted)) == bot_hinted
        and restore("M504090200000001000033") == init(0)
        and restore("M504090400000001000039") == init(0)
        and restore("M500090000000000000979") == init(0)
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
        and update(init(0), 1, "[Reset]") == update(init(0), 1, "reset")
        and update(update(init(0), 1, "a1"), 1, "[Undo]") == update(update(init(0), 1, "a1"), 1, "undo")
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
    sample = "{\"score_a\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score_a\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score_a\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score_a\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
