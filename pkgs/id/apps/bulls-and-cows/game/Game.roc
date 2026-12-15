# Bulls and Cows: guess a secret 4-digit code with distinct digits.
# A guess scores bulls (right digit, right place) and cows (right
# digit, wrong place). Twelve guesses are allowed. Send the guess as
# four digits; in hotseat play, `set 1234` lets another player choose
# the code. The secret never appears in the view or records while a
# game is in progress; it is revealed only when the game ends.
Model : {
    seed : U64,
    secret : Str,
    guesses : List(Str),
    phase : Str,
    custom : Bool,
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

## The list [0, 1, ..., n-1], built recursively.
range_list : U64 -> List(U64)
range_list = |n| if n == 0 { [] } else { List.append(range_list(n - 1), n - 1) }

advance : U64 -> U64
advance = |rng| (61 * rng + 1723) % 10000

## Deal a code of four distinct digits from the seed.
deal : U64 -> Str
deal = |seed| {
    dealt = List.fold(range_list(4), { pool: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], rng: seed % 10000, out: "" }, |acc, _i| {
        rng = advance(acc.rng)
        idx = rng % List.len(acc.pool)
        picked = List.get(acc.pool, idx) |> with_default(0)
        { pool: List.keep_if(acc.pool, |d| d != picked), rng, out: "${acc.out}${picked.to_str()}" }
    })
    dealt.out
}

## Result.with_default does not exist in the pinned Roc nightly;
## this is the local equivalent.
with_default : Try(a, e), a -> a
with_default = |result, fallback| match result {
    Ok(value) => value
    Err(_) => fallback
}

init : U64 -> Model
init = |seed| { seed, secret: deal(seed), guesses: [], phase: "in_progress", custom: Bool.False }

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

valid_code : Str -> Bool
valid_code = |text| {
    bytes = Str.to_utf8(text)
    distinct = List.fold(bytes, [], |acc, b| if List.contains(acc, b) { acc } else { List.append(acc, b) })
    List.len(bytes) == 4
    and List.len(distinct) == 4
    and List.fold(bytes, Bool.True, |ok, b| ok and b >= 48 and b <= 57)
}

score_of : Str, Str -> { bulls : U64, cows : U64 }
score_of = |secret, guess| {
    secret_bytes = Str.to_utf8(secret)
    guess_bytes = Str.to_utf8(guess)
    bulls = List.fold(range_list(4), 0, |n, i|
        if (List.get(secret_bytes, i) |> with_default(0)) == (List.get(guess_bytes, i) |> with_default(1)) { n + 1 } else { n })
    common = List.fold(guess_bytes, 0, |n, b| if List.contains(secret_bytes, b) { n + 1 } else { n })
    { bulls, cows: common - bulls }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    if raw == "reset" {
        if m.custom { { ..m, guesses: [], phase: "in_progress" } } else { init(m.seed) }
    } else if Str.starts_with(raw, "set ") {
        code = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(raw), 4))
        if valid_code(code) { { seed: m.seed, secret: code, guesses: [], phase: "in_progress", custom: Bool.True } } else { m }
    } else if m.phase != "in_progress" or !valid_code(raw) {
        m
    } else {
        guesses = List.append(m.guesses, raw)
        phase =
            if raw == m.secret { "won" }
            else if List.len(guesses) >= 12 { "lost" }
            else { "in_progress" }
        { ..m, guesses, phase }
    }
}

history : Model -> Str
history = |m|
    List.fold(m.guesses, "", |s, guess| {
        score = score_of(m.secret, guess)
        "${s}${guess}: ${score.bulls.to_str()} bulls, ${score.cows.to_str()} cows\n"
    })

view : Model -> Str
view = |m| {
    status =
        if m.phase == "won" { "Won in ${List.len(m.guesses).to_str()} guesses! The code was ${m.secret}" }
        else if m.phase == "lost" { "Out of guesses. The code was ${m.secret}" }
        else { "Guesses ${List.len(m.guesses).to_str()}/12" }
    "BULLS AND COWS\n${history(m)}${status}\nSend four distinct digits to guess, or set 1234 for a hotseat code."
}

records : Model -> Str
records = |m| {
    outcome = m.phase
    summary = "Bulls and Cows ${m.phase} after ${List.len(m.guesses).to_str()} guesses"
    result = "{\"app_id\":\"bulls-and-cows\",\"result_kind\":\"match\",\"players\":[\"guesser\"],\"outcome\":\"${outcome}\",\"summary\":\"${summary}\"}"
    "{\"guesses\":${List.len(m.guesses).to_str()},\"app_result\":${result}}"
}

snapshot : Model -> Str
snapshot = |m| {
    guesses = List.fold(m.guesses, "", |s, guess| "${s}.${guess}")
    if m.custom { "B1c${m.secret}:${guesses}" } else { "B1s${m.seed.to_str()}:${guesses}" }
}

