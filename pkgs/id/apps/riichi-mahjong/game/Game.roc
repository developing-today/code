import hash.Blake3
import rng.Rng
import json.JsonText
import lib.RocText
import midway.CommandLog
import primitives.Cohort

## 4-player Riichi Mahjong with BLAKE3 wall commitment
## (via id-hash) and a solvable-by-construction Shanghai Solitaire mode.
## Conserves 100,000 total table points across all seats and the riichi pot.

GameMode : [Riichi, Shanghai]

MeldKind : [Pon, Chi]

OpenMeld : {
    kind : MeldKind,
    tile : U64,
    from_seat : U64,
}

Meld : [
    Triplet(U64),
    Sequence(U64),
]

Decomposition : {
    pair : U64,
    melds : List(Meld),
    is_chiitoi : Bool,
}

Yaku : {
    name : Str,
    han : U64,
}

Seat : {
    name : Str,
    wind : U64,
    hand : List(U64),
    discards : List(U64),
    melds : List(OpenMeld),
    riichi : Bool,
    is_human : Bool,
}

ClaimInfo : {
    tile : U64,
    from_seat : U64,
    can_ron : Bool,
    can_pon : Bool,
    can_chi : Bool,
    next_seat : U64,
}

TurnStage : [
    NeedDraw,
    NeedDiscard,
    ClaimOffer(ClaimInfo),
    RoundOver,
]

ShanghaiTile : {
    id : U64,
    kind : U64,
    x : U64,
    y : U64,
    z : U64,
    removed : Bool,
}

UndoPair : {
    a : U64,
    b : U64,
}

