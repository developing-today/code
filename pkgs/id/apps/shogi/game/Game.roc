import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList
import primitives.Cohort

## Shogi: Japanese chess on a 9x9 board, for two players at one screen.
##
## Sente (black, uppercase, moves first, at the bottom) and gote (white,
## lowercase, at the top) take turns. Captured pieces change sides and go
## into the captor's hand, unpromoted, and a turn can drop a piece from the
## hand onto any empty square instead of moving.
##
## Rules implemented:
##
## - Movement of king, rook, bishop, gold, silver, knight, lance and pawn,
##   and of the promoted dragon (rook plus king steps diagonally), horse
##   (bishop plus king steps orthogonally) and the gold-moving promoted
##   silver, knight, lance and pawn.
## - Promotion is optional for a move that starts or ends in the far three
##   ranks, and forced when the piece could never move again: a pawn or
##   lance on the last rank, a knight on the last two.
## - Drops: never onto the last rank for a pawn or lance or the last two
##   for a knight, never a second unpromoted pawn on a file (nifu), and
##   never a pawn drop that gives immediate checkmate (uchifuzume).
## - No move may leave your own king in check. A side with no legal move
##   loses (checkmate when in check). A position repeated for the fourth
##   time is a draw (sennichite), except that a side giving continuous
##   check across the repetition loses (perpetual check). A player may
##   also resign.
##
## Squares use USI coordinates: files 9 to 1 from left to right as sente
## sees the board, ranks a to i from top to bottom. Moves are typed in USI
## form: `7g7f`, `8h2b+` (promote), `P*5e` (drop). Commands are
## case-insensitive. `cpu` toggles a solo opponent playing gote (only
## before the first move or between games, so it cannot be switched off
## to take over a losing gote); the seed varies the CPU's choice among
## near-best moves, so rematches are not identical.
##
## Arcade layer: a score and grade (S-F, from sente's side), a capped and
## costed `hint` (3 per game, 150 points each) and `undo` (3 per game,
## 100 points each, never after the game ends and never refunding hints).
## `next` after a sente win raises the level (the CPU blunders less and
## gote starts with a growing hand handicap); after a loss it eases.
## Restarting or starting a new seed mid-game abandons the game and
## counts as a loss, so a losing position cannot be wiped for free.
## Restart and next preserve the cpu setting, level (next adjusts it)
## and the win/loss/draw record.
##
## Every move is a pure transition. Anything illegal (a malformed move, a
## move of the wrong side, a move into check, any move after the game
## ends) leaves the position unchanged, consumes no turn, and explains
## itself in a NOTICE line instead of failing silently.

Pos : { board : List(U64), hands : List(U64), turn : U64 }

Move : { from : U64, to : U64, drop : U64, promote : Bool }

Dir : { dx : U64, dy : U64 }

