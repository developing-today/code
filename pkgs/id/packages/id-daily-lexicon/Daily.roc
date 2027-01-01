# ABI.md drift audit (Run 117, 2026-12-27T02:03:55Z, base_sha 0be9176594cd): pure,
# host-independent Roc library module (`Daily` puzzle grading and replay) with no
# platform binding or FFI host surface; zero drift against
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
# and `pkgs/id/examples/roc-stdio/platform.roc`.
# Refs #20792, Refs #20785
## One host-independent daily puzzle with replayable, duplicate-aware feedback.
Daily := {}.{
    Mark := [Exact, Present, Absent].{}
    Status := [Playing, Won, Lost].{}
    State := { day : U64, attempts : List(Str), status : Status }.{}
    Turn := { state : State, marks : List(Mark), remaining : U64 }.{}
    Failure := [BadAnswer, BadGuess, Finished].{}

    ## A caller supplies the UTC day counter. Keep this bank stable for v1.
    solution : U64 -> Str
    solution = |day| {
        index = day - (day / 32) * 32
        List.get(words, index) ?? "amber"
    }

    start : U64 -> State
    start = |day| { day, attempts: [], status: Status.Playing }

    ## Lowercase ASCII only; reserve exact matches before awarding repeats
    ## from the residual answer multiset, from left to right.
    grade : Str, Str -> Try(List(Mark), Failure)
    grade = |answer, attempt| {
        target = Str.to_utf8(answer)
        letters = Str.to_utf8(attempt)
        if !valid(target) { Err(Failure.BadAnswer) }
        else if !valid(letters) { Err(Failure.BadGuess) }
        else {
            flags = List.map_with_index(letters, |letter, i| (List.get(target, i) ?? 0) == letter)
            remaining = List.keep_if(List.map_with_index(target, |letter, i| { letter, exact: List.get(flags, i) ?? Bool.False }),
                |entry| !entry.exact)
            scored = List.map_with_index(letters, |letter, i| {
                if List.get(flags, i) ?? Bool.False { Mark.Exact }
                else {
                    stock = List.len(List.keep_if(remaining, |entry| entry.letter == letter))
                    prefix = List.take_first(letters, i)
                    spent = List.fold(List.map_with_index(prefix, |prior, j| { prior, j }), 0.U64,
                        |n, entry| if entry.prior == letter and !(List.get(flags, entry.j) ?? Bool.False) { n + 1 } else { n })
                    if spent < stock { Mark.Present } else { Mark.Absent }
                }
            })
            Ok(scored)
        }
    }

    guess : State, Str -> Try(Turn, Failure)
    guess = |state, word| match state.status {
        Status.Won => Err(Failure.Finished)
        Status.Lost => Err(Failure.Finished)
        Status.Playing => {
            count = List.len(state.attempts)
            if count >= 6 { Err(Failure.Finished) }
            else { match grade(solution(state.day), word) {
                Err(reason) => Err(reason)
                Ok(marks) => {
                    remaining = 5 - count
                    next = if word == solution(state.day) { Status.Won }
                        else if remaining == 0 { Status.Lost } else { Status.Playing }
                    Ok({ state: { ..state, attempts: List.append(state.attempts, word), status: next }, marks, remaining })
                }
            } }
        }
    }

    ## Rebuild exact play from a day and accepted guesses, rejecting anything
    ## after the terminal result. No out-of-band score or flags are trusted.
    replay : U64, List(Str) -> Try(State, Failure)
    replay = |day, guesses| {
        if List.len(guesses) > 6 { Err(Failure.Finished) }
        else { List.fold(guesses, Ok(start(day)), |acc, word| match acc {
            Err(reason) => Err(reason)
            Ok(state) => match guess(state, word) {
                Err(reason) => Err(reason)
                Ok(turn) => Ok(turn.state)
            }
        }) }
    }
}

valid : List(U8) -> Bool
valid = |word| List.len(word) == 5 and List.all(word, |b| b >= 97 and b <= 122)

words : List(Str)
words = ["amber", "apart", "basil", "birch", "brisk", "charm", "coral", "crane",
    "daisy", "drape", "ember", "fable", "fiber", "flint", "gleam", "grain",
    "hatch", "ivory", "lemon", "lilac", "maple", "oasis", "ocean", "pearl",
    "piano", "plume", "quilt", "river", "slate", "stone", "tulip", "woven"]
