# Bulls and Cows: a deduction and code-breaking game with difficulty tiers,
# optional repeat-digit codes, a pure deduction ledger, limited positional hints,
# efficiency scoring with par targets, multi-round streak tracking, hotseat play,
# deterministic seeded daily challenges, last-guess danger warnings, conceding,
# and `climb`: escalating to the next tier after a win with the streak intact.
#
# Invariants:
# - Unrevealed secret digits never appear in view, layout, or records while a
#   round is in progress (only explicit `hint` positions or end-of-round reveal).
# - Invalid commands are rejected idempotently without mutating the model.
# - `restore(snapshot(m)) == m` holds for all reachable states, and legacy
#   `B1s...` / `B1c...` snapshots continue to restore cleanly.
import lib.RocNum
import lib.RocText
import primitives.Cohort

ModeSpec : {
    name : Str,
    code : Str,
    code_len : U64,
    max_guesses : U64,
    par : U64,
    max_hints : U64,
    base_score : U64,
}

Score : {
    bulls : U64,
    cows : U64,
}

Ledger : {
    confirmed : List(U64),
    possible : List(U64),
    eliminated : List(U64),
}

Model : {
    seed : U64,
    round_num : U64,
    daily_day : U64,
    mode : Str,
    allow_repeats : Bool,
    secret : Str,
    guesses : List(Str),
    hint_positions : List(U64),
    phase : Str,
    custom : Bool,
    is_replay : Bool,
    streak : U64,
    best_streak : U64,
    rounds_won : U64,
    rounds_played : U64,
    total_score : U64,
    last_score : U64,
    undos : U64,
    conceded : Bool,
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: view,
    }
}

hint_cost : U64
hint_cost = 150

undo_cost : U64
undo_cost = 75

par_bonus_per_guess : U64
par_bonus_per_guess = 120

par_penalty_per_guess : U64
par_penalty_per_guess = 90

streak_bonus_step : U64
streak_bonus_step = 75

streak_bonus_cap : U64
streak_bonus_cap = 375

## The list [0, 1, ..., n-1], built recursively.
range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

## Result.with_default does not exist in the pinned Roc nightly;
## this is the local equivalent.
with_default : Try(a, e), a -> a
with_default = |result, fallback| match result {
    Ok(value) => value
    Err(_) => fallback
}

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a > b { a - b } else { 0 }

repeat_str : Str, U64 -> Str
repeat_str = |s, n| if n == 0 { "" } else { "${s}${repeat_str(s, n - 1)}" }

pad_left : Str, U64, Str -> Str
pad_left = |s, width, ch| {
    len = List.len(Str.to_utf8(s))
    if len >= width { s } else { "${repeat_str(ch, width - len)}${s}" }
}

pad_right : Str, U64, Str -> Str
pad_right = |s, width, ch| {
    len = List.len(Str.to_utf8(s))
    if len >= width { s } else { "${s}${repeat_str(ch, width - len)}" }
}

pad2 : U64 -> Str
pad2 = |n| RocText.zero_pad(n, 2)

slice_from : Str, U64 -> Str
slice_from = |text, count| Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), count))

is_space_byte : U8 -> Bool
is_space_byte = |b| b == 32 or b == 9 or b == 13 or b == 10

reverse_bytes : List(U8) -> List(U8)
reverse_bytes = |bytes| {
    len = List.len(bytes)
    List.fold(range_list(len), [], |acc, i|
        match List.get(bytes, len - 1 - i) {
            Ok(b) => List.append(acc, b)
            Err(_) => acc
        })
}

trim_spaces : Str -> Str
trim_spaces = |text| {
    bytes = Str.to_utf8(text)
    trimmed_left = drop_leading_spaces(bytes)
    trimmed_rev = drop_leading_spaces(reverse_bytes(trimmed_left))
    Str.from_utf8_lossy(reverse_bytes(trimmed_rev))
}

drop_leading_spaces : List(U8) -> List(U8)
drop_leading_spaces = |bytes|
    match List.get(bytes, 0) {
        Ok(b) => if is_space_byte(b) { drop_leading_spaces(List.drop_first(bytes, 1)) } else { bytes }
        Err(_) => []
    }

to_lower_ascii : Str -> Str
to_lower_ascii = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    Str.from_utf8_lossy(bytes)
}

## Difficulty metadata, adjusted when repeat digits are allowed.
mode_spec : Str, Bool -> ModeSpec
mode_spec = |mode, allow_repeats| {
    rep_guess = if allow_repeats { 1 } else { 0 }
    if mode == "hard" {
        {
            name: "hard",
            code: "h",
            code_len: 5,
            max_guesses: 11 + rep_guess,
            par: 8 + rep_guess,
            max_hints: 3,
            base_score: if allow_repeats { 1750 } else { 1500 },
        }
    } else if mode == "master" {
        {
            name: "master",
            code: "m",
            code_len: 6,
            max_guesses: 13 + rep_guess,
            par: 10 + rep_guess,
            max_hints: 4,
            base_score: if allow_repeats { 2500 } else { 2200 },
        }
    } else {
        {
            name: "classic",
            code: "c",
            code_len: 4,
            max_guesses: 9 + rep_guess,
            par: 6 + rep_guess,
            max_hints: 2,
            base_score: if allow_repeats { 1200 } else { 1000 },
        }
    }
}

mode_from_code : Str -> Try(Str, Str)
mode_from_code = |code|
    if code == "c" { Ok("classic") }
    else if code == "h" { Ok("hard") }
    else if code == "m" { Ok("master") }
    else { Err("bad_mode") }

parse_mode_name : Str -> Try(Str, Str)
parse_mode_name = |name|
    if name == "classic" or name == "hard" or name == "master" { Ok(name) } else { Err("bad_mode") }

## Deterministic linear congruential stream (61*rng + 1723 mod 10000).
advance : U64 -> U64
advance = |rng| (61 * rng + 1723) % 10000

## Digit pool annotated as U64 so literals do not default to Dec.
digit_pool : List(U64)
digit_pool = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]

## Deal a code of `code_len` digits from `seed`.
## With `allow_repeats == False`, digits are drawn without replacement so
## Classic seed 0 yields "3572" (exact compatibility with the original game).
deal_code : U64, U64, Bool -> Str
deal_code = |seed, code_len, allow_repeats| {
    dealt = List.fold(range_list(code_len), { pool: digit_pool, rng: seed % 10000, out: "" }, |acc, _i| {
        rng = advance(acc.rng)
        pool_len = List.len(acc.pool)
        idx = if pool_len == 0 { 0 } else { rng % pool_len }
        picked = List.get(acc.pool, idx) |> with_default(0)
        next_pool = if allow_repeats { acc.pool } else { List.keep_if(acc.pool, |d| d != picked) }
        { pool: next_pool, rng, out: "${acc.out}${picked.to_str()}" }
    })
    dealt.out
}

## Derive the deterministic seed for a round number and mode configuration.
round_seed : U64, U64, Str, Bool -> U64
round_seed = |base_seed, round_num, mode, allow_repeats|
    if round_num == 0 and mode == "classic" and !allow_repeats {
        base_seed
    } else {
        mode_offset = if mode == "hard" { 311 } else if mode == "master" { 677 } else { 0 }
        rep_offset = if allow_repeats { 199 } else { 0 }
        (base_seed + 7919 * round_num + mode_offset + rep_offset) % 100000
    }

