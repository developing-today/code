import midway.HistorySave
import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng
import primitives.Cohort

## Mahjong Solitaire on the 144-tile Turtle layout.
##
## Tiles sit on five layers. A tile is free when no tile on the layer above
## overlaps it and at least one of its long sides (left or right) has no
## neighbour on its own layer. Remove free tiles in matching pairs:
## identical tiles match, any flower matches any flower and any season
## matches any season. Clear the layout to win.
##
## The seed fixes the deal. Tiles are removed in pairs from the full layout
## in a seeded order, each pair free at its turn, and the 72 face pairs are
## dealt onto those pairs in a seeded order, so every deal can be cleared.
## When no free pair matches, `shuffle` re-deals the faces still on the
## layout in the same way, so the rest can be cleared again; if no such
## arrangement exists the game is lost. `undo` takes back the last removal
## or shuffle.
##
## Position ids are 1 to 144 in layer, row, column order. Faces covered by a
## tile above are hidden from the view and the records; snapshots keep the
## seed and the move history and replay them.
##
## Every move is a pure transition. An illegal move (a removed, blocked or
## unknown tile, a pair that does not match, a shuffle while a pair is
## open, an undo with nothing to undo, malformed input, or any move after
## the game ends) changes nothing but the notice, which explains the
## rejection. Commands are canonicalised (case, brackets, punctuation,
## extra spaces and aliases) before they are applied or recorded.
##
## Arcade campaign: clearing a deal and typing `next` banks the deal
## score and raises the level, which shrinks the hint and shuffle caps.
## Hints, shuffles and undos cost score (hints and shuffles escalate),
## `reset` re-deals the same seed at the same level for a penalty, and
## `new <seed>` keeps the level and banked score. Nothing refunds a cost
## already paid, so undo/redo and hint cycles cannot farm score.

Model : {
    difficulty : Str,
    seed : U64,
    faces : List(U64),
    undo : List(List(U64)),
    selected : U64,
    shuffles : U64,
    history : List(Str),
    won : Bool,
    lost : Bool,
    level : U64,
    banked : U64,
    resets : U64,
    reseeds : U64,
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

## 144 positions; 144 is "no tile" for the selection.
tile_count : U64
tile_count = 144

no_tile : U64
no_tile = 144

## 99 marks a removed tile.
gone : U64
gone = 99

## ---- seeded randomness ---------------------------------------------------------

## Xorshift64; a zero state is replaced so the sequence never sticks at 0.

## Fisher-Yates shuffle driven by the generator.
shuffle : List(U64), U64 -> { items : List(U64), state : U64 }
shuffle = |items, state| {
    n = List.len(items)
    List.fold(RocList.range(0, n), { items, state }, |acc, k| {
        i = n - 1 - k
        if i == 0 {
            acc
        } else {
            s = Rng.step(acc.state)
            j = s % (i + 1)
            { items: swap(acc.items, i, j), state: s }
        }
    })
}

swap : List(U64), U64, U64 -> List(U64)
swap = |list, i, j| {
    a = List.get(list, i) ?? 0
    b = List.get(list, j) ?? 0
    RocList.replace_at(RocList.replace_at(list, i, b), j, a)
}

## ---- layout --------------------------------------------------------------------

## Half-tile coordinates of the 144 Turtle positions, ordered by layer,
## then row, then column. Position ids in text commands are these
## indices plus one.
pos_x : List(U64)
pos_x = [
    2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 6, 8, 10, 12, 14, 16, 18, 20, 4, 6, 8, 10,
    12, 14, 16, 18, 20, 22, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 0, 26, 28, 2, 4, 6,
    8, 10, 12, 14, 16, 18, 20, 22, 24, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 6, 8, 10, 12, 14,
    16, 18, 20, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 8, 10, 12, 14, 16, 18, 8, 10, 12,
    14, 16, 18, 8, 10, 12, 14, 16, 18, 8, 10, 12, 14, 16, 18, 8, 10, 12, 14, 16, 18, 8, 10, 12,
    14, 16, 18, 10, 12, 14, 16, 10, 12, 14, 16, 10, 12, 14, 16, 10, 12, 14, 16, 12, 14, 12, 14, 13,
]

pos_y : List(U64)
pos_y = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 2, 2, 2, 2, 2, 2, 2, 4, 4, 4, 4,
    4, 4, 4, 4, 4, 4, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 7, 7, 7, 8, 8, 8,
    8, 8, 8, 8, 8, 8, 8, 8, 8, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 12, 12, 12, 12, 12,
    12, 12, 12, 14, 14, 14, 14, 14, 14, 14, 14, 14, 14, 14, 14, 2, 2, 2, 2, 2, 2, 4, 4, 4,
    4, 4, 4, 6, 6, 6, 6, 6, 6, 8, 8, 8, 8, 8, 8, 10, 10, 10, 10, 10, 10, 12, 12, 12,
    12, 12, 12, 4, 4, 4, 4, 6, 6, 6, 6, 8, 8, 8, 8, 10, 10, 10, 10, 6, 6, 8, 8, 7,
]

pos_z : List(U64)
pos_z = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 4,
]

## The positions one layer up that overlap each position.
above : List(List(U64))
above = [
    [], [], [], [], [], [], [], [], [], [], [], [],
    [], [87], [88], [89], [90], [91], [92], [], [], [], [93], [94],
    [95], [96], [97], [98], [], [], [], [], [], [99], [100], [101],
    [102], [103], [104], [], [], [], [], [], [], [], [], [],
    [105], [106], [107], [108], [109], [110], [], [], [], [], [], [111],
    [112], [113], [114], [115], [116], [], [], [], [117], [118], [119], [120],
    [121], [122], [], [], [], [], [], [], [], [], [], [],
    [], [], [], [], [], [], [], [], [], [], [123], [124],
    [125], [126], [], [], [127], [128], [129], [130], [], [], [131], [132],
    [133], [134], [], [], [135], [136], [137], [138], [], [], [], [],
    [], [], [], [], [], [], [], [], [139], [140], [], [],
    [141], [142], [], [], [], [], [], [143], [143], [143], [143], [],
]

## The positions on the same layer touching each position's left side.
left_of : List(List(U64))
left_of = [
    [], [0], [1], [2], [3], [4], [5], [6], [7], [8], [9], [10],
    [], [12], [13], [14], [15], [16], [17], [18], [], [20], [21], [22],
    [23], [24], [25], [26], [27], [28], [42], [30], [31], [32], [33], [34],
    [35], [36], [37], [38], [39], [40], [], [41, 56], [43], [42], [45], [46],
    [47], [48], [49], [50], [51], [52], [53], [54], [55], [], [57], [58],
    [59], [60], [61], [62], [63], [64], [65], [], [67], [68], [69], [70],
    [71], [72], [73], [], [75], [76], [77], [78], [79], [80], [81], [82],
    [83], [84], [85], [], [87], [88], [89], [90], [91], [], [93], [94],
    [95], [96], [97], [], [99], [100], [101], [102], [103], [], [105], [106],
    [107], [108], [109], [], [111], [112], [113], [114], [115], [], [117], [118],
    [119], [120], [121], [], [123], [124], [125], [], [127], [128], [129], [],
    [131], [132], [133], [], [135], [136], [137], [], [139], [], [141], [],
]