Model : {
    seed : U64,
    origin_seed : U64,
    rng : U64,
    mode : GameMode,
    round : U64,
    turn : U64,
    stage : TurnStage,
    wall_full : List(U64),
    wall_salt : Str,
    wall_commit : Str,
    wall_revealed : Bool,
    draw_cursor : U64,
    dead_wall_start : U64,
    dora_indicator : U64,
    seats : List(Seat),
    points : List(I64),
    riichi_pot : I64,
    last_draw : U64,
    last_win : Str,
    last_yaku : List(Str),
    last_han : U64,
    last_fu : U64,
    wins : U64,
    rounds_done : U64,
    shanghai_tiles : List(ShanghaiTile),
    shanghai_undo : List(UndoPair),
    shanghai_cleared : U64,
    shanghai_hint : Str,
    command_log : List(Str),
    inspect : Str,
    notice : Str,
    phase : Str,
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants
# ---------------------------------------------------------------------------

total_table_points : I64
total_table_points = 100000

starting_seat_points : I64
starting_seat_points = 25000

riichi_stick_cost : I64
riichi_stick_cost = 1000

dead_wall_index : U64
dead_wall_index = 122

max_command_log : U64
max_command_log = 1600

no_tile : U64
no_tile = 99

shanghai_pair_count : U64
shanghai_pair_count = 18

match_rounds : U64
match_rounds = 4

hint_cap_per_round : U64
hint_cap_per_round = 6

cpu_cap_per_round : U64
cpu_cap_per_round = 6

# ---------------------------------------------------------------------------
# Tile Catalog & Helpers (0..33, 4 copies each = 136 tiles)
# ---------------------------------------------------------------------------

tile_code : U64 -> Str
tile_code = |t| {
    if t < 9 {
        "${(t + 1).to_str()}m"
    } else if t < 18 {
        "${(t - 8).to_str()}p"
    } else if t < 27 {
        "${(t - 17).to_str()}s"
    } else {
        match t {
            27 => "Ew"
            28 => "Sw"
            29 => "Ww"
            30 => "Nw"
            31 => "Wh"
            32 => "Gr"
            33 => "Rd"
            _ => "??"
        }
    }
}

tile_code_lower : U64 -> Str
tile_code_lower = |t| RocText.lowercase(tile_code(t))

parse_tile_code : Str -> Try(U64, [Invalid])
parse_tile_code = |raw| {
    s = RocText.lowercase(Str.trim(raw))
    bytes = Str.to_utf8(s)
    if List.len(bytes) == 2 {
        a = List.get(bytes, 0) ?? 0
        b = List.get(bytes, 1) ?? 0
        if a >= 49 and a <= 57 {
            n = U8.to_u64(a - 49)
            if b == 109 {
                Ok(n)
            } else if b == 112 {
                Ok(9 + n)
            } else if b == 115 {
                Ok(18 + n)
            } else {
                Err(Invalid)
            }
        } else if s == "ew" {
            Ok(27)
        } else if s == "sw" {
            Ok(28)
        } else if s == "ww" {
            Ok(29)
        } else if s == "nw" {
            Ok(30)
        } else if s == "wh" {
            Ok(31)
        } else if s == "gr" {
            Ok(32)
        } else if s == "rd" {
            Ok(33)
        } else {
            Err(Invalid)
        }
    } else {
        Err(Invalid)
    }
}

is_honor : U64 -> Bool
is_honor = |t| t >= 27 and t <= 33

is_terminal : U64 -> Bool
is_terminal = |t| t < 27 and ((t % 9) == 0 or (t % 9) == 8)

is_simple : U64 -> Bool
is_simple = |t| t < 27 and (t % 9) >= 1 and (t % 9) <= 7

tile_suit : U64 -> U64
tile_suit = |t| {
    if t < 9 { 0 }
    else if t < 18 { 1 }
    else if t < 27 { 2 }
    else { 3 }
}

dora_from_indicator : U64 -> U64
dora_from_indicator = |ind| {
    if ind < 9 {
        (ind + 1) % 9
    } else if ind < 18 {
        9 + ((ind - 9 + 1) % 9)
    } else if ind < 27 {
        18 + ((ind - 18 + 1) % 9)
    } else if ind < 31 {
        27 + ((ind - 27 + 1) % 4)
    } else if ind < 34 {
        31 + ((ind - 31 + 1) % 3)
    } else {
        0
    }
}

canonical_deck : List(U64)
canonical_deck = {
    List.fold(range_u64(34), [], |acc, t| {
        List.concat(acc, [t, t, t, t])
    })
}

range_u64 : U64 -> List(U64)
range_u64 = |n| {
    List.map_with_index(List.repeat(0.U8, n), |_, i| i)
}

sort_u64 : List(U64) -> List(U64)
sort_u64 = |xs| {
    List.fold(xs, [], |sorted, item| insert_sorted(sorted, item))
}

insert_sorted : List(U64), U64 -> List(U64)
insert_sorted = |sorted, item| {
    pos = List.fold_with_index(sorted, List.len(sorted), |acc, v, i| {
        if acc == List.len(sorted) and item < v { i } else { acc }
    })
    List.concat(List.append(List.take_first(sorted, pos), item), List.drop_first(sorted, pos))
}

remove_one_u64 : List(U64), U64 -> List(U64)
remove_one_u64 = |xs, target| {
    res = List.fold(xs, { out: [], removed: Bool.False }, |acc, v| {
        if !acc.removed and v == target {
            { ..acc, removed: Bool.True }
        } else {
            { ..acc, out: List.append(acc.out, v) }
        }
    })
    res.out
}

remove_at_u64 : List(U64), U64 -> List(U64)
remove_at_u64 = |xs, idx| {
    List.concat(List.take_first(xs, idx), List.drop_first(xs, idx + 1))
}

set_u64 : List(U64), U64, U64 -> List(U64)
set_u64 = |xs, idx, val| {
    List.map_with_index(xs, |v, i| if i == idx { val } else { v })
}

get_u64 : List(U64), U64 -> U64
get_u64 = |xs, idx| List.get(xs, idx) ?? 0

set_i64 : List(I64), U64, I64 -> List(I64)
set_i64 = |xs, idx, val| {
    List.map_with_index(xs, |v, i| if i == idx { val } else { v })
}

get_i64 : List(I64), U64 -> I64
get_i64 = |xs, idx| List.get(xs, idx) ?? 0

tile_counts : List(U64) -> List(U64)
tile_counts = |tiles| {
    List.fold(tiles, List.repeat(0.U64, 34), |counts, t| {
        if t < 34 {
            set_u64(counts, t, get_u64(counts, t) + 1)
        } else {
            counts
        }
    })
}

# ---------------------------------------------------------------------------
# Provably Fair BLAKE3 Wall Commitment (via id-hash)
# ---------------------------------------------------------------------------

wall_to_str : List(U64) -> Str
wall_to_str = |wall| Str.join_with(List.map(wall, tile_code), ",")

wall_preimage : Str, List(U64) -> Str
wall_preimage = |salt, wall| "${salt}|${wall_to_str(wall)}"

commit_wall : Str, List(U64) -> Str
commit_wall = |salt, wall| Blake3.hash_str(wall_preimage(salt, wall))

verify_wall_commit : Model -> Bool
verify_wall_commit = |m| {
    Str.count_utf8_bytes(m.wall_commit) == 64 and
        commit_wall(m.wall_salt, m.wall_full) == m.wall_commit
}

# ---------------------------------------------------------------------------
# Points Conservation (100,000 total across seats + riichi pot)
# ---------------------------------------------------------------------------

table_points_sum : Model -> I64
table_points_sum = |m| List.fold(m.points, m.riichi_pot, |acc, p| acc + p)

points_conserved : Model -> Bool
points_conserved = |m| table_points_sum(m) == total_table_points

# ---------------------------------------------------------------------------
# Deterministic Shuffle & Round Deal (via id-rng)
# ---------------------------------------------------------------------------

shuffle_wall : U64 -> { rng : U64, wall : List(U64) }
shuffle_wall = |rng_in| {
    match Rng.balanced_deal_order(rng_in, canonical_deck) {
        Ok(res) => { rng: res.state, wall: res.cards }
        Err(_) => match Rng.legacy_deal_order(rng_in, canonical_deck) {
            Ok(res) => { rng: res.state, wall: res.cards }
            Err(_) => { rng: Rng.step(rng_in), wall: canonical_deck }
        }
    }
}

seat_name : U64 -> Str
seat_name = |i| match i {
    0 => "East"
    1 => "South"
    2 => "West"
    3 => "North"
    _ => "Seat"
}

seat_wind_tile : U64 -> U64
seat_wind_tile = |i| 27 + (i % 4)

get_seat : Model, U64 -> Seat
get_seat = |m, idx| {
    default_seat = {
        name: seat_name(idx),
        wind: seat_wind_tile(idx),
        hand: [],
        discards: [],
        melds: [],
        riichi: Bool.False,
        is_human: idx == 0,
    }
    List.get(m.seats, idx) ?? default_seat
}

set_seat : Model, U64, Seat -> Model
set_seat = |m, idx, s| {
    { ..m, seats: List.map_with_index(m.seats, |old, i| if i == idx { s } else { old }) }
}

deal_round : U64, U64, U64, List(I64), I64, U64, U64, GameMode, List(ShanghaiTile), List(UndoPair), U64, Str, List(Str) -> Model
deal_round = |seed, rng_in, round_num, points, pot, wins, rounds_done, mode, sh_tiles, sh_undo, sh_cleared, sh_hint, cmd_log| {
    shuf = shuffle_wall(rng_in)
    wall = shuf.wall
    salt = "rm-v1:${seed.to_str()}:${round_num.to_str()}:${shuf.rng.to_str()}"
    commit = commit_wall(salt, wall)
    dora_ind = List.get(wall, dead_wall_index) ?? 0
    s0 = { name: "East", wind: 27, hand: sort_u64(List.sublist(wall, { start: 0, len: 13 })), discards: [], melds: [], riichi: Bool.False, is_human: Bool.True }
    s1 = { name: "South", wind: 28, hand: sort_u64(List.sublist(wall, { start: 13, len: 13 })), discards: [], melds: [], riichi: Bool.False, is_human: Bool.False }
    s2 = { name: "West", wind: 29, hand: sort_u64(List.sublist(wall, { start: 26, len: 13 })), discards: [], melds: [], riichi: Bool.False, is_human: Bool.False }
    s3 = { name: "North", wind: 30, hand: sort_u64(List.sublist(wall, { start: 39, len: 13 })), discards: [], melds: [], riichi: Bool.False, is_human: Bool.False }
    short_hash = Str.join_with(List.keep_oks(List.take_first(Str.to_utf8(commit), 12), |b| Str.from_utf8([b])), "")
    phase_str = if mode == Shanghai and sh_cleared == shanghai_pair_count { "shanghai_won" } else { "in_progress" }
    { difficulty: "normal",
        seed,
        origin_seed: seed,
        rng: shuf.rng,
        mode,
        round: round_num,
        turn: 0,
        stage: NeedDraw,
        wall_full: wall,
        wall_salt: salt,
        wall_commit: commit,
        wall_revealed: Bool.False,
        draw_cursor: 52,
        dead_wall_start: dead_wall_index,
        dora_indicator: dora_ind,
        seats: [s0, s1, s2, s3],
        points,
        riichi_pot: pot,
        last_draw: no_tile,
        last_win: "",
        last_yaku: [],
        last_han: 0,
        last_fu: 0,
        wins,
        rounds_done,
        shanghai_tiles: sh_tiles,
        shanghai_undo: sh_undo,
        shanghai_cleared: sh_cleared,
        shanghai_hint: sh_hint,
        command_log: cmd_log,
        inspect: "",
        notice: "Round ${round_num.to_str()} dealt! Wall BLAKE3: ${short_hash}... Type 'draw' (or 'd').",
        phase: phase_str,
    }
}

init : U64 -> Model
init = |raw_seed| {
    seed = raw_seed % 1000000
    rng0 = Rng.initialize(seed)
    sh_tiles = build_shanghai_board(seed)
    deal_round(
        seed,
        rng0,
        1,
        [starting_seat_points, starting_seat_points, starting_seat_points, starting_seat_points],
        0,
        0,
        0,
        Riichi,
        sh_tiles,
        [],
        0,
        "",
        [],
    )
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Hand Analysis: 4-Meld + Pair & Chiitoitsu Win / Tenpai Checker
# ---------------------------------------------------------------------------

first_nonzero : List(U64), U64 -> U64
first_nonzero = |counts, idx| {
    if idx >= 34 {
        34
    } else if get_u64(counts, idx) > 0 {
        idx
    } else {
        first_nonzero(counts, idx + 1)
    }
}

extract_melds : List(U64), U64, U64, Bool -> Try(List(Meld), [NoMatch])
extract_melds = |counts, start, needed, seq_first| {
    i = first_nonzero(counts, start)
    if i >= 34 {
        if needed == 0 { Ok([]) } else { Err(NoMatch) }
    } else if needed == 0 {
        Err(NoMatch)
    } else {
        c0 = get_u64(counts, i)
        try_trip = |_| {
            if c0 >= 3 {
                next = set_u64(counts, i, c0 - 3)
                match extract_melds(next, i, needed - 1, seq_first) {
                    Ok(rest) => Ok(List.prepend(rest, Triplet(i)))
                    Err(_) => Err(NoMatch)
                }
            } else {
                Err(NoMatch)
            }
        }
        try_seq = |_| {
            if i < 27 and (i % 9) <= 6 {
                c1 = get_u64(counts, i + 1)
                c2 = get_u64(counts, i + 2)
                if c1 >= 1 and c2 >= 1 {
                    n0 = set_u64(counts, i, c0 - 1)
                    n1 = set_u64(n0, i + 1, c1 - 1)
                    n2 = set_u64(n1, i + 2, c2 - 1)
                    match extract_melds(n2, i, needed - 1, seq_first) {
                        Ok(rest) => Ok(List.prepend(rest, Sequence(i)))
                        Err(_) => Err(NoMatch)
                    }
                } else {
                    Err(NoMatch)
                }
            } else {
                Err(NoMatch)
            }
        }
        if seq_first {
            match try_seq({}) {
                Ok(m) => Ok(m)
                Err(_) => try_trip({})
            }
        } else {
            match try_trip({}) {
                Ok(m) => Ok(m)
                Err(_) => try_seq({})
            }
        }
    }
}

find_standard_decomp : List(U64), U64, Bool -> Try(Decomposition, [NoWin])
find_standard_decomp = |counts, open_count, seq_first| {
    if open_count > 4 {
        Err(NoWin)
    } else {
        needed = 4 - open_count
        List.fold(range_u64(34), Err(NoWin), |acc, p| {
            match acc {
                Ok(d) => Ok(d)
                Err(_) => {
                    cp = get_u64(counts, p)
                    if cp >= 2 {
                        rem = set_u64(counts, p, cp - 2)
                        match extract_melds(rem, 0, needed, seq_first) {
                            Ok(melds) => Ok({ pair: p, melds, is_chiitoi: Bool.False })
                            Err(_) => Err(NoWin)
                        }
                    } else {
                        Err(NoWin)
                    }
                }
            }
        })
    }
}

is_chiitoitsu_counts : List(U64), U64 -> Bool
is_chiitoitsu_counts = |counts, open_count| {
    if open_count != 0 {
        Bool.False
    } else {
        pairs = List.fold(counts, 0.U64, |acc, c| if c == 2 { acc + 1 } else { acc })
        total = List.fold(counts, 0.U64, |acc, c| acc + c)
        pairs == 7 and total == 14
    }
}

decompose_hand : List(U64), U64 -> List(Decomposition)
decompose_hand = |closed_tiles, open_count| {
    expected = (4 - open_count) * 3 + 2
    if List.len(closed_tiles) != expected {
        []
    } else {
        counts = tile_counts(closed_tiles)
        d1 = match find_standard_decomp(counts, open_count, Bool.True) {
            Ok(d) => [d]
            Err(_) => []
        }
        d2 = match find_standard_decomp(counts, open_count, Bool.False) {
            Ok(d) => if List.any(d1, |prev| prev == d) { [] } else { [d] }
            Err(_) => []
        }
        d3 = if is_chiitoitsu_counts(counts, open_count) {
            [{ pair: 0, melds: [], is_chiitoi: Bool.True }]
        } else {
            []
        }
        List.concat(List.concat(d1, d2), d3)
    }
}

is_winning_shape : List(U64), U64 -> Bool
is_winning_shape = |closed_tiles, open_count| {
    List.len(decompose_hand(closed_tiles, open_count)) > 0
}

tenpai_waits : List(U64), U64 -> List(U64)
tenpai_waits = |closed_tiles, open_count| {
    expected = (4 - open_count) * 3 + 1
    if List.len(closed_tiles) != expected {
        []
    } else {
        counts = tile_counts(closed_tiles)
        List.keep_if(range_u64(34), |t| {
            get_u64(counts, t) < 4 and is_winning_shape(List.append(closed_tiles, t), open_count)
        })
    }
}

is_tenpai : List(U64), U64 -> Bool
is_tenpai = |closed_tiles, open_count| List.len(tenpai_waits(closed_tiles, open_count)) > 0

# ---------------------------------------------------------------------------
# Yaku, Han, Fu & Score Transfer
# ---------------------------------------------------------------------------

open_meld_tiles : OpenMeld -> List(U64)
open_meld_tiles = |m| match m.kind {
    Pon => [m.tile, m.tile, m.tile]
    Chi => [m.tile, m.tile + 1, m.tile + 2]
}

all_hand_tiles : List(U64), List(OpenMeld) -> List(U64)
all_hand_tiles = |closed_tiles, open_melds| {
    List.fold(open_melds, closed_tiles, |acc, om| List.concat(acc, open_meld_tiles(om)))
}

is_yakuhai_tile : U64, U64 -> Bool
is_yakuhai_tile = |t, seat_wind| {
    t == 31 or t == 32 or t == 33 or t == 27 or t == seat_wind
}

yakuhai_han_for_tile : U64, U64 -> U64
yakuhai_han_for_tile = |t, seat_wind| {
    dragon_h = if t == 31 or t == 32 or t == 33 { 1.U64 } else { 0.U64 }
    round_h = if t == 27 { 1.U64 } else { 0.U64 }
    seat_h = if t == seat_wind { 1.U64 } else { 0.U64 }
    dragon_h + round_h + seat_h
}

is_ryanmen_wait : List(Meld), U64 -> Bool
is_ryanmen_wait = |melds, win_tile| {
    if win_tile >= 27 {
        Bool.False
    } else {
        List.any(melds, |m| match m {
            Sequence(low) => {
                r = low % 9
                (win_tile == low and r <= 5) or (win_tile == low + 2 and r >= 1)
            }
            Triplet(_) => Bool.False
        })
    }
}

count_identical_seq_pairs : List(Meld) -> U64
count_identical_seq_pairs = |melds| {
    seqs = List.keep_oks(melds, |m| match m {
        Sequence(low) => Ok(low)
        Triplet(_) => Err(Skip)
    })
    counts = tile_counts(seqs)
    List.fold(counts, 0.U64, |acc, c| acc + (c / 2))
}

evaluate_decomp : Decomposition, List(U64), List(OpenMeld), U64, Bool, Bool, Bool, U64 -> { yaku : List(Yaku), han : U64, fu : U64 }
evaluate_decomp = |decomp, closed_tiles, open_melds, win_tile, is_tsumo, is_riichi, is_closed, seat_wind| {
    full = all_hand_tiles(closed_tiles, open_melds)
    open_as_melds = List.map(open_melds, |om| match om.kind {
        Pon => Triplet(om.tile)
        Chi => Sequence(om.tile)
    })
    all_melds = List.concat(decomp.melds, open_as_melds)

    y0 = if is_riichi and is_closed { [{ name: "Riichi", han: 1 }] } else { [] }
    y1 = if is_tsumo and is_closed { List.append(y0, { name: "Menzen Tsumo", han: 1 }) } else { y0 }
    y2 = if List.all(full, is_simple) { List.append(y1, { name: "Tanyao", han: 1 }) } else { y1 }
    y3 = if decomp.is_chiitoi {
        List.append(y2, { name: "Chiitoitsu", han: 2 })
    } else {
        ya_pair = if is_closed and List.len(decomp.melds) == 4 and List.all(decomp.melds, |m| match m {
            Sequence(_) => Bool.True
            Triplet(_) => Bool.False
        }) and !is_yakuhai_tile(decomp.pair, seat_wind) and is_ryanmen_wait(decomp.melds, win_tile) {
            List.append(y2, { name: "Pinfu", han: 1 })
        } else {
            y2
        }
        all_trip = List.len(all_melds) == 4 and List.all(all_melds, |m| match m {
            Triplet(_) => Bool.True
            Sequence(_) => Bool.False
        })
        yb = if all_trip { List.append(ya_pair, { name: "Toitoi", han: 2 }) } else { ya_pair }
        yh = List.fold(all_melds, yb, |acc, m| match m {
            Triplet(t) => {
                h = yakuhai_han_for_tile(t, seat_wind)
                if h > 0 { List.append(acc, { name: "Yakuhai ${tile_code(t)}", han: h }) } else { acc }
            }
            Sequence(_) => acc
        })
        ii = if is_closed { count_identical_seq_pairs(decomp.melds) } else { 0 }
        if ii >= 1 { List.append(yh, { name: "Iipeiko", han: ii }) } else { yh }
    }

    suits = List.fold(full, [], |acc, t| {
        s = tile_suit(t)
        if s < 3 and !List.contains(acc, s) { List.append(acc, s) } else { acc }
    })
    has_honors = List.any(full, is_honor)
    y4 = if List.len(suits) == 1 {
        if has_honors {
            List.append(y3, { name: "Honitsu", han: if is_closed { 3 } else { 2 } })
        } else {
            List.append(y3, { name: "Chinitsu", han: if is_closed { 6 } else { 5 } })
        }
    } else {
        y3
    }

    base_han = List.fold(y4, 0.U64, |acc, y| acc + y.han)
    is_pinfu = List.any(y4, |y| y.name == "Pinfu")
    fu = if decomp.is_chiitoi {
        25
    } else if is_pinfu and is_tsumo {
        20
    } else if is_pinfu {
        30
    } else {
        pair_fu = if is_yakuhai_tile(decomp.pair, seat_wind) { 2.U64 } else { 0.U64 }
        closed_trip_fu = List.fold(decomp.melds, 0.U64, |acc, m| match m {
            Triplet(t) => acc + (if is_terminal(t) or is_honor(t) { 8 } else { 4 })
            Sequence(_) => acc
        })
        open_trip_fu = List.fold(open_melds, 0.U64, |acc, om| match om.kind {
            Pon => acc + (if is_terminal(om.tile) or is_honor(om.tile) { 4 } else { 2 })
            Chi => acc
        })
        win_fu = if is_closed and !is_tsumo { 10.U64 } else if is_tsumo { 2.U64 } else { 0.U64 }
        raw_fu = 20 + pair_fu + closed_trip_fu + open_trip_fu + win_fu
        ((raw_fu + 9) / 10) * 10
    }
    { yaku: y4, han: base_han, fu }
}

score_hand : List(U64), List(OpenMeld), U64, Bool, Bool, U64, U64 -> Try({ yaku : List(Yaku), han : U64, fu : U64 }, [NoWin, NoYaku])
score_hand = |closed_tiles, open_melds, win_tile, is_tsumo, is_riichi, seat_wind, dora_indicator| {
    decomps = decompose_hand(closed_tiles, List.len(open_melds))
    if List.len(decomps) == 0 {
        Err(NoWin)
    } else {
        is_closed = List.len(open_melds) == 0
        best = List.fold(decomps, { yaku: [], han: 0.U64, fu: 0.U64 }, |acc, d| {
            ev = evaluate_decomp(d, closed_tiles, open_melds, win_tile, is_tsumo, is_riichi, is_closed, seat_wind)
            if ev.han > acc.han or (ev.han == acc.han and ev.fu > acc.fu) { ev } else { acc }
        })
        if best.han == 0 {
            Err(NoYaku)
        } else {
            dora_tile = dora_from_indicator(dora_indicator)
            full = all_hand_tiles(closed_tiles, open_melds)
            dora_cnt = List.fold(full, 0.U64, |acc, t| if t == dora_tile { acc + 1 } else { acc })
            if dora_cnt > 0 {
                Ok({
                    yaku: List.append(best.yaku, { name: "Dora", han: dora_cnt }),
                    han: best.han + dora_cnt,
                    fu: best.fu,
                })
            } else {
                Ok(best)
            }
        }
    }
}

pow2_u64 : U64 -> U64
pow2_u64 = |exp| {
    if exp == 0 { 1 } else { 2 * pow2_u64(exp - 1) }
}

round_up_100 : I64 -> I64
round_up_100 = |v| {
    if v <= 0 { 0 } else { ((v + 99) / 100) * 100 }
}

base_points_for : U64, U64 -> I64
base_points_for = |han, fu| {
    if han >= 13 {
        8000
    } else if han >= 11 {
        6000
    } else if han >= 8 {
        4000
    } else if han >= 6 {
        3000
    } else if han == 5 or (han == 4 and fu >= 40) or (han == 3 and fu >= 70) {
        2000
    } else {
        raw = U64.to_i64_wrap(fu) * U64.to_i64_wrap(pow2_u64(2 + han))
        if raw > 2000 { 2000 } else { raw }
    }
}

apply_win_transfer : Model, U64, U64, Bool, U64, U64, List(Yaku), U64 -> Model
apply_win_transfer = |m, winner, loser, is_tsumo, han, fu, yaku, win_tile| {
    base = base_points_for(han, fu)
    pot = m.riichi_pot
    new_points = if is_tsumo {
        if winner == 0 {
            each = round_up_100(base * 2)
            List.map_with_index(m.points, |p, i| {
                if i == 0 { p + each * 3 + pot } else { p - each }
            })
        } else {
            dealer_pay = round_up_100(base * 2)
            other_pay = round_up_100(base)
            List.map_with_index(m.points, |p, i| {
                if i == winner { p + dealer_pay + other_pay * 2 + pot }
                else if i == 0 { p - dealer_pay }
                else { p - other_pay }
            })
        }
    } else {
        pay = if winner == 0 { round_up_100(base * 6) } else { round_up_100(base * 4) }
        List.map_with_index(m.points, |p, i| {
            if i == winner { p + pay + pot }
            else if i == loser { p - pay }
            else { p }
        })
    }
    kind_str = if is_tsumo { "TSUMO" } else { "RON" }
    yaku_names = List.map(yaku, |y| "${y.name}(${y.han.to_str()})")
    pay_total = if is_tsumo {
        if winner == 0 { round_up_100(base * 2) * 3 } else { round_up_100(base * 2) + round_up_100(base) * 2 }
    } else {
        if winner == 0 { round_up_100(base * 6) } else { round_up_100(base * 4) }
    }
    summary = "${seat_name(winner)} ${kind_str} ${tile_code(win_tile)}! ${han.to_str()} han ${fu.to_str()} fu -> +${(pay_total + pot).to_str()} pts [${Str.join_with(yaku_names, ", ")}]"
    {
        ..m,
        points: new_points,
        riichi_pot: 0,
        wall_revealed: Bool.True,
        stage: RoundOver,
        last_win: summary,
        last_yaku: yaku_names,
        last_han: han,
        last_fu: fu,
        wins: if winner == 0 { m.wins + 1 } else { m.wins },
        rounds_done: m.rounds_done + 1,
        phase: if winner == 0 { "won" } else { "round_over" },
        notice: "${summary} | Type 'verify' or 'next'.",
    }
}

resolve_exhaustive_draw : Model -> Model
resolve_exhaustive_draw = |m| {
    tenpai_flags = List.map(m.seats, |s| is_tenpai(s.hand, List.len(s.melds)))
    tenpai_cnt = List.fold(tenpai_flags, 0.U64, |acc, f| if f { acc + 1 } else { acc })
    deltas = match tenpai_cnt {
        1 => (3000.I64, -1000.I64)
        2 => (1500.I64, -1500.I64)
        3 => (1000.I64, -3000.I64)
        _ => (0.I64, 0.I64)
    }
    new_points = List.map_with_index(m.points, |p, i| {
        is_t = List.get(tenpai_flags, i) ?? Bool.False
        if is_t { p + deltas.0 } else { p + deltas.1 }
    })
    summary = "Exhaustive draw (Ryukyoku): ${tenpai_cnt.to_str()} seat(s) tenpai."
    {
        ..m,
        points: new_points,
        wall_revealed: Bool.True,
        stage: RoundOver,
        last_win: summary,
        last_yaku: ["Ryukyoku"],
        last_han: 0,
        last_fu: 0,
        rounds_done: m.rounds_done + 1,
        phase: "draw",
        notice: "${summary} Type 'verify' to audit BLAKE3 wall or 'next'.",
    }
}

# ---------------------------------------------------------------------------
# Claims & Deterministic AI Opponents
# ---------------------------------------------------------------------------

chi_options : List(U64), U64 -> List(U64)
chi_options = |hand, tile| {
    if tile >= 27 {
        []
    } else {
        suit_base = (tile / 9) * 9
        r = tile % 9
        counts = tile_counts(hand)
        candidates = [
            if r >= 2 { [suit_base + r - 2] } else { [] },
            if r >= 1 and r <= 7 { [suit_base + r - 1] } else { [] },
            if r <= 6 { [suit_base + r] } else { [] },
        ]
        List.keep_if(List.join(candidates), |low| {
            needed = List.keep_if([low, low + 1, low + 2], |x| x != tile)
            List.all(needed, |x| get_u64(counts, x) >= 1)
        })
    }
}

can_pon_tile : List(U64), U64 -> Bool
can_pon_tile = |hand, tile| {
    get_u64(tile_counts(hand), tile) >= 2
}

can_ron_seat : Model, U64, U64 -> Bool
can_ron_seat = |m, seat_idx, tile| {
    s = get_seat(m, seat_idx)
    closed = List.append(s.hand, tile)
    match score_hand(closed, s.melds, tile, Bool.False, s.riichi, s.wind, m.dora_indicator) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

can_tsumo_seat : Model, U64, U64 -> Bool
can_tsumo_seat = |m, seat_idx, draw_tile| {
    s = get_seat(m, seat_idx)
    match score_hand(s.hand, s.melds, draw_tile, Bool.True, s.riichi, s.wind, m.dora_indicator) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

ai_discard_priority : List(U64), U64 -> U64
ai_discard_priority = |counts, tile| {
    c = get_u64(counts, tile)
    if is_honor(tile) {
        if c == 1 { 100 }
        else if c == 2 { 40 }
        else { 5 }
    } else {
        r = tile % 9
        has_prev = r > 0 and get_u64(counts, tile - 1) > 0
        has_next = r < 8 and get_u64(counts, tile + 1) > 0
        has_skip = (r > 1 and get_u64(counts, tile - 2) > 0) or (r < 7 and get_u64(counts, tile + 2) > 0)
        adj = (if has_prev { 1.U64 } else { 0.U64 }) + (if has_next { 1.U64 } else { 0.U64 })
        term_bonus = if r == 0 or r == 8 { 15.U64 } else { 0.U64 }
        if c == 1 and adj == 0 and !has_skip { 85 + term_bonus }
        else if c == 1 and adj == 0 { 65 + term_bonus }
        else if c == 1 and adj == 1 { 45 + term_bonus }
        else if c == 2 { 25 }
        else { 10 }
    }
}

choose_ai_discard : List(U64) -> U64
choose_ai_discard = |hand| {
    counts = tile_counts(hand)
    best = List.fold_with_index(hand, { idx: 0.U64, score: 0.U64 }, |acc, t, i| {
        sc = ai_discard_priority(counts, t)
        if i == 0 or sc > acc.score {
            { idx: i, score: sc }
        } else {
            acc
        }
    })
    best.idx
}

draw_from_wall : Model -> Try({ model : Model, tile : U64 }, [WallEmpty])
draw_from_wall = |m| {
    if m.draw_cursor >= m.dead_wall_start {
        Err(WallEmpty)
    } else {
        tile = List.get(m.wall_full, m.draw_cursor) ?? 0
        Ok({
            model: { ..m, draw_cursor: m.draw_cursor + 1, last_draw: tile },
            tile,
        })
    }
}

advance_ai_turns : Model, U64 -> Model
advance_ai_turns = |m, start_seat| {
    if start_seat == 0 or m.stage == RoundOver {
        if m.stage == RoundOver {
            m
        } else {
            { ..m, turn: 0, stage: NeedDraw }
        }
    } else {
        match draw_from_wall(m) {
            Err(_) => resolve_exhaustive_draw(m)
            Ok(dr) => {
                m1 = dr.model
                seat = get_seat(m1, start_seat)
                hand_drawn = sort_u64(List.append(seat.hand, dr.tile))
                seat_drawn = { ..seat, hand: hand_drawn }
                m2 = set_seat(m1, start_seat, seat_drawn)
                if can_tsumo_seat(m2, start_seat, dr.tile) {
                    match score_hand(hand_drawn, seat.melds, dr.tile, Bool.True, seat.riichi, seat.wind, m2.dora_indicator) {
                        Ok(sc) => apply_win_transfer(m2, start_seat, start_seat, Bool.True, sc.han, sc.fu, sc.yaku, dr.tile)
                        Err(_) => resolve_ai_discard(m2, start_seat, seat_drawn)
                    }
                } else {
                    resolve_ai_discard(m2, start_seat, seat_drawn)
                }
            }
        }
    }
}

resolve_ai_discard : Model, U64, Seat -> Model
resolve_ai_discard = |m, seat_idx, seat| {
    # A riichi seat must tsumogiri (discard the tile it just drew);
    # m.last_draw holds that tile. Other seats use the public heuristic.
    d_idx = if seat.riichi {
        match resolve_discard_arg(seat.hand, tile_code_lower(m.last_draw)) {
            Ok(i) => i
            Err(_) => choose_ai_discard(seat.hand)
        }
    } else {
        choose_ai_discard(seat.hand)
    }
    d_tile = List.get(seat.hand, d_idx) ?? 0
    new_hand = remove_at_u64(seat.hand, d_idx)
    # AI declares riichi when its discard leaves it tenpai (closed hand,
    # 1000+ pts): the danger line / genbutsu advice is then reachable.
    declares = !seat.riichi and List.len(seat.melds) == 0 and
        get_i64(m.points, seat_idx) >= riichi_stick_cost and is_tenpai(new_hand, 0)
    updated_seat = { ..seat, hand: new_hand, discards: List.append(seat.discards, d_tile), riichi: seat.riichi or declares }
    m_seated = set_seat(m, seat_idx, updated_seat)
    m1 = if declares {
        {
            ..m_seated,
            points: set_i64(m_seated.points, seat_idx, get_i64(m_seated.points, seat_idx) - riichi_stick_cost),
            riichi_pot: m_seated.riichi_pot + riichi_stick_cost,
        }
    } else {
        m_seated
    }
    riichi_note = if declares { " ${seat_name(seat_idx)} RIICHI!" } else { "" }
    next_seat = (seat_idx + 1) % 4
    east = get_seat(m1, 0)
    h_ron = can_ron_seat(m1, 0, d_tile)
    h_pon = !east.riichi and can_pon_tile(east.hand, d_tile)
    h_chi = !east.riichi and seat_idx == 3 and List.len(chi_options(east.hand, d_tile)) > 0
    if h_ron or h_pon or h_chi {
        opts = List.join([
            if h_ron { ["ron"] } else { [] },
            if h_pon { ["pon"] } else { [] },
            if h_chi { ["chi"] } else { [] },
            ["pass"],
        ])
        {
            ..m1,
            turn: 0,
            stage: ClaimOffer({
                tile: d_tile,
                from_seat: seat_idx,
                can_ron: h_ron,
                can_pon: h_pon,
                can_chi: h_chi,
                next_seat,
            }),
            notice: "${seat_name(seat_idx)} discarded ${tile_code(d_tile)}!${riichi_note} You can: ${Str.join_with(opts, " | ")}.",
        }
    } else if next_seat == 0 {
        {
            ..m1,
            turn: 0,
            stage: NeedDraw,
            notice: "AI discarded ${tile_code(d_tile)} (${seat_name(seat_idx)}).${riichi_note} Your turn: 'draw'.",
        }
    } else {
        advance_ai_turns(m1, next_seat)
    }
}

# ---------------------------------------------------------------------------
# Shanghai Solitaire Mode (3-layer turtle, 36 tiles = 18 solvable pairs)
# ---------------------------------------------------------------------------

shanghai_slots : List({ x : U64, y : U64, z : U64 })
shanghai_slots = {
    l0 = List.join(List.map(range_u64(4), |y| List.map(range_u64(6), |x| { x, y, z: 0 })))
    l1 = List.join(List.map([1.U64, 2.U64], |y| List.map([1.U64, 2.U64, 3.U64, 4.U64], |x| { x, y, z: 1 })))
    l2 = List.join(List.map([1.U64, 2.U64], |y| List.map([2.U64, 3.U64], |x| { x, y, z: 2 })))
    List.concat(List.concat(l0, l1), l2)
}

shanghai_is_free : List(ShanghaiTile), ShanghaiTile -> Bool
shanghai_is_free = |tiles, t| {
    if t.removed {
        Bool.False
    } else {
        covered = List.any(tiles, |u| !u.removed and u.z > t.z and u.x == t.x and u.y == t.y)
        left_blocked = List.any(tiles, |u| !u.removed and u.z == t.z and u.y == t.y and u.x + 1 == t.x)
        right_blocked = List.any(tiles, |u| !u.removed and u.z == t.z and u.y == t.y and u.x == t.x + 1)
        !covered and (!left_blocked or !right_blocked)
    }
}

build_shanghai_board : U64 -> List(ShanghaiTile)
build_shanghai_board = |seed| {
    base = List.map_with_index(shanghai_slots, |s, i| {
        { id: i, kind: 0, x: s.x, y: s.y, z: s.z, removed: Bool.False }
    })
    rng0 = Rng.initialize(U64.bitwise_xor(seed, 23063))
    kind_pool = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 27, 28, 31, 33]
    kinds = match Rng.balanced_deal_order(rng0, kind_pool) {
        Ok(res) => res.cards
        Err(_) => kind_pool
    }
    peeled = List.fold(kinds, { tiles: base, rng: rng0 }, |acc, kind_val| {
        free_ids = List.map(List.keep_if(acc.tiles, |t| shanghai_is_free(acc.tiles, t)), |t| t.id)
        cnt = List.len(free_ids)
        if cnt < 2 {
            acc
        } else {
            d1 = match Rng.draw_index(acc.rng, cnt) {
                Ok(r) => r
                Err(_) => { state: Rng.step(acc.rng), index: 0 }
            }
            id_a = List.get(free_ids, d1.index) ?? 0
            rem_ids = remove_at_u64(free_ids, d1.index)
            d2 = match Rng.draw_index(d1.state, List.len(rem_ids)) {
                Ok(r) => r
                Err(_) => { state: Rng.step(d1.state), index: 0 }
            }
            id_b = List.get(rem_ids, d2.index) ?? 0
            updated = List.map(acc.tiles, |t| {
                if t.id == id_a or t.id == id_b {
                    { ..t, kind: kind_val, removed: Bool.True }
                } else {
                    t
                }
            })
            { tiles: updated, rng: d2.state }
        }
    })
    List.map(peeled.tiles, |t| { ..t, removed: Bool.False })
}

shanghai_find_hint : List(ShanghaiTile) -> Try(UndoPair, [NoHint])
shanghai_find_hint = |tiles| {
    free = List.keep_if(tiles, |t| shanghai_is_free(tiles, t))
    List.fold(free, Err(NoHint), |acc, a| {
        match acc {
            Ok(p) => Ok(p)
            Err(_) => {
                match List.find_first(free, |b| b.id > a.id and b.kind == a.kind) {
                    Ok(b) => Ok({ a: a.id, b: b.id })
                    Err(_) => Err(NoHint)
                }
            }
        }
    })
}

shanghai_remaining : Model -> U64
shanghai_remaining = |m| List.fold(m.shanghai_tiles, 0.U64, |acc, t| if !t.removed { acc + 1 } else { acc })

shanghai_tile_by_id : List(ShanghaiTile), U64 -> Try(ShanghaiTile, [NotFound])
shanghai_tile_by_id = |tiles, target_id| {
    match List.find_first(tiles, |t| t.id == target_id) {
        Ok(t) => Ok(t)
        Err(_) => Err(NotFound)
    }
}

# ---------------------------------------------------------------------------
# Command Dispatch
# ---------------------------------------------------------------------------

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| b != 58 and b != 59 and b != 10 and b != 13)
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

record_cmd : Model, Str -> Model
record_cmd = |m, raw_cmd| {
    clean = sanitize_cmd(raw_cmd)
    if clean == "" or List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, clean) }
    }
}