## Derive a deterministic seed for a YYYYMMDD daily challenge date.
daily_seed : U64, Str, Bool -> U64
daily_seed = |day_num, mode, allow_repeats| {
    mode_offset = if mode == "hard" { 401 } else if mode == "master" { 829 } else { 0 }
    rep_offset = if allow_repeats { 251 } else { 0 }
    ((day_num % 100000000) * 265443 + 1723 + mode_offset + rep_offset) % 100000
}

parse_daily_day : Str -> Try(U64, Str)
parse_daily_day = |raw| {
    compact = Str.from_utf8_lossy(List.keep_if(Str.to_utf8(raw), |b| b != 45))
    bytes = Str.to_utf8(compact)
    all_digits = List.fold(bytes, Bool.True, |ok, b| ok and b >= 48 and b <= 57)
    if List.len(bytes) != 8 or !all_digits {
        Err("bad_day")
    } else {
        day_num = U64.from_str(compact) |> with_default(0)
        year = day_num / 10000
        month = (day_num / 100) % 100
        day = day_num % 100
        if year >= 1970 and year <= 2999 and month >= 1 and month <= 12 and day >= 1 and day <= 31 {
            Ok(day_num)
        } else {
            Err("bad_day")
        }
    }
}

## A real date in 2026 for a seed: the day of the year is split into a month
## and a day, so the date can be shown, shared and saved.
default_daily_day : U64 -> U64
default_daily_day = |seed| {
    split = List.fold([31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31], { month: 1, left: seed % 365, found: Bool.False }, |acc, days|
        if acc.found or acc.left < days { { ..acc, found: Bool.True } }
        else { { month: acc.month + 1, left: acc.left - days, found: Bool.False } })
    20260000 + split.month * 100 + split.left + 1
}

format_day : U64 -> Str
format_day = |day_num| {
    year = day_num / 10000
    month = (day_num / 100) % 100
    day = day_num % 100
    "${year.to_str()}-${pad2(month)}-${pad2(day)}"
}

## Count occurrences of byte `target` inside `bytes`.
count_byte : List(U8), U8 -> U64
count_byte = |bytes, target|
    List.fold(bytes, 0, |n, b| if b == target { n + 1 } else { n })

## Validate a candidate code against length, ASCII digits, and repeat policy.
valid_code_for : Str, U64, Bool -> Bool
valid_code_for = |text, expected_len, allow_repeats| {
    bytes = Str.to_utf8(text)
    all_digits = List.fold(bytes, Bool.True, |ok, b| ok and b >= 48 and b <= 57)
    if List.len(bytes) != expected_len or !all_digits {
        Bool.False
    } else if allow_repeats {
        Bool.True
    } else {
        distinct = List.fold(bytes, [], |acc, b| if List.contains(acc, b) { acc } else { List.append(acc, b) })
        List.len(distinct) == expected_len
    }
}

## Classic 4-digit distinct validator kept for clarity and tests.
valid_code : Str -> Bool
valid_code = |text| valid_code_for(text, 4, Bool.False)

digit_to_byte : U64 -> U8
digit_to_byte = |d| match d {
    0 => 48
    1 => 49
    2 => 50
    3 => 51
    4 => 52
    5 => 53
    6 => 54
    7 => 55
    8 => 56
    _ => 57
}

byte_to_digit : U8 -> U64
byte_to_digit = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

## Multiset-accurate Bulls and Cows scoring (handles both unique and repeat digits).
score_of : Str, Str -> Score
score_of = |secret, guess| {
    secret_bytes = Str.to_utf8(secret)
    guess_bytes = Str.to_utf8(guess)
    len = RocNum.min_u64(List.len(secret_bytes), List.len(guess_bytes))
    bulls = List.fold(range_list(len), 0, |n, i|
        if (List.get(secret_bytes, i) |> with_default(0)) == (List.get(guess_bytes, i) |> with_default(1)) {
            n + 1
        } else {
            n
        })
    total_matches = List.fold(digit_pool, 0, |acc, d| {
        byte = digit_to_byte(d)
        acc + RocNum.min_u64(count_byte(secret_bytes, byte), count_byte(guess_bytes, byte))
    })
    { bulls, cows: RocNum.sub_floor(total_matches, bulls) }
}

digit_at : Str, U64 -> U64
digit_at = |code, idx| {
    b = List.get(Str.to_utf8(code), idx) |> with_default(48)
    byte_to_digit(b)
}

distinct_digits_of : Str -> List(U64)
distinct_digits_of = |code|
    List.fold(Str.to_utf8(code), [], |acc, b| {
        d = byte_to_digit(b)
        if List.contains(acc, d) { acc } else { List.append(acc, d) }
    })

add_unique : List(U64), U64 -> List(U64)
add_unique = |items, val| if List.contains(items, val) { items } else { List.append(items, val) }

merge_unique : List(U64), List(U64) -> List(U64)
merge_unique = |base, extra| List.fold(extra, base, |acc, v| add_unique(acc, v))

## Pure deduction ledger derived solely from guesses, their scores, and any
## positions revealed by explicit `hint` commands. Never reads unhinted secret digits.
deduce_ledger : Model -> Ledger
deduce_ledger = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    scored = List.map(m.guesses, |g| { guess: g, score: score_of(m.secret, g), digits: distinct_digits_of(g) })
    hint_digits = List.fold(m.hint_positions, [], |acc, pos| add_unique(acc, digit_at(m.secret, pos)))

    # Pass 1: direct eliminations (0-match guesses) and direct confirmations (hints, mono-digit hits).
    elim0 = List.fold(scored, [], |acc, entry|
        if entry.score.bulls + entry.score.cows == 0 {
            merge_unique(acc, entry.digits)
        } else if !m.allow_repeats and entry.score.bulls + entry.score.cows == spec.code_len {
            missing = List.keep_if(digit_pool, |d| !List.contains(entry.digits, d))
            merge_unique(acc, missing)
        } else {
            acc
        })
    conf0 = List.fold(scored, hint_digits, |acc, entry|
        if List.len(entry.digits) == 1 and entry.score.bulls > 0 {
            merge_unique(acc, entry.digits)
        } else {
            acc
        })

    # Pass 2: in unique-digit mode, if remaining non-eliminated digits in a guess
    # equal bulls + cows, every remaining digit in that guess is confirmed.
    conf1 =
        if m.allow_repeats {
            conf0
        } else {
            List.fold(scored, conf0, |acc, entry| {
                matches = entry.score.bulls + entry.score.cows
                rem = List.keep_if(entry.digits, |d| !List.contains(elim0, d))
                if matches > 0 and List.len(rem) == matches { merge_unique(acc, rem) } else { acc }
            })
        }

    # Pass 3: in unique-digit mode, once code_len digits are confirmed, all others are eliminated.
    elim1 =
        if !m.allow_repeats and List.len(conf1) >= spec.code_len {
            merge_unique(elim0, List.keep_if(digit_pool, |d| !List.contains(conf1, d)))
        } else {
            elim0
        }

    confirmed = List.keep_if(digit_pool, |d| List.contains(conf1, d))
    eliminated = List.keep_if(digit_pool, |d| List.contains(elim1, d) and !List.contains(conf1, d))
    possible = List.keep_if(digit_pool, |d| !List.contains(confirmed, d) and !List.contains(eliminated, d))
    { confirmed, possible, eliminated }
}