Model : {
    seed : U64,
    pos : Pos,
    history : List(Str),
    keys : List(Str),
    checks : List(Bool),
    status : Str,
    winner : U64,
    selected : U64,
    cpu : Bool,
    notice : Str,
    level : U64,
    hints : U64,
    undos : U64,
    wins : U64,
    losses : U64,
    draws : U64,
    difficulty : Str,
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

## ---- pieces --------------------------------------------------------------------

## Kinds 1 to 14 for sente; gote adds 16. Kinds 1 to 7 are also the hand
## order, so a hand slot is kind - 1.
pawn : U64
pawn = 1
lance : U64
lance = 2
knight : U64
knight = 3
silver : U64
silver = 4
gold : U64
gold = 5
bishop : U64
bishop = 6
rook : U64
rook = 7
king : U64
king = 8
horse : U64
horse = 13
dragon : U64
dragon = 14

no_selection : U64
no_selection = 999

## The letter of an unpromoted kind; promoted kinds use their base letter.
letter : U64 -> Str
letter = |k| List.get(["?", "P", "L", "N", "S", "G", "B", "R", "K", "P", "L", "N", "S", "B", "R"], k) ?? "?"

side_of : U64 -> U64
side_of = |p| if p == 0 { 0 } else if p > 16 { 2 } else { 1 }

kind_of : U64 -> U64
kind_of = |p| if p > 16 { p - 16 } else { p }

promoted_kind : U64 -> U64
promoted_kind = |k| if k <= silver { k + 8 } else if k == bishop { horse } else if k == rook { dragon } else { k }

base_kind : U64 -> U64
base_kind = |k| if k == horse { bishop } else if k == dragon { rook } else if k >= 9 { k - 8 } else { k }

can_promote : U64 -> Bool
can_promote = |k| k <= silver or k == bishop or k == rook

other : U64 -> U64
other = |s| if s == 1 { 2 } else { 1 }

## ---- geometry --------------------------------------------------------------------

## Steps as offsets plus 2 (so dx = 1 means one file to the left as sente
## sees it); dy = 1 is forward for sente. Gote mirrors dy.
forward_steps : U64 -> List(Dir)
forward_steps = |k| {
    gold_steps = [{ dx: 1, dy: 1 }, { dx: 2, dy: 1 }, { dx: 3, dy: 1 }, { dx: 1, dy: 2 }, { dx: 3, dy: 2 }, { dx: 2, dy: 3 }]
    if k == pawn {
        [{ dx: 2, dy: 1 }]
    } else if k == knight {
        [{ dx: 1, dy: 0 }, { dx: 3, dy: 0 }]
    } else if k == silver {
        [{ dx: 1, dy: 1 }, { dx: 2, dy: 1 }, { dx: 3, dy: 1 }, { dx: 1, dy: 3 }, { dx: 3, dy: 3 }]
    } else if k == gold or (k >= 9 and k <= 12) {
        gold_steps
    } else if k == king {
        List.concat(diagonal, orthogonal)
    } else if k == horse {
        orthogonal
    } else if k == dragon {
        diagonal
    } else {
        []
    }
}

slides : U64 -> List(Dir)
slides = |k| {
    if k == lance {
        [{ dx: 2, dy: 1 }]
    } else if k == bishop or k == horse {
        diagonal
    } else if k == rook or k == dragon {
        orthogonal
    } else {
        []
    }
}

diagonal : List(Dir)
diagonal = [{ dx: 1, dy: 1 }, { dx: 3, dy: 1 }, { dx: 1, dy: 3 }, { dx: 3, dy: 3 }]

orthogonal : List(Dir)
orthogonal = [{ dx: 2, dy: 1 }, { dx: 2, dy: 3 }, { dx: 1, dy: 2 }, { dx: 3, dy: 2 }]

## One step from a square for a side, or Err off the board.
step : U64, Dir, U64 -> Try(U64, [Off])
step = |index, d, s| {
    dy = if s == 1 { d.dy } else { 4 - d.dy }
    c = index % 9 + d.dx
    r = index / 9 + dy
    if c >= 2 and c <= 10 and r >= 2 and r <= 10 { Ok((r - 2) * 9 + c - 2) } else { Err(Off) }
}

## Rows 0 to 2 are sente's promotion zone and rows 6 to 8 gote's.
in_zone : U64, U64 -> Bool
in_zone = |s, row| if s == 1 { row <= 2 } else { row >= 6 }

## A pawn or lance on the last rank, or a knight on the last two, could
## never move again.
dead_end : U64, U64, U64 -> Bool
dead_end = |s, k, row| {
    far = if s == 1 { row } else { 8 - row }
    if k == pawn or k == lance { far == 0 } else if k == knight { far <= 1 } else { Bool.False }
}

## ---- positions -----------------------------------------------------------------

start_rows : List(Str)
start_rows = ["lnsgkgsnl", ".r.....b.", "ppppppppp", ".........", ".........", ".........", "PPPPPPPPP", ".B.....R.", "LNSGKGSNL"]

## A board from nine rows of letters: uppercase sente, lowercase gote, a
## `+` before a letter for a promoted piece, `.` for an empty square.
board_from_rows : List(Str) -> List(U64)
board_from_rows = |rows| List.fold(rows, [], |acc, row| {
    cells = List.fold(Str.to_utf8(row), { out: [], plus: Bool.False }, |st, b| {
        if b == 43 {
            { out: st.out, plus: Bool.True }
        } else {
            upper = if b >= 97 and b <= 122 { b - 32 } else { b }
            base = letter_kind(upper)
            k = if base == 0 { 0 } else if st.plus { promoted_kind(base) } else { base }
            piece = if k == 0 { 0 } else if b >= 97 { k + 16 } else { k }
            { out: List.append(st.out, piece), plus: Bool.False }
        }
    })
    List.concat(acc, cells.out)
})

## The kind for an uppercase letter, or 0.
letter_kind : U8 -> U64
letter_kind = |b| List.fold(RocList.range(1, 9), 0, |found, k| if found == 0 and Str.to_utf8(letter(k)) == [b] { k } else { found })

start_pos : Pos
start_pos = { board: board_from_rows(start_rows), hands: List.repeat(0, 14), turn: 1 }

cell : List(U64), U64 -> U64
cell = |board, i| List.get(board, i) ?? 0

hand_count : Pos, U64, U64 -> U64
hand_count = |pos, s, k| List.get(pos.hands, (s - 1) * 7 + k - 1) ?? 0

king_square : List(U64), U64 -> U64
king_square = |board, s| {
    target = if s == 1 { king } else { king + 16 }
    List.fold(RocList.range(0, 81), 81, |found, i| if found == 81 and cell(board, i) == target { i } else { found })
}

## ---- attacks and moves ----------------------------------------------------------

## Does the piece on `from` attack `target`?
attacks_from : List(U64), U64, U64 -> Bool
attacks_from = |board, from, target| {
    p = cell(board, from)
    s = side_of(p)
    k = kind_of(p)
    by_step = !List.all(forward_steps(k), |d| !lands(from, d, s, target))
    by_slide = !List.all(slides(k), |d| !ray_hits(board, from, d, s, target))
    by_step or by_slide
}

lands : U64, Dir, U64, U64 -> Bool
lands = |from, d, s, target| match step(from, d, s) {
    Ok(next) => next == target
    Err(_) => Bool.False
}

ray_hits : List(U64), U64, Dir, U64, U64 -> Bool
ray_hits = |board, at, d, s, target| match step(at, d, s) {
    Ok(next) => if next == target { Bool.True } else if cell(board, next) != 0 { Bool.False } else { ray_hits(board, next, d, s, target) }
    Err(_) => Bool.False
}

## Is square `target` attacked by any piece of side `by`?
attacked : List(U64), U64, U64 -> Bool
attacked = |board, target, by| !List.all(RocList.range(0, 81), |i| side_of(cell(board, i)) != by or !attacks_from(board, i, target))

in_check : Pos, U64 -> Bool
in_check = |pos, s| {
    k = king_square(pos.board, s)
    k < 81 and attacked(pos.board, k, other(s))
}

## Every move of the side to move that obeys piece movement, promotion and
## drop rules, before the king-safety and uchifuzume checks.
pseudo_moves : Pos -> List(Move)
pseudo_moves = |pos| {
    s = pos.turn
    board = pos.board
    on_board = List.fold(RocList.range(0, 81), [], |acc, from| {
        p = cell(board, from)
        if side_of(p) != s {
            acc
        } else {
            k = kind_of(p)
            stepped = List.fold(forward_steps(k), [], |ts, d| {
                match step(from, d, s) {
                    Ok(t) => if side_of(cell(board, t)) == s { ts } else { List.append(ts, t) }
                    Err(_) => ts
                }
            })
            reach = List.fold(slides(k), stepped, |ts, d| ray_targets(board, from, d, s, ts))
            List.fold(reach, acc, |ms, t| {
                optional = can_promote(k) and (in_zone(s, from / 9) or in_zone(s, t / 9))
                forced = dead_end(s, k, t / 9)
                plain = if forced { ms } else { List.append(ms, { from, to: t, drop: 0, promote: Bool.False }) }
                if optional { List.append(plain, { from, to: t, drop: 0, promote: Bool.True }) } else { plain }
            })
        }
    })
    drops = List.fold(RocList.range(1, 8), [], |acc, k| {
        if hand_count(pos, s, k) == 0 {
            acc
        } else {
            own_pawn = if s == 1 { pawn } else { pawn + 16 }
            List.fold(RocList.range(0, 81), acc, |ms, t| {
                col = t % 9
                nifu = k == pawn and !List.all(RocList.range(0, 9), |r| cell(board, r * 9 + col) != own_pawn)
                if cell(board, t) != 0 or dead_end(s, k, t / 9) or nifu {
                    ms
                } else {
                    List.append(ms, { from: 81, to: t, drop: k, promote: Bool.False })
                }
            })
        }
    })
    List.concat(on_board, drops)
}

ray_targets : List(U64), U64, Dir, U64, List(U64) -> List(U64)
ray_targets = |board, at, d, s, acc| match step(at, d, s) {
    Ok(next) => {
        owner = side_of(cell(board, next))
        if owner == s {
            acc
        } else if owner == 0 {
            ray_targets(board, next, d, s, List.append(acc, next))
        } else {
            List.append(acc, next)
        }
    }
    Err(_) => acc
}

apply_move : Pos, Move -> Pos
apply_move = |pos, m| {
    s = pos.turn
    offset = if s == 1 { 0 } else { 16 }
    if m.from == 81 {
        slot = (s - 1) * 7 + m.drop - 1
        {
            board: RocList.replace_at(pos.board, m.to, m.drop + offset),
            hands: RocList.replace_at(pos.hands, slot, (List.get(pos.hands, slot) ?? 1) - 1),
            turn: other(s),
        }
    } else {
        captured = cell(pos.board, m.to)
        hands =
            if captured == 0 {
                pos.hands
            } else {
                slot = (s - 1) * 7 + base_kind(kind_of(captured)) - 1
                RocList.replace_at(pos.hands, slot, (List.get(pos.hands, slot) ?? 0) + 1)
            }
        k = kind_of(cell(pos.board, m.from))
        moved = if m.promote { promoted_kind(k) } else { k }
        {
            board: RocList.replace_at(RocList.replace_at(pos.board, m.from, 0), m.to, moved + offset),
            hands,
            turn: other(s),
        }
    }
}

## Legal moves: the mover's king is not left in check, and (when `deep`)
## a pawn drop may not give checkmate. The checkmate test inside that rule
## uses the shallow move list.
legal_moves_with : Pos, Bool -> List(Move)
legal_moves_with = |pos, deep| {
    s = pos.turn
    List.keep_if(pseudo_moves(pos), |m| {
        next = apply_move(pos, m)
        if in_check(next, s) {
            Bool.False
        } else if deep and m.from == 81 and m.drop == pawn and in_check(next, other(s)) {
            !List.is_empty(legal_moves_with(next, Bool.False))
        } else {
            Bool.True
        }
    })
}

legal_moves : Pos -> List(Move)
legal_moves = |pos| legal_moves_with(pos, Bool.True)

## ---- notation ------------------------------------------------------------------

square_name : U64 -> Str
square_name = |i| {
    files = ["9", "8", "7", "6", "5", "4", "3", "2", "1"]
    ranks = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
    "${List.get(files, i % 9) ?? "?"}${List.get(ranks, i / 9) ?? "?"}"
}

usi : Move -> Str
usi = |m| {
    if m.from == 81 {
        "${letter(m.drop)}*${square_name(m.to)}"
    } else {
        plus = if m.promote { "+" } else { "" }
        "${square_name(m.from)}${square_name(m.to)}${plus}"
    }
}

## SFEN of a position (board, side to move, hands, move number).
sfen : Pos, U64 -> Str
sfen = |pos, ply| {
    rows = List.map(RocList.range(0, 9), |r| {
        done = List.fold(RocList.range(0, 9), { text: "", gap: 0.U64 }, |st, c| {
            p = cell(pos.board, r * 9 + c)
            if p == 0 {
                { text: st.text, gap: st.gap + 1 }
            } else {
                k = kind_of(p)
                mark = if k >= 9 and k != king { "+" } else { "" }
                name = if side_of(p) == 2 { RocText.lowercase(letter(k)) } else { letter(k) }
                gap_text = if st.gap > 0 { st.gap.to_str() } else { "" }
                { text: "${st.text}${gap_text}${mark}${name}", gap: 0.U64 }
            }
        })
        if done.gap > 0 { "${done.text}${done.gap.to_str()}" } else { done.text }
    })
    in_hand = List.fold([1, 2], "", |acc, s| List.fold([rook, bishop, gold, silver, knight, lance, pawn], acc, |text, k| {
        n = hand_count(pos, s, k)
        name = if s == 2 { RocText.lowercase(letter(k)) } else { letter(k) }
        if n == 0 { text } else if n == 1 { "${text}${name}" } else { "${text}${n.to_str()}${name}" }
    }))
    side = if pos.turn == 1 { "b" } else { "w" }
    hands = if in_hand == "" { "-" } else { in_hand }
    placed = Str.join_with(rows, "/")
    move_number = ply + 1
    "${placed} ${side} ${hands} ${move_number.to_str()}"
}

## The position part of the SFEN, for repetition.
position_key : Pos -> Str
position_key = |pos| sfen(pos, 0)

## ---- game flow -----------------------------------------------------------------

hint_cap : U64
hint_cap = 3

undo_cap : U64
undo_cap = 3

max_level : U64
max_level = 6

## Level 1 is the standard setup. Level 0 eases (sente starts with a
## pawn in hand); levels 2 to 6 handicap sente by giving gote a growing
## hand: pawn, gold, bishop, rook, rook and bishop.
level_hands : U64 -> List(U64)
level_hands = |level| {
    if level == 0 {
        [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    } else if level == 2 {
        [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]
    } else if level == 3 {
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0]
    } else if level == 4 {
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0]
    } else if level == 5 {
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
    } else if level == 6 {
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1]
    } else {
        List.repeat(0, 14)
    }
}