verb_of_cmd : Str -> Str
verb_of_cmd = |cmd| List.get(split_words(cmd), 0) ?? ""

count_cmd_total : Model, List(Str) -> U64
count_cmd_total = |m, verbs| {
    List.fold(m.command_log, 0.U64, |acc, cmd| {
        if List.contains(verbs, verb_of_cmd(cmd)) { acc + 1 } else { acc }
    })
}

count_cmd_since_boundary : Model, List(Str) -> U64
count_cmd_since_boundary = |m, verbs| {
    List.fold(m.command_log, 0.U64, |acc, cmd| {
        v = verb_of_cmd(cmd)
        if List.contains(["next", "rematch", "round", "reset", "new", "seed"], v) {
            0
        } else if List.contains(verbs, v) {
            acc + 1
        } else {
            acc
        }
    })
}

hints_used_total : Model -> U64
hints_used_total = |m| count_cmd_total(m, ["hint"])

cpu_used_total : Model -> U64
cpu_used_total = |m| count_cmd_total(m, ["cpu", "auto"])

split_words : Str -> List(Str)
split_words = |s| List.keep_if(Str.split_on(Str.trim(s), " "), |w| w != "")

resolve_discard_arg : List(U64), Str -> Try(U64, [Invalid])
resolve_discard_arg = |hand, arg| {
    match RocText.canonical_u64(arg) {
        Ok(idx1) => if idx1 >= 1 and idx1 <= List.len(hand) { Ok(idx1 - 1) } else { Err(Invalid) }
        Err(_) => match parse_tile_code(arg) {
            Ok(code) => {
                found = List.fold_with_index(hand, no_tile, |acc, t, i| {
                    if acc == no_tile and t == code { i } else { acc }
                })
                if found != no_tile { Ok(found) } else { Err(Invalid) }
            }
            Err(_) => Err(Invalid)
        }
    }
}

handle_riichi_draw : Model -> Model
handle_riichi_draw = |m| {
    if m.stage != NeedDraw {
        { ..m, notice: "! Cannot draw right now (finish discard/claim or start 'next' round)." }
    } else {
        match draw_from_wall(m) {
            Err(_) => resolve_exhaustive_draw(m)
            Ok(dr) => {
                east = get_seat(dr.model, 0)
                new_hand = sort_u64(List.append(east.hand, dr.tile))
                m1 = set_seat(dr.model, 0, { ..east, hand: new_hand })
                tsumo_note = if can_tsumo_seat(m1, 0, dr.tile) { " TSUMO available!" } else { "" }
                waits = tenpai_waits(remove_one_u64(new_hand, dr.tile), List.len(east.melds))
                riichi_note = if !east.riichi and List.len(east.melds) == 0 and List.len(waits) > 0 and get_i64(m1.points, 0) >= riichi_stick_cost {
                    " You may call 'riichi'."
                } else {
                    ""
                }
                {
                    ..m1,
                    stage: NeedDiscard,
                    inspect: "",
                    notice: "Drew ${tile_code(dr.tile)}.${tsumo_note}${riichi_note} Discard with 'discard <n>' or 'discard <code>'.",
                }
            }
        }
    }
}

handle_riichi_discard : Model, Str -> Model
handle_riichi_discard = |m, arg| {
    if m.stage != NeedDiscard {
        { ..m, notice: "! Not in discard step. Use 'draw', 'pon'/'chi'/'ron'/'pass', or 'next'." }
    } else {
        east = get_seat(m, 0)
        resolved = if arg == "" and east.riichi {
            resolve_discard_arg(east.hand, tile_code_lower(m.last_draw))
        } else {
            resolve_discard_arg(east.hand, arg)
        }
        match resolved {
            Err(_) => { ..m, notice: "! Usage: discard <1..${List.len(east.hand).to_str()}> or tile code (e.g. '1m', 'ew')." }
            Ok(idx) => {
                t = List.get(east.hand, idx) ?? 0
                if east.riichi and t != m.last_draw {
                    { ..m, notice: "! In Riichi you must discard the drawn tile (${tile_code(m.last_draw)})." }
                } else {
                    new_hand = remove_at_u64(east.hand, idx)
                    m1 = set_seat(m, 0, { ..east, hand: new_hand, discards: List.append(east.discards, t) })
                    m2 = { ..m1, inspect: "" }
                    ron_seat = List.fold([1.U64, 2.U64, 3.U64], 0.U64, |acc, i| {
                        ai = get_seat(m2, i)
                        if acc == 0 and (ai.riichi or m2.round >= 3) and
                            !List.contains(ai.discards, t) and can_ron_seat(m2, i, t) {
                            i
                        } else {
                            acc
                        }
                    })
                    if ron_seat == 0 {
                        advance_ai_turns(m2, 1)
                    } else {
                        ai = get_seat(m2, ron_seat)
                        match score_hand(List.append(ai.hand, t), ai.melds, t, Bool.False, ai.riichi, ai.wind, m2.dora_indicator) {
                            Ok(sc) => apply_win_transfer(m2, ron_seat, 0, Bool.False, sc.han, sc.fu, sc.yaku, t)
                            Err(_) => advance_ai_turns(m2, 1)
                        }
                    }
                }
            }
        }
    }
}