## Choose the next position to reveal for a `hint` command deterministically.
## Prefers unrevealed positions not yet matched as a bull in previous guesses.
pick_hint_position : Model -> Try(U64, Str)
pick_hint_position = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    if List.len(m.hint_positions) >= spec.max_hints {
        Err("no_hints")
    } else {
        candidates = List.keep_if(range_list(spec.code_len), |pos| !List.contains(m.hint_positions, pos))
        if List.len(candidates) == 0 {
            Err("all_revealed")
        } else {
            unmatched = List.keep_if(candidates, |pos| {
                target = digit_at(m.secret, pos)
                !List.any(m.guesses, |g| digit_at(g, pos) == target)
            })
            pool = if List.len(unmatched) > 0 { unmatched } else { candidates }
            start = (m.seed + List.len(m.hint_positions)) % List.len(pool)
            Ok(List.get(pool, start) |> with_default(0))
        }
    }
}

## Calculate score earned on a win, accounting for par delta, hints, and streak.
round_score : Model, U64, U64 -> U64
round_score = |m, guesses_used, streak_after| {
    spec = mode_spec(m.mode, m.allow_repeats)
    par_adj =
        if guesses_used <= spec.par {
            spec.base_score + (spec.par - guesses_used) * par_bonus_per_guess
        } else {
            RocNum.sub_floor(spec.base_score, (guesses_used - spec.par) * par_penalty_per_guess)
        }
    hint_pen = List.len(m.hint_positions) * hint_cost + m.undos * undo_cost
    streak_bonus =
        if streak_after <= 1 {
            0
        } else {
            RocNum.min_u64((streak_after - 1) * streak_bonus_step, streak_bonus_cap)
        }
    RocNum.max_u64(100, RocNum.sub_floor(par_adj + streak_bonus, hint_pen))
}

rating_label : Model -> Str
rating_label = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    n = List.len(m.guesses)
    if n == 1 { "MIRACLE" }
    else if n + 2 <= spec.par { "MASTERMIND" }
    else if n <= spec.par { "ON PAR" }
    else if n <= spec.par + 2 { "SOLID" }
    else { "CLUTCH" }
}

ClimbTarget : {
    mode : Str,
    allow_repeats : Bool,
    label : Str,
}

## The next rung up the difficulty ladder: classic -> hard -> master ->
## master with repeat digits (the top rung, where climb is refused).
## Repeat policy carries across tier steps so a repeats player stays one.
climb_target : Model -> Try(ClimbTarget, Str)
climb_target = |m|
    if m.mode == "classic" {
        Ok({ mode: "hard", allow_repeats: m.allow_repeats, label: "HARD" })
    } else if m.mode == "hard" {
        Ok({ mode: "master", allow_repeats: m.allow_repeats, label: "MASTER" })
    } else if !m.allow_repeats {
        Ok({ mode: "master", allow_repeats: Bool.True, label: "MASTER (repeats)" })
    } else {
        Err("top_rung")
    }

## Session grade from scored rounds. S needs a real sample (3+ rounds at
## 90%+); a single win is an A, a single loss an F, no rounds no grade.
session_grade : Model -> Str
session_grade = |m|
    if m.rounds_played == 0 {
        "-"
    } else {
        pct = m.rounds_won * 100 / m.rounds_played
        if m.rounds_played >= 3 and pct >= 90 { "S" }
        else if pct >= 75 { "A" }
        else if pct >= 60 { "B" }
        else if pct >= 40 { "C" }
        else if pct >= 20 { "D" }
        else { "F" }
    }

## Canonicalise a typed code: "35 72", "35-72" and "3572" are the same guess.
compact_code : Str -> Str
compact_code = |text| Str.from_utf8_lossy(List.keep_if(Str.to_utf8(text), |b| b != 32 and b != 45 and b != 9))

init : U64 -> Model
init = |seed| {
    seed,
    round_num: 0,
    daily_day: 0,
    mode: "classic",
    allow_repeats: Bool.False,
    secret: deal_code(seed, 4, Bool.False),
    guesses: [],
    hint_positions: [],
    phase: "in_progress",
    custom: Bool.False,
    is_replay: Bool.False,
    streak: 0,
    best_streak: 0,
    rounds_won: 0,
    rounds_played: 0,
    total_score: 0,
    last_score: 0,
    undos: 0,
    conceded: Bool.False,
    difficulty: "normal",
}

start_fresh_round : Model, U64, U64, Str, Bool -> Model
start_fresh_round = |m, next_round_num, next_daily, next_mode, next_repeats| {
    spec = mode_spec(next_mode, next_repeats)
    next_secret =
        if next_daily > 0 {
            deal_code(daily_seed(next_daily, next_mode, next_repeats), spec.code_len, next_repeats)
        } else {
            deal_code(round_seed(m.seed, next_round_num, next_mode, next_repeats), spec.code_len, next_repeats)
        }
    {
        ..m,
        round_num: next_round_num,
        daily_day: next_daily,
        mode: next_mode,
        allow_repeats: next_repeats,
        secret: next_secret,
        guesses: [],
        hint_positions: [],
        phase: "in_progress",
        custom: Bool.False,
        is_replay: Bool.False,
        last_score: 0,
        undos: 0,
        conceded: Bool.False,
    }
}

apply_guess : Model, Str -> Model
apply_guess = |m, guess| {
    spec = mode_spec(m.mode, m.allow_repeats)
    guesses = List.append(m.guesses, guess)
    if guess == m.secret {
        if m.is_replay or m.custom {
            { ..m, guesses, phase: "won", last_score: 0 }
        } else {
            new_streak = m.streak + 1
            earned = round_score(m, List.len(guesses), new_streak)
            {
                ..m,
                guesses,
                phase: "won",
                streak: new_streak,
                best_streak: RocNum.max_u64(m.best_streak, new_streak),
                rounds_won: m.rounds_won + 1,
                rounds_played: m.rounds_played + 1,
                total_score: m.total_score + earned,
                last_score: earned,
            }
        }
    } else if List.len(guesses) >= spec.max_guesses {
        if m.is_replay or m.custom {
            { ..m, guesses, phase: "lost", last_score: 0 }
        } else {
            {
                ..m,
                guesses,
                phase: "lost",
                streak: 0,
                rounds_played: m.rounds_played + 1,
                last_score: 0,
            }
        }
    } else {
        { ..m, guesses, phase: "in_progress" }
    }
}

