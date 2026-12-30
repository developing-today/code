app [program] {
    pf: platform "../roc-stdio/platform.roc",
    lex: "../../packages/id-daily-lexicon/package.roc",
}

import lex.Daily

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Starts at UTC day `0` (ignoring the host `U64` seed/mode code), bounds `DL1`
## checkpoints to 60 UTF-8 bytes, and emits escape-free plain text from `view`.

Model : { state : Daily.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| start(0)

start : U64 -> Model
start = |day| { state: Daily.start(day), reply: "Guess a five-letter word. = exact, ~ misplaced, . absent. Type help." }

update : Model, Str -> Model
update = |model, raw| {
    tokens = List.keep_if(Str.split_on(Str.trim(raw), " "), |token| token != "")
    match tokens {
        ["day", value] => match read_day(value) {
            Err(_) => { ..model, reply: "ERROR expected a nonnegative UTC day index" }
            Ok(day) => start(day)
        }
        ["restart"] => start(model.state.day)
        ["save"] => { ..model, reply: checkpoint(model.state) }
        ["load", token] => match restore(token) {
            Err(_) => { ..model, reply: "ERROR invalid DL1 checkpoint" }
            Ok(state) => { state, reply: "LOADED DL1" }
        }
        ["letters"] => { ..model, reply: letters(model.state) }
        ["share"] => { ..model, reply: share(model.state) }
        ["help"] => { ..model, reply: "Enter a five-letter guess or guess <word>; day <UTC index>; restart; save; load <DL1 token>; letters; share; look; quit." }
        ["look"] => model
        ["quit"] => { ..model, reply: "BYE daily-lexicon" }
        ["guess", word] => play(model, word)
        [word] => play(model, word)
        [] => model
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

play : Model, Str -> Model
play = |model, word| match Daily.guess(model.state, word) {
    Err(Daily.Failure.BadGuess) => { ..model, reply: "ERROR guess must be five lowercase ASCII letters" }
    Err(Daily.Failure.Finished) => { ..model, reply: "Round finished. Use restart or day <index>." }
    Err(Daily.Failure.BadAnswer) => { ..model, reply: "ERROR invalid word bank entry" }
    Ok(turn) => {
        reply = match turn.state.status {
            Daily.Status.Won => "SOLVED"
            Daily.Status.Lost => Str.join_with(["OUT OF GUESSES: ", Daily.solution(model.state.day)], "")
            Daily.Status.Playing => Str.join_with(["MARKS ", feedback(turn.marks)], "")
        }
        { state: turn.state, reply }
    }
}

checkpoint : Daily.State -> Str
checkpoint = |state| {
    words = if List.len(state.attempts) == 0 { "-" } else { Str.join_with(state.attempts, ",") }
    Str.join_with(["DL1", U64.to_str(state.day), words], ":")
}

restore : Str -> Try(Daily.State, [Invalid])
restore = |token| {
    if List.len(Str.to_utf8(token)) > 60 { Err(Invalid) }
    else { match Str.split_on(token, ":") {
        ["DL1", raw_day, words] => match read_day(raw_day) {
            Err(_) => Err(Invalid)
            Ok(day) => {
                guesses = if words == "-" { [] } else { Str.split_on(words, ",") }
                match Daily.replay(day, guesses) {
                    Err(_) => Err(Invalid)
                    Ok(state) => if checkpoint(state) == token { Ok(state) } else { Err(Invalid) }
                }
            }
        }
        _ => Err(Invalid)
    } }
}

share : Daily.State -> Str
share = |state| {
    n = U64.to_str(List.len(state.attempts))
    result = match state.status {
        Daily.Status.Playing => Str.join_with(["playing", n], " ")
        Daily.Status.Won => Str.join_with(["won", n], " ")
        Daily.Status.Lost => Str.join_with(["lost", n], " ")
    }
    rows = List.map(state.attempts, |word| match Daily.grade(Daily.solution(state.day), word) {
        Err(_) => "?????"
        Ok(marks) => feedback(marks)
    })
    header = Str.join_with(["Share: Daily Lexicon day=", U64.to_str(state.day), " ", result, "/6"], "")
    Str.join_with(List.prepend(rows, header), " ")
}

letters : Daily.State -> Str
letters = |state| {
    ranks = List.fold(state.attempts, Dict.empty(), |all, word| match Daily.grade(Daily.solution(state.day), word) {
        Err(_) => all
        Ok(marks) => {
            bytes = Str.to_utf8(word)
            List.fold_with_index(marks, all, |group, mark, index| match List.get(bytes, index) {
                Err(_) => group
                Ok(byte) => {
                    rank = match mark {
                        Daily.Mark.Exact => 3.U8
                        Daily.Mark.Present => 2
                        Daily.Mark.Absent => 1
                    }
                    old = Dict.get(group, byte) ?? 0
                    if rank > old { Dict.insert(group, byte, rank) } else { group }
                }
            })
        }
    })
    alphabet = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n",
        "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z"]
    ranked = List.map_with_index(alphabet, |letter, index| {
        rank = Dict.get(ranks, U64.to_u8_wrap(index + 97)) ?? 0
        { letter, rank }
    })
    Str.join_with(["LETTERS exact=", letter_group(ranked, 3), " misplaced=", letter_group(ranked, 2),
        " absent=", letter_group(ranked, 1), " untried=", letter_group(ranked, 0)], "")
}

letter_group : List({ letter : Str, rank : U8 }), U8 -> Str
letter_group = |ranked, rank| {
    selected = List.keep_if(ranked, |entry| entry.rank == rank)
    if List.len(selected) == 0 { "-" } else { Str.join_with(List.map(selected, |entry| entry.letter), "") }
}

feedback : List(Daily.Mark) -> Str
feedback = |marks| Str.join_with(List.map(marks, |mark| match mark {
    Daily.Mark.Exact => "="
    Daily.Mark.Present => "~"
    Daily.Mark.Absent => "."
}), "")

view : Model -> Str
view = |model| {
    state = model.state
    status = match state.status {
        Daily.Status.Playing => "playing"
        Daily.Status.Won => "won"
        Daily.Status.Lost => "lost"
    }
    remaining = 6 - List.len(state.attempts)
    header = Str.join_with(["DAILY LEXICON day=", U64.to_str(state.day), " ", status,
        " remaining=", U64.to_str(remaining)], "")
    rows = List.map_with_index(List.repeat(0.U8, 6), |_, i| match List.get(state.attempts, i) {
        Err(_) => ".....  ..... "
        Ok(word) => match Daily.grade(Daily.solution(state.day), word) {
            Err(_) => "?????  ????? "
            Ok(marks) => Str.join_with([word, "  ", feedback(marks)], "")
        }
    })
    Str.join_with(List.append(List.prepend(rows, header), model.reply), "\n")
}

read_day : Str -> Try(U64, [Invalid])
read_day = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 { Err(Invalid) }
    else {
        result = List.fold(bytes, Ok(0.U64), |acc, byte| match acc {
            Err(_) => Err(Invalid)
            Ok(n) =>
                if byte < 48 or byte > 57 { Err(Invalid) }
                else {
                    digit = U8.to_u64(byte - 48)
                    if n > (18446744073709551615 - digit) / 10 { Err(Invalid) }
                    else { Ok(n * 10 + digit) }
                }
        })
        match result {
            Err(_) => Err(Invalid)
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
        }
    }
}
