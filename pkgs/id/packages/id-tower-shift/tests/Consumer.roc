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