## Leaving a scored round mid-play forfeits it: streak resets and the round
## counts as played. Every round-abandoning command routes through here so
## mode/daily/repeats/set cannot evade a loss or preserve a streak.
abandon : Model -> Model
abandon = |m|
    if m.phase == "in_progress" and List.len(m.guesses) > 0 and !m.is_replay and !m.custom {
        { ..m, streak: 0, rounds_played: m.rounds_played + 1 }
    } else {
        m
    }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, raw| {
    cmd = trim_spaces(raw)
    lower = to_lower_ascii(cmd)
    spec = mode_spec(m.mode, m.allow_repeats)
    if lower == "reset" {
        if m.custom {
            { ..m, guesses: [], hint_positions: [], phase: "in_progress", is_replay: m.is_replay or m.phase != "in_progress", last_score: 0, undos: 0, conceded: Bool.False }
        } else {
            was_finished = m.phase != "in_progress"
            { ..m, guesses: [], hint_positions: [], phase: "in_progress", is_replay: m.is_replay or was_finished, last_score: 0, undos: 0, conceded: Bool.False }
        }
    } else if lower == "next" or lower == "new" {
        start_fresh_round(abandon(m), m.round_num + 1, 0, m.mode, m.allow_repeats)
    } else if lower == "undo" {
        if m.phase != "in_progress" or List.is_empty(m.guesses) {
            m
        } else {
            { ..m, guesses: List.drop_last(m.guesses, 1), undos: m.undos + 1 }
        }
    } else if lower == "climb" or lower == "level up" or lower == "harder" {
        # Escalation is earned: only a won round climbs, and the streak (and
        # its growing bonus) carries into the harder tier. The finished
        # round was already counted, so no abandon/forfeit applies here.
        if m.phase != "won" {
            m
        } else {
            match climb_target(m) {
                Ok(target) => start_fresh_round(m, m.round_num + 1, 0, target.mode, target.allow_repeats)
                Err(_) => m
            }
        }
    } else if lower == "concede" or lower == "give up" or lower == "give-up" or lower == "surrender" {
        # Conceding reveals the code and ends the round as a loss. In a
        # scored round it counts as played and resets the streak even with
        # no guesses made, so peek-then-concede cannot preserve a streak;
        # `next` afterwards does not count it a second time (abandon only
        # fires mid-round), and `reset` afterwards is an unscored replay.
        if m.phase != "in_progress" {
            m
        } else if m.is_replay or m.custom {
            { ..m, phase: "lost", conceded: Bool.True, last_score: 0 }
        } else {
            { ..m, phase: "lost", conceded: Bool.True, streak: 0, rounds_played: m.rounds_played + 1, last_score: 0 }
        }
    } else if lower == "hint" {
        if m.phase != "in_progress" {
            m
        } else {
            match pick_hint_position(m) {
                Ok(pos) => { ..m, hint_positions: List.append(m.hint_positions, pos) }
                Err(_) => m
            }
        }
    } else if lower == "classic" or lower == "hard" or lower == "master" {
        start_fresh_round(abandon(m), m.round_num + 1, 0, lower, m.allow_repeats)
    } else if Str.starts_with(lower, "mode ") {
        arg = trim_spaces(slice_from(lower, 5))
        match parse_mode_name(arg) {
            Ok(next_mode) => start_fresh_round(abandon(m), m.round_num + 1, 0, next_mode, m.allow_repeats)
            Err(_) => m
        }
    } else if lower == "repeats on" or lower == "allow-repeats on" {
        start_fresh_round(abandon(m), m.round_num + 1, 0, m.mode, Bool.True)
    } else if lower == "repeats off" or lower == "allow-repeats off" {
        start_fresh_round(abandon(m), m.round_num + 1, 0, m.mode, Bool.False)
    } else if lower == "allow-repeats" or lower == "repeats" {
        start_fresh_round(abandon(m), m.round_num + 1, 0, m.mode, !m.allow_repeats)
    } else if lower == "daily" {
        day = default_daily_day(m.seed)
        fresh = start_fresh_round(abandon(m), m.round_num, day, m.mode, m.allow_repeats)
        if m.daily_day == day and m.phase != "in_progress" { { ..fresh, is_replay: Bool.True } } else { fresh }
    } else if Str.starts_with(lower, "daily ") {
        arg = trim_spaces(slice_from(lower, 6))
        match parse_daily_day(arg) {
            Ok(day) => {
                fresh = start_fresh_round(abandon(m), m.round_num, day, m.mode, m.allow_repeats)
                if m.daily_day == day and m.phase != "in_progress" { { ..fresh, is_replay: Bool.True } } else { fresh }
            }
            Err(_) => m
        }
    } else if Str.starts_with(lower, "set ") {
        code = compact_code(trim_spaces(slice_from(cmd, 4)))
        if valid_code_for(code, spec.code_len, m.allow_repeats) {
            { ..abandon(m), secret: code, guesses: [], hint_positions: [], phase: "in_progress", custom: Bool.True, daily_day: 0, is_replay: Bool.False, last_score: 0, undos: 0, conceded: Bool.False }
        } else {
            m
        }
    } else if Str.starts_with(lower, "guess ") {
        code = compact_code(trim_spaces(slice_from(cmd, 6)))
        if m.phase != "in_progress" or !valid_code_for(code, spec.code_len, m.allow_repeats) {
            m
        } else {
            apply_guess(m, code)
        }
    } else if m.phase != "in_progress" or !valid_code_for(compact_code(cmd), spec.code_len, m.allow_repeats) {
        m
    } else {
        apply_guess(m, compact_code(cmd))
    }
}

wants : Model -> Str
wants = |_m| "{}"

marker_bar : Score, U64 -> Str
marker_bar = |score, code_len| {
    misses = RocNum.sub_floor(code_len, score.bulls + score.cows)
    "${repeat_str("X", score.bulls)}${repeat_str("o", score.cows)}${repeat_str(".", misses)}"
}

history_table : Model -> Str
history_table = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    if List.len(m.guesses) == 0 {
        "  (no guesses yet)\n"
    } else {
        header = "  #   ${pad_right("Guess", 8, " ")}Bulls  Cows  Marks\n  --  ------  -----  ----  ${repeat_str("-", spec.code_len)}\n"
        rows = List.fold(range_list(List.len(m.guesses)), "", |s, i| {
            guess = List.get(m.guesses, i) |> with_default("")
            sc = score_of(m.secret, guess)
            num = pad_left((i + 1).to_str(), 2, "0")
            gcol = pad_right(guess, 8, " ")
            bcol = pad_left(sc.bulls.to_str(), 3, " ")
            ccol = pad_left(sc.cows.to_str(), 4, " ")
            "${s}  ${num}  ${gcol}${bcol}    ${ccol}  ${marker_bar(sc, spec.code_len)}\n"
        })
        "${header}${rows}"
    }
}

format_digit_list : List(U64) -> Str
format_digit_list = |digits|
    if List.len(digits) == 0 {
        "-"
    } else {
        List.fold(range_list(List.len(digits)), "", |s, i| {
            d = List.get(digits, i) |> with_default(0)
            if i == 0 { d.to_str() } else { "${s} ${d.to_str()}" }
        })
    }

code_mask : Model -> Str
code_mask = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    List.fold(range_list(spec.code_len), "", |s, i| {
        token =
            if m.phase != "in_progress" or List.contains(m.hint_positions, i) {
                digit_at(m.secret, i).to_str()
            } else {
                "_"
            }
        if i == 0 { token } else { "${s} ${token}" }
    })
}

mode_badge : Model -> Str
mode_badge = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    label = if m.mode == "hard" { "HARD" } else if m.mode == "master" { "MASTER" } else { "CLASSIC" }
    kind = if m.allow_repeats { "r" } else { "u" }
    daily = if m.daily_day > 0 { " [DAILY ${format_day(m.daily_day)}]" } else { "" }
    hotseat = if m.custom { " [HOTSEAT]" } else { "" }
    replay = if m.is_replay { " [REPLAY]" } else { "" }
    "[${label} ${spec.code_len.to_str()}${kind}]${daily}${hotseat}${replay}"
}

ledger_section : Model -> Str
ledger_section = |m| {
    ledger = deduce_ledger(m)
    "Ledger (+${List.len(ledger.confirmed).to_str()} confirmed | ?${List.len(ledger.possible).to_str()} possible | X${List.len(ledger.eliminated).to_str()} eliminated)\n  [+] ${format_digit_list(ledger.confirmed)}\n  [?] ${format_digit_list(ledger.possible)}\n  [X] ${format_digit_list(ledger.eliminated)}\n"
}

## Endgame danger, derived from guesses left: the last guess and the
## two-left warning are called out explicitly, and once par is reached
## the per-guess over-par cost is quoted before it is paid.
danger_note : Model -> Str
danger_note = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    used = List.len(m.guesses)
    remaining = sat_sub(spec.max_guesses, used)
    if remaining == 1 {
        if m.streak > 0 {
            " | !! LAST GUESS: miss and your ${m.streak.to_str()}-win streak ends !!"
        } else {
            " | !! LAST GUESS: miss and the round is lost !!"
        }
    } else if remaining == 2 {
        " | Warning: only 2 guesses left"
    } else if used >= spec.par {
        " | Past par: each extra guess costs ${par_penalty_per_guess.to_str()} pts"
    } else {
        ""
    }
}