handle_declare_riichi : Model -> Model
handle_declare_riichi = |m| {
    east = get_seat(m, 0)
    if m.stage != NeedDiscard {
        { ..m, notice: "! Declare 'riichi' on your discard turn (after drawing)." }
    } else if east.riichi {
        { ..m, notice: "! Already in Riichi." }
    } else if List.len(east.melds) > 0 {
        { ..m, notice: "! Cannot declare Riichi with an open hand." }
    } else if get_i64(m.points, 0) < riichi_stick_cost {
        { ..m, notice: "! Need at least 1000 points to declare Riichi." }
    } else {
        # Check if discarding any tile yields tenpai
        tenpai_idx = List.fold_with_index(east.hand, no_tile, |acc, _, i| {
            if acc != no_tile {
                acc
            } else {
                rem = remove_at_u64(east.hand, i)
                if is_tenpai(rem, 0) { i } else { acc }
            }
        })
        if tenpai_idx == no_tile {
            { ..m, notice: "! Not in tenpai yet; cannot declare Riichi." }
        } else {
            m1 = set_seat(m, 0, { ..east, riichi: Bool.True })
            new_pts = set_i64(m1.points, 0, get_i64(m1.points, 0) - riichi_stick_cost)
            t = List.get(east.hand, tenpai_idx) ?? 0
            {
                ..m1,
                points: new_pts,
                riichi_pot: m1.riichi_pot + riichi_stick_cost,
                notice: "RIICHI declared (-1000 pts to pot)! Suggested discard: ${tile_code(t)} (#${(tenpai_idx + 1).to_str()}).",
            }
        }
    }
}

handle_pon : Model -> Model
handle_pon = |m| {
    match m.stage {
        ClaimOffer(info) => {
            if !info.can_pon {
                { ..m, notice: "! Pon is not legal on ${tile_code(info.tile)}." }
            } else {
                east = get_seat(m, 0)
                h1 = remove_one_u64(east.hand, info.tile)
                h2 = remove_one_u64(h1, info.tile)
                meld = { kind: Pon, tile: info.tile, from_seat: info.from_seat }
                m1 = set_seat(m, 0, { ..east, hand: h2, melds: List.append(east.melds, meld) })
                {
                    ..m1,
                    turn: 0,
                    stage: NeedDiscard,
                    last_draw: no_tile,
                    notice: "PON ${tile_code(info.tile)} from ${seat_name(info.from_seat)}! Discard a tile.",
                }
            }
        }
        _ => { ..m, notice: "! No discard currently offered for Pon." }
    }
}

handle_chi : Model, Str -> Model
handle_chi = |m, arg| {
    match m.stage {
        ClaimOffer(info) => {
            if !info.can_chi {
                { ..m, notice: "! Chi is only legal from North's discard with two sequence partners." }
            } else {
                east = get_seat(m, 0)
                opts = chi_options(east.hand, info.tile)
                chosen = if arg == "" {
                    Ok(List.get(opts, 0) ?? 0)
                } else {
                    match parse_tile_code(arg) {
                        Ok(c) => if List.contains(opts, c) { Ok(c) } else { Err(Invalid) }
                        Err(_) => Err(Invalid)
                    }
                }
                match chosen {
                    Err(_) => { ..m, notice: "! Chi low tile must be one of: ${Str.join_with(List.map(opts, tile_code), " ")}." }
                    Ok(chosen_low) => {
                        partners = List.keep_if([chosen_low, chosen_low + 1, chosen_low + 2], |x| x != info.tile)
                        new_hand = List.fold(partners, east.hand, |h, pp| remove_one_u64(h, pp))
                        meld = { kind: Chi, tile: chosen_low, from_seat: info.from_seat }
                        m1 = set_seat(m, 0, { ..east, hand: new_hand, melds: List.append(east.melds, meld) })
                        seq_str = "${tile_code(chosen_low)}-${tile_code(chosen_low + 1)}-${tile_code(chosen_low + 2)}"
                        {
                            ..m1,
                            turn: 0,
                            stage: NeedDiscard,
                            last_draw: no_tile,
                            notice: "CHI ${seq_str} from North! Discard a tile.",
                        }
                    }
                }
            }
        }
        _ => { ..m, notice: "! No discard currently offered for Chi." }
    }
}

handle_tsumo : Model -> Model
handle_tsumo = |m| {
    if m.stage != NeedDiscard {
        { ..m, notice: "! Tsumo can only be declared on your discard turn after drawing." }
    } else {
        east = get_seat(m, 0)
        win_tile = if m.last_draw != no_tile { m.last_draw } else { List.last(east.hand) ?? 0 }
        match score_hand(east.hand, east.melds, win_tile, Bool.True, east.riichi, east.wind, m.dora_indicator) {
            Ok(sc) => apply_win_transfer(m, 0, 0, Bool.True, sc.han, sc.fu, sc.yaku, win_tile)
            Err(NoYaku) => { ..m, notice: "! Winning shape but no yaku (dora alone does not count)." }
            Err(NoWin) => { ..m, notice: "! Hand is not a winning 4-meld+pair (or chiitoitsu) hand yet." }
        }
    }
}

handle_ron : Model -> Model
handle_ron = |m| {
    match m.stage {
        ClaimOffer(info) => {
            if !info.can_ron {
                { ..m, notice: "! Ron is not legal on ${tile_code(info.tile)}." }
            } else {
                east = get_seat(m, 0)
                closed = List.append(east.hand, info.tile)
                match score_hand(closed, east.melds, info.tile, Bool.False, east.riichi, east.wind, m.dora_indicator) {
                    Ok(sc) => apply_win_transfer(m, 0, info.from_seat, Bool.False, sc.han, sc.fu, sc.yaku, info.tile)
                    Err(_) => { ..m, notice: "! Ron rejected: no valid yaku." }
                }
            }
        }
        _ => { ..m, notice: "! No discard currently offered for Ron." }
    }
}

handle_pass : Model -> Model
handle_pass = |m| {
    match m.stage {
        ClaimOffer(info) => advance_ai_turns({ ..m, notice: "Passed claim on ${tile_code(info.tile)}." }, info.next_seat)
        _ => { ..m, notice: "! Nothing to pass right now." }
    }
}

# ---------------------------------------------------------------------------
# Hint & CPU Autoplay for East (public information only)
#
# Everything below reads ONLY East's own hand plus public table state:
# all discard rivers, all open melds, riichi flags, points, and the dora
# indicator. It never reads the other seats' closed hands or the wall,
# so hints and CPU moves cannot leak hidden information (see expects).
# ---------------------------------------------------------------------------

## Tiles any player at the table can account for: East's hand, every
## discard river, every open meld, and the dora indicator.
public_seen_counts : Model -> List(U64)
public_seen_counts = |m| {
    east = get_seat(m, 0)
    discards = List.join(List.map(m.seats, |s| s.discards))
    meld_tiles = List.join(List.map(m.seats, |s| List.join(List.map(s.melds, open_meld_tiles))))
    tile_counts(List.join([east.hand, discards, meld_tiles, [m.dora_indicator]]))
}

## Opponents who have declared riichi (public), as seat indices.
riichi_opponents : Model -> List(U64)
riichi_opponents = |m| {
    List.keep_if([1.U64, 2.U64, 3.U64], |i| get_seat(m, i).riichi)
}

## A discard is dangerous if some riichi opponent has not discarded it
## themselves (not genbutsu against them). Public discards only.
discard_is_danger : Model, U64 -> Bool
discard_is_danger = |m, tile| {
    List.any(riichi_opponents(m), |i| !List.contains(get_seat(m, i).discards, tile))
}

## East tiles that are genbutsu (safe) against every riichi opponent.
safe_tiles_in_hand : Model -> List(U64)
safe_tiles_in_hand = |m| {
    east = get_seat(m, 0)
    List.keep_if(east.hand, |t| !discard_is_danger(m, t))
}

## Rough hand-shape score for a closed hand after a discard: melds and
## pairs first, then two-tile shapes, keeping dora / yakuhai honors.
## This is a tiebreak heuristic only; exact tenpai/ukeire outrank it.
hand_shape_score : List(U64), U64, U64 -> U64
hand_shape_score = |tiles, seat_wind, dora_tile| {
    counts = tile_counts(tiles)
    List.fold(range_u64(34), 0.U64, |acc, t| {
        c = get_u64(counts, t)
        base = if c >= 3 { 30.U64 } else if c == 2 { 18.U64 } else { 0.U64 }
        adj = if t < 27 and (t % 9) < 8 and c > 0 and get_u64(counts, t + 1) > 0 { 12.U64 } else { 0.U64 }
        kan = if t < 27 and (t % 9) < 7 and c > 0 and get_u64(counts, t + 1) == 0 and get_u64(counts, t + 2) > 0 { 6.U64 } else { 0.U64 }
        dora_bonus = if t == dora_tile { c * 4 } else { 0.U64 }
        yakuhai = if is_yakuhai_tile(t, seat_wind) and c >= 2 { 8.U64 } else { 0.U64 }
        acc + base + adj + kan + dora_bonus + yakuhai
    })
}

## Best discard for East right now. Ranking: exact tenpai after the
## discard, then ukeire (unseen copies of the waits, from public
## counts), then hand shape and tile isolation; discards that are
## dangerous against a riichi opponent are heavily penalized unless
## they are the tenpai-making discard.
choose_hint_discard : Model -> { idx : U64, tile : U64, tenpai : Bool, waits : List(U64), ukeire : U64, danger : Bool, score : I64 }
choose_hint_discard = |m| {
    east = get_seat(m, 0)
    seen = public_seen_counts(m)
    dora_tile = dora_from_indicator(m.dora_indicator)
    hand_counts = tile_counts(east.hand)
    List.fold_with_index(east.hand, { idx: 0.U64, tile: List.get(east.hand, 0) ?? 0, tenpai: Bool.False, waits: [], ukeire: 0.U64, danger: Bool.False, score: -1000000.I64 }, |acc, t, i| {
        rest = remove_at_u64(east.hand, i)
        waits = tenpai_waits(rest, List.len(east.melds))
        tenpai = List.len(waits) > 0
        ukeire = List.fold(waits, 0.U64, |u, w| {
            s = get_u64(seen, w)
            if s < 4 { u + (4 - s) } else { u }
        })
        danger = discard_is_danger(m, t)
        shape = hand_shape_score(rest, east.wind, dora_tile)
        iso = ai_discard_priority(hand_counts, t)
        score = (if tenpai { 100000.I64 } else { 0.I64 }) +
            U64.to_i64_wrap(ukeire) * 1000 +
            U64.to_i64_wrap(shape) * 2 +
            U64.to_i64_wrap(iso) -
            (if danger and tenpai { 200.I64 } else if danger { 5000.I64 } else { 0.I64 })
        if score > acc.score {
            { idx: i, tile: t, tenpai, waits, ukeire, danger, score }
        } else {
            acc
        }
    })
}

handle_riichi_hint : Model -> Model
handle_riichi_hint = |m| {
    east = get_seat(m, 0)
    notice = match m.stage {
        NeedDraw => {
            waits = tenpai_waits(east.hand, List.len(east.melds))
            if List.len(waits) > 0 {
                "Hint: draw. Tenpai waits: ${Str.join_with(List.map(waits, tile_code), " ")}."
            } else {
                "Hint: draw, then 'hint' again for a discard."
            }
        }
        NeedDiscard => {
            if m.last_draw != no_tile and can_tsumo_seat(m, 0, m.last_draw) {
                "Hint: tsumo now - winning hand!"
            } else if east.riichi {
                "Hint: in riichi, discard the drawn ${tile_code(m.last_draw)}."
            } else {
                h = choose_hint_discard(m)
                danger_note = if h.danger { " DANGER vs riichi!" } else { "" }
                if h.tenpai {
                    "Hint: discard ${tile_code(h.tile)} (#${(h.idx + 1).to_str()}) -> TENPAI waits ${Str.join_with(List.map(h.waits, tile_code), " ")} (ukeire ${h.ukeire.to_str()}).${danger_note}"
                } else {
                    "Hint: discard ${tile_code(h.tile)} (#${(h.idx + 1).to_str()}) - best shape/safety.${danger_note}"
                }
            }
        }
        ClaimOffer(info) => {
            if info.can_ron {
                "Hint: ron ${tile_code(info.tile)} now - winning claim!"
            } else if info.can_pon or info.can_chi {
                "Hint: pon/chi opens your hand; pass keeps it closed."
            } else {
                "Hint: pass - no winning claim on ${tile_code(info.tile)}."
            }
        }
        RoundOver => "Hint: 'next' deals a rematch; 'verify' checks the wall."
    }
    { ..m, inspect: "", notice }
}

## CPU plays East's current decision, one step, through the same
## handlers a human command uses (so AI turns, claims, and riichi
## constraints all behave identically). Claims: ron if possible,
## otherwise pass (never opens the hand blindly).
handle_cpu : Model -> Model
handle_cpu = |m| {
    if m.mode == Shanghai {
        match shanghai_find_hint(m.shanghai_tiles) {
            Ok(p) => handle_shanghai_pair({ ..m, inspect: "" }, p.a.to_str(), p.b.to_str())
            Err(_) => { ..m, notice: "! CPU: no free matching pair; use 'undo' or 'reset'." }
        }
    } else {
        east = get_seat(m, 0)
        match m.stage {
            NeedDraw => {
                drawn = handle_riichi_draw(m)
                if Str.count_utf8_bytes(drawn.notice) <= 71 {
                    { ..drawn, notice: "CPU: ${drawn.notice}" }
                } else {
                    drawn
                }
            }
            NeedDiscard => {
                if m.last_draw != no_tile and can_tsumo_seat(m, 0, m.last_draw) {
                    handle_tsumo(m)
                } else {
                    idx = if east.riichi {
                        match resolve_discard_arg(east.hand, tile_code_lower(m.last_draw)) {
                            Ok(i) => i
                            Err(_) => 0
                        }
                    } else {
                        choose_hint_discard(m).idx
                    }
                    tile = List.get(east.hand, idx) ?? 0
                    after = handle_riichi_discard(m, (idx + 1).to_str())
                    prefix = "CPU discarded ${tile_code(tile)}. "
                    if Str.count_utf8_bytes(prefix) + Str.count_utf8_bytes(after.notice) <= 76 {
                        { ..after, notice: "${prefix}${after.notice}" }
                    } else {
                        after
                    }
                }
            }
            ClaimOffer(info) => {
                if info.can_ron {
                    handle_ron(m)
                } else {
                    handle_pass(m)
                }
            }
            RoundOver => { ..m, notice: "! CPU: round over - 'next' for a rematch." }
        }
    }
}

## Current points leader (public): seat index and points, first max wins.
leader_of : Model -> { seat : U64, points : I64 }
leader_of = |m| {
    List.fold_with_index(m.points, { seat: 0.U64, points: get_i64(m.points, 0) }, |acc, p, i| {
        if p > acc.points { { seat: i, points: p } } else { acc }
    })
}

## The board numbers its tiles 00 to 35, so accept "05" as well as "5".
shanghai_id : Str -> Try(U64, [BadNumber])
shanghai_id = |text| {
    digits = if Str.count_utf8_bytes(text) == 2 { Str.drop_prefix(text, "0") } else { text }
    match RocText.canonical_u64(digits) {
        Ok(id) => Ok(id)
        Err(_) => Err(BadNumber)
    }
}