level_text : U64 -> Str
level_text = |level| {
    if level == 0 {
        "level 0 (easy: sente starts with a pawn in hand)"
    } else if level == 2 {
        "level 2 (gote starts with a pawn in hand)"
    } else if level == 3 {
        "level 3 (gote starts with a gold in hand)"
    } else if level == 4 {
        "level 4 (gote starts with a bishop in hand)"
    } else if level == 5 {
        "level 5 (gote starts with a rook in hand)"
    } else if level == 6 {
        "level 6 (gote starts with rook and bishop in hand)"
    } else {
        "level 1 (standard setup)"
    }
}

init_at : U64, U64, Bool, U64, U64, U64 -> Model
init_at = |seed, level, cpu, wins, losses, draws| {
    pos = { board: start_pos.board, hands: level_hands(level), turn: 1 }
    { difficulty: "normal",
        seed,
        pos,
        history: [],
        keys: [position_key(pos)],
        checks: [in_check(pos, pos.turn)],
        status: "play",
        winner: 0,
        selected: no_selection,
        cpu,
        notice: "",
        level,
        hints: 0,
        undos: 0,
        wins,
        losses,
        draws,
    }
}

init : U64 -> Model
init = |seed| init_at(seed, 1, Bool.False, 0, 0, 0)

with_notice : Model, Str -> Model
with_notice = |model, text| { ..model, notice: text }

## A fresh game carrying the setup and record over; abandoning a game in
## progress (moves played, or hint/undo budget spent) counts as a loss.
fresh_like : Model, U64, U64, Str -> Model
fresh_like = |model, seed, level, text| {
    abandoned = model.status == "play" and (!List.is_empty(model.history) or model.hints > 0 or model.undos > 0)
    fresh = init_at(seed, level, model.cpu, model.wins, model.losses + (if abandoned { 1 } else { 0 }), model.draws)
    with_notice(fresh, text)
}

## ---- solo CPU opponent -----------------------------------------------------
## Greedy one-ply material play for gote: captures, promotion and
## check/mate bonuses fall out of evaluating every legal reply
## position. Deterministic: ties keep the first move in legal order.

piece_value : U64 -> U64
piece_value = |k| List.get([0, 100, 300, 320, 450, 550, 800, 1000, 0, 500, 500, 500, 550, 1100, 1200], k) ?? 0

material : Pos, U64 -> U64
material = |pos, side| {
    board = List.fold(pos.board, 0, |acc, p| if side_of(p) == side { acc + piece_value(kind_of(p)) } else { acc })
    hand = List.fold([pawn, lance, knight, silver, gold, bishop, rook], 0, |acc, k| acc + hand_count(pos, side, k) * (piece_value(k) + piece_value(k) / 10))
    board + hand
}

evaluate : Pos, U64 -> U64
evaluate = |pos, side| {
    own = material(pos, side)
    opp = material(pos, other(side))
    base = if own >= opp { 100000 + own - opp } else { 100000 - (opp - own) }
    if List.is_empty(legal_moves(pos)) { if pos.turn == side { 0 } else { base + 100000 } }
    else if in_check(pos, pos.turn) and pos.turn != side { base + 50 }
    else { base }
}

## How far below its best move the CPU may stray, by level: low levels
## blunder, high levels always play the greedy best. The seed and move
## number pick among the near-best moves, so a rematch differs.
cpu_margin : U64 -> U64
cpu_margin = |level| List.get([350, 180, 90, 40, 15, 0, 0], level) ?? 0

cpu_reply : Model -> Model
cpu_reply = |model| {
    if !model.cpu or model.status != "play" or model.pos.turn != 2 {
        model
    } else {
        scored = List.map(legal_moves(model.pos), |m| { move: m, score: evaluate(apply_move(model.pos, m), 2) })
        best = List.fold(scored, 0, |acc, entry| if entry.score > acc { entry.score } else { acc })
        if List.is_empty(scored) {
            model
        } else {
            near = List.keep_if(scored, |entry| entry.score + cpu_margin(model.level) >= best)
            pick = (model.seed % 997 * 31 + List.len(model.history) * 17 + model.level * 7) % List.len(near)
            match List.get(near, pick) {
                Ok(entry) => commit(model, entry.move)
                Err(_) => model
            }
        }
    }
}

## The greedy best move for the side to move, as USI text ("" if none).
best_move_text : Model -> Str
best_move_text = |model| {
    side = model.pos.turn
    best = List.fold(legal_moves(model.pos), { text: "", score: 0, found: Bool.False }, |acc, m| {
        score = evaluate(apply_move(model.pos, m), side)
        if !acc.found or score > acc.score { { text: usi(m), score: score, found: Bool.True } } else { acc }
    })
    best.text
}

## Score from sente's side, kept as a rank offset by 20000 so debt (hint
## and undo costs, material deficit, a loss) shows as a negative score.
score_rank : Model -> U64
score_rank = |model| {
    own = material(model.pos, 1)
    opp = material(model.pos, 2)
    bonus = if model.winner == 1 { 1000 } else if model.status == "repetition" { 300 } else { 0 }
    gains = 400 + (if own > opp { own - opp } else { 0 }) + bonus
    costs = (if opp > own { opp - own } else { 0 }) + model.hints * 150 + model.undos * 100 + List.len(model.history) * 3 + (if model.winner == 2 { 600 } else { 0 })
    if 20000 + gains >= costs { 20000 + gains - costs } else { 0 }
}

score_text : Model -> Str
score_text = |model| {
    rank = score_rank(model)
    if rank >= 20000 { (rank - 20000).to_str() } else { "-${(20000 - rank).to_str()}" }
}

grade_text : Model -> Str
grade_text = |model| {
    rank = score_rank(model)
    if rank >= 21500 {
        "S"
    } else if rank >= 21100 {
        "A"
    } else if rank >= 20700 {
        "B"
    } else if rank >= 20350 {
        "C"
    } else if rank >= 20000 {
        "D"
    } else {
        "F"
    }
}

