import tower.Tower

Consumer := {}.{}

expect {
    s = Tower.start(Tower.Size.Three)
    s.a == [1, 2, 3] and s.turns == 0 and !Tower.solved(s)
}

expect {
    Tower.target(Tower.Size.Three) == 7 and Tower.target(Tower.Size.Four) == 15
        and Tower.target(Tower.Size.Five) == 31 and Tower.disks(Tower.Size.Five) == 5
}

expect match Tower.play(Tower.start(Tower.Size.Four), Tower.Peg.B, Tower.Peg.C) {
    Err(Tower.Failure.EmptySource) => Bool.True
    _ => Bool.False
}

expect match Tower.play(Tower.start(Tower.Size.Five), Tower.Peg.A, Tower.Peg.A) {
    Err(Tower.Failure.SamePeg) => Bool.True
    _ => Bool.False
}

expect match Tower.play(Tower.start(Tower.Size.Three), Tower.Peg.A, Tower.Peg.C) {
    Err(_) => Bool.False
    Ok(s) => match Tower.play(s, Tower.Peg.A, Tower.Peg.C) {
        Err(Tower.Failure.Blocked) => s.a == [2, 3] and s.c == [1] and s.turns == 1
        _ => Bool.False
    }
}

expect {
    s = Tower.start(Tower.Size.Three)
    sequence = [(Tower.Peg.A, Tower.Peg.C), (Tower.Peg.A, Tower.Peg.B), (Tower.Peg.C, Tower.Peg.B),
        (Tower.Peg.A, Tower.Peg.C), (Tower.Peg.B, Tower.Peg.A), (Tower.Peg.B, Tower.Peg.C),
        (Tower.Peg.A, Tower.Peg.C)]
    result = List.fold(sequence, Ok(s), |previous, action| match previous {
        Err(reason) => Err(reason)
        Ok(state) => match action { (from, to) => Tower.play(state, from, to) }
    })
    match result {
        Err(_) => Bool.False
        Ok(won) => match Tower.play(won, Tower.Peg.C, Tower.Peg.A) {
            Err(Tower.Failure.Finished) => Tower.solved(won) and won.turns == 7 and won.c == [1, 2, 3]
            _ => Bool.False
        }
    }
}

expect {
    s = Tower.start(Tower.Size.Three)
    match Tower.legal(s) {
        [first, second] => match (first.from, first.to, second.from, second.to) {
            (Tower.Peg.A, Tower.Peg.B, Tower.Peg.A, Tower.Peg.C) => s.turns == 0
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    s = Tower.start(Tower.Size.Four)
    match Tower.play(s, Tower.Peg.A, Tower.Peg.C) {
        Err(_) => Bool.False
        Ok(next) => {
            options = Tower.legal(next)
            List.len(options) == 3 and List.all(options, |option| match Tower.play(next, option.from, option.to) {
                Ok(moved) => moved.turns == 2
                Err(_) => Bool.False
            })
        }
    }
}

expect {
    s = Tower.start(Tower.Size.Five)
    capped : Tower.State
    capped = { ..s, turns: 256 }
    List.len(Tower.legal(capped)) == 0
}

hop : Tower.Peg, Tower.Peg -> Tower.Move
hop = |from, to| { from, to }

three_solution : List(Tower.Move)
three_solution = [
    hop(Tower.Peg.A, Tower.Peg.C), hop(Tower.Peg.A, Tower.Peg.B),
    hop(Tower.Peg.C, Tower.Peg.B), hop(Tower.Peg.A, Tower.Peg.C),
    hop(Tower.Peg.B, Tower.Peg.A), hop(Tower.Peg.B, Tower.Peg.C),
    hop(Tower.Peg.A, Tower.Peg.C),
]

expect match Tower.replay(Tower.Size.Four, []) {
    Ok(state) => state.a == [1, 2, 3, 4] and state.turns == 0
    Err(_) => Bool.False
}

expect match Tower.replay(Tower.Size.Three, three_solution) {
    Ok(state) => Tower.solved(state) and state.turns == 7 and state.c == [1, 2, 3]
    Err(_) => Bool.False
}

expect match Tower.replay(Tower.Size.Three, [hop(Tower.Peg.A, Tower.Peg.C), hop(Tower.Peg.A, Tower.Peg.C)]) {
    Err(Tower.ReplayFailure.Rejected(problem)) => match problem.reason {
        Tower.Failure.Blocked => problem.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Tower.replay(Tower.Size.Three, List.repeat(hop(Tower.Peg.A, Tower.Peg.C), 257)) {
    Err(Tower.ReplayFailure.TooLong) => Bool.True
    _ => Bool.False
}

expect match Tower.replay(Tower.Size.Three, List.append(three_solution, hop(Tower.Peg.C, Tower.Peg.A))) {
    Err(Tower.ReplayFailure.Rejected(problem)) => match problem.reason {
        Tower.Failure.Finished => problem.ordinal == 8
        _ => Bool.False
    }
    _ => Bool.False
}