handle_shanghai_pair : Model, Str, Str -> Model
handle_shanghai_pair = |m, a_str, b_str| {
    match (shanghai_id(a_str), shanghai_id(b_str)) {
        (Ok(id_a), Ok(id_b)) => {
            if id_a == id_b {
                { ..m, notice: "! Pick two different tile IDs." }
            } else {
                match (shanghai_tile_by_id(m.shanghai_tiles, id_a), shanghai_tile_by_id(m.shanghai_tiles, id_b)) {
                    (Ok(ta), Ok(tb)) => {
                        if ta.removed or tb.removed {
                            { ..m, notice: "! One or both tiles are already removed." }
                        } else if !shanghai_is_free(m.shanghai_tiles, ta) or !shanghai_is_free(m.shanghai_tiles, tb) {
                            { ..m, notice: "! Both tiles must be free (uncovered & left/right open)." }
                        } else if ta.kind != tb.kind {
                            { ..m, notice: "! Mismatch: #${id_a.to_str()}(${tile_code(ta.kind)}) != #${id_b.to_str()}(${tile_code(tb.kind)})." }
                        } else {
                            updated = List.map(m.shanghai_tiles, |t| {
                                if t.id == id_a or t.id == id_b { { ..t, removed: Bool.True } } else { t }
                            })
                            new_cleared = m.shanghai_cleared + 1
                            won = new_cleared == shanghai_pair_count
                            {
                                ..m,
                                shanghai_tiles: updated,
                                shanghai_undo: List.append(m.shanghai_undo, { a: id_a, b: id_b }),
                                shanghai_cleared: new_cleared,
                                shanghai_hint: "",
                                phase: if won { "shanghai_won" } else { m.phase },
                                notice: if won {
                                    "Shanghai board CLEARED! All 18 pairs removed!"
                                } else {
                                    "Cleared pair ${tile_code(ta.kind)} (#${id_a.to_str()} & #${id_b.to_str()})! ${new_cleared.to_str()}/18."
                                },
                            }
                        }
                    }
                    _ => { ..m, notice: "! Tile IDs must be in 0..35." }
                }
            }
        }
        _ => { ..m, notice: "! Usage: pair <id1> <id2>" }
    }
}

handle_shanghai_hint : Model -> Model
handle_shanghai_hint = |m| {
    match shanghai_find_hint(m.shanghai_tiles) {
        Ok(p) => {
            code = match shanghai_tile_by_id(m.shanghai_tiles, p.a) {
                Ok(t) => tile_code(t.kind)
                Err(_) => "??"
            }
            msg = "pair ${p.a.to_str()} ${p.b.to_str()} (${code})"
            { ..m, shanghai_hint: msg, notice: "Hint: try '${msg}'." }
        }
        Err(_) => { ..m, notice: "! No free matching pairs left! Use 'undo' or 'reset'." }
    }
}

handle_shanghai_undo : Model -> Model
handle_shanghai_undo = |m| {
    match List.last(m.shanghai_undo) {
        Err(_) => { ..m, notice: "! Nothing to undo." }
        Ok(last_pair) => {
            updated = List.map(m.shanghai_tiles, |t| {
                if t.id == last_pair.a or t.id == last_pair.b { { ..t, removed: Bool.False } } else { t }
            })
            new_undo = List.take_first(m.shanghai_undo, List.len(m.shanghai_undo) - 1)
            new_cleared = if m.shanghai_cleared > 0 { m.shanghai_cleared - 1 } else { 0 }
            {
                ..m,
                shanghai_tiles: updated,
                shanghai_undo: new_undo,
                shanghai_cleared: new_cleared,
                shanghai_hint: "",
                phase: if m.phase == "shanghai_won" { "in_progress" } else { m.phase },
                notice: "Undid pair (#${last_pair.a.to_str()} & #${last_pair.b.to_str()}).",
            }
        }
    }
}