## Take back the last move (a full round against the CPU) by replaying
## the shortened history. Capped and costed; never after the game ends
## (death cannot be undone) and never refunding hints already spent.
undo : Model -> Model
undo = |model| {
    n = List.len(model.history)
    if model.status != "play" {
        with_notice(model, "the game is over, so undo is closed; type next for the next game or restart to retry this level.")
    } else if n == 0 {
        with_notice(model, "nothing to undo yet; make a move first (for example 7g7f).")
    } else if model.undos >= undo_cap {
        with_notice(model, "undo budget spent (${undo_cap.to_str()} per game); play on, resign, or restart (restarting mid-game counts as a loss).")
    } else {
        keep = if model.cpu and n >= 2 { n - 2 } else { n - 1 }
        moves = List.sublist(model.history, { start: 0, len: keep })
        start = init_at(model.seed, model.level, Bool.False, model.wins, model.losses, model.draws)
        replayed = List.fold(moves, start, |m, move| update(m, 0, move))
        left = undo_cap - model.undos - 1
        {
            ..replayed,
            cpu: model.cpu,
            hints: model.hints,
            undos: model.undos + 1,
            wins: model.wins,
            losses: model.losses,
            draws: model.draws,
            notice: "undid the last ${if model.cpu { "round" } else { "move" }} for 100 points; ${left.to_str()} undo(s) left this game. Hints already spent stay spent.",
        }
    }
}

hint : Model -> Model
hint = |model| {
    if model.status != "play" {
        with_notice(model, "the game is over, so there is nothing to hint; type next or restart.")
    } else if model.hints >= hint_cap {
        with_notice(model, "hint budget spent (${hint_cap.to_str()} per game); type moves to list legal moves, or play on unaided.")
    } else {
        suggestion = best_move_text(model)
        left = hint_cap - model.hints - 1
        {
            ..model,
            hints: model.hints + 1,
            notice: "hint for ${side_name(model.pos.turn)}: try ${suggestion} (cost 150 points, ${left.to_str()} hint(s) left; the charge stands even if you undo).",
        }
    }
}

help_text : Str
help_text = "commands: a USI move like 7g7f, 8h2b+ (promote) or P*5e (drop); hint (3 per game, 150 pts); undo (3 per game, 100 pts); moves; cpu (toggle solo, before move 1 or between games); resign; restart (mid-game counts as a loss); new <seed>; next (after a result: win raises the level, loss eases it); help."

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    one = List.len(args) == 1
    if Str.contains(raw, "{") {
        cpu_reply(update_pointer(model, raw))
    } else if List.is_empty(args) {
        with_notice(model, "empty command; type a move like 7g7f, or help for the command list.")
    } else if command == "help" or command == "?" or command == "commands" {
        if one { with_notice(model, help_text) } else { with_notice(model, "help takes no arguments; type help on its own.") }
    } else if command == "hint" {
        if one { hint(model) } else { with_notice(model, "hint takes no arguments; type hint on its own.") }
    } else if command == "moves" or command == "legal" {
        if !one {
            with_notice(model, "moves takes no arguments; type moves on its own.")
        } else if model.status != "play" {
            with_notice(model, "the game is over, so there are no legal moves; type next or restart.")
        } else {
            names = legal_names(model)
            shown = if List.len(names) > 40 { List.concat(List.sublist(names, { start: 0, len: 40 }), ["..."]) } else { names }
            with_notice(model, "legal moves for ${side_name(model.pos.turn)}: ${Str.join_with(shown, " ")}")
        }
    } else if command == "undo" or command == "takeback" {
        if one { undo(model) } else { with_notice(model, "undo takes no arguments; type undo on its own.") }
    } else if command == "cpu" or command == "solo" {
        if !one {
            with_notice(model, "cpu takes no arguments; type cpu to toggle the solo opponent.")
        } else if model.status == "play" and !List.is_empty(model.history) {
            with_notice(model, "cpu can only be toggled before the first move or between games, so a losing side cannot be taken over; restart first (mid-game restart counts as a loss).")
        } else {
            toggled = { ..model, cpu: !model.cpu, selected: no_selection }
            with_notice(toggled, if toggled.cpu { "cpu on: you are sente, the CPU plays gote from the next game or first move." } else { "cpu off: two players at one screen." })
        }
    } else if command == "restart" or command == "reset" {
        if !one {
            with_notice(model, "restart takes no arguments; type restart on its own.")
        } else if model.status == "play" and List.is_empty(model.history) and model.hints == 0 and model.undos == 0 {
            with_notice({ ..model, selected: no_selection }, "already at the starting position of ${level_text(model.level)}; nothing to restart.")
        } else {
            fresh_like(model, model.seed, model.level, "restarted at ${level_text(model.level)} with the same setup and record${if model.status == "play" { "; abandoning the game in progress counts as a loss" } else { "" }}.")
        }
    } else if command == "new" {
        if List.len(args) != 2 {
            with_notice(model, "new needs a seed number, for example new 42; it keeps the cpu setting, level and record.")
        } else {
            match U64.from_str(List.get(args, 1) ?? "") {
                Ok(seed) => fresh_like(model, seed, model.level, "new game, seed ${seed.to_str()}, ${level_text(model.level)}; cpu setting and record kept${if model.status == "play" and !List.is_empty(model.history) { "; abandoning the game in progress counts as a loss" } else { "" }}.")
                Err(_) => with_notice(model, "that seed is not a whole number; try new 42.")
            }
        }
    } else if command == "next" or command == "rematch" {
        if !one {
            with_notice(model, "next takes no arguments; type next on its own after a result.")
        } else if model.status == "play" {
            with_notice(model, "next is for after a result; finish this game first (or resign), because a win raises the level and a loss eases it.")
        } else {
            level = if model.winner == 1 and model.level < max_level { model.level + 1 } else if model.winner == 2 and model.level > 0 { model.level - 1 } else { model.level }
            verdict = if model.winner == 1 { "sente won, so the level rises" } else if model.winner == 2 { "sente lost, so the level eases" } else { "drawn, so the level holds" }
            fresh_like(model, model.seed + 1, level, "${verdict}: ${level_text(level)}. Record kept; good luck.")
        }
    } else if command == "resign" or command == "concede" or command == "surrender" {
        if !one {
            with_notice(model, "resign takes no arguments; type resign on its own.")
        } else if model.status != "play" {
            with_notice(model, "the game is already over (${status_line(model)}); type next or restart.")
        } else {
            winner = other(model.pos.turn)
            {
                ..model,
                history: List.append(model.history, "resign"),
                status: "resigned",
                winner,
                selected: no_selection,
                notice: "",
                wins: model.wins + (if winner == 1 { 1 } else { 0 }),
                losses: model.losses + (if winner == 2 { 1 } else { 0 }),
            }
        }
    } else if !one {
        with_notice(model, "one command at a time: a single move like 7g7f, or help for the command list. Nothing was played.")
    } else if model.status != "play" {
        with_notice(model, "the game is over (${status_line(model)}); moves no longer apply. Type next for the next level or restart to retry.")
    } else {
        cpu_reply(play_text(model, command))
    }
}

## Find the legal move with this USI text (any case). A move whose
## promotion is forced may leave out the `+`.
play_text : Model, Str -> Model
play_text = |model, text| {
    moves = legal_moves(model.pos)
    exact = List.keep_if(moves, |m| RocText.lowercase(usi(m)) == text or (m.from == 81 and RocText.lowercase("${letter(m.drop)}${square_name(m.to)}") == text))
    forced = List.keep_if(moves, |m| m.promote and RocText.lowercase(usi(m)) == "${text}+" and List.all(moves, |n| RocText.lowercase(usi(n)) != text))
    match List.get(List.concat(exact, forced), 0) {
        Ok(m) => commit(model, m)
        Err(_) => {
            names = List.map(moves, usi)
            shown = if List.len(names) > 5 { List.sublist(names, { start: 0, len: 5 }) } else { names }
            tried = if List.len(Str.to_utf8(text)) <= 12 { "\"${text}\"" } else { "that input" }
            with_notice(model, "${tried} is not a legal move for ${side_name(model.pos.turn)} here, so nothing was played and the turn is still yours. Moves look like 7g7f, 8h2b+ or P*5e; check the piece is yours, drops obey nifu and uchifuzume, and your king may not be left in check. Legal examples: ${Str.join_with(shown, " ")} (type moves for all).")
        }
    }
}

first_index : List(Str), Str, U64 -> U64
first_index = |items, target, i| {
    if i >= List.len(items) or (List.get(items, i) ?? "") == target { i } else { first_index(items, target, i + 1) }
}