status_line : Model -> Str
status_line = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    used = List.len(m.guesses)
    hints_used = List.len(m.hint_positions)
    session_note =
        if m.rounds_played > 0 {
            " | Session ${m.rounds_won.to_str()}/${m.rounds_played.to_str()} (grade ${session_grade(m)})"
        } else {
            ""
        }
    if m.phase == "won" {
        score_note = if m.is_replay { "replay (unscored)" } else { "+${m.last_score.to_str()} pts" }
        climb_note =
            match climb_target(m) {
                Ok(target) => " | Climb available: ${target.label}"
                Err(_) => " | Top rung reached"
            }
        "Won in ${used.to_str()}/${spec.max_guesses.to_str()} guesses (Par ${spec.par.to_str()})! Rating: ${rating_label(m)} | ${score_note} | The code was ${m.secret}${session_note}${climb_note}"
    } else if m.phase == "lost" {
        if m.conceded {
            "Conceded after ${used.to_str()}/${spec.max_guesses.to_str()} guesses. The code was ${m.secret}${session_note}"
        } else {
            "Out of guesses (${used.to_str()}/${spec.max_guesses.to_str()}). The code was ${m.secret}${session_note}"
        }
    } else {
        hint_note = if hints_used >= spec.max_hints { " (max)" } else { "" }
        "Guesses ${used.to_str()}/${spec.max_guesses.to_str()} (Par ${spec.par.to_str()}) | Hints ${hints_used.to_str()}/${spec.max_hints.to_str()}${hint_note} | Streak ${m.streak.to_str()} (Best ${m.best_streak.to_str()}) | Score ${m.total_score.to_str()} | Win next: ${round_score(m, used + 1, m.streak + 1).to_str()} pts${danger_note(m)}"
    }
}

# The illustrated table reads the first line starting with "Hint".
hint_line : Model -> Str
hint_line = |m| {
    if m.phase != "in_progress" {
        ""
    } else {
        spec = mode_spec(m.mode, m.allow_repeats)
        left = sat_sub(spec.max_hints, List.len(m.hint_positions))
        clues = List.fold(m.hint_positions, "", |acc, pos|
            "${acc} Position ${(pos + 1).to_str()} is ${digit_at(m.secret, pos).to_str()}."
        )
        "Hints: ${left.to_str()} left (-${hint_cost.to_str()} pts each).${clues}\n"
    }
}

view : Model -> Str
view = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    rep_word = if m.allow_repeats { "digits (repeats allowed)" } else { "distinct digits" }
    mask_line =
        if List.len(m.hint_positions) > 0 or m.phase != "in_progress" {
            "Mask: ${code_mask(m)}\n"
        } else {
            ""
        }
    action_note =
        if m.phase == "in_progress" {
            " Type 'concede' to give up and reveal the code (counts as a loss)."
        } else if m.phase == "won" {
            match climb_target(m) {
                Ok(target) => " Type 'climb' to escalate to ${target.label} with your streak intact."
                Err(_) => ""
            }
        } else {
            ""
        }
    "BULLS AND COWS ${mode_badge(m)}\n${hint_line(m)}${mask_line}${history_table(m)}${ledger_section(m)}${status_line(m)}\nSend ${spec.code_len.to_str()} ${rep_word} to guess (or guess <code>). Commands: hint, undo, concede, climb, next, reset, set <code>, mode classic|hard|master, repeats on|off, daily [YYYY-MM-DD]. Type 'hint' to reveal a digit, Type 'undo' to take a guess back (-75 pts), Type 'next' for a fresh code.${action_note}"
}

layout : Model, U64, U64 -> Str
layout = |m, width, _height|
    if width < 64 {
        view(m)
    } else {
        rule = repeat_str("=", 62)
        sub = repeat_str("-", 62)
        spec = mode_spec(m.mode, m.allow_repeats)
        rep_word = if m.allow_repeats { "digits (repeats ok)" } else { "distinct digits" }
        mask_line =
            if List.len(m.hint_positions) > 0 or m.phase != "in_progress" {
                "Code Mask: ${code_mask(m)}\n${sub}\n"
            } else {
                ""
            }
        "${rule}\n  BULLS AND COWS  ${mode_badge(m)}\n${rule}\n${hint_line(m)}${mask_line}${history_table(m)}${sub}\n${ledger_section(m)}${sub}\n${status_line(m)}\nSend ${spec.code_len.to_str()} ${rep_word} | hint (-${hint_cost.to_str()} pts) | undo | concede | climb | next | reset | mode | repeats | daily\n${rule}"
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
    spec = mode_spec(m.mode, m.allow_repeats)
    rep_json = if m.allow_repeats { "true" } else { "false" }
    conceded_json = if m.conceded { "true" } else { "false" }
    outcome = m.phase
    summary = "Bulls and Cows ${m.mode} ${m.phase} after ${List.len(m.guesses).to_str()} guesses"
    result = "{\"app_id\":\"bulls-and-cows\",\"result_kind\":\"match\",\"players\":[\"guesser\"],\"outcome\":\"${outcome}\",\"summary\":\"${summary}\"}"
    "{\"guesses\":${List.len(m.guesses).to_str()},\"mode\":\"${m.mode}\",\"code_len\":${spec.code_len.to_str()},\"allow_repeats\":${rep_json},\"par\":${spec.par.to_str()},\"hints_used\":${List.len(m.hint_positions).to_str()},\"hints_max\":${spec.max_hints.to_str()},\"score\":${m.last_score.to_str()},\"total_score\":${m.total_score.to_str()},\"streak\":${m.streak.to_str()},\"best_streak\":${m.best_streak.to_str()},\"rounds_won\":${m.rounds_won.to_str()},\"rounds_played\":${m.rounds_played.to_str()},\"daily_day\":${m.daily_day.to_str()},\"conceded\":${conceded_json},\"grade\":\"${session_grade(m)}\",\"guesses_left\":${sat_sub(spec.max_guesses, List.len(m.guesses)).to_str()},\"app_result\":${result}}"
}

join_with_dot : List(Str) -> Str
join_with_dot = |items|
    List.fold(range_list(List.len(items)), "", |s, i| {
        item = List.get(items, i) |> with_default("")
        if i == 0 { item } else { "${s}.${item}" }
    })

join_u64_dot : List(U64) -> Str
join_u64_dot = |items| join_with_dot(List.map(items, |n| n.to_str()))

bool_bit : Bool -> Str
bool_bit = |b| if b { "1" } else { "0" }

parse_bool_bit : Str -> Try(Bool, Str)
parse_bool_bit = |s| if s == "1" { Ok(Bool.True) } else if s == "0" { Ok(Bool.False) } else { Err("bad_bool") }

## The 18-field B2 core written before the conceded flag existed; kept so
## restore can canonical-check legacy 17/18-field snapshots exactly.
snapshot_core : Model -> Str
snapshot_core = |m| {
    spec = mode_spec(m.mode, m.allow_repeats)
    guesses = join_with_dot(m.guesses)
    hints = join_u64_dot(m.hint_positions)
    "B2|${spec.code}|${bool_bit(m.allow_repeats)}|${bool_bit(m.custom)}|${bool_bit(m.is_replay)}|${m.seed.to_str()}|${m.round_num.to_str()}|${m.daily_day.to_str()}|${m.secret}|${guesses}|${hints}|${m.streak.to_str()}|${m.best_streak.to_str()}|${m.rounds_won.to_str()}|${m.rounds_played.to_str()}|${m.total_score.to_str()}|${m.last_score.to_str()}|${m.undos.to_str()}"
}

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
id_raw_snapshot = |m| "${snapshot_core(m)}|${bool_bit(m.conceded)}"