dispatch : Model, Str -> Model
dispatch = |m, raw_cmd| {
    words = split_words(RocText.lowercase(Str.trim(raw_cmd)))
    verb = List.get(words, 0) ?? ""
    arg1 = List.get(words, 1) ?? ""
    arg2 = List.get(words, 2) ?? ""
    extra = List.len(words) > 3 or (List.len(words) == 3 and verb != "pair" and verb != "mode")
    no_arg_verbs = ["help", "h", "?", "board", "hand", "discards", "wall", "verify", "draw", "d", "pon", "riichi", "tsumo", "ron", "pass", "p", "next", "round", "rematch", "hint", "cpu", "auto", "undo"]
    if verb == "" {
        { ..m, notice: "! Empty command. Type 'help'." }
    } else if extra or (arg1 != "" and List.contains(no_arg_verbs, verb)) or (arg2 != "" and verb == "discard") or (arg2 != "" and verb == "chi") {
        { ..m, notice: "! Extra argument for '${verb}'. Type 'help'." }
    } else {
        match verb {
            "help" | "h" | "?" => { ..m, inspect: "help", notice: "Showing commands." }
            "mode" => {
                if arg1 == "shanghai" and arg2 == "" {
                    { ..m, mode: Shanghai, inspect: "", notice: "Switched to Shanghai Solitaire (36 tiles, 18 solvable pairs)." }
                } else if arg1 == "riichi" and arg2 == "" {
                    { ..m, mode: Riichi, inspect: "", notice: "Switched to 4-player Riichi Mahjong." }
                } else {
                    { ..m, notice: "! Usage: mode <riichi|shanghai>" }
                }
            }
            "board" => { ..m, inspect: "", notice: "Showing main table." }
            "hand" => { ..m, inspect: "hand", notice: "Showing East hand details." }
            "discards" => { ..m, inspect: "discards", notice: "Showing discard rivers for all 4 seats." }
            "wall" => { ..m, inspect: "wall", notice: "Showing wall status and BLAKE3 commitment." }
            "verify" => {
                ok = verify_wall_commit(m)
                status = if m.wall_revealed {
                    if ok { "BLAKE3 wall commitment VERIFIED OK." } else { "BLAKE3 MISMATCH!" }
                } else {
                    "Wall committed (live round); reveal unlocks at round end."
                }
                { ..m, inspect: "verify", notice: status }
            }
            "draw" | "d" => {
                if m.mode == Shanghai { { ..m, notice: "! In Shanghai mode use: pair <id1> <id2> | hint | undo." } }
                else { handle_riichi_draw(m) }
            }
            "discard" | "dis" => {
                if m.mode == Shanghai { { ..m, notice: "! Use 'pair <id1> <id2>' in Shanghai mode." } }
                else { handle_riichi_discard(m, arg1) }
            }
            "pon" | "chi" | "riichi" | "tsumo" | "ron" | "pass" | "p" => {
                if m.mode == Shanghai {
                    { ..m, notice: "! '${verb}' is a Riichi command; 'mode riichi' first." }
                } else if verb == "pon" {
                    handle_pon(m)
                } else if verb == "chi" {
                    handle_chi(m, arg1)
                } else if verb == "riichi" {
                    handle_declare_riichi(m)
                } else if verb == "tsumo" {
                    handle_tsumo(m)
                } else if verb == "ron" {
                    handle_ron(m)
                } else {
                    handle_pass(m)
                }
            }
            "next" | "round" | "rematch" => {
                if m.stage != RoundOver {
                    { ..m, notice: "! Round ${m.round.to_str()} is not over; 'next' cannot redeal mid-round." }
                } else {
                    new_match = m.round >= match_rounds
                    dealt = deal_round(
                        m.seed,
                        m.rng,
                        if new_match { 1 } else { m.round + 1 },
                        if new_match { [starting_seat_points, starting_seat_points, starting_seat_points, starting_seat_points] } else { m.points },
                        if new_match { 0 } else { m.riichi_pot },
                        m.wins,
                        m.rounds_done,
                        Riichi,
                        m.shanghai_tiles,
                        m.shanghai_undo,
                        m.shanghai_cleared,
                        m.shanghai_hint,
                        m.command_log,
                    )
                    kept = { ..dealt, origin_seed: m.origin_seed }
                    if new_match {
                        { ..kept, notice: "New match! Points reset to 25000; record kept. Type 'draw'." }
                    } else {
                        kept
                    }
                }
            }
            "pair" => {
                if m.mode != Shanghai {
                    { ..m, notice: "! 'pair' is Shanghai only; 'mode shanghai' first." }
                } else if arg1 == "" or arg2 == "" {
                    { ..m, notice: "! Usage: pair <id1> <id2>" }
                } else {
                    handle_shanghai_pair({ ..m, inspect: "" }, arg1, arg2)
                }
            }
            "hint" => {
                if count_cmd_since_boundary(m, ["hint"]) >= hint_cap_per_round {
                    { ..m, notice: "! Hint cap reached (${hint_cap_per_round.to_str()}/round); play it out." }
                } else if m.mode == Shanghai {
                    handle_shanghai_hint({ ..m, inspect: "" })
                } else {
                    handle_riichi_hint(m)
                }
            }
            "cpu" | "auto" => {
                if count_cmd_since_boundary(m, ["cpu", "auto"]) >= cpu_cap_per_round {
                    { ..m, notice: "! CPU cap reached (${cpu_cap_per_round.to_str()}/round); your move." }
                } else {
                    handle_cpu(m)
                }
            }
            "undo" => {
                if m.mode != Shanghai {
                    { ..m, notice: "! 'undo' is Shanghai only; 'mode shanghai' first." }
                } else {
                    handle_shanghai_undo({ ..m, inspect: "" })
                }
            }
            _ => { ..m, notice: "! Unknown command '${verb}'. Type 'help' for commands." }
        }
    }
}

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
id_raw_update = |m, _dt, raw| {
    trimmed = Str.trim(raw)
    lower = RocText.lowercase(trimmed)
    words = split_words(lower)
    verb = List.get(words, 0) ?? ""
    arg1 = List.get(words, 1) ?? ""
    inspect_only = List.contains(["help", "h", "?", "board", "hand", "discards", "wall", "verify"], verb)
    if verb != "" and !inspect_only and List.len(m.command_log) >= max_command_log {
        { ..m, notice: "! Command tape full; snapshot this game and start fresh." }
    } else if verb == "reset" or verb == "new" {
        if List.len(words) != 1 {
            { ..m, notice: "! Usage: reset" }
        } else {
            # Fresh table/board, same seed and mode; career record and the
            # snapshot tape (incl. hint/cpu cost) are kept, so resetting
            # cannot farm a clean record. Replay reproduces this exactly.
            fresh = init(m.seed)
            kept = {
                ..fresh,
                mode: m.mode,
                origin_seed: m.origin_seed,
                wins: m.wins,
                rounds_done: m.rounds_done,
                command_log: m.command_log,
                notice: "Reset ${if m.mode == Shanghai { "Shanghai" } else { "Riichi" }} (seed ${m.seed.to_str()}); record kept.",
            }
            record_cmd(kept, trimmed)
        }
    } else if verb == "seed" {
        match RocText.canonical_u64(arg1) {
            Ok(n) => {
                if List.len(words) != 2 {
                    { ..m, notice: "! Usage: seed <0..999999>" }
                } else if n >= 1000000 {
                    { ..m, notice: "! Seed must be 0..999999 (got ${n.to_str()})." }
                } else {
                    fresh = init(n)
                    kept = {
                        ..fresh,
                        origin_seed: m.origin_seed,
                        wins: m.wins,
                        rounds_done: m.rounds_done,
                        command_log: m.command_log,
                    }
                    record_cmd(kept, trimmed)
                }
            }
            Err(_) => { ..m, notice: "! Usage: seed <0..999999>" }
        }
    } else if verb == "" {
        { ..m, notice: "! Empty command. Type 'help'." }
    } else {
        next = dispatch(m, trimmed)
        # Invalid commands (loud "! ..." notice) change nothing and are
        # not taped, so they cannot fill or forge the snapshot.
        if Str.starts_with(next.notice, "!") {
            next
        } else {
            record_cmd(next, trimmed)
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = RocText.lowercase(Str.trim(line))
    if cmd == "records" {
        { ..m, inspect: "records" }
    } else {
        update(m, 1, line)
    }
}

# ---------------------------------------------------------------------------
# Escape-Free ASCII Views (0x1B-free, <= 78 cols)
# ---------------------------------------------------------------------------

format_hand_indexed : List(U64) -> Str
format_hand_indexed = |hand| format_hand_indexed_from(hand, 0)

format_hand_indexed_from : List(U64), U64 -> Str
format_hand_indexed_from = |hand, offset| {
    items = List.map_with_index(hand, |t, i| "${(offset + i + 1).to_str()}:${tile_code(t)}")
    Str.join_with(items, " ")
}

## Verbatim button row: every label is exactly a typed command, so the
## default-controls deck, text box, and Quake terminal agree.
buttons_line : List(Str) -> Str
buttons_line = |cmds| "Buttons: ${Str.join_with(cmds, " | ")}"

riichi_buttons : Model -> Str
riichi_buttons = |m| {
    east = get_seat(m, 0)
    match m.stage {
        NeedDraw => buttons_line(["draw", "hint", "cpu", "hand", "discards", "help"])
        NeedDiscard => {
            pick = if east.riichi {
                match resolve_discard_arg(east.hand, tile_code_lower(m.last_draw)) {
                    Ok(i) => i
                    Err(_) => 0
                }
            } else {
                choose_hint_discard(m).idx
            }
            tsumo_btn = if m.last_draw != no_tile and can_tsumo_seat(m, 0, m.last_draw) { ["tsumo"] } else { [] }
            riichi_btn = if !east.riichi and List.len(east.melds) == 0 and get_i64(m.points, 0) >= riichi_stick_cost and choose_hint_discard(m).tenpai { ["riichi"] } else { [] }
            buttons_line(List.join([["discard ${(pick + 1).to_str()}"], tsumo_btn, riichi_btn, ["hint", "cpu", "hand", "help"]]))
        }
        ClaimOffer(info) => buttons_line(List.join([
            if info.can_ron { ["ron"] } else { [] },
            if info.can_pon { ["pon"] } else { [] },
            if info.can_chi { ["chi"] } else { [] },
            ["pass", "hint", "cpu", "help"],
        ]))
        RoundOver => buttons_line(["next", "verify", "hint", "help"])
    }
}

format_melds : List(OpenMeld) -> Str
format_melds = |melds| {
    if List.len(melds) == 0 {
        "closed"
    } else {
        Str.join_with(List.map(melds, |om| match om.kind {
            Pon => "[PON ${tile_code(om.tile)}x3]"
            Chi => "[CHI ${tile_code(om.tile)}-${tile_code(om.tile + 1)}-${tile_code(om.tile + 2)}]"
        }), " ")
    }
}

wrap_tiles : List(U64), U64 -> List(Str)
wrap_tiles = |tiles, per_line| {
    if List.len(tiles) == 0 {
        ["  (none)"]
    } else {
        chunk_count = (List.len(tiles) + per_line - 1) / per_line
        List.map(range_u64(chunk_count), |ci| {
            slice = List.sublist(tiles, { start: ci * per_line, len: per_line })
            "  ${Str.join_with(List.map(slice, tile_code), " ")}"
        })
    }
}

short_commit : Str -> Str
short_commit = |hex| {
    Str.join_with(List.keep_oks(List.take_first(Str.to_utf8(hex), 16), |b| Str.from_utf8([b])), "")
}

header_lines : Model -> List(Str)
header_lines = |m| {
    mode_tag = if m.mode == Shanghai { "SHANGHAI" } else { "RIICHI" }
    cons = if points_conserved(m) { "OK" } else { "ERR" }
    live = if m.dead_wall_start > m.draw_cursor { m.dead_wall_start - m.draw_cursor } else { 0 }
    [
        "=== RIICHI MAHJONG [${mode_tag}] === Seed ${m.seed.to_str()} | R${m.round.to_str()} | Wall ${live.to_str()} left",
        "Pts: E:${get_i64(m.points, 0).to_str()} S:${get_i64(m.points, 1).to_str()} W:${get_i64(m.points, 2).to_str()} N:${get_i64(m.points, 3).to_str()} | Pot:${m.riichi_pot.to_str()} [${cons}]",
        "Dora:${tile_code(dora_from_indicator(m.dora_indicator))} (ind ${tile_code(m.dora_indicator)}) | Commit:${short_commit(m.wall_commit)}...",
    ]
}

view_riichi_main : Model -> Str
view_riichi_main = |m| {
    east = get_seat(m, 0)
    south = get_seat(m, 1)
    west = get_seat(m, 2)
    north = get_seat(m, 3)
    stage_str = match m.stage {
        NeedDraw => "YOUR TURN: draw (d)"
        NeedDiscard => "YOUR TURN: discard <n|code> | riichi | tsumo"
        ClaimOffer(info) => "OFFER ${tile_code(info.tile)} (${seat_name(info.from_seat)}): ron|pon|chi|pass"
        RoundOver => "ROUND OVER: verify | next"
    }
    riichi_tag = if east.riichi { " [RIICHI]" } else { "" }
    h1 = format_hand_indexed(List.take_first(east.hand, 7))
    h2 = format_hand_indexed_from(List.drop_first(east.hand, 7), 7)
    hand_lines = if h2 == "" {
        ["Hand: ${h1}"]
    } else {
        ["Hand: ${h1}", "      ${h2}"]
    }
    waits = if List.len(east.hand) == 13 - List.len(east.melds) * 3 {
        tenpai_waits(east.hand, List.len(east.melds))
    } else {
        []
    }
    wait_line = if List.len(waits) > 0 {
        ["TENPAI waits: ${Str.join_with(List.map(waits, tile_code), " ")}"]
    } else {
        []
    }
    table_lines = [
        "+------------------------------------------------------------------+",
        "| North:${List.len(north.hand).to_str()}t  disc:${List.len(north.discards).to_str()}   West:${List.len(west.hand).to_str()}t  disc:${List.len(west.discards).to_str()}   South:${List.len(south.hand).to_str()}t  disc:${List.len(south.discards).to_str()} |",
        "| Melds: ${format_melds(east.melds)}${riichi_tag} |",
        "+------------------------------------------------------------------+",
        "Stage: ${stage_str}",
    ]
    leader = leader_of(m)
    east_pts = get_i64(m.points, 0)
    leader_line = "Goal: lead after R${match_rounds.to_str()} | Leader: ${seat_name(leader.seat)} ${leader.points.to_str()} | You: ${east_pts.to_str()} (gap ${(leader.points - east_pts).to_str()})"
    danger_seats = riichi_opponents(m)
    danger_line = if List.len(danger_seats) == 0 {
        []
    } else {
        safe = List.take_first(safe_tiles_in_hand(m), 6)
        safe_str = if List.len(safe) == 0 { "none" } else { Str.join_with(List.map(safe, tile_code), " ") }
        ["Danger: ${Str.join_with(List.map(danger_seats, seat_name), "+")} in RIICHI | safe: ${safe_str}"]
    }
    buttons = riichi_buttons(m)
    budget_line = "Hints ${count_cmd_since_boundary(m, ["hint"]).to_str()}/${hint_cap_per_round.to_str()} | CPU ${count_cmd_since_boundary(m, ["cpu", "auto"]).to_str()}/${cpu_cap_per_round.to_str()} | Wins ${m.wins.to_str()}/${m.rounds_done.to_str()} rounds"
    grade_line = if m.stage == RoundOver and m.round >= match_rounds {
        ["Match over: grade ${grade_of(m)} | 'next' starts a new match (record kept)."]
    } else if m.stage == RoundOver {
        ["Next round ${(m.round + 1).to_str()}/${match_rounds.to_str()}: ${if m.round + 1 >= 3 { "AI rons any winning discard!" } else { "AI riichi is live; watch danger." }}"]
    } else if m.round >= 3 {
        ["Danger: AI rons any winning discard in R${m.round.to_str()} (riichi or not)."]
    } else {
        []
    }
    all_lines = List.join([
        header_lines(m),
        table_lines,
        [leader_line, budget_line],
        grade_line,
        danger_line,
        hand_lines,
        wait_line,
        [
            "> ${m.notice}",
            buttons,
            "Cmd: discard <n|code> | mode shanghai | seed <n> | reset",
        ],
    ])
    Str.join_with(all_lines, "\n")
}

view_hand : Model -> Str
view_hand = |m| {
    east = get_seat(m, 0)
    waits = if List.len(east.hand) == 13 - List.len(east.melds) * 3 {
        tenpai_waits(east.hand, List.len(east.melds))
    } else {
        []
    }
    h1 = format_hand_indexed(List.take_first(east.hand, 7))
    h2 = format_hand_indexed_from(List.drop_first(east.hand, 7), 7)
    lines = List.join([
        header_lines(m),
        [
            "--- EAST HAND (${List.len(east.hand).to_str()} closed, ${List.len(east.melds).to_str()} open) ---",
            "  ${h1}",
        ],
        if h2 == "" { [] } else { ["  ${h2}"] },
        [
            "Melds: ${format_melds(east.melds)}",
            "Riichi: ${if east.riichi { "YES" } else { "no" }}",
            "Waits: ${if List.len(waits) == 0 { "(not tenpai)" } else { Str.join_with(List.map(waits, tile_code), " ") }}",
            riichi_buttons(m),
        ],
    ])
    Str.join_with(lines, "\n")
}

view_discards : Model -> Str
view_discards = |m| {
    seat_lines = List.join(List.map(range_u64(4), |i| {
        s = get_seat(m, i)
        tail = List.take_last(s.discards, 18)
        dstr = if List.len(tail) == 0 { "(none)" } else { Str.join_with(List.map(tail, tile_code), " ") }
        ["${s.name} (${List.len(s.discards).to_str()}): ${dstr}"]
    }))
    Str.join_with(List.join([header_lines(m), ["--- DISCARD RIVERS ---"], seat_lines, [riichi_buttons(m)]]), "\n")
}

view_wall : Model -> Str
view_wall = |m| {
    live = if m.dead_wall_start > m.draw_cursor { m.dead_wall_start - m.draw_cursor } else { 0 }
    lines = List.join([
        header_lines(m),
        [
            "--- WALL & COMMITMENT ---",
            "Total wall: ${List.len(m.wall_full).to_str()} | Drawn: ${m.draw_cursor.to_str()} | Live: ${live.to_str()} | Dead: 14",
            "BLAKE3: ${m.wall_commit}",
            "Status: ${if m.wall_revealed { "REVEALED" } else { "SEALED (reveals at round end)" }}",
            riichi_buttons(m),
        ],
    ])
    Str.join_with(lines, "\n")
}

view_verify : Model -> Str
view_verify = |m| {
    ok = verify_wall_commit(m)
    reveal_lines = if m.wall_revealed {
        List.concat(
            [
                "Result: ${if ok { "VERIFIED OK" } else { "MISMATCH" }}",
                "Salt: ${m.wall_salt}",
                "First 16 tiles:",
            ],
            wrap_tiles(List.take_first(m.wall_full, 16), 16),
        )
    } else {
        [
            "Status: SEALED (commitment locked before play)",
            "Round-end win or draw reveals salt + 136-tile preimage.",
        ]
    }
    Str.join_with(List.join([
        header_lines(m),
        ["--- BLAKE3 WALL VERIFY ---", "Commit: ${m.wall_commit}"],
        reveal_lines,
        [riichi_buttons(m)],
    ]), "\n")
}

pad2 : U64 -> Str
pad2 = |n| RocText.zero_pad(n, 2)

format_shanghai_row : List(ShanghaiTile), U64, U64 -> Str
format_shanghai_row = |tiles, z, y| {
    cells = List.keep_oks(range_u64(6), |x| {
        match List.find_first(tiles, |t| t.z == z and t.y == y and t.x == x) {
            Err(_) => Err(Empty)
            Ok(t) => {
                if t.removed {
                    Ok("   .   ")
                } else {
                    free = shanghai_is_free(tiles, t)
                    if free {
                        Ok("[${pad2(t.id)}:${tile_code(t.kind)}]")
                    } else {
                        Ok(" ${pad2(t.id)}:${tile_code(t.kind)} ")
                    }
                }
            }
        }
    })
    "  y${y.to_str()}: ${Str.join_with(cells, " ")}"
}

view_shanghai : Model -> Str
view_shanghai = |m| {
    rem = shanghai_remaining(m)
    hint_line = if m.shanghai_hint == "" { [] } else { ["Hint: ${m.shanghai_hint}"] }
    dead = rem > 0 and match shanghai_find_hint(m.shanghai_tiles) {
        Ok(_) => Bool.False
        Err(_) => Bool.True
    }
    status_line = if rem == 0 {
        "Board cleared! Grade ${grade_of(m)} (hints/cpu cost score)."
    } else if dead {
        "Danger: no free matching pair - 'undo' or 'reset'."
    } else {
        "Goal: clear all 18 pairs | Hints ${count_cmd_since_boundary(m, ["hint"]).to_str()}/${hint_cap_per_round.to_str()} CPU ${count_cmd_since_boundary(m, ["cpu", "auto"]).to_str()}/${cpu_cap_per_round.to_str()}"
    }
    sh_buttons = if rem == 0 {
        buttons_line(["mode riichi", "reset", "help"])
    } else {
        buttons_line(["hint", "cpu", "undo", "mode riichi", "help"])
    }
    lines = List.join([
        header_lines(m),
        [
            "--- SHANGHAI SOLITAIRE (Cleared ${m.shanghai_cleared.to_str()}/18 | Left ${rem.to_str()}/36) ---",
            "Legend: [id:cd]=FREE   id:cd=blocked   .=empty",
            "Layer 2 (Top):",
            format_shanghai_row(m.shanghai_tiles, 2, 1),
            format_shanghai_row(m.shanghai_tiles, 2, 2),
            "Layer 1 (Mid):",
            format_shanghai_row(m.shanghai_tiles, 1, 1),
            format_shanghai_row(m.shanghai_tiles, 1, 2),
            "Layer 0 (Base):",
            format_shanghai_row(m.shanghai_tiles, 0, 0),
            format_shanghai_row(m.shanghai_tiles, 0, 1),
            format_shanghai_row(m.shanghai_tiles, 0, 2),
            format_shanghai_row(m.shanghai_tiles, 0, 3),
        ],
        [status_line],
        hint_line,
        [
            "> ${m.notice}",
            sh_buttons,
            "Cmd: pair <id1> <id2> | hint | cpu | undo | mode riichi | reset",
        ],
    ])
    Str.join_with(lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    Str.join_with([
        "=== RIICHI MAHJONG HELP ===",
        "Riichi mode (default, 4 seats, 100000 conserved pts):",
        "  draw | d              Draw next tile from live wall",
        "  discard <n|code>      Discard tile by 1-based index or code (1m,ew)",
        "  pon | chi [low]       Claim AI discard to open a meld",
        "  riichi                Declare Riichi (-1000 pts to pot) when tenpai",
        "  tsumo | ron           Declare winning hand (yaku required)",
        "  pass | p              Pass claim offer and continue AI turns",
        "  hand | discards       Show detailed hand or all 4 discard rivers",
        "  wall | verify         Inspect 136-tile wall & BLAKE3 commit",
        "  hint                  Best discard (max 6/round, -25 score each)",
        "  cpu | auto            CPU plays East (max 6/round, -50 score)",
        "  next | rematch        Next round, only after round over (R1-R4)",
        "Goal: lead on points after round 4 for grade A/S. AI declares",
        "riichi when tenpai and rons your discard (any AI from round 3).",
        "Shanghai Solitaire mode:",
        "  mode shanghai         Switch to 3-layer solvable turtle board",
        "  pair <id1> <id2>      Remove a matching free pair",
        "  hint | cpu | undo     Free pair, CPU pair, or undo last removal",
        "General:",
        "  mode riichi | seed <n> | reset | board | help | records",
        "  reset/seed keep your win record and hint/cpu score cost.",
        if m.mode == Shanghai { buttons_line(["hint", "cpu", "undo", "mode riichi", "board"]) } else { riichi_buttons(m) },
    ], "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "hand" {
        view_hand(m)
    } else if m.inspect == "discards" {
        view_discards(m)
    } else if m.inspect == "wall" {
        view_wall(m)
    } else if m.inspect == "verify" {
        view_verify(m)
    } else if m.mode == Shanghai {
        view_shanghai(m)
    } else {
        view_riichi_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# JSON Records Export
# ---------------------------------------------------------------------------

score_of : Model -> U64
score_of = |m| {
    e_pts = get_i64(m.points, 0)
    pt_bonus = if e_pts > 25000 { I64.to_u64_wrap((e_pts - 25000) / 100) } else { 0 }
    gross = m.wins * 500 + m.shanghai_cleared * 100 + pt_bonus + m.last_han * 50
    cost = hints_used_total(m) * 25 + cpu_used_total(m) * 50
    if gross > cost { gross - cost } else { 0 }
}

## Match grade (4 rounds): S/A for winning the match, then by points.
grade_of : Model -> Str
grade_of = |m| {
    e_pts = get_i64(m.points, 0)
    leader = leader_of(m)
    if m.mode == Shanghai {
        if m.shanghai_cleared == shanghai_pair_count {
            help_used = hints_used_total(m) + cpu_used_total(m)
            if help_used == 0 { "S" } else if help_used <= 3 { "A" } else if help_used <= 6 { "B" } else { "C" }
        } else {
            "-"
        }
    } else if m.round < match_rounds or m.stage != RoundOver {
        "-"
    } else if leader.seat == 0 and e_pts >= 40000 {
        "S"
    } else if leader.seat == 0 {
        "A"
    } else if e_pts >= 25000 {
        "B"
    } else if e_pts >= 15000 {
        "C"
    } else {
        "D"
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
id_raw_records = |m| {
    mode_str = if m.mode == Shanghai { "shanghai" } else { "riichi" }
    conserved = points_conserved(m)
    verified = verify_wall_commit(m)
    live = if m.dead_wall_start > m.draw_cursor { m.dead_wall_start - m.draw_cursor } else { 0 }
    sc = score_of(m)
    pts_arr = "[${Str.join_with(List.map(m.points, I64.to_str), ",")}]"
    summary = "Riichi Mahjong (${mode_str}) round ${m.round.to_str()}, score ${sc.to_str()}, shanghai ${m.shanghai_cleared.to_str()}/18"
    app_result = Str.join_with([
        "{\"app_id\":\"riichi-mahjong\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${sc.to_str()}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"riichi-mahjong\"",
        "\"mode\":${JsonText.quote(mode_str)}",
        "\"seed\":${m.seed.to_str()}",
        "\"round\":${m.round.to_str()}",
        "\"wall_commit\":${JsonText.quote(m.wall_commit)}",
        "\"wall_verified\":${if verified { "true" } else { "false" }}",
        "\"wall_revealed\":${if m.wall_revealed { "true" } else { "false" }}",
        "\"live_wall\":${live.to_str()}",
        "\"points\":${pts_arr}",
        "\"riichi_pot\":${m.riichi_pot.to_str()}",
        "\"points_conserved\":${if conserved { "true" } else { "false" }}",
        "\"wins\":${m.wins.to_str()}",
        "\"score\":${sc.to_str()}",
        "\"shanghai_cleared\":${m.shanghai_cleared.to_str()}",
        "\"shanghai_remaining\":${shanghai_remaining(m).to_str()}",
        "\"match_rounds\":${match_rounds.to_str()}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"hints_used\":${hints_used_total(m).to_str()}",
        "\"cpu_used\":${cpu_used_total(m).to_str()}",
        "\"rounds_done\":${m.rounds_done.to_str()}",
        "\"phase\":${JsonText.quote(m.phase)}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (RM1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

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
id_raw_snapshot = |m| CommandLog.write("RM1", m.origin_seed, m.command_log)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| CommandLog.restore(raw, "RM1", max_command_log, init, |acc, cmd| update(acc, 1, cmd), snapshot)

# ---------------------------------------------------------------------------
# Test Helpers
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.wall_commit == b.wall_commit and
        a.points == b.points and
        a.riichi_pot == b.riichi_pot and
        a.shanghai_cleared == b.shanghai_cleared and
        a.phase == b.phase
}

max_line_len : Str -> U64
max_line_len = |s| {
    List.fold(Str.split_on(s, "\n"), 0.U64, |acc, line| {
        n = List.len(Str.to_utf8(line))
        if n > acc { n } else { acc }
    })
}

has_escape : Str -> Bool
has_escape = |s| List.any(Str.to_utf8(s), |b| b == 27)

clear_all_shanghai : Model -> Model
clear_all_shanghai = |start| {
    List.fold(range_u64(shanghai_pair_count), start, |acc, _| {
        match shanghai_find_hint(acc.shanghai_tiles) {
            Ok(p) => update(acc, 1, "pair ${p.a.to_str()} ${p.b.to_str()}")
            Err(_) => acc
        }
    })
}

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests (34 numbered + hint/cpu/button tests)
# ---------------------------------------------------------------------------

# 1. Canonical deck has exactly 136 tiles: 4 copies of every tile ID 0..33.
expect {
    counts = tile_counts(canonical_deck)
    List.len(canonical_deck) == 136 and
        List.len(counts) == 34 and
        List.all(counts, |c| c == 4)
}

# 2. Shuffled wall preserves exact 136-tile multiset (no duplicates or drops).
expect {
    m = init(42)
    counts = tile_counts(m.wall_full)
    List.len(m.wall_full) == 136 and List.all(counts, |c| c == 4)
}

# 3. Initial deal gives 13 tiles to each of 4 seats and leaves 70 live + 14 dead.
expect {
    m = init(0)
    List.len(m.seats) == 4 and
        List.all(m.seats, |s| List.len(s.hand) == 13 and List.len(s.discards) == 0 and List.len(s.melds) == 0) and
        m.draw_cursor == 52 and
        m.dead_wall_start - m.draw_cursor == 70
}

# 4. Initial table conserves exactly 100,000 points across all 4 seats + pot.
expect {
    m = init(7)
    m.points == [25000, 25000, 25000, 25000] and
        m.riichi_pot == 0 and
        table_points_sum(m) == 100000 and
        points_conserved(m)
}

# 5. BLAKE3 wall commitment is 64-char hex and matches preimage via id-hash.
expect {
    m = init(123)
    List.len(Str.to_utf8(m.wall_commit)) == 64 and
        verify_wall_commit(m) and
        m.wall_commit == Blake3.hash_str(wall_preimage(m.wall_salt, m.wall_full))
}

# 6. Tampering with wall_full breaks SHA-256 commitment verification.
expect {
    m = init(55)
    t0 = get_u64(m.wall_full, 0)
    t1 = (t0 + 1) % 34
    tampered = { ..m, wall_full: set_u64(m.wall_full, 0, t1) }
    !verify_wall_commit(tampered)
}

# 7. Different seeds produce distinct walls and distinct SHA-256 commits.
expect {
    a = init(1)
    b = init(2)
    a.wall_commit != b.wall_commit and a.wall_full != b.wall_full
}

# 8. Deterministic seed initialization & `seed <n>` command match exactly.
expect {
    a = init(99)
    b = update(init(0), 1, "seed 99")
    a.wall_commit == b.wall_commit and a.points == b.points and
        b.seed == 99 and same_model(restore(snapshot(b)), b) and
        init(1000042).seed == 42 and
        Str.starts_with(update(init(0), 1, "seed 1000000").notice, "!")
}

# 9. Tile code round-trip works for all 34 tiles (Man, Pin, Sou, Winds, Dragons).
expect {
    List.all(range_u64(34), |t| parse_tile_code(tile_code(t)) == Ok(t))
}

# 10. Dora indicator wraps cleanly within each suit, winds, and dragons.
expect {
    dora_from_indicator(0) == 1 and
        dora_from_indicator(8) == 0 and
        dora_from_indicator(17) == 9 and
        dora_from_indicator(26) == 18 and
        dora_from_indicator(30) == 27 and
        dora_from_indicator(33) == 31
}

# 11. Draw transitions East from 13 to 14 tiles and NeedDraw -> NeedDiscard.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "d")
    List.len(get_seat(m1, 0).hand) == 14 and
        m1.stage == NeedDiscard and
        m1.draw_cursor == 53
}

# 12. Cannot draw twice in a row before discarding.
expect {
    m1 = play(init(0), ["draw", "draw"])
    List.len(get_seat(m1, 0).hand) == 14 and m1.stage == NeedDiscard
}

# 13. Discard removes 1 tile, runs AI turns, and returns to East (or ClaimOffer).
expect {
    m1 = play(init(0), ["draw", "discard 1"])
    east = get_seat(m1, 0)
    List.len(east.hand) == 13 and
        List.len(east.discards) == 1 and
        points_conserved(m1) and
        (m1.stage == NeedDraw or match m1.stage {
            ClaimOffer(_) => Bool.True
            RoundOver => Bool.True
            _ => Bool.False
        })
}

# 14. Discard accepts tile code (e.g. 'discard 1m') in addition to 1-based index.
expect {
    m0 = update(init(0), 1, "draw")
    first_tile = List.get(get_seat(m0, 0).hand, 0) ?? 0
    m1 = update(m0, 1, "discard ${tile_code(first_tile)}")
    List.len(get_seat(m1, 0).discards) == 1 and
        List.get(get_seat(m1, 0).discards, 0) == Ok(first_tile)
}

# 15. Pon claim legality check and execution opens a 3-tile meld and moves to NeedDiscard.
expect {
    m0 = init(0)
    east = get_seat(m0, 0)
    # Give East a pair of 5m (tile 4) and offer 5m from South
    staged_east = { ..east, hand: [4, 4, 0, 1, 2, 9, 10, 11, 18, 19, 20, 27, 27] }
    m1 = set_seat(m0, 0, staged_east)
    m2 = { ..m1, stage: ClaimOffer({ tile: 4, from_seat: 1, can_ron: Bool.False, can_pon: Bool.True, can_chi: Bool.False, next_seat: 2 }) }
    m3 = update(m2, 1, "pon")
    after = get_seat(m3, 0)
    m3.stage == NeedDiscard and
        List.len(after.melds) == 1 and
        List.len(after.hand) == 11 and
        List.get(after.melds, 0) == Ok({ kind: Pon, tile: 4, from_seat: 1 })
}

# 16. Chi claim legality only allows sequence partners from North's discard.
expect {
    hand = [1, 2, 9, 10, 11, 18, 19, 20, 21, 22, 27, 27, 28]
    chi_options(hand, 0) == [0] and
        chi_options(hand, 3) == [1] and
        List.len(chi_options(hand, 27)) == 0
}

# 17. Chi execution opens a sequence meld and moves to NeedDiscard.
expect {
    m0 = init(0)
    east = get_seat(m0, 0)
    staged_east = { ..east, hand: [1, 2, 9, 10, 11, 18, 19, 20, 21, 22, 27, 27, 28] }
    m1 = set_seat(m0, 0, staged_east)
    m2 = { ..m1, stage: ClaimOffer({ tile: 0, from_seat: 3, can_ron: Bool.False, can_pon: Bool.False, can_chi: Bool.True, next_seat: 0 }) }
    m3 = update(m2, 1, "chi")
    after = get_seat(m3, 0)
    m3.stage == NeedDiscard and
        List.len(after.melds) == 1 and
        List.get(after.melds, 0) == Ok({ kind: Chi, tile: 0, from_seat: 3 })
}

# 18. Riichi declaration deducts 1000 pts into pot and conserves 100,000 total.
expect {
    m0 = init(0)
    east = get_seat(m0, 0)
    # Clean tenpai: 123m 456m 789m 23p 55s + extra 9s
    clean_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22, 26]
    m1 = { ..set_seat(m0, 0, { ..east, hand: clean_hand }), stage: NeedDiscard, last_draw: 26 }
    m2 = update(m1, 1, "riichi")
    get_seat(m2, 0).riichi and
        get_i64(m2.points, 0) == 24000 and
        m2.riichi_pot == 1000 and
        points_conserved(m2)
}

# 19. Riichi is rejected when hand is not tenpai.
expect {
    m0 = init(0)
    east = get_seat(m0, 0)
    bad_hand = [0, 2, 4, 6, 8, 9, 11, 13, 15, 17, 27, 28, 29, 30]
    m1 = { ..set_seat(m0, 0, { ..east, hand: bad_hand }), stage: NeedDiscard, last_draw: 30 }
    m2 = update(m1, 1, "riichi")
    !get_seat(m2, 0).riichi and m2.riichi_pot == 0
}

# 20. 4-meld+pair win checker recognizes standard wins and rejects non-wins.
expect {
    win_hand = [0, 1, 2, 3, 4, 5, 12, 13, 14, 21, 22, 23, 31, 31]
    bad_hand = [0, 1, 2, 3, 4, 5, 12, 13, 14, 21, 22, 24, 31, 31]
    is_winning_shape(win_hand, 0) and !is_winning_shape(bad_hand, 0)
}

# 21. Tenpai waits finds exact two-sided wait (1p and 4p for 2p-3p).
expect {
    hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22]
    tenpai_waits(hand, 0) == [9, 12]
}

# 22. Chiitoitsu (7 distinct pairs) is recognized and scored as 2 han 25 fu.
expect {
    hand = [0, 0, 2, 2, 9, 9, 11, 11, 18, 18, 27, 27, 31, 31]
    match score_hand(hand, [], 31, Bool.False, Bool.False, 27, 5) {
        Ok(sc) => sc.han == 2 and sc.fu == 25 and List.any(sc.yaku, |y| y.name == "Chiitoitsu")
        Err(_) => Bool.False
    }
}

# 23. Tanyao + Pinfu + Menzen Tsumo scores cleanly and rejects open/invalid hands properly.
expect {
    # 234m 567m 234p 567s 33p, won on 4m (ryanmen 23-4m), self-draw, closed
    hand = [1, 2, 3, 4, 5, 6, 10, 11, 12, 22, 23, 24, 11, 11]
    match score_hand(hand, [], 3, Bool.True, Bool.False, 27, 27) {
        Ok(sc) => {
            names = List.map(sc.yaku, |y| y.name)
            sc.han >= 3 and
                List.contains(names, "Tanyao") and
                List.contains(names, "Pinfu") and
                List.contains(names, "Menzen Tsumo")
        }
        Err(_) => Bool.False
    }
}

# 24. Toitoi + Yakuhai (Red Dragon + East Wind) scores 4+ han.
expect {
    # 111m 999p 31x3 27x3 55s
    hand = [0, 0, 0, 17, 17, 17, 33, 33, 33, 27, 27, 27, 22, 22]
    match score_hand(hand, [], 22, Bool.False, Bool.False, 27, 5) {
        Ok(sc) => {
            names = List.map(sc.yaku, |y| y.name)
            sc.han >= 5 and List.contains(names, "Toitoi")
        }
        Err(_) => Bool.False
    }
}

# 25. Honitsu (single suit + honors) awards 3 han closed / 2 han open.
expect {
    closed_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 27, 27, 27, 31, 31]
    open_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 31, 31]
    open_melds = [{ kind: Pon, tile: 27, from_seat: 1 }]
    c_ok = match score_hand(closed_hand, [], 2, Bool.False, Bool.False, 27, 10) {
        Ok(sc) => List.any(sc.yaku, |y| y.name == "Honitsu" and y.han == 3)
        Err(_) => Bool.False
    }
    o_ok = match score_hand(open_hand, open_melds, 2, Bool.False, Bool.False, 27, 10) {
        Ok(sc) => List.any(sc.yaku, |y| y.name == "Honitsu" and y.han == 2)
        Err(_) => Bool.False
    }
    c_ok and o_ok
}

# 26. Tsumo win reveals wall, verifies SHA-256 commit, awards riichi pot, and conserves 100,000 pts.
expect {
    m0 = init(11)
    east = get_seat(m0, 0)
    hand = [1, 2, 3, 4, 5, 6, 10, 11, 12, 22, 23, 24, 11, 11]
    m1 = {
        ..set_seat(m0, 0, { ..east, hand, riichi: Bool.True }),
        stage: NeedDiscard,
        last_draw: 3,
        points: [24000, 25000, 25000, 25000],
        riichi_pot: 1000,
    }
    m2 = update(m1, 1, "tsumo")
    m2.stage == RoundOver and
        m2.wall_revealed and
        verify_wall_commit(m2) and
        m2.riichi_pot == 0 and
        get_i64(m2.points, 0) > 25000 and
        m2.wins == 1 and
        points_conserved(m2)
}

# 27. Ron win transfers points strictly from loser to winner and conserves 100,000 pts.
expect {
    m0 = init(13)
    east = get_seat(m0, 0)
    # Waiting on 4m (tile 3)
    hand = [1, 2, 4, 5, 6, 10, 11, 12, 22, 23, 24, 11, 11]
    m1 = {
        ..set_seat(m0, 0, { ..east, hand }),
        stage: ClaimOffer({ tile: 3, from_seat: 2, can_ron: Bool.True, can_pon: Bool.False, can_chi: Bool.False, next_seat: 3 }),
    }
    m2 = update(m1, 1, "ron")
    m2.stage == RoundOver and
        m2.wall_revealed and
        get_i64(m2.points, 0) > 25000 and
        get_i64(m2.points, 2) < 25000 and
        get_i64(m2.points, 1) == 25000 and
        get_i64(m2.points, 3) == 25000 and
        points_conserved(m2)
}

# 28. Exhaustive draw (Ryukyoku) transfers tenpai payments and conserves 100,000 pts.
expect {
    m0 = init(17)
    m1 = { ..m0, draw_cursor: m0.dead_wall_start, stage: NeedDraw }
    m2 = update(m1, 1, "draw")
    m2.stage == RoundOver and m2.wall_revealed and m2.phase == "draw" and points_conserved(m2)
}

# 29. Shanghai board has 36 tiles (18 matching pairs), layered z in {0,1,2}.
expect {
    m = init(21)
    cnt = List.len(m.shanghai_tiles)
    has_l0 = List.any(m.shanghai_tiles, |t| t.z == 0)
    has_l1 = List.any(m.shanghai_tiles, |t| t.z == 1)
    has_l2 = List.any(m.shanghai_tiles, |t| t.z == 2)
    pair_ok = List.all(range_u64(34), |k| {
        n = List.fold(m.shanghai_tiles, 0.U64, |acc, t| if t.kind == k { acc + 1 } else { acc })
        n == 0 or n == 2
    })
    cnt == 36 and has_l0 and has_l1 and has_l2 and pair_ok
}

# 30. Shanghai free-tile rule blocks covered tiles and interior middle tiles.
expect {
    m = init(21)
    # Tile at (x=2, y=1, z=0) is covered by z=1 and z=2
    covered = match List.find_first(m.shanghai_tiles, |t| t.z == 0 and t.x == 2 and t.y == 1) {
        Ok(t) => !shanghai_is_free(m.shanghai_tiles, t)
        Err(_) => Bool.False
    }
    # Tile at (x=0, y=0, z=0) is uncovered and left-free
    corner = match List.find_first(m.shanghai_tiles, |t| t.z == 0 and t.x == 0 and t.y == 0) {
        Ok(t) => shanghai_is_free(m.shanghai_tiles, t)
        Err(_) => Bool.False
    }
    covered and corner
}

# 31. Shanghai hint + pair removal + undo + full 18-pair board clear to win.
expect {
    m0 = update(init(21), 1, "mode shanghai")
    hint_m = update(m0, 1, "hint")
    pair_after = match shanghai_find_hint(m0.shanghai_tiles) {
        Ok(p) => update(m0, 1, "pair ${p.a.to_str()} ${p.b.to_str()}")
        Err(_) => m0
    }
    undone = update(pair_after, 1, "undo")
    won = clear_all_shanghai(m0)
    hint_m.shanghai_hint != "" and
        pair_after.shanghai_cleared == 1 and
        shanghai_remaining(pair_after) == 34 and
        undone.shanghai_cleared == 0 and
        shanghai_remaining(undone) == 36 and
        won.shanghai_cleared == 18 and
        shanghai_remaining(won) == 0 and
        won.phase == "shanghai_won"
}

# 32. Canonical RM1 snapshot/restore round-trips initial and multi-mode games.
expect {
    s0 = init(0)
    s1 = play(init(42), ["draw", "hand", "wall", "verify", "mode shanghai", "hint"])
    Str.starts_with(snapshot(s0), "RM1:") and
        Str.starts_with(snapshot(s1), "RM1:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 33. Malformed RM1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("RM2:0:0:"), init(0)) and
        same_model(restore("RM1:01:0:"), init(0)) and
        same_model(restore("RM1:0:2:draw"), init(0)) and
        same_model(restore("RM1:0:0:extra"), init(0)) and
        same_model(restore("RM1:1000000:0:"), init(0))
}

# 34. records JSON, stdio "records" toggle, wants v1, and escape-free <=78-col views.
expect {
    m0 = stdio_init(0)
    m_rec = stdio_update(m0, "records")
    m_hlp = stdio_update(m_rec, "help")
    rec = records(m0)
    all_views = [
        view(m0),
        view(update(m0, 1, "hand")),
        view(update(m0, 1, "discards")),
        view(update(m0, 1, "wall")),
        view(update(m0, 1, "verify")),
        view(update(m0, 1, "help")),
        view(update(m0, 1, "mode shanghai")),
    ]
    Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"mode\":\"riichi\"") and
        Str.contains(rec, "\"wall_commit\":\"") and
        Str.contains(rec, "\"points_conserved\":true") and
        Str.contains(rec, "\"score\":") and
        Str.contains(rec, "\"shanghai_cleared\":0") and
        Str.contains(stdio_view(m_rec), "\"app_result\"") and
        Str.contains(stdio_view(m_hlp), "RIICHI MAHJONG HELP") and
        layout(m0, 80, 24) == view(m0) and
        Str.starts_with(wants(m0), "{") and
        List.all(all_views, |v| !has_escape(v) and max_line_len(v) <= 78)
}

# The two-digit ids drawn on the solitaire board are accepted as written.
expect {
    m0 = update(init(5), 1, "mode shanghai")
    two = |id| if id < 10 { "0${id.to_str()}" } else { id.to_str() }
    free = List.keep_if(m0.shanghai_tiles, |t| shanghai_is_free(m0.shanghai_tiles, t))
    outcome = |x, y| {
        m = update(m0, 1, "pair ${x} ${y}")
        { cleared: m.shanghai_cleared, notice: m.notice }
    }
    List.len(free) > 0 and List.all(free, |a| List.all(free, |b| outcome(two(a.id), two(b.id)) == outcome(a.id.to_str(), b.id.to_str()))) and shanghai_id("007") == Err(BadNumber) and shanghai_id("0") == Ok(0) and shanghai_id("00") == Ok(0)
}

# 35. Riichi 'hint' stays in Riichi mode and finds the tenpai discard
# (discard 9s, waits 1p/4p) without changing hand, stage, or points.
expect {
    m0 = init(0)
    east = get_seat(m0, 0)
    clean_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22, 26]
    m1 = { ..set_seat(m0, 0, { ..east, hand: clean_hand }), stage: NeedDiscard, last_draw: 26 }
    h = choose_hint_discard(m1)
    m2 = update(m1, 1, "hint")
    h.tile == 26 and
        h.tenpai and
        h.waits == [9, 12] and
        h.ukeire > 0 and
        m2.mode == Riichi and
        m2.stage == NeedDiscard and
        get_seat(m2, 0).hand == clean_hand and
        m2.points == m1.points and
        Str.contains(m2.notice, "TENPAI") and
        Str.contains(m2.notice, "9s")
}

# 36. Hint covers draw / claim / round-over stages with legal advice.
expect {
    m0 = init(0)
    east = get_seat(m0, 0)
    tenpai_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22]
    draw_hint = update({ ..set_seat(m0, 0, { ..east, hand: tenpai_hand }), stage: NeedDraw }, 1, "hint")
    ron_hint = update({ ..m0, stage: ClaimOffer({ tile: 3, from_seat: 2, can_ron: Bool.True, can_pon: Bool.False, can_chi: Bool.False, next_seat: 3 }) }, 1, "hint")
    over_hint = update({ ..m0, stage: RoundOver }, 1, "hint")
    Str.contains(draw_hint.notice, "Tenpai waits: 1p 4p") and
        Str.contains(ron_hint.notice, "ron 4m") and
        Str.contains(over_hint.notice, "next") and
        draw_hint.mode == Riichi and
        ron_hint.mode == Riichi
}

# 37. CPU autoplay: draws, discards the hinted tenpai tile (AI turns then
# run), rons a winning claim, passes a non-winning claim, and clears a
# Shanghai pair. All through the normal handlers.
expect {
    m_draw = update(init(0), 1, "cpu")
    m_disc = update(m_draw, 1, "cpu")
    east0 = get_seat(init(0), 0)
    clean_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22, 26]
    staged = { ..set_seat(init(0), 0, { ..east0, hand: clean_hand }), stage: NeedDiscard, last_draw: 26 }
    m_cpu = update(staged, 1, "cpu")
    ron_hand = [1, 2, 4, 5, 6, 10, 11, 12, 22, 23, 24, 11, 11]
    ron_staged = {
        ..set_seat(init(13), 0, { ..get_seat(init(13), 0), hand: ron_hand }),
        stage: ClaimOffer({ tile: 3, from_seat: 2, can_ron: Bool.True, can_pon: Bool.False, can_chi: Bool.False, next_seat: 3 }),
    }
    m_ron = update(ron_staged, 1, "auto")
    pass_staged = { ..init(13), stage: ClaimOffer({ tile: 3, from_seat: 3, can_ron: Bool.False, can_pon: Bool.True, can_chi: Bool.False, next_seat: 0 }) }
    m_pass = update(pass_staged, 1, "cpu")
    m_sh = update(update(init(21), 1, "mode shanghai"), 1, "cpu")
    List.len(get_seat(m_draw, 0).hand) == 14 and
        m_draw.stage == NeedDiscard and
        List.len(get_seat(m_disc, 0).hand) == 13 and
        List.len(get_seat(m_disc, 0).discards) == 1 and
        List.contains(get_seat(m_cpu, 0).discards, 26) and
        List.len(get_seat(m_cpu, 0).hand) == 13 and
        points_conserved(m_cpu) and
        m_ron.stage == RoundOver and
        m_ron.wins == 1 and
        m_pass.stage == NeedDraw and
        m_sh.shanghai_cleared == 1
}

# 38. Hidden information cannot leak: changing South's closed hand and
# the undealt wall (same public table) changes neither the hint, the
# chosen discard, nor the rendered view.
expect {
    m0 = init(0)
    east = get_seat(m0, 0)
    clean_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22, 26]
    m_a = { ..set_seat(m0, 0, { ..east, hand: clean_hand }), stage: NeedDiscard, last_draw: 26 }
    south = get_seat(m_a, 1)
    m_b1 = set_seat(m_a, 1, { ..south, hand: [33, 33, 33, 32, 32, 32, 31, 31, 31, 30, 30, 30, 29] })
    m_b = { ..m_b1, wall_full: List.map(m_b1.wall_full, |t| (t + 1) % 34) }
    hint_a = update(m_a, 1, "hint")
    hint_b = update(m_b, 1, "hint")
    pick_a = choose_hint_discard(m_a)
    pick_b = choose_hint_discard(m_b)
    hint_a.notice == hint_b.notice and
        view(m_a) == view(m_b) and
        pick_a.idx == pick_b.idx and
        pick_a.tile == pick_b.tile and
        pick_a.waits == pick_b.waits and
        pick_a.ukeire == pick_b.ukeire
}

