import lib.RocJson
import lib.Pointer
import lib.RocList
import lib.RocText
import rng.Rng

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
## the game ends) returns the state unchanged.

Model : {
    seed : U64,
    faces : List(U64),
    undo : List(List(U64)),
    selected : U64,
    shuffles : U64,
    history : List(Str),
    won : Bool,
    lost : Bool,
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
    { seed, faces, undo: [], selected: no_tile, shuffles: 0, history: [], won: Bool.False, lost: Bool.False }
}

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

## ---- moves -----------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "next" and List.len(args) == 1 {
        if model.won or model.lost { deal(model.seed + 1) } else { model }
    } else if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { deal(model.seed) }
    } else if command == "new" and List.len(args) == 2 {
        match U64.from_str(List.get(args, 1) ?? "") {
            Ok(seed) => deal(seed)
            Err(_) => model
        }
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else {
        apply_move(model, Str.join_with(List.map(args, RocText.lowercase), " "))
    }
}

## Apply one canonical move and record it, or return the model unchanged.
apply_move : Model, Str -> Model
apply_move = |model, move| {
    if model.won or model.lost {
        model
    } else {
        match next_state(model, move) {
            Ok(next) => settle({ ..next, history: List.append(model.history, move) })
            Err(_) => model
        }
    }
}

## After a move: won when the layout is clear, lost when no free pair
## matches and no shuffle can find an arrangement that clears.
settle : Model -> Model
settle = |model| {
    clear = List.all(model.faces, |f| f == gone)
    if clear {
        { ..model, won: Bool.True }
    } else if has_pair(model.faces) {
        model
    } else {
        stuck_for_good = match reshuffle(model) {
            Ok(_) => Bool.False
            Err(_) => Bool.True
        }
        { ..model, lost: stuck_for_good }
    }
}

## A 1-based position id as an index, or 144 when invalid.
tile_id : Str -> U64
tile_id = |text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= tile_count { v - 1 } else { no_tile }
    Err(_) => no_tile
}

## Remove two free matching tiles, keeping the faces before for undo.
remove : Model, U64, U64 -> Try(Model, [Illegal])
remove = |model, i, j| {
    fi = List.get(model.faces, i) ?? gone
    fj = List.get(model.faces, j) ?? gone
    if i != j and is_free(model.faces, i) and is_free(model.faces, j) and matches(fi, fj) {
        Ok({ ..model, faces: RocList.replace_at(RocList.replace_at(model.faces, i, gone), j, gone), undo: List.append(model.undo, model.faces), selected: no_tile })
    } else {
        Err(Illegal)
    }
}

next_state : Model, Str -> Try(Model, [Illegal])
next_state = |model, move| {
    args = Str.split_on(move, " ")
    command = List.get(args, 0) ?? ""
    if command == "select" and List.len(args) == 2 {
        i = tile_id(List.get(args, 1) ?? "")
        if i == no_tile or !(is_free(model.faces, i)) {
            Err(Illegal)
        } else if model.selected == i {
            Ok({ ..model, selected: no_tile })
        } else if model.selected != no_tile and matches(List.get(model.faces, model.selected) ?? gone, List.get(model.faces, i) ?? gone) {
            remove(model, model.selected, i)
        } else {
            Ok({ ..model, selected: i })
        }
    } else if command == "match" and List.len(args) == 3 {
        i = tile_id(List.get(args, 1) ?? "")
        j = tile_id(List.get(args, 2) ?? "")
        if i == no_tile or j == no_tile { Err(Illegal) } else { remove(model, i, j) }
    } else if command == "deselect" and List.len(args) == 1 {
        if model.selected == no_tile { Err(Illegal) } else { Ok({ ..model, selected: no_tile }) }
    } else if command == "undo" and List.len(args) == 1 {
        match List.last(model.undo) {
            Ok(before) => Ok({ ..model, faces: before, undo: List.drop_last(model.undo, 1), selected: no_tile })
            Err(_) => Err(Illegal)
        }
    } else if command == "hint" and List.len(args) == 1 {
        free = free_tiles(model.faces)
        first = List.fold(free, no_tile, |acc, i| if acc == no_tile and List.any(free, |j| j != i and matches(List.get(model.faces, i) ?? gone, List.get(model.faces, j) ?? gone)) { i } else { acc })
        if first == no_tile { Err(Illegal) } else { Ok({ ..model, selected: first }) }
    } else if command == "shuffle" and List.len(args) == 1 {
        if has_pair(model.faces) {
            Err(Illegal)
        } else {
            match reshuffle(model) {
                Ok(faces) => Ok({ ..model, faces, undo: List.append(model.undo, model.faces), selected: no_tile, shuffles: model.shuffles + 1 })
                Err(_) => Err(Illegal)
            }
        }
    } else {
        Err(Illegal)
    }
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
        valid = tap.release and tap.is_click
        if !valid {
            model
        } else if button == "primary" {
            i = tile_at(model.faces, tap.x, tap.y)
            if i == no_tile { model } else { apply_move(model, "select ${(i + 1).to_str()}") }
        } else if button == "secondary" {
            apply_move(model, "deselect")
        } else {
            model
        }
    }
    Err(_) => model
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

