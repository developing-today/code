app [program] {
    pf: platform "../roc-stdio/platform.roc",
    lex: "../../packages/id-daily-lexicon/package.roc",
}

import lex.Daily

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
        ["help"] => { ..model, reply: "Enter a five-letter guess or guess <word>; day <UTC index>; restart; look; quit." }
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