## The positions on the same layer touching each position's right side.
right_of : List(List(U64))
right_of = [
    [1], [2], [3], [4], [5], [6], [7], [8], [9], [10], [11], [],
    [13], [14], [15], [16], [17], [18], [19], [], [21], [22], [23], [24],
    [25], [26], [27], [28], [29], [], [31], [32], [33], [34], [35], [36],
    [37], [38], [39], [40], [41], [43], [30, 45], [44], [], [46], [47], [48],
    [49], [50], [51], [52], [53], [54], [55], [56], [43], [58], [59], [60],
    [61], [62], [63], [64], [65], [66], [], [68], [69], [70], [71], [72],
    [73], [74], [], [76], [77], [78], [79], [80], [81], [82], [83], [84],
    [85], [86], [], [88], [89], [90], [91], [92], [], [94], [95], [96],
    [97], [98], [], [100], [101], [102], [103], [104], [], [106], [107], [108],
    [109], [110], [], [112], [113], [114], [115], [116], [], [118], [119], [120],
    [121], [122], [], [124], [125], [126], [], [128], [129], [130], [], [132],
    [133], [134], [], [136], [137], [138], [], [140], [], [142], [], [],
]

## Free: on the layout, nothing overlapping from above, and an open left or
## right side.
is_free : List(U64), U64 -> Bool
is_free = |faces, i| {
    here = |j| (List.get(faces, j) ?? gone) != gone
    clear = |list| List.all(list, |j| !(here(j)))
    side = |table| List.get(table, i) ?? []
    here(i) and clear(side(above)) and (clear(side(left_of)) or clear(side(right_of)))
}

## Uncovered: on the layout with nothing overlapping from above, so its face
## shows even when both sides are blocked.
is_uncovered : List(U64), U64 -> Bool
is_uncovered = |faces, i| (List.get(faces, i) ?? gone) != gone and List.all(List.get(above, i) ?? [], |j| (List.get(faces, j) ?? gone) == gone)

free_tiles : List(U64) -> List(U64)
free_tiles = |faces| List.keep_if(RocList.range(0, tile_count), |i| is_free(faces, i))

## Faces: 0 to 8 dots, 9 to 17 bamboo, 18 to 26 characters, 27 to 30 winds,
## 31 to 33 dragons, 34 to 37 flowers and 38 to 41 seasons.
face_codes : List(Str)
face_codes = [
    "p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8", "p9",
    "s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9",
    "m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8", "m9",
    "We", "Ws", "Ww", "Wn", "Dr", "Dg", "Dw",
    "F1", "F2", "F3", "F4", "S1", "S2", "S3", "S4",
]

face_code : U64 -> Str
face_code = |f| List.get(face_codes, f) ?? "??"

## Identical faces match; flowers match flowers and seasons match seasons.
matches : U64, U64 -> Bool
matches = |a, b| {
    if a == gone or b == gone {
        Bool.False
    } else if a >= 34 and a <= 37 {
        b >= 34 and b <= 37
    } else if a >= 38 {
        b >= 38 and b <= 41
    } else {
        a == b
    }
}

## Some pair of free tiles matches.
has_pair : List(U64) -> Bool
has_pair = |faces| {
    free = free_tiles(faces)
    List.any(free, |i| List.any(free, |j| j > i and matches(List.get(faces, i) ?? gone, List.get(faces, j) ?? gone)))
}

## ---- deal ------------------------------------------------------------------------

Pair : { a : U64, b : U64 }

## The 72 face pairs of a full set: two pairs of each of the 34 suited,
## wind and dragon faces, two flower pairs and two season pairs.
full_pairs : List(Pair)
full_pairs = List.concat(
    List.map(RocList.range(0, 68), |k| { a: k / 2, b: k / 2 }),
    [{ a: 34, b: 35 }, { a: 36, b: 37 }, { a: 38, b: 39 }, { a: 40, b: 41 }],
)

## Remove the tiles on the layout two at a time, each pair free at its turn,
## picking both tiles from the generator. Fails if fewer than two tiles are
## free while some remain.
removal_order : List(U64), U64 -> { faces : List(U64), pairs : List(Pair), ok : Bool, state : U64 }
removal_order = |faces, state| {
    count = List.len(List.keep_if(faces, |f| f != gone))
    List.fold(RocList.range(0, count / 2), { faces, pairs: [], ok: Bool.True, state }, |acc, _k| {
        if !acc.ok {
            acc
        } else {
            free = free_tiles(acc.faces)
            n = List.len(free)
            if n < 2 {
                { ..acc, ok: Bool.False }
            } else {
                s1 = Rng.step(acc.state)
                i = List.get(free, s1 % n) ?? 0
                rest = List.keep_if(free, |k| k != i)
                s2 = Rng.step(s1)
                j = List.get(rest, s2 % (n - 1)) ?? 0
                { faces: RocList.replace_at(RocList.replace_at(acc.faces, i, gone), j, gone), pairs: List.append(acc.pairs, { a: i, b: j }), ok: Bool.True, state: s2 }
            }
        }
    })
}

## Up to 40 tries at a removal order for the tiles on the layout; the
## first that works gets the face pairs dealt onto it in a seeded order.
## The order is returned too: playing it clears the layout.
arrange : List(U64), List(Pair), U64 -> Try({ faces : List(U64), plan : List(Pair) }, [Stuck])
arrange = |faces, face_pairs, state| {
    found = List.fold(RocList.range(0, 40), { done: Bool.False, faces: faces, plan: [], state }, |acc, _try| {
        if acc.done {
            acc
        } else {
            order = removal_order(faces, acc.state)
            if order.ok {
                idx = shuffle(RocList.range(0, List.len(face_pairs)), order.state)
                dealt = List.fold(RocList.range(0, List.len(order.pairs)), faces, |fs, k| {
                    spot = List.get(order.pairs, k) ?? { a: 0, b: 0 }
                    pair = List.get(face_pairs, List.get(idx.items, k) ?? 0) ?? { a: gone, b: gone }
                    RocList.replace_at(RocList.replace_at(fs, spot.a, pair.a), spot.b, pair.b)
                })
                { done: Bool.True, faces: dealt, plan: order.pairs, state: idx.state }
            } else {
                { ..acc, state: order.state }
            }
        }
    })
    if found.done { Ok({ faces: found.faces, plan: found.plan }) } else { Err(Stuck) }
}

init : U64 -> Model
init = |seed| deal(seed)

deal : U64 -> Model
deal = |seed| {
    faces = match arrange(List.repeat(0, tile_count), full_pairs, deal_state(seed)) {
        Ok(dealt) => dealt.faces
        Err(_) => List.repeat(gone, tile_count)
    }
    { difficulty: "normal", seed, faces, undo: [], selected: no_tile, shuffles: 0, history: [], won: Bool.False, lost: Bool.False, level: 1, banked: 0, resets: 0, reseeds: 0, notice: "" }
}

## A deal carrying campaign state (level, banked score, reset counts).
deal_campaign : U64, U64, U64, U64, U64 -> Model
deal_campaign = |seed, level, banked, resets, reseeds| { ..deal(seed), level, banked, resets, reseeds }

## The next deal's seed: jumps by level so a memorised deal never repeats.
next_seed : U64, U64 -> U64
next_seed = |seed, level| if seed > 18446744073709551615 - level * 1009 { level * 1009 } else { seed + level * 1009 }

deal_state : U64 -> U64
deal_state = |seed| Rng.step(U64.bitwise_xor(seed, 11400714819323198485))