play : Model, List(Str) -> Model
play = |start, moves| List.fold(moves, start, |m, move| update(m, 1, move))

restore_legacy : Str -> Model
restore_legacy = |text| {
    parts = Str.split_on(text, ":")
    if List.len(parts) != 2 {
        init(0)
    } else {
        head = List.get(parts, 0) |> with_default("")
        tail = List.get(parts, 1) |> with_default("")
        guesses = if tail == "" { [] } else { List.drop_first(Str.split_on(tail, "."), 1) }
        base =
            if Str.starts_with(head, "B1c") {
                code = slice_from(head, 3)
                if valid_code(code) { { ..init(0), secret: code, custom: Bool.True } } else { init(0) }
            } else if Str.starts_with(head, "B1s") {
                seed = U64.from_str(slice_from(head, 3)) |> with_default(999999)
                if seed > 100000 { init(0) } else { init(seed) }
            } else {
                init(0)
            }
        rebuilt = play(base, guesses)
        if rebuilt.guesses == guesses { rebuilt } else { init(0) }
    }
}

parse_hint_positions : Str, U64, U64 -> Try(List(U64), Str)
parse_hint_positions = |text, code_len, max_hints|
    if text == "" {
        Ok([])
    } else {
        tokens = Str.split_on(text, ".")
        parsed = List.fold(tokens, Ok([]), |acc, tok|
            match acc {
                Err(e) => Err(e)
                Ok(list) =>
                    match U64.from_str(tok) {
                        Err(_) => Err("bad_hint")
                        Ok(pos) =>
                            if pos >= code_len or List.contains(list, pos) {
                                Err("bad_hint")
                            } else {
                                Ok(List.append(list, pos))
                            }
                    }
            })
        match parsed {
            Ok(list) => if List.len(list) <= max_hints { Ok(list) } else { Err("too_many_hints") }
            Err(e) => Err(e)
        }
    }

