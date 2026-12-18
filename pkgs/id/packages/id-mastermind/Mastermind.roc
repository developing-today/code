## Local Mastermind with an explicit guesser projection. The trusted game
## host must keep State/solution private; this is not an authorization
## boundary or a proof of isolation in the ID runtime.
Mastermind := {}.{
    Status := [Playing, Won, Lost].{}
    Feedback := { exact : U64, misplaced : U64 }.{}
    Guess := { pegs : List(U64), feedback : Feedback }.{}
    State := { answer : List(U64), guesses : List(Guess), status : Status }.{}
    View := { history : List(Guess), remaining : U64, status : Status }.{}
    Failure := [BadSecret, BadGuess, Finished, RevealTooEarly].{}
    ReplayFailure := [InvalidStart, Rejected({ ordinal : U64, reason : Failure })].{}

    start : List(U64) -> Try(State, Failure)
    start = |secret| {
        if valid(secret) { Ok({ answer: secret, guesses: [], status: Status.Playing }) }
        else { Err(Failure.BadSecret) }
    }

    ## Use states only from start/guess/replay; each valid input uses one turn.
    guess : State, List(U64) -> Try(State, Failure)
    guess = |state, pegs| match state.status {
        Status.Playing =>
            if !valid(pegs) { Err(Failure.BadGuess) }
            else {
                feedback = compare(state.answer, pegs)
                guesses = List.append(state.guesses, { pegs, feedback })
                status = if feedback.exact == 4 { Status.Won } else if List.len(guesses) == 10 { Status.Lost } else { Status.Playing }
                Ok({ ..state, guesses, status })
            }
        _ => Err(Failure.Finished)
    }

    ## The permitted text command is exactly four ASCII digits 1 through 6.
    guess_text : State, Str -> Try(State, Failure)
    guess_text = |state, command| {
        if Str.count_utf8_bytes(command) != 4 { Err(Failure.BadGuess) }
        else {
            bytes = Str.to_utf8(command)
            if List.all(bytes, |byte| byte >= 49 and byte <= 54) {
                guess(state, List.map(bytes, |byte| (byte - 48).to_u64()))
            } else {
                Err(Failure.BadGuess)
            }
        }
    }

    ## Guesses and aggregate feedback are public; no answer field exists
    ## on this type. Before terminal, even the explicit reveal refuses.
    observe : State -> View
    observe = |state| { history: state.guesses, remaining: remaining(state.guesses), status: state.status }

    ## Lexicographically first code consistent with public feedback only.
    ## The search examines at most 6^4 codes and nine previous guesses.
    ## This is a deterministic hint, not optimal search or a secret reveal.
    suggest : View -> Try(List(U64), [Finished, InvalidHistory, NoConsistentGuess])
    suggest = |view| match suggest_bounded(view, 1296) {
        Ok(guess_pegs) => Ok(guess_pegs)
        Err(Finished) => Err(Finished)
        Err(InvalidHistory) => Err(InvalidHistory)
        Err(_) => Err(NoConsistentGuess)
    }

    ## Check only a bounded prefix of the public search space. Exhausting
    ## that prefix is not proof that public feedback is inconsistent.
    suggest_bounded : View, U64 -> Try(List(U64), [Finished, InvalidHistory, NoConsistentGuess, SearchBudgetExceeded])
    suggest_bounded = |view, maximum| match view.status {
        Status.Playing => {
            count = List.len(view.history)
            if count >= 10 or view.remaining != 10 - count or !List.all(view.history, |entry|
                valid(entry.pegs) and entry.feedback.exact < 4 and entry.feedback.misplaced <= 4 - entry.feedback.exact) {
                Err(InvalidHistory)
            } else {
                candidate_at(view.history, 0, maximum)
            }
        }
        _ => Err(Finished)
    }

    show : View -> Str
    show = |view| {
        header = Str.join_with([status_text(view.status), " | Remaining ", view.remaining.to_str()], "")
        rows = List.map(view.history, history_line)
        Str.join_with(List.concat([header], rows), "\n")
    }

    reveal : State -> Try(List(U64), Failure)
    reveal = |state| match state.status {
        Status.Playing => Err(Failure.RevealTooEarly)
        _ => Ok(state.answer)
    }

    replay : List(U64), List(Str) -> Try(State, ReplayFailure)
    replay = |secret, lines| match start(secret) {
        Err(_) => Err(ReplayFailure.InvalidStart)
        Ok(state) => replay_at(state, lines, 0)
    }
}

valid : List(U64) -> Bool
valid = |pegs| List.len(pegs) == 4 and List.all(pegs, |peg| peg >= 1 and peg <= 6)

remaining : List(Mastermind.Guess) -> U64
remaining = |history| 10 - List.len(history)

colors : List(U64)
colors = [1, 2, 3, 4, 5, 6]

occurrences : List(U64), U64 -> U64
occurrences = |values, color| List.fold(values, 0, |count, value| if value == color { count + 1 } else { count })