## The faces still on the layout, grouped into matching pairs: sorted, so
## identical faces sit together and flowers and seasons stay in their class.
remaining_pairs : List(U64) -> List(Pair)
remaining_pairs = |faces| {
    sorted = List.fold(RocList.range(0, 42), [], |acc, f| List.concat(acc, List.keep_if(faces, |g| g == f)))
    List.map(RocList.range(0, List.len(sorted) / 2), |k| { a: List.get(sorted, 2 * k) ?? gone, b: List.get(sorted, 2 * k + 1) ?? gone })
}

## The generator for the n-th shuffle of a deal (counting from 0).
shuffle_state : U64, U64 -> U64
shuffle_state = |seed, n| Rng.step(U64.bitwise_xor(U64.bitwise_xor(seed, 7046029254386353131), U64.shl_wrap(n + 1, 32)))

reshuffle : Model -> Try(List(U64), [Stuck])
reshuffle = |model| {
    placed = List.map(model.faces, |f| if f == gone { gone } else { 0 })
    match arrange(placed, remaining_pairs(model.faces), shuffle_state(model.seed, model.shuffles)) {
        Ok(dealt) => Ok(dealt.faces)
        Err(_) => Err(Stuck)
    }
}

help_text = "Commands: select <id> (again to deselect, a matching free tile removes the pair), match <id> <id>, deselect, hint (capped, escalating cost), undo (-25), shuffle (only when no free pair matches, capped), resign, next (after a win or loss), reset (same seed and level, -200), new <seed> (keeps level and banked score), help. Buttons in the view work typed exactly, brackets included; case and aliases (h, u, sh, d, r, n, sel, m) are accepted."

reject : Model, Str -> Model
reject = |model, message| { ..model, notice: message }

## Canonicalisation: lower case, and brackets or sentence punctuation
## around a word are dropped, so "[Hint]", "hint!" and "HINT" are one
## command. Tabs count as spaces.
strip_word : Str -> Str
strip_word = |token| List.fold(["[", "]", "(", ")", ".", ",", "!", ";", ":"], RocText.lowercase(token), |acc, punct| Str.join_with(Str.split_on(acc, punct), ""))

words_of : Str -> List(Str)
words_of = |raw| List.keep_if(List.map(Str.split_on(Str.join_with(Str.split_on(Str.trim(raw), "\t"), " "), " "), strip_word), |part| part != "")

alias_command : Str -> Str
alias_command = |command|
    if command == "h" or command == "?" {
        "help"
    } else if command == "u" {
        "undo"
    } else if command == "sh" {
        "shuffle"
    } else if command == "d" or command == "desel" or command == "clear" {
        "deselect"
    } else if command == "r" or command == "restart" {
        "reset"
    } else if command == "n" {
        "next"
    } else if command == "sel" or command == "pick" or command == "tile" {
        "select"
    } else if command == "m" or command == "pair" {
        "match"
    } else if command == "giveup" or command == "give-up" or command == "quit" {
        "resign"
    } else {
        command
    }

## The canonical form recorded in history and required in snapshots:
## aliased command word, numbers without leading zeroes.
normalize_number : Str -> Str
normalize_number = |token| match U64.from_str(token) {
    Ok(v) => v.to_str()
    Err(_) => token
}

canonical_move : Str -> Str
canonical_move = |raw| {
    tokens = words_of(raw)
    match List.first(tokens) {
        Ok(first) => Str.join_with(List.concat([alias_command(first)], List.map(List.drop_first(tokens, 1), normalize_number)), " ")
        Err(_) => ""
    }
}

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
id_raw_update = |model, _player, raw|
    if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        tokens = words_of(raw)
        command = alias_command(List.get(tokens, 0) ?? "")
        arity = List.len(tokens)
        if arity == 0 {
            reject(model, "Empty command. Type help for the commands, or use a button from the Buttons row.")
        } else if command == "help" {
            if arity == 1 { { ..model, notice: help_text } } else { reject(model, "Usage: help (no arguments).") }
        } else if command == "next" {
            if arity != 1 {
                reject(model, "Usage: next (no arguments), after a win or a loss.")
            } else if model.won {
                level = if model.level >= 99 { 99 } else { model.level + 1 }
                gained = if deal_gains(model) > deal_costs(model) { deal_gains(model) - deal_costs(model) } else { 0 }
                cap = (level - 1) * 9000
                banked = if model.banked + gained > cap { cap } else { model.banked + gained }
                deal_campaign(next_seed(model.seed, model.level), level, banked, model.resets, model.reseeds)
            } else if model.lost {
                deal_campaign(next_seed(model.seed, model.level), model.level, model.banked, model.resets, model.reseeds)
            } else {
                reject(model, "next is only for after a win or a loss: this deal is still live. Clear it, or resign.")
            }
        } else if command == "reset" {
            if arity != 1 {
                reject(model, "Usage: reset (no arguments). It re-deals this seed at this level for -200.")
            } else if List.is_empty(model.history) and !(model.won) and !(model.lost) {
                reject(model, "Nothing to reset: this deal is untouched, and resetting it would only cost -200.")
            } else {
                deal_campaign(model.seed, model.level, model.banked, model.resets + 1, model.reseeds)
            }
        } else if command == "new" {
            if arity != 2 {
                reject(model, "Usage: new <seed>, for example new 42.")
            } else {
                seed_text = List.get(tokens, 1) ?? ""
                match U64.from_str(seed_text) {
                    Ok(seed) =>
                        if List.is_empty(model.history) and model.level == 1 and model.banked == 0 and model.resets == 0 and model.reseeds == 0 {
                            deal(seed)
                        } else {
                            deal_campaign(seed, model.level, model.banked, model.resets, model.reseeds + 1)
                        }
                    Err(_) => reject(model, "'${seed_text}' is not a seed: new takes one whole number, for example new 42.")
                }
            }
        } else {
            apply_move(model, canonical_move(raw))
        }
    }

## Apply one canonical move and record it, or explain the rejection in
## the notice and change nothing else.
apply_move : Model, Str -> Model
apply_move = |model, move|
    if model.won {
        reject(model, "This deal is already cleared. next banks the score and raises the level; reset replays this seed.")
    } else if model.lost {
        reject(model, "This deal is lost. next deals again at this level; reset replays this seed.")
    } else {
        match next_state(model, move) {
            Ok(next) => settle({ ..next, history: List.append(model.history, move) })
            Err(message) => reject(model, message)
        }
    }

## After a move: won when the layout is clear, lost when no free pair
## matches and no shuffle is left that can clear the rest.
settle : Model -> Model
settle = |model| {
    clear = List.all(model.faces, |f| f == gone)
    if model.won or model.lost {
        model
    } else if clear {
        { ..model, won: Bool.True, notice: "Cleared. ${model.notice}" }
    } else if has_pair(model.faces) {
        model
    } else if model.shuffles >= shuffle_cap(model.level) {
        { ..model, lost: Bool.True, notice: "Stuck with no shuffles left at this level. ${model.notice}" }
    } else {
        stuck_for_good = match reshuffle(model) {
            Ok(_) => Bool.False
            Err(_) => Bool.True
        }
        if stuck_for_good {
            { ..model, lost: Bool.True, notice: "Stuck: no shuffle can clear the rest. ${model.notice}" }
        } else {
            model
        }
    }
}

## A 1-based position id as an index, or 144 when invalid.
tile_id : Str -> U64
tile_id = |text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= tile_count { v - 1 } else { no_tile }
    Err(_) => no_tile
}