## Live score: 100 per pair cleared, -25 per hint, -50 per shuffle.
score_of : Model -> U64
score_of = |model| {
    left = List.len(List.keep_if(model.faces, |f| f != gone))
    cleared = (tile_count - left) / 2
    hints = List.len(List.keep_if(model.history, |h| h == "hint"))
    gross = cleared * 100
    cost = hints * 25 + model.shuffles * 50
    if gross > cost { gross - cost } else { 0 }
}

## How many distinct free matching pairs are open right now.
open_pairs : Model -> U64
open_pairs = |model| {
    free = free_tiles(model.faces)
    List.fold(free, 0, |acc, i| acc + List.len(List.keep_if(free, |j| j > i and matches(List.get(model.faces, i) ?? gone, List.get(model.faces, j) ?? gone))))
}

view : Model -> Str
view = |model| {
    rows = List.map(RocList.range(0, 16), |y| Str.join_with(List.map(RocList.range(0, 30), |x| map_cell(model, x, y)), ""))
    left = List.len(List.keep_if(model.faces, |f| f != gone))
    free = free_tiles(model.faces)
    free_text = Str.join_with(List.map(free, |i| "${(i + 1).to_str()}:${face_code(List.get(model.faces, i) ?? gone)}"), " ")
    status =
        if model.won {
            "CLEARED score=${score_of(model).to_str()} in ${List.len(model.history).to_str()} moves with ${model.shuffles.to_str()} shuffles - next deals a new turtle"
        } else if model.lost {
            "STUCK: no free pair matches and no shuffle can clear the rest - reset or new"
        } else if has_pair(model.faces) {
            "${left.to_str()} tiles left - score=${score_of(model).to_str()} - ${open_pairs(model).to_str()} open pairs${if open_pairs(model) == 1 { " DANGER only one pair open" } else { "" }} - shuffles ${model.shuffles.to_str()}"
        } else {
            "${left.to_str()} tiles left - no free pair matches: shuffle or undo"
        }
    selected_line =
        if model.selected == no_tile {
            "No tile selected"
        } else {
            "Selected ${(model.selected + 1).to_str()}:${face_code(List.get(model.faces, model.selected) ?? gone)}"
        }
    help = "[Hint] [Undo] [Shuffle] [Next] [Reset] select <id>, match <id> <id>, deselect, hint (-25, selects a matching tile), undo, shuffle (only when stuck), next (after clear/stuck), reset, new <seed>"
    Str.join_with(List.concat(List.concat(["MAHJONG SOLITAIRE turtle seed=${model.seed.to_str()}"], rows), [status, selected_line, "Free: ${free_text}", help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## The public projection: every tile still on the layout with its place,
## whether it is free, and its face only when nothing covers it.
records : Model -> Str
records = |model| {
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
            { key: "score", value: RocJson.Number(score_of(model).to_str()) },
            { key: "open_pairs", value: RocJson.Number(open_pairs(model).to_str()) },
            { key: "can_undo", value: RocJson.Bool(!(List.is_empty(model.undo))) },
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
## checks. Faces are not stored, so covered faces stay out of saves too.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "left", value: RocJson.Number(List.len(List.keep_if(model.faces, |f| f != gone)).to_str()) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "shuffles", value: RocJson.Number(model.shuffles.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
    ]),
    "{}",
)

## Re-deal the seed and replay. Any move that does not apply, or a check
## field that disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !(RocJson.has_number_u64(doc, "seed")) {
            init(0)
        } else {
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0))
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = apply_move(acc.model, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            left = List.len(List.keep_if(m.faces, |f| f != gone))
            consistent = replayed.ok and RocJson.has_number_u64(doc, "left") and RocJson.get_number_u64_or(doc, "left", 0) == left and RocJson.get_number_u64_or(doc, "selected", 0) == m.selected and RocJson.has_number_u64(doc, "shuffles") and RocJson.get_number_u64_or(doc, "shuffles", 0) == m.shuffles and RocJson.get_bool_or(doc, "won", Bool.False) == m.won and RocJson.get_bool_or(doc, "lost", Bool.False) == m.lost
            if consistent { m } else { init(0) }
        }
    }
    Err(_) => init(0)
}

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
    List.len(moves) == 72 and done.won and !(done.lost) and !(play(deal(seed), List.drop_last(moves, 1)).won) and update(done, 0, "undo") == done
})