# 39. View declares a stage-sensitive button row, a goal/leader line,
# and a danger line naming riichi opponents and genbutsu-safe tiles.
expect {
    m0 = init(0)
    v_draw = view(m0)
    v_discard = view(update(m0, 1, "draw"))
    v_claim = view({ ..m0, stage: ClaimOffer({ tile: 3, from_seat: 2, can_ron: Bool.True, can_pon: Bool.False, can_chi: Bool.False, next_seat: 3 }) })
    v_over = view({ ..m0, stage: RoundOver })
    leader_m = { ..m0, points: [20000, 30000, 25000, 25000] }
    east = get_seat(m0, 0)
    south = get_seat(m0, 1)
    clean_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22, 26]
    danger_m = set_seat(
        set_seat(m0, 0, { ..east, hand: clean_hand }),
        1,
        { ..south, riichi: Bool.True, discards: [0] },
    )
    v_danger = view({ ..danger_m, stage: NeedDiscard, last_draw: 26 })
    hint_danger = update({ ..danger_m, stage: NeedDiscard, last_draw: 26 }, 1, "hint")
    Str.contains(v_draw, "Buttons: draw | hint | cpu | hand") and
        Str.contains(v_discard, "Buttons: discard ") and
        Str.contains(v_claim, "Buttons: ron | pass | hint | cpu | help") and
        Str.contains(v_over, "Buttons: next | verify | hint | help") and
        !Str.contains(v_draw, "[Buttons:") and
        Str.contains(v_discard, "8:") and
        Str.contains(v_draw, "Goal: lead after R4") and
        Str.contains(v_draw, "Leader: East 25000") and
        Str.contains(view(leader_m), "Leader: South 30000") and
        Str.contains(view(leader_m), "(gap 10000)") and
        Str.contains(v_danger, "Danger: South in RIICHI") and
        Str.contains(v_danger, "safe: 1m") and
        Str.contains(hint_danger.notice, "DANGER vs riichi") and
        List.all([v_draw, v_discard, v_claim, v_over, v_danger], |v| !has_escape(v) and max_line_len(v) <= 78)
}