parse_id : Str -> Try(U64, Str)
parse_id = |text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= tile_count { Ok(v - 1) } else { Err("Tile id ${text} is out of range: ids run 1 to 144.") }
    Err(_) => Err("'${text}' is not a tile id: ids run 1 to 144.")
}

blocked_reason : Model, U64 -> Str
blocked_reason = |model, i|
    if (List.get(model.faces, i) ?? gone) == gone {
        "Tile ${(i + 1).to_str()} is already removed."
    } else if is_uncovered(model.faces, i) {
        "Tile ${(i + 1).to_str()} is blocked: both long sides have a neighbour."
    } else {
        "Tile ${(i + 1).to_str()} is covered from above, so it cannot be taken yet."
    }

## Remove two free matching tiles, keeping the faces before for undo.
remove : Model, U64, U64 -> Try(Model, Str)
remove = |model, i, j| {
    fi = List.get(model.faces, i) ?? gone
    fj = List.get(model.faces, j) ?? gone
    if i == j {
        Err("A pair needs two different tiles: ${(i + 1).to_str()} cannot match itself.")
    } else if !(is_free(model.faces, i)) {
        Err(blocked_reason(model, i))
    } else if !(is_free(model.faces, j)) {
        Err(blocked_reason(model, j))
    } else if !(matches(fi, fj)) {
        Err("${(i + 1).to_str()}:${face_code(fi)} does not match ${(j + 1).to_str()}:${face_code(fj)}: identical faces match, and flowers or seasons match within their family.")
    } else {
        left = List.len(List.keep_if(model.faces, |f| f != gone)) - 2
        Ok({ ..model, faces: RocList.replace_at(RocList.replace_at(model.faces, i, gone), j, gone), undo: List.append(model.undo, model.faces), selected: no_tile, notice: "Matched ${(i + 1).to_str()}:${face_code(fi)} with ${(j + 1).to_str()}:${face_code(fj)}. ${left.to_str()} tiles left." })
    }
}

next_state : Model, Str -> Try(Model, Str)
next_state = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    arity = List.len(args)
    if command == "select" {
        if arity != 2 {
            Err("Usage: select <id>, for example select 144.")
        } else {
            match parse_id(List.get(args, 1) ?? "") {
                Err(message) => Err(message)
                Ok(i) =>
                    if !(is_free(model.faces, i)) {
                        Err(blocked_reason(model, i))
                    } else if model.selected == i {
                        Ok({ ..model, selected: no_tile, notice: "Deselected ${(i + 1).to_str()}:${face_code(List.get(model.faces, i) ?? gone)}." })
                    } else if model.selected != no_tile and matches(List.get(model.faces, model.selected) ?? gone, List.get(model.faces, i) ?? gone) {
                        remove(model, model.selected, i)
                    } else if model.selected != no_tile {
                        Ok({ ..model, selected: i, notice: "${(model.selected + 1).to_str()}:${face_code(List.get(model.faces, model.selected) ?? gone)} does not match ${(i + 1).to_str()}:${face_code(List.get(model.faces, i) ?? gone)}, so the selection moved to ${(i + 1).to_str()}." })
                    } else {
                        Ok({ ..model, selected: i, notice: "Selected ${(i + 1).to_str()}:${face_code(List.get(model.faces, i) ?? gone)}. Select a matching free tile to remove the pair, or the same tile to deselect." })
                    }
            }
        }
    } else if command == "match" {
        if arity != 3 {
            Err("Usage: match <id> <id>, for example match 1 12.")
        } else {
            match parse_id(List.get(args, 1) ?? "") {
                Err(message) => Err(message)
                Ok(i) => match parse_id(List.get(args, 2) ?? "") {
                    Err(message) => Err(message)
                    Ok(j) => remove(model, i, j)
                }
            }
        }
    } else if command == "hint" {
        if arity != 1 {
            Err("Usage: hint (no arguments). It selects one tile of a free pair, never its partner.")
        } else if hints_used(model) >= hint_cap(model.level) {
            Err("No hints left at level ${model.level.to_str()}: the cap is ${hint_cap(model.level).to_str()} per deal. Undo, shuffle when stuck, or resign.")
        } else {
            match hint_tile(model) {
                Err(_) => Err("No free pair matches, so there is nothing to hint: shuffle or undo.")
                Ok(i) =>
                    if model.selected == i {
                        Err("Tile ${(i + 1).to_str()} is already selected by the last hint; find its matching free tile in the Free list. No charge.")
                    } else {
                        cost = 150 + 100 * hints_used(model)
                        left = hint_cap(model.level) - hints_used(model) - 1
                        Ok({ ..model, selected: i, notice: "Hint (-${cost.to_str()}): tile ${(i + 1).to_str()}:${face_code(List.get(model.faces, i) ?? gone)} has a free match. ${left.to_str()} hints left this deal." })
                    }
            }
        }
    } else if command == "deselect" {
        if arity != 1 {
            Err("Usage: deselect (no arguments).")
        } else if model.selected == no_tile {
            Err("Nothing is selected, so there is nothing to deselect.")
        } else {
            Ok({ ..model, selected: no_tile, notice: "Deselected ${(model.selected + 1).to_str()}." })
        }
    } else if command == "undo" {
        if arity != 1 {
            Err("Usage: undo (no arguments). It takes back the last removal or shuffle for -25; hint, shuffle and reset costs are never refunded.")
        } else {
            match List.last(model.undo) {
                Ok(before) => {
                    left = List.len(List.keep_if(before, |f| f != gone))
                    Ok({ ..model, faces: before, undo: List.drop_last(model.undo, 1), selected: no_tile, notice: "Undid the last removal or shuffle (-25). ${left.to_str()} tiles left." })
                }
                Err(_) => Err("Nothing to undo: no removal or shuffle has been made this deal.")
            }
        }
    } else if command == "shuffle" {
        if arity != 1 {
            Err("Usage: shuffle (no arguments), only when no free pair matches.")
        } else if has_pair(model.faces) {
            Err("Shuffle is only for when stuck: ${free_pair_count(model.faces).to_str()} free pair(s) still match.")
        } else if model.shuffles >= shuffle_cap(model.level) {
            Err("No shuffles left at level ${model.level.to_str()}: the cap is ${shuffle_cap(model.level).to_str()} per deal. Undo or resign.")
        } else {
            match reshuffle(model) {
                Ok(faces) => {
                    cost = 50 + 50 * model.shuffles
                    left = shuffle_cap(model.level) - model.shuffles - 1
                    Ok({ ..model, faces, undo: List.append(model.undo, model.faces), selected: no_tile, shuffles: model.shuffles + 1, notice: "Shuffled the remaining faces (-${cost.to_str()}). ${left.to_str()} shuffles left this deal." })
                }
                Err(_) => Err("No arrangement of the remaining faces can clear the rest, so a shuffle cannot help: undo or resign.")
            }
        }
    } else if command == "resign" {
        if arity != 1 {
            Err("Usage: resign (no arguments). It loses this deal; next then deals again at this level.")
        } else {
            left = List.len(List.keep_if(model.faces, |f| f != gone))
            Ok({ ..model, lost: Bool.True, selected: no_tile, notice: "Resigned with ${left.to_str()} tiles left. next deals again at level ${model.level.to_str()}; reset replays this seed for -200." })
        }
    } else {
        Err("Unknown command '${command}'. Type help for the commands.")
    }
}

