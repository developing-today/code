import puzzle.Mastermind

Consumer := {}.{}

expect match Mastermind.start([1, 2, 3, 4]) {
    Err(_) => Bool.False
    Ok(host) => match Mastermind.reveal(host) {
        Err(Mastermind.Failure.RevealTooEarly) => match Mastermind.guess_text(host, "1111") {
            Err(_) => Bool.False
            Ok(one) => {
                public : Mastermind.View
                public = Mastermind.observe(one)
                early = Mastermind.show(public) == "Playing | Remaining 9\n1111: exact 1, misplaced 0"
                match Mastermind.guess_text(one, "1234") {
                    Err(_) => Bool.False
                    Ok(done) => match Mastermind.reveal(done) {
                        Err(_) => Bool.False
                        Ok(solution) => early and solution == [1, 2, 3, 4] and
                            Str.starts_with(Mastermind.show(Mastermind.observe(done)), "Won | Remaining 8")
                    }
                }
            }
        }
        _ => Bool.False
    }
}

expect {
    host_a = Mastermind.replay([1, 2, 3, 4], ["1111"]) ?? crash "valid"
    host_b = Mastermind.replay([1, 6, 6, 6], ["1111"]) ?? crash "valid"
    suggestion_a = Mastermind.suggest(Mastermind.observe(host_a))
    suggestion_b = Mastermind.suggest(Mastermind.observe(host_b))
    suggestion_a == Ok([1, 2, 2, 2]) and suggestion_b == suggestion_a
}

expect {
    inconsistent : Mastermind.View
    inconsistent = {
        history: [
            { pegs: [1, 1, 1, 1], feedback: { exact: 1, misplaced: 0 } },
            { pegs: [1, 1, 1, 1], feedback: { exact: 0, misplaced: 0 } },
        ],
        remaining: 8,
        status: Mastermind.Status.Playing,
    }
    Mastermind.suggest(inconsistent) == Err(NoConsistentGuess) and
        Mastermind.suggest({ ..inconsistent, remaining: 10 }) == Err(InvalidHistory)
}

expect {
    host = Mastermind.replay([1, 2, 3, 4], ["1111"]) ?? crash "valid public guess"
    view = Mastermind.observe(host)
    Mastermind.suggest_bounded(view, 43) == Err(SearchBudgetExceeded)
        and Mastermind.suggest_bounded(view, 44) == Ok([1, 2, 2, 2])
        and Mastermind.suggest_bounded(view, 0) == Err(SearchBudgetExceeded)
}
expect {
    impossible : Mastermind.View
    impossible = {
        history: [
            { pegs: [1, 1, 1, 1], feedback: { exact: 1, misplaced: 0 } },
            { pegs: [1, 1, 1, 1], feedback: { exact: 0, misplaced: 0 } },
        ],
        remaining: 8,
        status: Mastermind.Status.Playing,
    }
    Mastermind.suggest_bounded(impossible, 1295) == Err(SearchBudgetExceeded)
        and Mastermind.suggest_bounded(impossible, 1296) == Err(NoConsistentGuess)
        and Mastermind.suggest_bounded({ ..impossible, remaining: 9 }, 0) == Err(InvalidHistory)
}