restore_v2 : Str -> Model
restore_v2 = |text| {
    parts = Str.split_on(text, "|")
    if List.len(parts) != 17 and List.len(parts) != 18 and List.len(parts) != 19 {
        init(0)
    } else {
        get_p = |idx| List.get(parts, idx) |> with_default("")
        mode_res = mode_from_code(get_p(1))
        rep_res = parse_bool_bit(get_p(2))
        custom_res = parse_bool_bit(get_p(3))
        replay_res = parse_bool_bit(get_p(4))
        seed_res = U64.from_str(get_p(5))
        round_res = U64.from_str(get_p(6))
        daily_res = U64.from_str(get_p(7))
        secret = get_p(8)
        guesses_raw = get_p(9)
        hints_raw = get_p(10)
        streak_res = U64.from_str(get_p(11))
        best_res = U64.from_str(get_p(12))
        won_res = U64.from_str(get_p(13))
        played_res = U64.from_str(get_p(14))
        total_res = U64.from_str(get_p(15))
        last_res = U64.from_str(get_p(16))
        undos_res = if List.len(parts) >= 18 { U64.from_str(get_p(17)) } else { Ok(0) }
        conceded_res = if List.len(parts) == 19 { parse_bool_bit(get_p(18)) } else { Ok(Bool.False) }
        match (mode_res, rep_res, custom_res, replay_res, seed_res, round_res, daily_res, streak_res, best_res, won_res, played_res, total_res, last_res, undos_res, conceded_res) {
            (Ok(mode), Ok(allow_repeats), Ok(custom), Ok(is_replay), Ok(seed), Ok(round_num), Ok(daily_day), Ok(streak), Ok(best_streak), Ok(rounds_won), Ok(rounds_played), Ok(total_score), Ok(last_score), Ok(undos), Ok(conceded)) => {
                spec = mode_spec(mode, allow_repeats)
                guesses = if guesses_raw == "" { [] } else { Str.split_on(guesses_raw, ".") }
                guesses_ok = List.len(guesses) <= spec.max_guesses and List.all(guesses, |g| valid_code_for(g, spec.code_len, allow_repeats))
                hints_res = parse_hint_positions(hints_raw, spec.code_len, spec.max_hints)
                expected_secret_ok =
                    if custom {
                        valid_code_for(secret, spec.code_len, allow_repeats)
                    } else if daily_day > 0 {
                        (match parse_daily_day(daily_day.to_str()) { Ok(_) => Bool.True, Err(_) => Bool.False })
                        and secret == deal_code(daily_seed(daily_day, mode, allow_repeats), spec.code_len, allow_repeats)
                    } else {
                        secret == deal_code(round_seed(seed, round_num, mode, allow_repeats), spec.code_len, allow_repeats)
                    }
                phase =
                    if List.contains(guesses, secret) { "won" }
                    else if conceded or List.len(guesses) >= spec.max_guesses { "lost" }
                    else { "in_progress" }
                # Concede only fires mid-round, so a conceded snapshot with
                # the secret guessed or the guess budget spent is forged.
                conceded_ok = !conceded or (!List.contains(guesses, secret) and List.len(guesses) < spec.max_guesses)
                match hints_res {
                    Ok(hint_positions) => {
                        stats_ok = streak <= best_streak and rounds_won <= rounds_played
                        if expected_secret_ok and guesses_ok and stats_ok and conceded_ok {
                            rebuilt = {
                                seed,
                                round_num,
                                daily_day,
                                mode,
                                allow_repeats,
                                secret,
                                guesses,
                                hint_positions,
                                phase,
                                custom,
                                is_replay,
                                streak,
                                best_streak,
                                rounds_won,
                                rounds_played,
                                total_score,
                                last_score,
                                undos,
                                conceded,
                                difficulty: "normal",
                            }
                            # Exact canonical check at every vintage: 19-field
                            # current, 18-field pre-concede core, 17-field
                            # pre-undo (its core is the text plus "|0" undos).
                            canonical =
                                if List.len(parts) == 19 { snapshot(rebuilt) == text }
                                else if List.len(parts) == 18 { snapshot_core(rebuilt) == text }
                                else { snapshot_core(rebuilt) == "${text}|0" }
                            if canonical { rebuilt } else { init(0) }
                        } else {
                            init(0)
                        }
                    }
                    Err(_) => init(0)
                }
            }
            _ => init(0)
        }
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    if Str.starts_with(text, "B2|") {
        restore_v2(text)
    } else if Str.starts_with(text, "B1s") or Str.starts_with(text, "B1c") {
        restore_legacy(text)
    } else {
        init(0)
    }

# --- Expect Tests ---

## Hand-derived oracle for seed 0: the deal stream 1723, 6826, 8109, 6372
## picks digits 3, 5, 7, 2 from the shrinking pool.
expect init(0).secret == "3572"

## Classic scoring oracles
expect score_of("1234", "1243") == { bulls: 2, cows: 2 }
expect score_of("1234", "4321") == { bulls: 0, cows: 4 }
expect score_of("1234", "5678") == { bulls: 0, cows: 0 }
expect score_of("1234", "1235") == { bulls: 3, cows: 0 }
expect score_of("3572", "0123") == { bulls: 0, cows: 2 }

## Repeat-digit multiset scoring oracles
expect score_of("1123", "1111") == { bulls: 2, cows: 0 }
expect score_of("1123", "2114") == { bulls: 1, cows: 2 }
expect score_of("1122", "2211") == { bulls: 0, cows: 4 }
expect score_of("1234", "1111") == { bulls: 1, cows: 0 }
expect score_of("5555", "5505") == { bulls: 3, cows: 0 }
expect score_of("12123", "21213") == { bulls: 1, cows: 4 }

## Validation across difficulty tiers and repeat-digit policy
expect valid_code("1234") and !valid_code("1123") and !valid_code("123") and !valid_code("12a4") and !valid_code("12345")
expect valid_code_for("1123", 4, Bool.True) and !valid_code_for("1123", 4, Bool.False)
expect valid_code_for("12345", 5, Bool.False) and !valid_code_for("1234", 5, Bool.False)
expect valid_code_for("112233", 6, Bool.True) and !valid_code_for("112233", 6, Bool.False)

## Difficulty tiers: Classic (4), Hard (5), Master (6) + allow-repeats
expect {
    hard = update(init(7), 1, "mode hard")
    master = update(init(7), 1, "mode master")
    rep = update(init(7), 1, "allow-repeats on")
    hard.mode == "hard" and List.len(Str.to_utf8(hard.secret)) == 5 and mode_spec("hard", Bool.False).max_guesses == 11
    and master.mode == "master" and List.len(Str.to_utf8(master.secret)) == 6 and mode_spec("master", Bool.False).par == 10
    and rep.allow_repeats and valid_code_for(rep.secret, 4, Bool.True)
}

## Classic round-trip win, loss, hotseat, reset, and legacy restore
expect {
    won = update(init(0), 1, "3572")
    won.phase == "won" and won.streak == 1 and restore(snapshot(won)) == won
}
expect play(init(0), ["1123", "123", "abcd", "12345", "mode bogus", "daily bad"]) == init(0)
expect {
    lost = play(init(0), List.repeat("0123", 9))
    lost.phase == "lost" and List.len(lost.guesses) == 9 and update(lost, 1, "4567") == lost and restore(snapshot(lost)) == lost
}
expect {
    hotseat = play(init(0), ["set 9876", "9876"])
    hotseat.phase == "won" and hotseat.custom and hotseat.last_score == 0 and hotseat.streak == 0 and hotseat.rounds_won == 0 and restore(snapshot(hotseat)) == hotseat
}
expect update(play(init(0), ["set 9876"]), 1, "reset").secret == "9876"
expect restore("B1s0:.0123") == play(init(0), ["0123"]) and restore("junk") == init(0)

## Secret never leaks while in progress (view, layout, records)
expect !Str.contains(view(init(0)), "3572") and !Str.contains(layout(init(0), 80, 24), "3572") and !Str.contains(records(init(0)), "3572")
expect Str.contains(view(update(init(0), 1, "3572")), "3572")

## Hint budget, scoring cost, and snapshot round-trip
expect {
    m0 = init(0)
    m1 = update(m0, 1, "hint")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "hint")
    no_hint_win = update(m0, 1, m0.secret)
    two_hint_win = update(m2, 1, m2.secret)
    List.len(m1.hint_positions) == 1
    and List.len(m2.hint_positions) == 2
    and m3 == m2
    and no_hint_win.last_score == two_hint_win.last_score + 2 * hint_cost
    and restore(snapshot(m2)) == m2
    and Str.contains(view(m1), "Hints 1/2")
}

## Pure deduction ledger: elimination, confirmation, and zero-sum counts
expect {
    m = play(init(0), ["0146"]) # secret is 3572 -> 0 bulls, 0 cows!
    ledger = deduce_ledger(m)
    List.len(ledger.eliminated) == 4
    and List.len(ledger.confirmed) == 0
    and List.len(ledger.possible) == 6
    and List.contains(ledger.eliminated, 0) and List.contains(ledger.eliminated, 6)
}
expect {
    m = play(init(0), ["7532"]) # all 4 digits present -> confirms 2,3,5,7 and eliminates other 6
    ledger = deduce_ledger(m)
    ledger.confirmed == [2, 3, 5, 7] and List.len(ledger.eliminated) == 6 and List.len(ledger.possible) == 0
}

## Streak tracking across rounds, bonus scoring, reset-replay protection, and daily challenge
expect {
    r1 = update(init(0), 1, init(0).secret)
    r2_start = update(r1, 1, "next")
    r2 = update(r2_start, 1, r2_start.secret)
    r3_start = update(r2, 1, "next")
    r3_lost = play(r3_start, List.repeat(if r3_start.secret == "0123" { "4567" } else { "0123" }, 9))
    r1.streak == 1 and r1.last_score == 1600
    and r2.streak == 2 and r2.best_streak == 2 and r2.rounds_won == 2 and r2.last_score == 1675
    and r3_lost.streak == 0 and r3_lost.best_streak == 2 and r3_lost.rounds_played == 3
    and restore(snapshot(r2)) == r2
    and restore(snapshot(r3_lost)) == r3_lost
}
expect {
    d1 = update(init(1), 1, "daily 2026-12-19")
    d2 = update(init(99), 1, "daily 20261219")
    d1.daily_day == 20261219 and d1.secret == d2.secret and restore(snapshot(d1)) == d1
}
expect {
    won = update(init(0), 1, "3572")
    replayed = update(update(won, 1, "reset"), 1, "3572")
    replayed.is_replay and replayed.streak == 1 and replayed.total_score == won.total_score
}

## View/layout table rendering includes structured history columns and deduction ledger
expect {
    m = play(init(0), ["0123", "3572"])
    v = view(m)
    w = layout(m, 80, 24)
    Str.contains(v, "Bulls  Cows  Marks")
    and Str.contains(v, "0123")
    and Str.contains(v, "XXXX")
    and Str.contains(v, "Ledger")
    and Str.contains(w, "====")
    and layout(m, 40, 20) == v
}

## Hard, Master, and repeat-digit full round-trips with hints and snapshot/restore
expect {
    h0 = play(init(5), ["MODE HARD", "HINT"])
    h_won = update(h0, 1, h0.secret)
    m0 = play(init(9), ["master", "repeats on", "hint"])
    m_won = update(m0, 1, m0.secret)
    h_won.mode == "hard" and h_won.phase == "won" and List.len(h_won.hint_positions) == 1
    and restore(snapshot(h0)) == h0 and restore(snapshot(h_won)) == h_won
    and m_won.mode == "master" and m_won.allow_repeats and m_won.phase == "won"
    and restore(snapshot(m0)) == m0 and restore(snapshot(m_won)) == m_won
}

## Repeat-digit deduction ledger confirms mono-digit hits and eliminates misses
expect {
    r0 = play(init(0), ["repeats on", "set 1123", "1111", "9999"])
    ledger = deduce_ledger(r0)
    List.contains(ledger.confirmed, 1) and List.contains(ledger.eliminated, 9)
}

## Hint reveals a single masked position without leaking the full secret
expect {
    m1 = update(init(0), 1, "hint")
    v1 = view(m1)
    Str.contains(v1, "Mask:") and Str.contains(v1, "_") and !Str.contains(v1, "3572")
}

## Every seed's daily date is a real date, so its save loads again.
expect default_daily_day(0) == 20260101 and default_daily_day(31) == 20260201 and default_daily_day(58) == 20260228 and default_daily_day(59) == 20260301 and default_daily_day(364) == 20261231
expect {
    d = update(init(239), 1, "daily")
    d.daily_day == 20260828 and restore(snapshot(d)) == d
}

## Bare daily is deterministic per seed, and forfeiting mid-round resets streak
expect {
    d1 = update(init(42), 1, "daily")
    d2 = update(init(42), 1, "daily")
    d1.daily_day == 20260212 and d1 == d2
}
expect {
    r1 = update(init(0), 1, init(0).secret)
    r2_started = play(r1, ["next", "0123"])
    r2_forfeit = update(r2_started, 1, "next")
    r1.streak == 1 and r2_forfeit.streak == 0 and r2_forfeit.best_streak == 1 and r2_forfeit.rounds_played == 2
}

## Tampered B2 snapshots safely fall back to init(0)
expect restore("B2|c|0|0|0|0|0|0|9999|||0|0|0|0|0|0") == init(0)
expect restore("B2|c|0|0|0|0|0|0|3572||0.0|0|0|0|0|0|0") == init(0)
expect restore("B2|c|0|0|0|0|0|0|3572|||2|1|0|0|0|0") == init(0)
expect restore("B2|c|0|0|0|0|0|99999999|3572|||0|0|0|0|0|0") == init(0)
expect restore("B2|z|0|0|0|0|0|0|3572|||0|0|0|0|0|0") == init(0)

## Score integrity: custom codes cannot farm, abandoning forfeits, no secret reuse
expect {
    farmed = play(init(0), ["set 1234", "1234", "set 1234", "1234"])
    farmed.total_score == 0 and farmed.streak == 0 and farmed.rounds_won == 0
}
expect {
    won = update(init(0), 1, init(0).secret)
    fled = play(won, ["next", "0123", "hard", "classic"])
    fled.streak == 0 and fled.rounds_played == 2 and fled.secret != won.secret
}
expect {
    daily = update(init(1), 1, "daily 2026-12-19")
    daily_won = update(daily, 1, daily.secret)
    daily_again = update(daily_won, 1, "daily 2026-12-19")
    daily_again.is_replay
}

## Undo takes a guess back at a score cost, is snapshot-safe, and the
## status line quotes the win-next potential.
expect {
    m = play(init(0), ["0123", "undo"])
    List.is_empty(m.guesses) and m.undos == 1
    and update(init(0), 1, "undo") == init(0)
    and restore(snapshot(m)) == m
    and Str.contains(view(m), "Win next:")
    and Str.contains(view(m), "Type 'undo'")
    and round_score(m, 1, 1) == round_score(init(0), 1, 1) - 75
}

## Danger warnings escalate as guesses run out, then the round is lost.
expect {
    seven = play(init(0), List.repeat("0123", 7))
    eight = play(init(0), List.repeat("0123", 8))
    nine = update(eight, 1, "0123")
    Str.contains(view(seven), "Warning: only 2 guesses left")
    and Str.contains(view(eight), "LAST GUESS")
    and Str.contains(view(play(init(0), List.repeat("0123", 6))), "Past par")
    and nine.phase == "lost" and !nine.conceded
    and Str.contains(view(nine), "Out of guesses")
    and Str.contains(view(nine), "grade F")
}

## Concede reveals the code, counts as a scored loss exactly once, and
## reset afterwards is an unscored replay of the revealed code.
expect {
    conceded = play(init(0), ["0123", "concede"])
    after_next = update(conceded, 1, "next")
    replay_win = play(conceded, ["reset", "3572"])
    conceded.phase == "lost" and conceded.conceded and conceded.rounds_played == 1
    and Str.contains(view(conceded), "Conceded after 1/9")
    and Str.contains(view(conceded), "3572")
    and Str.contains(records(conceded), "\"conceded\":true")
    and update(conceded, 1, "4567") == conceded
    and update(conceded, 1, "concede") == conceded
    and after_next.rounds_played == 1 and after_next.phase == "in_progress" and !after_next.conceded
    and replay_win.phase == "won" and replay_win.is_replay and replay_win.total_score == 0 and replay_win.streak == 0
    and restore(snapshot(conceded)) == conceded
}
expect {
    # Peek-then-concede with no guesses still forfeits the streak, while a
    # hotseat concede is unscored.
    won = update(init(0), 1, init(0).secret)
    peeked = play(won, ["next", "give up"])
    hotseat = play(init(0), ["set 9876", "surrender"])
    won.streak == 1 and peeked.streak == 0 and peeked.rounds_played == 2
    and hotseat.phase == "lost" and hotseat.conceded and hotseat.rounds_played == 0
    and restore(snapshot(peeked)) == peeked
}

## Climb escalates classic -> hard -> master -> master+repeats after wins,
## carrying the streak; it is refused mid-round, after a loss, and at the top.
expect {
    c_won = update(init(0), 1, init(0).secret)
    h_start = update(c_won, 1, "climb")
    h_won = update(h_start, 1, h_start.secret)
    m_start = update(h_won, 1, "level up")
    m_won = update(m_start, 1, m_start.secret)
    r_start = update(m_won, 1, "harder")
    r_won = update(r_start, 1, r_start.secret)
    Str.contains(view(c_won), "Type 'climb'")
    and Str.contains(view(c_won), "grade A")
    and h_start.mode == "hard" and List.len(Str.to_utf8(h_start.secret)) == 5 and h_start.streak == 1 and h_start.phase == "in_progress"
    and m_start.mode == "master" and List.len(Str.to_utf8(m_start.secret)) == 6 and m_start.streak == 2
    and r_start.mode == "master" and r_start.allow_repeats and r_start.streak == 3
    and r_won.phase == "won" and r_won.streak == 4 and r_won.rounds_won == 4
    and Str.contains(view(r_won), "Top rung reached")
    and update(r_won, 1, "climb") == r_won
    and update(init(0), 1, "climb") == init(0)
    and update(play(init(0), ["concede"]), 1, "climb").phase == "lost"
    and restore(snapshot(r_start)) == r_start
    and restore(snapshot(r_won)) == r_won
}

## Session grade needs a sample for S; no scored rounds means no grade.
expect session_grade(init(0)) == "-"
expect {
    three_wins = play(init(0), [init(0).secret, "next"])
    w2 = update(three_wins, 1, three_wins.secret)
    w3_start = update(w2, 1, "next")
    w3 = update(w3_start, 1, w3_start.secret)
    session_grade(w3) == "S" and Str.contains(view(w3), "Session 3/3 (grade S)")
}

## Typed codes are canonicalised: guess prefix, spaces and hyphens.
expect {
    spaced = play(init(0), ["guess 01-23"])
    won = update(init(0), 1, "35 72")
    hotseat = play(init(0), ["set 98 76", "guess 9876"])
    spaced.guesses == ["0123"]
    and won.phase == "won" and won.guesses == ["3572"]
    and hotseat.phase == "won" and hotseat.secret == "9876"
    and update(init(0), 1, "guess 1123") == init(0)
}

## Legacy B2 vintages still restore exactly; a forged conceded-win does not.
expect restore("B2|c|0|0|0|0|0|0|3572|||0|0|0|0|0|0") == init(0)
expect restore("B2|c|0|0|0|0|0|0|3572|||0|0|0|0|0|0|0") == init(0)
expect restore("B2|c|0|0|0|0|0|0|3572|||0|0|0|0|0|0|0|0") == init(0)
expect restore("B2|c|0|0|0|0|0|0|3572|3572||1|1|1|1|1600|1600|0|1") == init(0)

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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

expect {
    first = update(init(0), 1, "hint")
    second = restore(snapshot(update(first, 1, "hint")))
    Str.contains(view(init(0)), "Hints: 2 left (-150 pts each).")
    and Str.contains(view(first), "Hints: 1 left (-150 pts each). Position 1 is 3.")
    and Str.contains(layout(second, 80, 24), "Hints: 0 left (-150 pts each). Position 1 is 3. Position 3 is 7.")
}