## First free tile that has a free matching partner, for `hint`. The
## partner is deliberately not named: finding it in the Free list is
## the player's half of the hint.
hint_tile : Model -> Try(U64, [Illegal])
hint_tile = |model| {
    free = free_tiles(model.faces)
    hits = List.keep_if(free, |i| List.any(free, |j| j != i and matches(List.get(model.faces, i) ?? gone, List.get(model.faces, j) ?? gone)))
    match List.first(hits) {
        Ok(i) => Ok(i)
        Err(_) => Err(Illegal)
    }
}

hints_used : Model -> U64
hints_used = |model| List.count_if(model.history, |move| move == "hint")

undos_used : Model -> U64
undos_used = |model| List.count_if(model.history, |move| move == "undo")

## Escalation: higher levels allow fewer hints and shuffles per deal.
hint_cap : U64 -> U64
hint_cap = |level| if level >= 5 { 2 } else { 7 - level }

shuffle_cap : U64 -> U64
shuffle_cap = |level| if level >= 3 { 1 } else { 4 - level }

hints_left : Model -> U64
hints_left = |model| if hints_used(model) >= hint_cap(model.level) { 0 } else { hint_cap(model.level) - hints_used(model) }

shuffles_left : Model -> U64
shuffles_left = |model| if model.shuffles >= shuffle_cap(model.level) { 0 } else { shuffle_cap(model.level) - model.shuffles }

free_pair_count : List(U64) -> U64
free_pair_count = |faces| {
    free = free_tiles(faces)
    List.fold(free, 0, |total, i| total + List.count_if(free, |j| j > i and matches(List.get(faces, i) ?? gone, List.get(faces, j) ?? gone)))
}

## Live arcade score. Pairs pay 100 and clearing pays a level-scaled
## bonus; hints cost 150, 250, ... shuffles 50, 100, ... undos 25 each,
## and resets/reseeds 200 each. Costs are read from history and the
## campaign counters, which undo never rewrites, so no cycle refunds.
deal_gains : Model -> U64
deal_gains = |model| {
    removed = tile_count - List.len(List.keep_if(model.faces, |f| f != gone))
    bonus = if model.won { 500 + 100 * ((if model.level > 10 { 10 } else { model.level }) - 1) } else { 0 }
    removed / 2 * 100 + bonus
}

deal_costs : Model -> U64
deal_costs = |model| {
    hints = hints_used(model)
    hint_total = if hints == 0 { 0 } else { 150 * hints + 50 * hints * (hints - 1) }
    hint_total + 25 * model.shuffles * (model.shuffles + 1) + 25 * undos_used(model)
}

score : Model -> I64
score = |model| model.banked.to_i64_wrap() + deal_gains(model).to_i64_wrap() - deal_costs(model).to_i64_wrap() - (200 * (model.resets + model.reseeds)).to_i64_wrap()

## Projected grade for this deal: hints weigh most, then shuffles,
## then undos. S is a clean clear with none of them.
grade : Model -> Str
grade = |model| {
    penalty = 3 * hints_used(model) + 2 * model.shuffles + undos_used(model)
    if penalty == 0 { "S" } else if penalty <= 3 { "A" } else if penalty <= 7 { "B" } else if penalty <= 12 { "C" } else { "D" }
}

## The topmost tile on the layout covering a half-tile cell, or 144.
tile_at : List(U64), U64, U64 -> U64
tile_at = |faces, x, y| List.fold(RocList.range(0, tile_count), no_tile, |best, i| {
    px = List.get(pos_x, i) ?? 0
    py = List.get(pos_y, i) ?? 0
    covers = (List.get(faces, i) ?? gone) != gone and x >= px and x <= px + 1 and y >= py and y <= py + 1
    higher = best == no_tile or (List.get(pos_z, i) ?? 0) > (List.get(pos_z, best) ?? 0)
    if covers and higher { i } else { best }
})

## A primary click selects the topmost tile under the pointer and a
## secondary click clears the selection. x and y are half-tile cells, x
## from 0 to 29 and y from 0 to 15.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        if !(tap.release and tap.is_click) {
            model
        } else if button == "primary" {
            i = tile_at(model.faces, tap.x, tap.y)
            if i == no_tile {
                reject(model, "No tile there: click a tile on the layout, or select <id> from the Free list.")
            } else {
                apply_move(model, "select ${(i + 1).to_str()}")
            }
        } else if button == "secondary" {
            apply_move(model, "deselect")
        } else {
            reject(model, "That pointer button does nothing here: primary click selects, secondary click deselects.")
        }
    }
    Err(_) => reject(model, "That input was not a command or a pointer click. Type help for the commands.")
}

## ---- views -----------------------------------------------------------------------

## One half-tile cell of the top-down map, two characters wide: a tile's
## top-left cell shows its face (or ?? when covered), its top-right cell its
## layer and * when free, its lower cells a frame; [] marks the selection.
map_cell : Model, U64, U64 -> Str
map_cell = |model, x, y| {
    i = tile_at(model.faces, x, y)
    if i == no_tile {
        "  "
    } else {
        px = List.get(pos_x, i) ?? 0
        py = List.get(pos_y, i) ?? 0
        top = y == py
        left = x == px
        if top and left {
            if is_uncovered(model.faces, i) { face_code(List.get(model.faces, i) ?? gone) } else { "??" }
        } else if top {
            marker = if i == model.selected { "<" } else if is_free(model.faces, i) { "*" } else { " " }
            "${(List.get(pos_z, i) ?? 0).to_str()}${marker}"
        } else if left {
            "|_"
        } else {
            "_|"
        }
    }
}

## The declared button row: every label works typed exactly as shown,
## brackets included, and only buttons that do something right now are
## listed. Commands that need an id or a seed stay in the help line.
buttons_row : Model -> Str
buttons_row = |model| {
    live = !(model.won) and !(model.lost)
    specs = [
        { label: "[hint]", show: live and has_pair(model.faces) and hints_left(model) > 0 },
        { label: "[deselect]", show: live and model.selected != no_tile },
        { label: "[undo]", show: live and !(List.is_empty(model.undo)) },
        { label: "[shuffle]", show: live and !(has_pair(model.faces)) and shuffles_left(model) > 0 },
        { label: "[resign]", show: live },
        { label: "[next]", show: model.won or model.lost },
        { label: "[reset]", show: !(List.is_empty(model.history)) or model.won or model.lost },
        { label: "[help]", show: Bool.True },
    ]
    labels = List.map(List.keep_if(specs, |spec| spec.show), |spec| spec.label)
    "Buttons: ${Str.join_with(labels, " ")}"
}