compare : List(U64), List(U64) -> Mastermind.Feedback
compare = |answer, guess| {
    exact = List.fold_with_index(guess, 0, |acc, peg, index|
        if (List.get(answer, index) ?? 0) == peg { acc + 1 } else { acc }
    )
    overlap = List.fold(colors, 0, |acc, color| {
        a = occurrences(answer, color)
        b = occurrences(guess, color)
        acc + (if a < b { a } else { b })
    })
    { exact, misplaced: overlap - exact }
}

candidate_at : List(Mastermind.Guess), U64, U64 -> Try(List(U64), [NoConsistentGuess, SearchBudgetExceeded])
candidate_at = |history, index, maximum| {
    if index >= 1296 {
        Err(NoConsistentGuess)
    } else if index >= maximum {
        Err(SearchBudgetExceeded)
    } else {
        pegs = [index / 216 + 1, (index / 36) % 6 + 1, (index / 6) % 6 + 1, index % 6 + 1]
        if List.all(history, |entry| {
            feedback = compare(pegs, entry.pegs)
            feedback.exact == entry.feedback.exact and feedback.misplaced == entry.feedback.misplaced
        }) {
            Ok(pegs)
        } else {
            candidate_at(history, index + 1, maximum)
        }
    }
}

status_text : Mastermind.Status -> Str
status_text = |status| match status {
    Mastermind.Status.Playing => "Playing"
    Mastermind.Status.Won => "Won"
    Mastermind.Status.Lost => "Lost"
}

history_line : Mastermind.Guess -> Str
history_line = |entry| {
    digits = Str.join_with(List.map(entry.pegs, |peg| peg.to_str()), "")
    Str.join_with([
        digits, ": exact ", entry.feedback.exact.to_str(), ", misplaced ", entry.feedback.misplaced.to_str(),
    ], "")
}

replay_at : Mastermind.State, List(Str), U64 -> Try(Mastermind.State, Mastermind.ReplayFailure)
replay_at = |state, lines, cursor| match List.get(lines, cursor) {
    Err(_) => Ok(state)
    Ok(line) => match Mastermind.guess_text(state, line) {
        Err(reason) => Err(Mastermind.ReplayFailure.Rejected({ ordinal: cursor + 1, reason }))
        Ok(next) => replay_at(next, lines, cursor + 1)
    }
}

expect match Mastermind.start([1, 2, 3, 7]) {
    Err(Mastermind.Failure.BadSecret) => Bool.True
    _ => Bool.False
}

expect match Mastermind.replay([1, 1, 2, 2], ["1213", "2211"]) {
    Err(_) => Bool.False
    Ok(host) => Mastermind.show(Mastermind.observe(host)) ==
        "Playing | Remaining 8\n1213: exact 1, misplaced 2\n2211: exact 0, misplaced 4"
}

expect match (Mastermind.replay([1, 2, 3, 4], ["1111"]), Mastermind.replay([1, 6, 6, 6], ["1111"])) {
    (Ok(a), Ok(b)) => {
        first = Mastermind.show(Mastermind.observe(a))
        second = Mastermind.show(Mastermind.observe(b))
        first == second and second == "Playing | Remaining 9\n1111: exact 1, misplaced 0"
    }
    _ => Bool.False
}

expect match Mastermind.replay([1, 2, 3, 4], ["1111"]) {
    Err(_) => Bool.False
    Ok(host) => match Mastermind.reveal(host) {
        Err(Mastermind.Failure.RevealTooEarly) => Bool.True
        _ => Bool.False
    }
}

expect match Mastermind.replay([1, 1, 2, 2], ["1213", "1122"]) {
    Err(_) => Bool.False
    Ok(host) => match Mastermind.reveal(host) {
        Err(_) => Bool.False
        Ok(answer) => answer == [1, 1, 2, 2] and
            Mastermind.show(Mastermind.observe(host)) == "Won | Remaining 8\n1213: exact 1, misplaced 2\n1122: exact 4, misplaced 0"
    }
}

expect match Mastermind.replay([1, 2, 3, 4], List.repeat("6666", 10)) {
    Err(_) => Bool.False
    Ok(host) => match (Mastermind.observe(host).status, Mastermind.reveal(host)) {
        (Mastermind.Status.Lost, Ok(answer)) => answer == [1, 2, 3, 4] and Mastermind.observe(host).remaining == 0
        _ => Bool.False
    }
}

expect match Mastermind.replay([1, 2, 3, 4], List.repeat("6666", 11)) {
    Err(Mastermind.ReplayFailure.Rejected(problem)) => match problem.reason {
        Mastermind.Failure.Finished => problem.ordinal == 11
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Mastermind.replay([1, 2, 3, 4], ["1111", "12é"]) {
    Err(Mastermind.ReplayFailure.Rejected(problem)) => match problem.reason {
        Mastermind.Failure.BadGuess => problem.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Mastermind.replay([1, 2, 3, 4], List.append(List.repeat("6666", 9), "1234")) {
    Err(_) => Bool.False
    Ok(host) => match (Mastermind.observe(host).status, Mastermind.reveal(host)) {
        (Mastermind.Status.Won, Ok(answer)) => answer == [1, 2, 3, 4] and Mastermind.observe(host).remaining == 0
        _ => Bool.False
    }
}