all_checked_parity : List(Bool), U64, U64, U64 -> Bool
all_checked_parity = |checks, j, last_idx, rem| {
    if j > last_idx {
        Bool.True
    } else if (last_idx - j) % 2 == rem and !(List.get(checks, j) ?? Bool.False) {
        Bool.False
    } else {
        all_checked_parity(checks, j + 1, last_idx, rem)
    }
}

## Returns the side (1 or 2) that gave continuous check across the repetition
## span, or 0 for a normal sennichite draw.
perpetual_checker : List(Str), List(Bool), Str, U64 -> U64
perpetual_checker = |keys, checks, key, mover| {
    start_idx = first_index(keys, key, 0)
    last_idx = List.len(keys) - 1
    if last_idx <= start_idx + 1 {
        0
    } else {
        mover_checks = all_checked_parity(checks, start_idx + 1, last_idx, 0)
        other_checks = all_checked_parity(checks, start_idx + 1, last_idx, 1)
        if mover_checks and !other_checks {
            mover
        } else if other_checks and !mover_checks {
            other(mover)
        } else {
            0
        }
    }
}

## Play a legal move and settle the result: no legal reply loses, the fourth
## time a position appears is a draw unless one side gave perpetual check
## (which loses).
commit : Model, Move -> Model
commit = |model, m| {
    pos = apply_move(model.pos, m)
    key = position_key(pos)
    keys = List.append(model.keys, key)
    checks = List.append(model.checks, in_check(pos, pos.turn))
    seen = List.len(List.keep_if(keys, |k| k == key))
    stuck = List.is_empty(legal_moves(pos))
    checker = if !stuck and seen >= 4 { perpetual_checker(keys, checks, key, model.pos.turn) } else { 0 }
    status =
        if stuck { "checkmate" }
        else if seen >= 4 and checker != 0 { "perpetual_check" }
        else if seen >= 4 { "repetition" }
        else { "play" }
    winner =
        if stuck { model.pos.turn }
        else if seen >= 4 and checker != 0 { other(checker) }
        else { 0 }
    {
        ..model,
        pos,
        history: List.append(model.history, usi(m)),
        keys,
        checks,
        status,
        winner,
        selected: no_selection,
        notice: "",
        wins: model.wins + (if status != "play" and winner == 1 { 1 } else { 0 }),
        losses: model.losses + (if status != "play" and winner == 2 { 1 } else { 0 }),
        draws: model.draws + (if status == "repetition" { 1 } else { 0 }),
    }
}

## Pointer: x is the column from the left (file 9) and y the row from the
## top (rank a) on the board; y = 9 is sente's hand and y = 10 gote's, with
## x = 0 to 6 for pawn, lance, knight, silver, gold, bishop and rook.
## Click a piece (or a hand piece) of the side to move to select it, then a
## square to move or drop there. A primary click promotes when promotion
## is allowed; a secondary click declines it.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        valid = tap.release and tap.is_click and (button == "primary" or button == "secondary")
        x = tap.x
        y = tap.y
        s = model.pos.turn
        if !(tap.release and tap.is_click) {
            model
        } else if !valid {
            with_notice(model, "that click button does nothing here; primary click moves (promoting when allowed), secondary click moves without promoting.")
        } else if model.status != "play" {
            with_notice(model, "the game is over (${status_line(model)}); board clicks no longer apply. Type next or restart.")
        } else if y == 8 + s and x < 7 {
            hand_kind = x + 1
            if model.selected == 100 + hand_kind {
                { ..model, selected: no_selection, notice: "" }
            } else if hand_count(model.pos, s, hand_kind) > 0 {
                { ..model, selected: 100 + hand_kind, notice: "" }
            } else {
                with_notice(model, "${side_name(s)} has no ${letter(hand_kind)} in hand to drop; capture one first, or select a piece on the board.")
            }
        } else if y > 8 or x > 8 {
            with_notice(model, "that click is off the board; click a ${side_name(s)} piece (or its hand row), then a target square.")
        } else {
            target = y * 9 + x
            if target == model.selected {
                { ..model, selected: no_selection, notice: "" }
            } else if side_of(cell(model.pos.board, target)) == s {
                { ..model, selected: target, notice: "" }
            } else if model.selected == no_selection {
                with_notice(model, "select one of ${side_name(s)}'s pieces first, then click where it should go; ${square_name(target)} holds no ${side_name(s)} piece.")
            } else {
                moves = legal_moves(model.pos)
                matching =
                    if model.selected >= 100 {
                        List.keep_if(moves, |m| m.from == 81 and m.drop == model.selected - 100 and m.to == target)
                    } else {
                        List.keep_if(moves, |m| m.from == model.selected and m.to == target)
                    }
                promoting = List.keep_if(matching, |m| m.promote)
                plain = List.keep_if(matching, |m| !m.promote)
                choice = if button == "primary" { List.concat(promoting, plain) } else { plain }
                match List.get(choice, 0) {
                    Ok(m) => commit(model, m)
                    Err(_) => with_notice(model, "the selected piece cannot legally go to ${square_name(target)} (movement, drop rules, or king safety), so nothing was played; pick another square or piece, or type moves.")
                }
            }
        }
    }
    Err(_) => with_notice(model, "that input was not a readable click or command; type a move like 7g7f, or help.")
}

## ---- views -----------------------------------------------------------------------

side_name : U64 -> Str
side_name = |s| if s == 1 { "Sente" } else { "Gote" }

hand_text : Pos, U64 -> Str
hand_text = |pos, s| {
    parts = List.keep_if(List.map([rook, bishop, gold, silver, knight, lance, pawn], |k| {
        n = hand_count(pos, s, k)
        if n == 0 { "" } else { "${letter(k)}${n.to_str()}" }
    }), |t| t != "")
    if List.is_empty(parts) { "-" } else { Str.join_with(parts, " ") }
}

piece_text : U64 -> Str
piece_text = |p| {
    if p == 0 {
        " . "
    } else {
        k = kind_of(p)
        name = if side_of(p) == 2 { RocText.lowercase(letter(k)) } else { letter(k) }
        if k >= 9 and k != king { "+${name} " } else { " ${name} " }
    }
}

status_line : Model -> Str
status_line = |model| {
    s = model.pos.turn
    if model.status == "checkmate" {
        if in_check(model.pos, s) { "CHECKMATE: ${side_name(model.winner)} wins" } else { "NO LEGAL MOVE: ${side_name(model.winner)} wins" }
    } else if model.status == "resigned" {
        "${side_name(other(model.winner))} resigned: ${side_name(model.winner)} wins"
    } else if model.status == "perpetual_check" {
        "PERPETUAL CHECK: ${side_name(other(model.winner))} loses, ${side_name(model.winner)} wins"
    } else if model.status == "repetition" {
        "DRAW by fourfold repetition"
    } else {
        selection =
            if model.selected == no_selection {
                ""
            } else if model.selected >= 100 {
                " - selected ${letter(model.selected - 100)} in hand"
            } else {
                " - selected ${square_name(model.selected)}"
            }
        check = if in_check(model.pos, s) { " - CHECK" } else { "" }
        "${side_name(s)} to move${check}${selection}"
    }
}

danger_line : Model -> Str
danger_line = |model| {
    own = material(model.pos, 1)
    opp = material(model.pos, 2)
    if model.status == "play" and in_check(model.pos, model.pos.turn) {
        "DANGER: ${side_name(model.pos.turn)}'s king is in check - escape, block or capture the attacker now, or the next move may be mate."
    } else if model.status == "play" and opp >= own + 700 {
        "DANGER: sente is down ${(opp - own).to_str()} material; trade pieces, promote, or drop defenders before gote's attack lands."
    } else {
        ""
    }
}

## Only commands that work verbatim right now, for the controls deck.
buttons_line : Model -> Str
buttons_line = |model| {
    commands =
        if model.status != "play" {
            ["next", "restart", "cpu", "help"]
        } else {
            List.concat(
                List.concat(
                    if List.is_empty(model.history) { ["cpu"] } else { [] },
                    if model.hints < hint_cap { ["hint"] } else { [] },
                ),
                List.concat(
                    List.concat(["moves"], if !List.is_empty(model.history) and model.undos < undo_cap { ["undo"] } else { [] }),
                    ["resign", "restart", "help"],
                ),
            )
        }
    "Buttons: ${Str.join_with(List.map(commands, |c| "[${c}]"), " ")}"
}