view : Model -> Str
view = |model| {
    rows = List.map(RocList.range(0, 16), |y| Str.join_with(List.map(RocList.range(0, 30), |x| map_cell(model, x, y)), ""))
    left = List.len(List.keep_if(model.faces, |f| f != gone))
    free = free_tiles(model.faces)
    free_text = Str.join_with(List.map(free, |i| "${(i + 1).to_str()}:${face_code(List.get(model.faces, i) ?? gone)}"), " ")
    pairs = free_pair_count(model.faces)
    projected = if model.won { "" } else { " projected" }
    goal = "GOAL: clear all 144 tiles (72 pairs) at level ${model.level.to_str()} - score ${score(model).to_str()} (banked ${model.banked.to_str()}), grade ${grade(model)}${projected}; S needs no hints, shuffles or undos this deal"
    danger =
        if model.won {
            "DANGER: none - deal cleared; next banks the score and raises the level (fewer hints and shuffles)"
        } else if model.lost {
            "DANGER: deal lost - next deals again at level ${model.level.to_str()}, reset replays this seed for -200"
        } else if pairs == 0 {
            "DANGER: no free pair matches - shuffle (${shuffles_left(model).to_str()} left) or undo, or the deal is lost"
        } else if pairs == 1 {
            "DANGER: only 1 free pair matches - taking it may strand the rest; ${hints_left(model).to_str()} hints and ${shuffles_left(model).to_str()} shuffles left"
        } else {
            "DANGER: ${pairs.to_str()} free pairs match; a wrong pair can strand tiles - ${hints_left(model).to_str()} hints and ${shuffles_left(model).to_str()} shuffles left this deal"
        }
    status =
        if model.won {
            "CLEARED in ${List.len(model.history).to_str()} moves with ${model.shuffles.to_str()} shuffles - score ${score(model).to_str()} grade ${grade(model)} - next deals again"
        } else if model.lost {
            "STUCK: this deal is lost - next, reset or new <seed>"
        } else if has_pair(model.faces) {
            "${left.to_str()} tiles left - ${List.len(free).to_str()} free - shuffles ${model.shuffles.to_str()} - score ${score(model).to_str()}"
        } else {
            "${left.to_str()} tiles left - no free pair matches: shuffle or undo"
        }
    selected_line =
        if model.selected == no_tile {
            "No tile selected"
        } else {
            "Selected ${(model.selected + 1).to_str()}:${face_code(List.get(model.faces, model.selected) ?? gone)}"
        }
    help = "select <id>, match <id> <id>, deselect, hint (capped, escalating cost), undo (-25), shuffle (only when stuck), resign, next after a win/loss, reset (-200), new <seed>, help"
    Str.join_with(List.concat(List.concat(["MAHJONG SOLITAIRE turtle seed=${model.seed.to_str()} level=${model.level.to_str()}", goal, danger], rows), [status, "Notice: ${model.notice}", selected_line, "Free: ${free_text}", help, buttons_row(model)]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: every tile still on the layout with its place,
## whether it is free, and its face only when nothing covers it.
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
    tiles = List.keep_if(RocList.range(0, tile_count), |i| (List.get(model.faces, i) ?? gone) != gone)
    tile_json = |i| RocJson.Object([
        { key: "id", value: RocJson.Number((i + 1).to_str()) },
        { key: "x", value: RocJson.Number((List.get(pos_x, i) ?? 0).to_str()) },
        { key: "y", value: RocJson.Number((List.get(pos_y, i) ?? 0).to_str()) },
        { key: "z", value: RocJson.Number((List.get(pos_z, i) ?? 0).to_str()) },
        { key: "face", value: RocJson.String(if is_uncovered(model.faces, i) { face_code(List.get(model.faces, i) ?? gone) } else { "??" }) },
        { key: "free", value: RocJson.Bool(is_free(model.faces, i)) },
    ])
    outcome = if model.won { "won" } else if model.lost { "lost" } else { "in_progress" }
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("mahjong-solitaire") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "tiles", value: RocJson.Array(List.map(tiles, tile_json)) },
            { key: "left", value: RocJson.Number(List.len(tiles).to_str()) },
            { key: "selected", value: RocJson.Number(if model.selected == no_tile { "0" } else { (model.selected + 1).to_str() }) },
            { key: "has_pair", value: RocJson.Bool(has_pair(model.faces)) },
            { key: "shuffles", value: RocJson.Number(model.shuffles.to_str()) },
            { key: "can_undo", value: RocJson.Bool(!(List.is_empty(model.undo))) },
            { key: "score", value: RocJson.Number(score(model).to_str()) },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "banked", value: RocJson.Number(model.banked.to_str()) },
            { key: "grade", value: RocJson.String(grade(model)) },
            { key: "hints", value: RocJson.Number(hints_used(model).to_str()) },
            { key: "hints_left", value: RocJson.Number(hints_left(model).to_str()) },
            { key: "shuffles_left", value: RocJson.Number(shuffles_left(model).to_str()) },
            { key: "undos", value: RocJson.Number(undos_used(model).to_str()) },
            { key: "resets", value: RocJson.Number(model.resets.to_str()) },
            { key: "reseeds", value: RocJson.Number(model.reseeds.to_str()) },
            { key: "notice", value: RocJson.String(model.notice) },
            { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
            { key: "won", value: RocJson.Bool(model.won) },
            { key: "lost", value: RocJson.Bool(model.lost) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("mahjong-solitaire") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String("${List.len(tiles).to_str()} tiles left after ${List.len(model.history).to_str()} moves, ${model.shuffles.to_str()} shuffles") },
                ]),
            },
        ]),
        "{}",
    )
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed fixes the deal and the history replays
## the moves; the tiles left, selection, shuffles and end flags are kept as
## checks, and the campaign fields ride along additively. Faces are not
## stored, so covered faces stay out of saves too.
snapshot_body : Model -> Str
snapshot_body = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "left", value: RocJson.Number(List.len(List.keep_if(model.faces, |f| f != gone)).to_str()) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "shuffles", value: RocJson.Number(model.shuffles.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "banked", value: RocJson.Number(model.banked.to_str()) },
        { key: "resets", value: RocJson.Number(model.resets.to_str()) },
        { key: "reseeds", value: RocJson.Number(model.reseeds.to_str()) },
    ]),
    "{}",
)