## Illegal moves leave the state unchanged.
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
            "{\"type\":\"pointer\"}",
        ],
        |bad| update(g, 0, bad) == g,
    ) and a != b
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
    top.selected == 143 and corner.selected == 75 and away.selected == no_tile and update(g, 0, Pointer.click("primary", 0, 0)) == g and update(g, 0, Pointer.click("middle", 13, 7)) == g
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
    after.lost and !(after.won) and update(after, 0, "shuffle") == after and update(after, 0, "undo") == after and Str.contains(view(after), "STUCK") and Str.contains(records(after), "\"outcome\":\"lost\"")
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
expect {
    g = deal(2)
    update(update(g, 0, List.first(plan_moves(2)) ?? ""), 0, "reset") == g and update(g, 0, "new 9") == deal(9)
}

## Hidden information: covered faces never show. At the deal 84 tiles are
## uncovered and 60 covered, and the records hide exactly those 60.
expect {
    g = deal(6)
    uncovered = List.len(List.keep_if(RocList.range(0, tile_count), |i| is_uncovered(g.faces, i)))
    hidden = List.len(Str.split_on(records(g), "\"face\":\"??\"")) - 1
    uncovered == 84 and hidden == 60 and !(Str.contains(snapshot(g), "\"p1\"")) and Str.contains(view(g), "MAHJONG SOLITAIRE turtle seed=6")
}

## Hint/score/next/buttons (lane SK): hint selects a free matching tile and
## replays through snapshots, a cleared pair scores 100, next re-deals.
expect {
    g = deal(6)
    hinted = update(g, 0, "hint")
    matched = update(g, 0, List.first(plan_moves(6)) ?? "")
    done = play(g, plan_moves(6))
    hinted.selected != no_tile and is_free(hinted.faces, hinted.selected)
    and restore(snapshot(hinted)) == hinted
    and score_of(matched) == 100
    and open_pairs(g) > 0
    and done.won and update(done, 0, "next") == deal(7)
    and update(g, 0, "next") == g
    and Str.contains(view(g), "[Hint] [Undo] [Shuffle] [Next]")
    and Str.contains(view(g), "score=0")
}