play : Model, List(Str) -> Model
play = |start, moves| List.fold(moves, start, |m, move| update(m, 1, move))

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, ":")
    if List.len(parts) != 2 {
        init(0)
    } else {
        head = List.get(parts, 0) |> with_default("")
        tail = List.get(parts, 1) |> with_default("")
        guesses = if tail == "" { [] } else { List.drop_first(Str.split_on(tail, "."), 1) }
        base =
            if Str.starts_with(head, "B1c") {
                code = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(head), 3))
                if valid_code(code) { { seed: 0, secret: code, guesses: [], phase: "in_progress", custom: Bool.True } } else { init(0) }
            } else if Str.starts_with(head, "B1s") {
                seed = U64.from_str(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(head), 3))) |> with_default(999999)
                if seed > 100000 { init(0) } else { init(seed) }
            } else {
                init(0)
            }
        rebuilt = play(base, guesses)
        if snapshot(rebuilt) == text { rebuilt } else { init(0) }
    }
}

## Hand-derived oracle for seed 0: the deal stream 1723, 6826, 8109,
## 6372 picks digits 3, 5, 7, 2 from the shrinking pool.
expect init(0).secret == "3572"
expect score_of("1234", "1243") == { bulls: 2, cows: 2 }
expect score_of("1234", "4321") == { bulls: 0, cows: 4 }
expect score_of("1234", "5678") == { bulls: 0, cows: 0 }
expect score_of("1234", "1235") == { bulls: 3, cows: 0 }
expect score_of("3572", "0123") == { bulls: 0, cows: 2 }
expect valid_code("1234") and !valid_code("1123") and !valid_code("123") and !valid_code("12a4") and !valid_code("12345")
expect {
    won = update(init(0), 1, "3572")
    won.phase == "won" and restore(snapshot(won)) == won
}
expect play(init(0), ["1123", "123", "abcd", "12345"]) == init(0)
expect {
    lost = play(init(0), List.repeat("0123", 12))
    lost.phase == "lost" and List.len(lost.guesses) == 12 and update(lost, 1, "4567") == lost and restore(snapshot(lost)) == lost
}
expect {
    hotseat = play(init(0), ["set 9876", "9876"])
    hotseat.phase == "won" and hotseat.custom and restore(snapshot(hotseat)) == hotseat
}
expect update(play(init(0), ["set 9876"]), 1, "reset").secret == "9876"
expect !Str.contains(view(init(0)), "3572") and !Str.contains(records(init(0)), "3572")
expect Str.contains(view(update(init(0), 1, "3572")), "3572")
expect restore("B1s0:.0123") == play(init(0), ["0123"]) and restore("junk") == init(0)
expect advance(0) == 1723
expect advance(1723) == 6826
expect (List.get([10, 11, 12, 13], 3) |> with_default(99)) == 13
expect range_list(4) == [0, 1, 2, 3]
expect deal(0) == "3572"
expect List.keep_if([0, 1, 2, 3], |d| d != 2) == [0, 1, 3]
expect (1723 % 10) == 3
expect {
    one = List.fold(range_list(1), { pool: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], rng: 0, out: "" }, |acc, _i| {
        rng = advance(acc.rng)
        idx = rng % List.len(acc.pool)
        picked = List.get(acc.pool, idx) |> with_default(0)
        { pool: List.keep_if(acc.pool, |d| d != picked), rng, out: "${acc.out}${picked.to_str()}" }
    })
    one.out == "3" and one.rng == 1723
}
expect {
    two = List.fold(range_list(2), { pool: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], rng: 0, out: "" }, |acc, _i| {
        rng = advance(acc.rng)
        idx = rng % List.len(acc.pool)
        picked = List.get(acc.pool, idx) |> with_default(0)
        { pool: List.keep_if(acc.pool, |d| d != picked), rng, out: "${acc.out}${picked.to_str()}" }
    })
    two.out == "35"
}
expect List.fold(range_list(4), 0, |acc, _i| advance(acc)) == 6372
expect {
    one = List.fold(range_list(1), { pool: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], rng: 0, out: "" }, |acc, _i| {
        rng = advance(acc.rng)
        idx = rng % List.len(acc.pool)
        picked = List.get(acc.pool, idx) |> with_default(0)
        { pool: List.keep_if(acc.pool, |d| d != picked), rng, out: "${acc.out}${picked.to_str()}" }
    })
    one.rng == 1723
}
expect {
    one = List.fold(range_list(1), { pool: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], rng: 0, out: "" }, |acc, _i| {
        rng = advance(acc.rng)
        idx = rng % List.len(acc.pool)
        picked = List.get(acc.pool, idx) |> with_default(0)
        { pool: List.keep_if(acc.pool, |d| d != picked), rng, out: "${acc.out}${picked.to_str()}" }
    })
    one.out == "3"
}
expect {
    one = List.fold(range_list(1), { pool: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], rng: 0, out: "" }, |acc, _i| {
        rng = advance(acc.rng)
        idx = rng % List.len(acc.pool)
        picked = List.get(acc.pool, idx) |> with_default(0)
        { pool: List.keep_if(acc.pool, |d| d != picked), rng, out: "${acc.out}${picked.to_str()}" }
    })
    one.pool == [0, 1, 2, 4, 5, 6, 7, 8, 9]
}