## Re-deal the seed inside its campaign and replay. The campaign fields
## are additive: a legacy snapshot without them restores as level 1
## with nothing banked. Forged values are bounded (level 1 to 99,
## banked no more than a clean clear of every earlier level could have
## paid, resets and reseeds capped, history capped and required to be
## canonical), and any move that does not apply, or a check field that
## disagrees with the replay, restores a fresh seed-zero game. The
## notice is re-derived by the replay, never read from the snapshot.
restore_body : Str -> Model
restore_body = |text| match RocJson.decode(text) {
    Ok(doc) => {
        level = RocJson.get_number_u64_or(doc, "level", 1)
        banked = RocJson.get_number_u64_or(doc, "banked", 0)
        resets = RocJson.get_number_u64_or(doc, "resets", 0)
        reseeds = RocJson.get_number_u64_or(doc, "reseeds", 0)
        history = RocJson.get_strings_or(doc, "history", [])
        bounded = level >= 1 and level <= 99 and banked <= (level - 1) * 9000 and resets <= 10000 and reseeds <= 10000 and List.len(history) <= 5000 and List.all(history, |move| move == canonical_move(move))
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !(RocJson.has_number_u64(doc, "seed")) or !(bounded) {
            init(0)
        } else {
            base = deal_campaign(RocJson.get_number_u64_or(doc, "seed", 0), level, banked, resets, reseeds)
            replayed = List.fold(history, { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            left = List.len(List.keep_if(m.faces, |f| f != gone))
            consistent = replayed.ok and RocJson.has_number_u64(doc, "left") and RocJson.get_number_u64_or(doc, "left", 0) == left and RocJson.has_number_u64(doc, "selected") and RocJson.get_number_u64_or(doc, "selected", 0) == m.selected and RocJson.has_number_u64(doc, "shuffles") and RocJson.get_number_u64_or(doc, "shuffles", 0) == m.shuffles and RocJson.get_bool_or(doc, "won", Bool.False) == m.won and RocJson.get_bool_or(doc, "lost", Bool.False) == m.lost
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## The notice line rides along in the snapshot, so a world host that restores
## the snapshot publishes the same records (#32066). Older snapshots without
## it restore as before, and a refused one still restores the fresh game.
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
id_raw_snapshot = |model| HistorySave.with_note(snapshot_body(model), "notice", model.notice)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| HistorySave.keep_note(text, "notice", restore_body(text), |m| m.notice, |m, note| { ..m, notice: note }, snapshot)


## ---- helpers -------------------------------------------------------------------

## ---- deterministic test oracle -------------------------------------------------

## The removal order the deal was built on, as match moves.
plan_moves : U64 -> List(Str)
plan_moves = |seed| match arrange(List.repeat(0, tile_count), full_pairs, deal_state(seed)) {
    Ok(dealt) => List.map(dealt.plan, |p| "match ${(p.a + 1).to_str()} ${(p.b + 1).to_str()}")
    Err(_) => []
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## The first item that passes, or the fallback.
first_where : List(U64), U64, (U64 -> Bool) -> U64
first_where = |items, fallback, pass| List.fold(items, { found: Bool.False, value: fallback }, |acc, k| if !acc.found and pass(k) { { found: Bool.True, value: k } } else { acc }).value

count_of : List(U64), U64 -> U64
count_of = |list, v| List.len(List.keep_if(list, |x| x == v))

## A model holding only the given faces at the given positions.
crafted : List({ i : U64, f : U64 }) -> Model
crafted = |spots| {
    faces = List.fold(spots, List.repeat(gone, tile_count), |fs, spot| RocList.replace_at(fs, spot.i, spot.f))
    { ..deal(0), faces }
}

## The layout tables agree with the coordinates: 144 distinct positions on
## five layers of 87, 36, 16, 4 and 1, with the overlap and side tables
## recomputed from scratch.
expect {
    ids = RocList.range(0, tile_count)
    at = |list, i| List.get(list, i) ?? 0
    near = |a, b| (if a >= b { a - b } else { b - a }) < 2
    recompute_above = List.map(ids, |i| List.keep_if(ids, |j| at(pos_z, j) == at(pos_z, i) + 1 and near(at(pos_x, j), at(pos_x, i)) and near(at(pos_y, j), at(pos_y, i))))
    recompute_left = List.map(ids, |i| List.keep_if(ids, |j| at(pos_z, j) == at(pos_z, i) and at(pos_x, j) + 2 == at(pos_x, i) and near(at(pos_y, j), at(pos_y, i))))
    recompute_right = List.map(ids, |i| List.keep_if(ids, |j| at(pos_z, j) == at(pos_z, i) and at(pos_x, j) == at(pos_x, i) + 2 and near(at(pos_y, j), at(pos_y, i))))
    distinct = List.all(ids, |i| List.all(ids, |j| j == i or at(pos_x, i) != at(pos_x, j) or at(pos_y, i) != at(pos_y, j) or at(pos_z, i) != at(pos_z, j)))
    layers = List.map(RocList.range(0, 5), |z| count_of(pos_z, z))
    List.len(pos_x) == 144 and List.len(pos_y) == 144 and List.len(pos_z) == 144 and distinct and layers == [87, 36, 16, 4, 1] and recompute_above == above and recompute_left == left_of and recompute_right == right_of
}

## A full deal holds every tile once: four of each suited, wind and dragon
## face and one of each flower and season. Deals are seeded.
expect {
    g = deal(5)
    List.all(RocList.range(0, 34), |f| count_of(g.faces, f) == 4) and List.all(RocList.range(34, 42), |f| count_of(g.faces, f) == 1) and deal(5) == g and deal(6) != g
}

## Freedom: the top tile is free, the four tiles under it are not, and an
## end of the bottom row is free while its inner neighbour is blocked.
expect {
    g = deal(1)
    is_free(g.faces, 143) and List.all([139, 140, 141, 142], |i| !(is_free(g.faces, i)) and !(is_uncovered(g.faces, i))) and is_free(g.faces, 75) and !(is_free(g.faces, 76)) and List.len(free_tiles(g.faces)) >= 2
}

## Matching: identical faces, any two flowers, any two seasons.
expect matches(4, 4) and !(matches(4, 5)) and matches(34, 37) and matches(38, 41) and !(matches(37, 38)) and !(matches(gone, gone))

## Every deal clears by playing the order it was built on.
expect List.all([0, 1, 2], |seed| {
    moves = plan_moves(seed)
    done = play(deal(seed), moves)
    List.len(moves) == 72 and done.won and !(done.lost) and !(play(deal(seed), List.drop_last(moves, 1)).won) and update(done, 0, "undo").faces == done.faces and update(done, 0, "undo").history == done.history and Str.contains(update(done, 0, "undo").notice, "already cleared")
})

## Illegal moves leave the game state unchanged and explain themselves
## in the notice. A non-click pointer event is not a move at all.
expect {
    g = deal(2)
    blocked = first_where(RocList.range(0, tile_count), 0, |i| !(is_free(g.faces, i)))
    free = free_tiles(g.faces)
    a = List.first(free) ?? 0
    b = first_where(free, a, |j| j != a and !(matches(List.get(g.faces, a) ?? gone, List.get(g.faces, j) ?? gone)))
    List.all(
        [
            "select ${(blocked + 1).to_str()}",
            "select 0",
            "select 145",
            "select x",
            "match ${(a + 1).to_str()} ${(b + 1).to_str()}",
            "match ${(a + 1).to_str()} ${(a + 1).to_str()}",
            "match ${(a + 1).to_str()}",
            "deselect",
            "undo",
            "shuffle",
            "dance",
            "new x",
            "reset",
            "next",
            "",
        ],
        |bad| {
            after = update(g, 0, bad)
            after.faces == g.faces and after.history == g.history and after.selected == g.selected and after.shuffles == g.shuffles and after.notice != g.notice
        },
    ) and a != b and update(g, 0, "{\"type\":\"pointer\"}") == g
}

## Selecting: a second matching tile removes the pair, the same tile twice
## deselects, a non-matching tile moves the selection, and clicks pick the
## topmost tile under the pointer.
expect {
    g = deal(3)
    first = List.first(plan_moves(3)) ?? ""
    parts = Str.split_on(first, " ")
    x = List.get(parts, 1) ?? ""
    y = List.get(parts, 2) ?? ""
    a = update(g, 0, "select ${x}")
    twice = update(a, 0, "select ${x}")
    pair = update(a, 0, "select ${y}")
    xi = tile_id(x)
    yi = tile_id(y)
    a.selected == xi and twice.selected == no_tile and (List.get(pair.faces, xi) ?? 0) == gone and (List.get(pair.faces, yi) ?? 0) == gone and pair.selected == no_tile and update(g, 0, first) == { ..pair, history: [first] }
}
expect {
    g = deal(3)
    top = update(g, 0, Pointer.click("primary", 13, 7))
    corner = update(g, 0, Pointer.click("primary", 2, 15))
    away = update(top, 0, Pointer.click("secondary", 0, 0))
    top.selected == 143 and corner.selected == 75 and away.selected == no_tile and update(g, 0, Pointer.click("primary", 0, 0)).faces == g.faces and Str.contains(update(g, 0, Pointer.click("primary", 0, 0)).notice, "No tile there") and Str.contains(update(g, 0, Pointer.click("middle", 13, 7)).notice, "does nothing")
}

## Undo takes back the last removal.
expect {
    g = deal(4)
    first = List.first(plan_moves(4)) ?? ""
    once = update(g, 0, first)
    back = update(once, 0, "undo")
    back.faces == g.faces and List.is_empty(back.undo) and back.history == [first, "undo"]
}

## Two rows of four on the bottom layer whose free ends hold four different
## faces are stuck; a shuffle re-deals them so a pair is open again, and
## undo brings the stuck layout back.
expect {
    stuck = crafted([
        { i: 0, f: 0 }, { i: 1, f: 2 }, { i: 2, f: 3 }, { i: 3, f: 1 },
        { i: 75, f: 2 }, { i: 76, f: 0 }, { i: 77, f: 1 }, { i: 78, f: 3 },
    ])
    shuffled = update(stuck, 0, "shuffle")
    back = update(shuffled, 0, "undo")
    !(has_pair(stuck.faces)) and has_pair(shuffled.faces) and shuffled.shuffles == 1 and List.all([0, 1, 2, 3], |f| count_of(shuffled.faces, f) == 2) and back.faces == stuck.faces and Str.contains(view(stuck), "shuffle or undo")
}

## Two tiles left stacked can never be paired: the game is lost and takes
## no more moves.
expect {
    g = crafted([{ i: 143, f: 5 }, { i: 139, f: 5 }, { i: 0, f: 7 }, { i: 11, f: 7 }])
    after = update(g, 0, "match 1 12")
    after.lost and !(after.won) and update(after, 0, "shuffle").faces == after.faces and Str.contains(update(after, 0, "undo").notice, "lost") and Str.contains(view(after), "STUCK") and Str.contains(view(after), "[next]") and Str.contains(records(after), "\"outcome\":\"lost\"")
}

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = deal(7)
    plan = plan_moves(7)
    first = Str.split_on(List.first(plan) ?? "", " ")
    x = List.get(first, 1) ?? ""
    moves = List.concat(["select ${x}", "deselect", "select ${x}", "select ${x}"], List.concat(List.take_first(plan, 3), ["undo"]))
    steps = List.fold(moves, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    List.all(steps, |s| restore(snapshot(s)) == s)
}
expect {
    g = deal(8)
    plan = plan_moves(8)
    half = play(g, List.take_first(plan, 30))
    rest = List.drop_first(plan, 30)
    done = play(half, rest)
    play(restore(snapshot(half)), rest) == done and done.won and restore(snapshot(done)) == done
}
expect restore("not json") == init(0)
expect {
    g = update(deal(2), 0, List.first(plan_moves(2)) ?? "")
    restore(snapshot({ ..g, won: Bool.True })) == init(0) and restore(snapshot({ ..g, shuffles: 2 })) == init(0) and restore(snapshot({ ..g, selected: 4 })) == init(0) and restore(snapshot({ ..g, history: ["select 999"] })) == init(0)
}
## Reset re-deals the same seed at the same level for -200 and keeps the
## campaign; new keeps the level and banked score once play has started,
## but is a free setup choice on an untouched game.
expect {
    g = deal(2)
    played = update(g, 0, List.first(plan_moves(2)) ?? "")
    reset = update(played, 0, "reset")
    reseeded = update(played, 0, "new 9")
    reset.faces == g.faces and reset.seed == 2 and reset.level == 1 and reset.resets == 1 and score(reset) == -200 and restore(snapshot(reset)) == reset and reseeded.seed == 9 and reseeded.reseeds == 1 and score(reseeded) == -200 and update(g, 0, "new 9") == deal(9)
}

## Hidden information: covered faces never show. At the deal 84 tiles are
## uncovered and 60 covered, and the records hide exactly those 60.
expect {
    g = deal(6)
    uncovered = List.len(List.keep_if(RocList.range(0, tile_count), |i| is_uncovered(g.faces, i)))
    hidden = List.len(Str.split_on(records(g), "\"face\":\"??\"")) - 1
    uncovered == 84 and hidden == 60 and !(Str.contains(snapshot(g), "\"p1\"")) and Str.contains(view(g), "MAHJONG SOLITAIRE turtle seed=6")
}

## Arcade pass: hint selects one tile of a free pair (never its
## partner), live score and grade, GOAL and DANGER lines, and a
## state-aware Buttons row whose labels work typed exactly.
expect {
    g = init(0)
    hinted = update(g, 0, "hint")
    hinted.selected != no_tile and is_free(hinted.faces, hinted.selected) and hints_used(hinted) == 1 and score(hinted) == -150 and grade(hinted) == "A" and Str.contains(update(g, 0, "next").notice, "still live") and Str.contains(view(g), "GOAL: clear all 144 tiles") and Str.contains(view(g), "DANGER:") and Str.contains(view(g), "Buttons: [hint] [resign] [help]") and update(g, 0, "[hint]") == hinted and update(g, 0, " [HINT]! ") == hinted and restore(snapshot(hinted)) == hinted
}

## Canonicalisation and aliases: case, brackets, leading zeroes and
## short forms all land on the same recorded move.
expect {
    g = deal(3)
    first = List.first(plan_moves(3)) ?? ""
    played = update(g, 0, first)
    update(g, 0, "SEL 076") == update(g, 0, "select 76") and update(played, 0, "U") == update(played, 0, "undo") and update(g, 0, "sh").notice == update(g, 0, "shuffle").notice and Str.contains(update(g, 0, "select 999").notice, "out of range") and Str.contains(update(g, 0, "dance").notice, "Unknown command") and Str.contains(update(g, 0, "shuffle").notice, "only for when stuck")
}

## Hints escalate, are capped per deal, and are never refunded by
## deselecting or undoing; undo/redo cycles lose score instead of
## farming it.
expect {
    g = init(0)
    twice = play(g, ["hint", "deselect", "hint"])
    capped = play(g, ["hint", "deselect", "hint", "deselect", "hint", "deselect", "hint", "deselect", "hint", "deselect", "hint", "deselect", "hint"])
    first = List.first(plan_moves(0)) ?? ""
    cycled = play(g, [first, "undo", first])
    hints_used(twice) == 2 and score(twice) == -400 and Str.contains(twice.notice, "-250") and hints_used(capped) == 6 and Str.contains(capped.notice, "No hints left") and score(capped) == -2400 and score(cycled) == 75 and undos_used(cycled) == 1
}

## Winning and typing next banks the deal score and escalates: level 2,
## a jumped seed and a smaller hint cap. Resigning loses the deal and
## next deals again at the same level with nothing banked.
expect {
    done = play(deal(0), plan_moves(0))
    nxt = update(done, 0, "next")
    resigned = update(deal(0), 0, "resign")
    again = update(resigned, 0, "next")
    done.won and score(done) == 7700 and grade(done) == "S" and nxt.level == 2 and nxt.banked == 7700 and nxt.seed == 1009 and hint_cap(nxt.level) == 5 and shuffle_cap(nxt.level) == 2 and Str.contains(view(nxt), "level=2") and resigned.lost and Str.contains(view(resigned), "[next]") and again.level == 1 and again.banked == 0 and again.seed == 1009 and !(again.lost)
}

## Snapshots: legacy saves without the campaign fields still restore,
## and forged campaign values or non-canonical history are rejected.
expect {
    legacy = "{\"version\":1,\"seed\":2,\"history\":[],\"left\":144,\"selected\":144,\"shuffles\":0,\"won\":false,\"lost\":false}"
    g = deal(2)
    restore(legacy) == g and restore(snapshot({ ..g, level: 100 })) == init(0) and restore(snapshot({ ..g, banked: 1 })) == init(0) and restore(snapshot({ ..g, resets: 10001 })) == init(0) and restore(snapshot({ ..g, history: ["u"] })) == init(0) and restore(snapshot({ ..g, history: ["select 076"] })) == init(0)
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