view : Model -> Str
view = |model| {
    pos = model.pos
    header = "SHOGI seed=${model.seed.to_str()} - move ${(List.len(model.history) + 1).to_str()} - ${level_text(model.level)}"
    goal = "GOAL: checkmate gote (or leave gote with no legal move) before your king falls${if model.cpu { "; you are sente against the CPU" } else { "; cpu toggles a solo opponent" }}. Win to raise the level, lose and it eases."
    danger = danger_line(model)
    notice_line = if model.notice == "" { "" } else { "NOTICE: ${model.notice}" }
    files = "   9  8  7  6  5  4  3  2  1"
    rows = List.map(RocList.range(0, 9), |r| {
        ranks = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
        "|${Str.join_with(List.map(RocList.range(0, 9), |c| piece_text(cell(pos.board, r * 9 + c))), "")}| ${List.get(ranks, r) ?? "?"}"
    })
    last = List.last(model.history) ?? "-"
    lines = List.concat(
        [header, goal, "Gote hand:  ${hand_text(pos, 2)}", files, " +${Str.join_with(List.repeat("---", 9), "")}+"],
        List.map(rows, |t| " ${t}"),
    )
    extras = List.keep_if([danger, notice_line], |t| t != "")
    footer = List.concat([
        " +${Str.join_with(List.repeat("---", 9), "")}+",
        "Sente hand: ${hand_text(pos, 1)}",
        "${status_line(model)} - last move ${last}",
    ], List.concat(extras, [
        "score ${score_text(model)} grade ${grade_text(model)}${if model.status == "play" { " (provisional)" } else { "" }} - material sente ${material(pos, 1).to_str()} gote ${material(pos, 2).to_str()} - cpu ${if model.cpu { "on (you are sente)" } else { "off (two players)" }}",
        "record W${model.wins.to_str()} L${model.losses.to_str()} D${model.draws.to_str()} - hints left ${(hint_cap - model.hints).to_str()} (150 pts) - undos left ${(undo_cap - model.undos).to_str()} (100 pts)",
        "type a move: 7g7f, 8h2b+ (promote), P*5e (drop) - or help",
        buttons_line(model),
    ]))
    Str.join_with(List.concat(lines, footer), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

outcome : Model -> Str
outcome = |model| {
    if model.winner == 1 {
        "sente_wins"
    } else if model.winner == 2 {
        "gote_wins"
    } else if model.status == "repetition" {
        "draw"
    } else {
        "in_progress"
    }
}

legal_names : Model -> List(Str)
legal_names = |model| if model.status == "play" { List.map(legal_moves(model.pos), usi) } else { [] }

## Shogi has no hidden information: both hands are public, so every viewer
## gets the same record. The touch board and the computer opponent choose from
## `legal_moves`.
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
id_raw_records = |model| {
    pos = model.pos
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("shogi") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "sfen", value: RocJson.String(sfen(pos, List.len(model.history))) },
            { key: "turn", value: RocJson.String(if pos.turn == 1 { "sente" } else { "gote" }) },
            { key: "check", value: RocJson.Bool(in_check(pos, pos.turn)) },
            { key: "legal_moves", value: RocJson.from_strings(legal_names(model)) },
            { key: "moves", value: RocJson.from_strings(model.history) },
            { key: "status", value: RocJson.String(model.status) },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "cpu", value: RocJson.Bool(model.cpu) },
            { key: "score", value: RocJson.Number(score_text(model)) },
            { key: "grade", value: RocJson.String(grade_text(model)) },
            { key: "hints_left", value: RocJson.Number((hint_cap - model.hints).to_str()) },
            { key: "undos_left", value: RocJson.Number((undo_cap - model.undos).to_str()) },
            { key: "wins", value: RocJson.Number(model.wins.to_str()) },
            { key: "losses", value: RocJson.Number(model.losses.to_str()) },
            { key: "draws", value: RocJson.Number(model.draws.to_str()) },
            { key: "notice", value: RocJson.String(model.notice) },
            { key: "selected", value: RocJson.String(if model.selected == no_selection { "" } else if model.selected >= 100 { "${letter(model.selected - 100)}*" } else { square_name(model.selected) }) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("shogi") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array([RocJson.String("sente"), RocJson.String("gote")]) },
                    { key: "outcome", value: RocJson.String(outcome(model)) },
                    { key: "summary", value: RocJson.String("${status_line(model)} after ${List.len(model.history).to_str()} moves") },
                ]),
            },
        ]),
        "{}",
    )
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed, the move list (USI text and
## `resign`), the selection, and the arcade fields (level, hint/undo
## budgets spent, record, notice). The SFEN is kept as a check on the
## replay. Fields added after version 1 shipped are additive: a legacy
## snapshot without them restores at level 1 with zeroed budgets and
## record, exactly the state it described.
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
        { key: "moves", value: RocJson.from_strings(model.history) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "cpu", value: RocJson.Number(if model.cpu { "1" } else { "0" }) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "undos", value: RocJson.Number(model.undos.to_str()) },
        { key: "wins", value: RocJson.Number(model.wins.to_str()) },
        { key: "losses", value: RocJson.Number(model.losses.to_str()) },
        { key: "draws", value: RocJson.Number(model.draws.to_str()) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "sfen", value: RocJson.String(sfen(model.pos, List.len(model.history))) },
    ]),
    "{}",
)