# 40. 'rematch' after round over deals the next round keeping points;
# 'next' mid-round is rejected (no redeal farming). Snapshot replay of the new
# hint/cpu verbs round-trips under the unchanged RM1 format.
expect {
    m0 = { ..init(7), stage: RoundOver, points: [30000, 20000, 25000, 25000] }
    m1 = update(m0, 1, "rematch")
    m_left = update(init(7), 1, "next")
    played = play(init(42), ["hint", "cpu", "hint", "cpu", "hint", "cpu"])
    m1.round == 2 and
        m1.stage == NeedDraw and
        m1.mode == Riichi and
        m1.points == [30000, 20000, 25000, 25000] and
        points_conserved(m1) and
        m_left.round == 1 and m_left.stage == NeedDraw and
        Str.starts_with(m_left.notice, "!") and
        Str.starts_with(snapshot(played), "RM1:") and
        same_model(restore(snapshot(played)), played)
}

# 41. Invalid input is loud ("! ..."), changes no gameplay state, and is
# not taped: extra args, wrong-mode verbs, bad chi low tile, empty input.
expect {
    m0 = play(init(3), ["draw"])
    bad = play(m0, ["draw now", "pair 1 2", "undo", "discard 1 2", "chi 9z", "frobnicate", ""])
    sh = update(init(3), 1, "mode shanghai")
    bad_sh = play(sh, ["pon", "tsumo", "pass 1 2", "pair 1", "mode riichi x"])
    get_seat(bad, 0).hand == get_seat(m0, 0).hand and
        bad.stage == m0.stage and
        bad.points == m0.points and
        bad.command_log == m0.command_log and
        Str.starts_with(bad.notice, "!") and
        bad_sh.mode == Shanghai and
        bad_sh.shanghai_cleared == 0 and
        bad_sh.command_log == sh.command_log and
        Str.starts_with(bad_sh.notice, "!")
}

# 42. Hint/cpu are capped per round and cost score; cpu cannot
# auto-solve Shanghai (6 pairs max, then the cap bites).
expect {
    hinted = play(init(3), ["hint", "hint", "hint", "hint", "hint", "hint", "hint"])
    sh_cpu = play(update(init(21), 1, "mode shanghai"), ["cpu", "cpu", "cpu", "cpu", "cpu", "cpu", "cpu"])
    count_cmd_since_boundary(hinted, ["hint"]) == 6 and
        Str.contains(hinted.notice, "Hint cap") and
        hints_used_total(hinted) == 6 and
        sh_cpu.shanghai_cleared == 6 and
        Str.contains(sh_cpu.notice, "CPU cap") and
        score_of(sh_cpu) == 600 - 300
}

# 43. AI declares riichi when tenpai (danger becomes reachable), and
# East dealing into that riichi loses the round to completion.
expect {
    m0 = init(0)
    south = get_seat(m0, 1)
    south14 = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22, 26]
    m_ai = resolve_ai_discard(m0, 1, { ..south, hand: south14 })
    east = get_seat(m0, 0)
    tenpai13 = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22]
    staged = {
        ..set_seat(
            set_seat(m0, 0, { ..east, hand: [9, 13, 14, 15, 16, 17, 18, 19, 20, 21, 27, 28, 29, 30] }),
            1,
            { ..south, hand: tenpai13, riichi: Bool.True },
        ),
        stage: NeedDiscard,
        last_draw: 30,
        points: [25000, 24000, 25000, 25000],
        riichi_pot: 1000,
    }
    lost = update(staged, 1, "discard 1p")
    get_seat(m_ai, 1).riichi and
        get_i64(m_ai.points, 1) == 24000 and
        m_ai.riichi_pot >= 1000 and
        points_conserved(m_ai) and
        lost.stage == RoundOver and
        get_i64(lost.points, 0) < 25000 and
        get_i64(lost.points, 1) > 24000 and
        lost.riichi_pot == 0 and
        points_conserved(lost)
}

# 44. Match structure: grade at round 4, 'next' then starts a new match
# (points reset, record kept); escalation is announced in the view.
expect {
    m0 = { ..init(7), stage: RoundOver, round: 4, points: [40000, 20000, 20000, 20000], wins: 2, rounds_done: 4 }
    m1 = update(m0, 1, "next")
    r3 = view({ ..init(7), round: 3 })
    grade_of(m0) == "S" and
        Str.contains(view(m0), "Match over: grade S") and
        m1.round == 1 and
        m1.points == [25000, 25000, 25000, 25000] and
        m1.wins == 2 and
        m1.stage == NeedDraw and
        Str.contains(r3, "AI rons any winning discard") and
        Str.contains(records(m0), "\"grade\":\"S\"")
}

# 45. Reset/seed keep the career record and tape, so they cannot farm a
# clean record; reachable snapshots including reset/seed replay exactly.
expect {
    played = play(init(42), ["draw", "discard 1", "reset", "draw"])
    seeded = play(init(42), ["draw", "seed 5", "draw"])
    staged = { ..init(9), wins: 3, rounds_done: 5 }
    reset_staged = update(staged, 1, "reset")
    seed_staged = update(staged, 1, "seed 5")
    same_model(restore(snapshot(played)), played) and
        same_model(restore(snapshot(seeded)), seeded) and
        reset_staged.wins == 3 and reset_staged.rounds_done == 5 and
        seed_staged.wins == 3 and seed_staged.seed == 5 and
        reset_staged.points == [25000, 25000, 25000, 25000]
}

# 46. Shanghai: verbatim buttons, goal line, dead-board danger, and a
# no-help clear grades S while hint/cpu help lowers the grade.
expect {
    m0 = update(init(21), 1, "mode shanghai")
    v = view(m0)
    dead_tiles = List.map(m0.shanghai_tiles, |t| { ..t, removed: t.id > 1, kind: if t.id == 1 { 1 } else { 0 } })
    dead = view({ ..m0, shanghai_tiles: dead_tiles, shanghai_cleared: 17 })
    won = clear_all_shanghai(m0)
    Str.contains(v, "Buttons: hint | cpu | undo | mode riichi | help") and
        Str.contains(v, "Goal: clear all 18 pairs") and
        Str.contains(dead, "Danger: no free matching pair") and
        won.phase == "shanghai_won" and
        grade_of(won) == "S" and
        max_line_len(v) <= 78 and max_line_len(dead) <= 78
}

# 47. Win to completion through the declared buttons: the discard button
# names the exact tenpai discard, tsumo appears only when winning.
expect {
    m0 = init(0)
    east = get_seat(m0, 0)
    clean_hand = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22, 22, 26]
    staged = { ..set_seat(m0, 0, { ..east, hand: clean_hand }), stage: NeedDiscard, last_draw: 26 }
    win_hand = [1, 2, 3, 4, 5, 6, 10, 11, 12, 22, 23, 24, 11, 11]
    win_staged = { ..set_seat(m0, 0, { ..east, hand: win_hand }), stage: NeedDiscard, last_draw: 3 }
    won = update(win_staged, 1, "tsumo")
    Str.contains(view(staged), "Buttons: discard 14 | riichi | hint | cpu") and
        Str.contains(view(win_staged), "tsumo") and
        won.stage == RoundOver and
        won.wins == 1 and
        points_conserved(won) and
        max_line_len(view(staged)) <= 78
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = stdio_init(0)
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
