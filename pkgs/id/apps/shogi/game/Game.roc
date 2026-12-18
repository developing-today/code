import lib.RocJson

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
##   time is a draw (sennichite); the special rule that a perpetual checker
##   loses instead is not implemented. A player may also resign.
##
## Squares use USI coordinates: files 9 to 1 from left to right as sente
## sees the board, ranks a to i from top to bottom. Moves are typed in USI
## form: `7g7f`, `8h2b+` (promote), `P*5e` (drop). The seed only labels the
## game: every game starts from the standard setup.
##
## Every move is a pure transition. Anything illegal (a malformed move, a
## move of the wrong side, a move into check, any move after the game ends)
## returns the state unchanged.

Pos : { board : List(U64), hands : List(U64), turn : U64 }

Move : { from : U64, to : U64, drop : U64, promote : Bool }

Dir : { dx : U64, dy : U64 }

Model : {
    seed : U64,
    pos : Pos,
    history : List(Str),
    keys : List(Str),
    status : Str,
    winner : U64,
    selected : U64,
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
letter_kind = |b| List.fold(range(1, 9), 0, |found, k| if found == 0 and Str.to_utf8(letter(k)) == [b] { k } else { found })

start_pos : Pos
start_pos = { board: board_from_rows(start_rows), hands: List.repeat(0, 14), turn: 1 }

cell : List(U64), U64 -> U64
cell = |board, i| List.get(board, i) ?? 0

hand_count : Pos, U64, U64 -> U64
hand_count = |pos, s, k| List.get(pos.hands, (s - 1) * 7 + k - 1) ?? 0

king_square : List(U64), U64 -> U64
king_square = |board, s| {
    target = if s == 1 { king } else { king + 16 }
    List.fold(range(0, 81), 81, |found, i| if found == 81 and cell(board, i) == target { i } else { found })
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
attacked = |board, target, by| !List.all(range(0, 81), |i| side_of(cell(board, i)) != by or !attacks_from(board, i, target))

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
    on_board = List.fold(range(0, 81), [], |acc, from| {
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
    drops = List.fold(range(1, 8), [], |acc, k| {
        if hand_count(pos, s, k) == 0 {
            acc
        } else {
            own_pawn = if s == 1 { pawn } else { pawn + 16 }
            List.fold(range(0, 81), acc, |ms, t| {
                col = t % 9
                nifu = k == pawn and !List.all(range(0, 9), |r| cell(board, r * 9 + col) != own_pawn)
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
            board: set_at(pos.board, m.to, m.drop + offset),
            hands: set_at(pos.hands, slot, (List.get(pos.hands, slot) ?? 1) - 1),
            turn: other(s),
        }
    } else {
        captured = cell(pos.board, m.to)
        hands =
            if captured == 0 {
                pos.hands
            } else {
                slot = (s - 1) * 7 + base_kind(kind_of(captured)) - 1
                set_at(pos.hands, slot, (List.get(pos.hands, slot) ?? 0) + 1)
            }
        k = kind_of(cell(pos.board, m.from))
        moved = if m.promote { promoted_kind(k) } else { k }
        {
            board: set_at(set_at(pos.board, m.from, 0), m.to, moved + offset),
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
    rows = List.map(range(0, 9), |r| {
        done = List.fold(range(0, 9), { text: "", gap: 0.U64 }, |st, c| {
            p = cell(pos.board, r * 9 + c)
            if p == 0 {
                { text: st.text, gap: st.gap + 1 }
            } else {
                k = kind_of(p)
                mark = if k >= 9 and k != king { "+" } else { "" }
                name = if side_of(p) == 2 { lower(letter(k)) } else { letter(k) }
                gap_text = if st.gap > 0 { st.gap.to_str() } else { "" }
                { text: "${st.text}${gap_text}${mark}${name}", gap: 0.U64 }
            }
        })
        if done.gap > 0 { "${done.text}${done.gap.to_str()}" } else { done.text }
    })
    in_hand = List.fold([1, 2], "", |acc, s| List.fold([rook, bishop, gold, silver, knight, lance, pawn], acc, |text, k| {
        n = hand_count(pos, s, k)
        name = if s == 2 { lower(letter(k)) } else { letter(k) }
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

init : U64 -> Model
init = |seed| {
    seed,
    pos: start_pos,
    history: [],
    keys: [position_key(start_pos)],
    status: "play",
    winner: 0,
    selected: no_selection,
}

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = lower(List.get(args, 0) ?? "")
    if command == "new" and List.len(args) == 2 {
        match U64.from_str(List.get(args, 1) ?? "") {
            Ok(seed) => init(seed)
            Err(_) => model
        }
    } else if command == "restart" and List.len(args) == 1 {
        if List.is_empty(model.history) and model.selected == no_selection { model } else { init(model.seed) }
    } else if model.status != "play" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if List.len(args) != 1 {
        model
    } else if command == "resign" {
        { ..model, history: List.append(model.history, "resign"), status: "resigned", winner: other(model.pos.turn), selected: no_selection }
    } else {
        play_text(model, command)
    }
}

## Find the legal move with this USI text (any case). A move whose
## promotion is forced may leave out the `+`.
play_text : Model, Str -> Model
play_text = |model, text| {
    moves = legal_moves(model.pos)
    exact = List.keep_if(moves, |m| lower(usi(m)) == text)
    forced = List.keep_if(moves, |m| m.promote and lower(usi(m)) == "${text}+" and List.all(moves, |n| lower(usi(n)) != text))
    match List.get(List.concat(exact, forced), 0) {
        Ok(m) => commit(model, m)
        Err(_) => model
    }
}

## Play a legal move and settle the result: no legal reply loses, and the
## fourth time a position appears is a draw.
commit : Model, Move -> Model
commit = |model, m| {
    pos = apply_move(model.pos, m)
    key = position_key(pos)
    keys = List.append(model.keys, key)
    seen = List.len(List.keep_if(keys, |k| k == key))
    stuck = List.is_empty(legal_moves(pos))
    {
        seed: model.seed,
        pos,
        history: List.append(model.history, usi(m)),
        keys,
        status: if stuck { "checkmate" } else if seen >= 4 { "repetition" } else { "play" },
        winner: if stuck { model.pos.turn } else { 0 },
        selected: no_selection,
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
        button = string_field(event, "button")
        valid = string_field(event, "type") == "pointer" and string_field(event, "event") == "release" and bool_field(event, "is_click") and has_numeric_field(event, "x") and has_numeric_field(event, "y") and (button == "primary" or button == "secondary")
        x = number_field(event, "x")
        y = number_field(event, "y")
        s = model.pos.turn
        if !valid {
            model
        } else if y == 8 + s and x < 7 {
            hand_kind = x + 1
            if model.selected == 100 + hand_kind {
                { ..model, selected: no_selection }
            } else if hand_count(model.pos, s, hand_kind) > 0 {
                { ..model, selected: 100 + hand_kind }
            } else {
                model
            }
        } else if y > 8 or x > 8 {
            model
        } else {
            target = y * 9 + x
            if target == model.selected {
                { ..model, selected: no_selection }
            } else if side_of(cell(model.pos.board, target)) == s {
                { ..model, selected: target }
            } else if model.selected == no_selection {
                model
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
                    Err(_) => model
                }
            }
        }
    }
    Err(_) => model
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
        name = if side_of(p) == 2 { lower(letter(k)) } else { letter(k) }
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

view : Model -> Str
view = |model| {
    pos = model.pos
    header = "SHOGI seed=${model.seed.to_str()} - move ${(List.len(model.history) + 1).to_str()}"
    files = "   9  8  7  6  5  4  3  2  1"
    rows = List.map(range(0, 9), |r| {
        ranks = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
        "|${Str.join_with(List.map(range(0, 9), |c| piece_text(cell(pos.board, r * 9 + c))), "")}| ${List.get(ranks, r) ?? "?"}"
    })
    last = List.last(model.history) ?? "-"
    lines = List.concat(
        [header, "Gote hand:  ${hand_text(pos, 2)}", files, " +${Str.join_with(List.repeat("---", 9), "")}+"],
        List.map(rows, |t| " ${t}"),
    )
    footer = [
        " +${Str.join_with(List.repeat("---", 9), "")}+",
        "Sente hand: ${hand_text(pos, 1)}",
        "${status_line(model)} - last move ${last}",
        "moves: 7g7f, 8h2b+ (promote), P*5e (drop), resign, restart, new <seed>",
    ]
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

## Shogi has no hidden information: both hands are public, so every viewer
## gets the same record.
records : Model -> Str
records = |model| {
    pos = model.pos
    encode(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("shogi") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "sfen", value: RocJson.String(sfen(pos, List.len(model.history))) },
            { key: "turn", value: RocJson.String(if pos.turn == 1 { "sente" } else { "gote" }) },
            { key: "check", value: RocJson.Bool(in_check(pos, pos.turn)) },
            { key: "legal_moves", value: RocJson.Number(List.len(legal_moves(pos)).to_str()) },
            { key: "moves", value: json_strings(model.history) },
            { key: "status", value: RocJson.String(model.status) },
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
    )
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed, the move list (USI text and
## `resign`) and the selection. The SFEN is kept as a check on the replay.
snapshot : Model -> Str
snapshot = |model| encode(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "moves", value: json_strings(model.history) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "sfen", value: RocJson.String(sfen(model.pos, List.len(model.history))) },
    ]),
)

## Replay the moves from the standard setup; a move that does not apply, a
## bad selection or an SFEN that disagrees restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        if number_field(doc, "version") != 1 or !has_numeric_field(doc, "seed") or !has_numeric_field(doc, "selected") {
            init(0)
        } else {
            replayed = List.fold(strings_field(doc, "moves"), { model: init(number_field(doc, "seed")), ok: Bool.True }, |acc, move| {
                next = update(acc.model, 0, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            sel = number_field(doc, "selected")
            sel_ok = sel == no_selection or (m.status == "play" and ((sel < 81 and side_of(cell(m.pos.board, sel)) == m.pos.turn) or (sel >= 101 and sel <= 107 and hand_count(m.pos, m.pos.turn, sel - 100) > 0)))
            consistent = replayed.ok and sel_ok and string_field(doc, "sfen") == sfen(m.pos, List.len(m.history))
            if consistent { { ..m, selected: sel } } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

range : U64, U64 -> List(U64)
range = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }

set_at : List(U64), U64, U64 -> List(U64)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

lower : Str -> Str
lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

json_strings : List(Str) -> RocJson
json_strings = |items| RocJson.Array(List.map(items, |text| RocJson.String(text)))
encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }

## ---- deterministic test oracle -------------------------------------------------

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, U64, U64 -> Str
click = |button, x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

## A test model at a given position, sente to move, with sente's hand in
## pawn, lance, knight, silver, gold, bishop, rook order.
at_position : List(Str), List(U64) -> Model
at_position = |rows, sente_hand| {
    pos = { board: board_from_rows(rows), hands: List.concat(sente_hand, List.repeat(0, 7)), turn: 1 }
    { ..init(0), pos, keys: [position_key(pos)] }
}

legal_names : Model -> List(Str)
legal_names = |model| List.map(legal_moves(model.pos), usi)

listed : List(Str), Str -> Bool
listed = |names, name| !List.all(names, |n| n != name)

perft : Pos, U64 -> U64
perft = |pos, depth| if depth == 0 { 1 } else { List.fold(legal_moves(pos), 0, |acc, m| acc + perft(apply_move(pos, m), depth - 1)) }

## Nine plies to checkmate: the bishop promotes on 3c, the horse takes the
## gold on 6a and a dropped gold mates the king on 4b.
mate_line : List(Str)
mate_line = ["7g7f", "6c6d", "8h3c+", "5a5b", "3c4c", "5b5a", "4c6a", "5a4b", "G*4c"]

## The standard setup has 30 legal moves and 900 two-ply sequences, the
## published perft counts.
expect List.len(legal_moves(start_pos)) == 30
expect perft(start_pos, 2) == 900
expect sfen(start_pos, 0) == "lnsgkgsnl/1r5b1/ppppppppp/9/9/9/PPPPPPPPP/1B5R1/LNSGKGSNL b - 1"
expect init(4) == init(4) and init(4).pos == init(9).pos

## The mate line ends the game with sente winning, and the records show it.
expect {
    done = play(init(0), mate_line)
    done.status == "checkmate" and done.winner == 1 and in_check(done.pos, 2) and List.is_empty(legal_moves(done.pos)) and sfen(done.pos, 9) == "lns+B1gsnl/1r3k1b1/ppp1pG1pp/3p5/9/2P6/PP1PPPPPP/7R1/LNSGKGSNL w 2P 10" and Str.contains(records(done), "\"outcome\":\"sente_wins\"")
}

## Illegal moves leave the state unchanged, and nothing moves after the end.
expect {
    m = init(0)
    List.all(["", "7g7e", "P*5e", "5c5d", "8h2b", "7g7f7e", "nonsense", "7g7f 3c3d", click("primary", 9, 0), click("primary", 0, 9), click("primary", 4, 0), click("middle", 2, 6)], |bad| update(m, 0, bad) == m)
}
expect {
    done = play(init(0), mate_line)
    update(done, 0, "4a3a") == done and update(done, 0, "resign") == done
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
    by_click = play(init(0), [click("primary", 2, 6), click("primary", 2, 5), click("primary", 6, 2), click("primary", 6, 3), click("primary", 1, 7), click("secondary", 7, 1), click("primary", 6, 0), click("primary", 7, 1), click("primary", 5, 9), click("primary", 4, 4)])
    by_click == by_text
}
expect {
    m = update(init(0), 0, click("primary", 2, 6))
    m.selected == 56 and update(m, 0, click("primary", 2, 6)).selected == no_selection and update(m, 0, click("primary", 2, 3)) == m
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

## Snapshot and restore round-trip at every step (with a selection along
## the way), and a restored game finishes the same way.
expect {
    steps = List.fold(mate_line, [init(3)], |acc, move| List.append(acc, update(List.last(acc) ?? init(3), 0, move)))
    selected = update(List.get(steps, 4) ?? init(3), 0, click("primary", 7, 7))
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