## Replay the moves from the level's setup; a move that does not apply, a
## bad selection, an SFEN that disagrees, or arcade fields outside their
## reachable ranges (level 0-6, budgets within their caps, cpu 0/1, a
## bounded record and move list) restores a fresh seed-zero game. An
## over-long notice is dropped rather than trusted.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        level = RocJson.get_number_u64_or(doc, "level", 1)
        hints = RocJson.get_number_u64_or(doc, "hints", 0)
        undos = RocJson.get_number_u64_or(doc, "undos", 0)
        wins = RocJson.get_number_u64_or(doc, "wins", 0)
        losses = RocJson.get_number_u64_or(doc, "losses", 0)
        draws = RocJson.get_number_u64_or(doc, "draws", 0)
        cpu = RocJson.get_number_u64_or(doc, "cpu", 0)
        moves = RocJson.get_strings_or(doc, "moves", [])
        fields_ok = level <= max_level and hints <= hint_cap and undos <= undo_cap and wins <= 10000 and losses <= 10000 and draws <= 10000 and cpu <= 1 and List.len(moves) <= 2000
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !RocJson.has_number_u64(doc, "seed") or !RocJson.has_number_u64(doc, "selected") or !fields_ok {
            init(0)
        } else {
            start = init_at(RocJson.get_number_u64_or(doc, "seed", 0), level, Bool.False, 0, 0, 0)
            replayed = List.fold(moves, { model: start, ok: Bool.True }, |acc, move| {
                next = update(acc.model, 0, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            sel = RocJson.get_number_u64_or(doc, "selected", 0)
            sel_ok = sel == no_selection or (m.status == "play" and ((sel < 81 and side_of(cell(m.pos.board, sel)) == m.pos.turn) or (sel >= 101 and sel <= 107 and hand_count(m.pos, m.pos.turn, sel - 100) > 0)))
            cpu_turn_ok = cpu == 0 or m.status != "play" or m.pos.turn == 1
            consistent = replayed.ok and sel_ok and cpu_turn_ok and RocJson.get_string_or(doc, "sfen", "") == sfen(m.pos, List.len(m.history))
            notice = RocJson.get_string_or(doc, "notice", "")
            if consistent {
                {
                    ..m,
                    selected: sel,
                    cpu: cpu == 1,
                    hints,
                    undos,
                    wins,
                    losses,
                    draws,
                    notice: if List.len(Str.to_utf8(notice)) <= 400 { notice } else { "" },
                }
            } else {
                init(0)
            }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

## ---- deterministic test oracle -------------------------------------------------

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## A test model at a given position, sente to move, with sente's hand in
## pawn, lance, knight, silver, gold, bishop, rook order.
at_position : List(Str), List(U64) -> Model
at_position = |rows, sente_hand| {
    pos = { board: board_from_rows(rows), hands: List.concat(sente_hand, List.repeat(0, 7)), turn: 1 }
    { ..init(0), pos, keys: [position_key(pos)], checks: [in_check(pos, pos.turn)] }
}

listed : List(Str), Str -> Bool
listed = |names, name| !List.all(names, |n| n != name)

perft : Pos, U64 -> U64
perft = |pos, depth| if depth == 0 { 1 } else { List.fold(legal_moves(pos), 0, |acc, m| acc + perft(apply_move(pos, m), depth - 1)) }

## Nine plies to checkmate: the bishop promotes on 3c, the horse takes the
## gold on 6a and a dropped gold mates the king on 4b.
mate_line : List(Str)
mate_line = ["7g7f", "6c6d", "8h3c+", "5a5b", "3c4c", "5b5a", "4c6a", "5a4b", "G*4c"]

## The mirror image: gote mates sente, so the lose path is reachable by
## checkmate and not only by resigning.
lose_line : List(Str)
lose_line = ["1g1f", "3c3d", "4g4f", "2b7g+", "5i5h", "7g6g", "5h5i", "6g4i", "5i6h", "g*6g"]

## The standard setup has 30 legal moves and 900 two-ply sequences, the
## published perft counts.
expect List.len(legal_moves(start_pos)) == 30
expect Str.contains(records(init(0)), "\"legal_moves\":[\"") and Str.contains(records(init(0)), "\"7g7f\"")
expect perft(start_pos, 2) == 900
expect sfen(start_pos, 0) == "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"
expect init(4) == init(4) and init(4).pos == init(9).pos

## The mate line ends the game with sente winning, and the records show it.
expect {
    done = play(init(0), mate_line)
    done.status == "checkmate" and done.winner == 1 and in_check(done.pos, 2) and List.is_empty(legal_moves(done.pos)) and sfen(done.pos, 9) == "lns+B1gsnl/1r3k1b1/ppp1pG1pp/3p5/9/2P6/PP1PPPPPP/7R1/LNSGKGSNL w 2P 10" and Str.contains(records(done), "\"outcome\":\"sente_wins\"")
}

## Illegal moves leave the position and turn unchanged and explain
## themselves in a notice (changed from silent rejection); nothing moves
## after the end either.
expect {
    m = init(0)
    List.all(["", "7g7e", "P*5e", "5c5d", "8h2b", "7g7f7e", "nonsense", "7g7f 3c3d", Pointer.click("primary", 9, 0), Pointer.click("primary", 0, 9), Pointer.click("primary", 4, 0), Pointer.click("middle", 2, 6)], |bad| {
        after = update(m, 0, bad)
        after.pos == m.pos and List.is_empty(after.history) and after.notice != "" and Str.contains(view(after), "NOTICE:")
    })
}
expect {
    done = play(init(0), mate_line)
    moved = update(done, 0, "4a3a")
    resigned = update(done, 0, "resign")
    moved.pos == done.pos and moved.history == done.history and moved.notice != "" and resigned.status == "checkmate" and resigned.notice != ""
}

## Uchifuzume: a pawn drop that would mate is not legal, though it is a
## pseudo-legal drop, while a gold drop on the same square mates.
expect {
    m = at_position([".......lk", ".........", ".......G.", ".........", ".........", ".........", ".........", ".........", "....K...."], [1, 0, 0, 0, 1, 0, 0])
    names = legal_names(m)
    mated = update(m, 0, "G*1b")
    !listed(names, "P*1b") and listed(List.map(pseudo_moves(m.pos), usi), "P*1b") and listed(names, "P*1c") and mated.status == "checkmate" and mated.winner == 1
}

## Nifu and drops with no future move are refused.
expect {
    names = legal_names(at_position(["....k....", ".........", ".........", ".........", ".........", ".........", "....P....", ".........", "....K...."], [1, 1, 1, 0, 0, 0, 0]))
    !listed(names, "P*5e") and listed(names, "P*4e") and !listed(names, "P*4a") and !listed(names, "L*4a") and !listed(names, "N*4b") and listed(names, "N*4c") and listed(names, "L*4b")
}

## Promotion: forced on the last rank (the `+` may be left out), optional
## when entering the zone.
expect {
    m = at_position(["....k....", ".....P...", ".........", ".....P...", ".........", ".........", ".........", ".........", "....K...."], [0, 0, 0, 0, 0, 0, 0])
    names = legal_names(m)
    !listed(names, "4b4a") and listed(names, "4b4a+") and listed(names, "4d4c") and listed(names, "4d4c+") and update(m, 0, "4b4a") == update(m, 0, "4b4a+") and update(m, 0, "4b4a").pos.board != m.pos.board
}

## Captured pieces go to the captor's hand unpromoted.
expect {
    after = play(init(0), ["7g7f", "3c3d", "8h2b+", "3a2b"])
    hand_count(after.pos, 1, bishop) == 1 and hand_count(after.pos, 2, bishop) == 1 and Str.contains(sfen(after.pos, 4), " b Bb ")
}

## Clicks play the same moves as text, including drops from the hand and
## a declined promotion.
expect {
    by_text = play(init(0), ["7g7f", "3c3d", "8h2b", "3a2b", "B*5e"])
    by_click = play(init(0), [Pointer.click("primary", 2, 6), Pointer.click("primary", 2, 5), Pointer.click("primary", 6, 2), Pointer.click("primary", 6, 3), Pointer.click("primary", 1, 7), Pointer.click("secondary", 7, 1), Pointer.click("primary", 6, 0), Pointer.click("primary", 7, 1), Pointer.click("primary", 5, 9), Pointer.click("primary", 4, 4)])
    by_click == by_text
}
expect {
    m = update(init(0), 0, Pointer.click("primary", 2, 6))
    m.selected == 56 and update(m, 0, Pointer.click("primary", 2, 6)).selected == no_selection and update(m, 0, Pointer.click("primary", 2, 3)).selected == 56 and update(m, 0, Pointer.click("primary", 2, 3)).notice != ""
}

## Resignation ends the game for the side to move.
expect {
    r = play(init(0), ["7g7f", "resign"])
    r.status == "resigned" and r.winner == 1 and Str.contains(records(r), "\"outcome\":\"sente_wins\"")
}

## The fourth appearance of a position is a draw.
expect {
    shuffle = ["2h1h", "8b9b", "1h2h", "9b8b"]
    eleven = play(init(0), List.drop_last(List.concat(List.concat(shuffle, shuffle), shuffle), 1))
    twelve = update(eleven, 0, "9b8b")
    eleven.status == "play" and twelve.status == "repetition" and twelve.winner == 0 and Str.contains(records(twelve), "\"outcome\":\"draw\"")
}

## Perpetual check loses for the checking side instead of drawing by sennichite.
expect {
    start = at_position(
        [
            "....k....",
            ".........",
            ".........",
            ".....R...",
            ".........",
            ".........",
            ".........",
            ".........",
            "....K....",
        ],
        [0, 0, 0, 0, 0, 0, 0],
    )
    cycle = ["4d5d", "5a4a", "5d4d", "4a5a"]
    eleven = play(start, List.drop_last(List.concat(List.concat(cycle, cycle), cycle), 1))
    twelve = update(eleven, 0, "4a5a")
    eleven.status == "play" and twelve.status == "perpetual_check" and
        twelve.winner == 2 and twelve.losses == 1 and twelve.draws == 0 and
        Str.contains(records(twelve), "\"outcome\":\"gote_wins\"") and
        Str.contains(status_line(twelve), "PERPETUAL CHECK")
}

## Snapshot and restore round-trip at every step (with a selection along
## the way), and a restored game finishes the same way.
expect {
    steps = List.fold(mate_line, [init(3)], |acc, move| List.append(acc, update(List.last(acc) ?? init(3), 0, move)))
    selected = update(List.get(steps, 4) ?? init(3), 0, Pointer.click("primary", 7, 7))
    resumed = restore(snapshot(List.get(steps, 4) ?? init(3)))
    List.all(steps, |m| restore(snapshot(m)) == m) and restore(snapshot(selected)) == selected and play(resumed, List.drop_first(mate_line, 4)) == (List.last(steps) ?? init(3))
}
expect restore("{}") == init(0)
expect restore("{\"version\":1,\"seed\":2,\"moves\":[\"7g7f\"],\"selected\":999,\"sfen\":\"wrong\"}") == init(0)

## The view shows both hands, the board and whose move it is.
expect {
    v = view(play(init(0), ["7g7f", "3c3d", "8h2b+", "3a2b"]))
    Str.contains(v, "Sente hand: B1") and Str.contains(v, "Gote hand:  B1") and Str.contains(v, "Sente to move") and Str.contains(v, "| l  n  s  g  k  g  .  n  l | a")
}


## Lane SL: solo CPU replies, undo, next, buttons; snapshot keeps cpu.
## (Buttons row and next-after-loss level easing updated in this pass.)
expect {
    solo = play(init(0), ["cpu", "7g7f"])
    List.len(solo.history) == 2 and solo.pos.turn == 1 and solo.status == "play"
    and restore(snapshot(solo)) == solo
    and List.is_empty(update(solo, 0, "undo").history)
    and update(solo, 0, "undo").cpu
    and play(solo, ["resign"]).status == "resigned"
    and Str.contains(view(solo), "Buttons: [hint] [moves] [undo] [resign] [restart] [help]")
    and Str.contains(view(solo), "cpu on")
    and update(play(solo, ["resign"]), 0, "next").seed == 1
    and update(play(solo, ["resign"]), 0, "next").level == 0
    and List.is_empty(update(play(solo, ["resign"]), 0, "next").history)
}

## Win and lose both play to completion through typed input, with score,
## grade, record, DANGER warning, and next escalating or easing the level.
expect {
    won = play(init(0), mate_line)
    lost = play(init(0), lose_line)
    danger = play(init(0), List.drop_last(lose_line, 1))
    won.status == "checkmate" and won.winner == 1 and won.wins == 1 and grade_text(won) == "S"
    and lost.status == "checkmate" and lost.winner == 2 and lost.losses == 1 and grade_text(lost) == "F"
    and Str.contains(view(init(0)), "GOAL:") and Str.contains(view(won), "score ") and Str.contains(view(won), "grade S")
    and Str.contains(view(danger), "DANGER:")
    and update(won, 0, "next").level == 2 and hand_count(update(won, 0, "next").pos, 2, pawn) == 1 and update(won, 0, "next").wins == 1
    and update(lost, 0, "next").level == 0 and hand_count(update(lost, 0, "next").pos, 1, pawn) == 1 and update(lost, 0, "next").losses == 1
    and Str.contains(view(won), "Buttons: [next] [restart] [cpu] [help]")
}

## DANGER also fires when the side to move is in check.
expect {
    m = at_position(["....k....", ".........", ".........", ".........", ".........", ".........", ".........", "....g....", "....K...."], [0, 0, 0, 0, 0, 0, 0])
    Str.contains(view(m), "DANGER:") and Str.contains(view(m), "CHECK")
}

## Case-insensitive commands and aliases; the drop star may be omitted.
expect {
    upper = play(init(0), [" 7G7F ", "6C6D"])
    finished = play(play(init(0), List.drop_last(mate_line, 1)), ["g4c"])
    List.len(upper.history) == 2 and finished.status == "checkmate" and finished.winner == 1
    and update(init(0), 0, "HELP").notice != "" and update(init(0), 0, "banana").notice != ""
    and List.is_empty(update(init(0), 0, "banana").history)
}

## Hint is capped and costed into debt; undo is capped, costed, cannot
## undo a finished game, and does not refund hints. Two-player undo
## takes back one ply (a full round only against the CPU), so after
## hint/7g7f/3c3d/undo the history is ["7g7f"] with gote to move again.
expect {
    hinted = play(init(0), ["hint", "hint", "hint", "hint"])
    undone = play(init(0), ["hint", "7g7f", "3c3d", "undo"])
    cycled = play(init(0), ["7g7f", "undo", "7g7f", "undo", "7g7f", "undo", "7g7f", "undo"])
    done = play(init(0), mate_line)
    hinted.hints == 3 and score_text(hinted) == "-50" and Str.contains(hinted.notice, "budget")
    and undone.history == ["7g7f"] and undone.pos.turn == 2 and undone.hints == 1 and undone.undos == 1
    and cycled.undos == 3 and List.len(cycled.history) == 1 and Str.contains(cycled.notice, "budget")
    and update(done, 0, "undo").status == "checkmate" and update(done, 0, "undo").history == done.history
    and update(done, 0, "hint").hints == done.hints
}

## Setup cannot be wiped or switched mid-game for free: cpu toggling is
## locked after move one, next waits for a result, and restart or a new
## seed mid-game abandons the game as a loss while keeping the setup.
expect {
    solo = play(init(0), ["cpu", "7g7f"])
    toggled = update(solo, 0, "cpu")
    restarted = update(solo, 0, "restart")
    reseeded = update(solo, 0, "new 42")
    toggled.cpu and toggled.notice != ""
    and update(solo, 0, "next").history == solo.history and update(solo, 0, "next").notice != ""
    and restarted.cpu and restarted.level == 1 and restarted.losses == 1 and List.is_empty(restarted.history)
    and reseeded.cpu and reseeded.seed == 42 and reseeded.losses == 1
    and update(init(0), 0, "new banana").notice != "" and update(init(0), 0, "restart").notice != ""
}

## The declared Buttons row is state-aware and every label works verbatim.
expect {
    start_view = view(init(0))
    mid_view = view(play(init(0), ["7g7f"]))
    Str.contains(start_view, "Buttons: [cpu] [hint] [moves] [resign] [restart] [help]")
    and Str.contains(mid_view, "Buttons: [hint] [moves] [undo] [resign] [restart] [help]")
    and !Str.contains(mid_view, "[next]") and !Str.contains(mid_view, "[cpu]")
    and update(init(0), 0, "cpu").cpu and update(init(0), 0, "hint").hints == 1
    and update(init(0), 0, "moves").notice != "" and update(init(0), 0, "resign").status == "resigned"
    and update(play(init(0), ["7g7f"]), 0, "undo").undos == 1
}

## Legacy snapshots restore to the state they described; forged arcade
## fields outside reachable ranges are rejected, and a snapshot carrying
## hint/undo/notice state round-trips exactly.
expect {
    legacy = restore("{\"version\":1,\"seed\":2,\"moves\":[\"7g7f\"],\"selected\":999,\"sfen\":\"lnsgkgsnl/1r5b1/ppppppppp/9/9/2P6/PP1PPPPPP/1B5R1/LNSGKGSNL w - 2\"}")
    spent = play(init(0), ["hint", "7g7f", "3c3d", "undo"])
    legacy == play(init(2), ["7g7f"])
    and restore(snapshot(spent)) == spent
    and restore("{\"version\":1,\"seed\":2,\"moves\":[],\"selected\":999,\"hints\":99,\"sfen\":\"lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1\"}") == init(0)
    and restore("{\"version\":1,\"seed\":2,\"moves\":[],\"selected\":999,\"level\":7,\"sfen\":\"lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1\"}") == init(0)
    and restore("{\"version\":1,\"seed\":2,\"moves\":[],\"selected\":999,\"cpu\":2,\"sfen\":\"lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1\"}") == init(0)
    and restore("{\"version\":1,\"seed\":2,\"moves\":[\"7g7f\"],\"selected\":999,\"cpu\":1,\"sfen\":\"lnsgkgsnl/1r5b1/ppppppppp/9/9/2P6/PP1PPPPPP/1B5R1/LNSGKGSNL w - 2\"}") == init(0)
}

## A draw holds the level on next and is recorded.
expect {
    shuffle = ["2h1h", "8b9b", "1h2h", "9b8b"]
    drawn = play(init(0), List.concat(List.concat(shuffle, shuffle), shuffle))
    drawn.status == "repetition" and drawn.draws == 1 and update(drawn, 0, "next").level == 1 and update(drawn, 0, "next").draws == 1
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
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
