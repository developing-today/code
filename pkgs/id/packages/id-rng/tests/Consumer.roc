import rng.Rng

Consumer := {}.{}

ResultRow : { state : U64, faces : List(U64) }

replay : U64, U64 -> ResultRow
replay = |state, count| List.fold(List.repeat(0.U8, count), { state, faces: [] }, |acc, _| {
    rolled = Rng.roll_six(acc.state)
    { state: rolled.state, faces: List.append(acc.faces, rolled.face) }
})

expect Rng.initialize(0) == 2685821657736338717.U64
expect Rng.initialize(3) == 3.U64 and Rng.initialize(18446744073709551615.U64) == 18446744073709551615.U64
expect Rng.step(0) == 8748534153485358512.U64
expect Rng.step(1) == 1082269761.U64
expect Rng.step(18446744073709551615.U64) == 1065361344.U64

expect replay(Rng.initialize(0), 12) == {
    state: 3812374786672744057.U64, faces: [4, 1, 6, 3, 1, 6, 3, 2, 4, 2, 5, 2],
}

expect replay(Rng.initialize(3), 12) == {
    state: 2218958084732182517.U64, faces: [4, 1, 4, 2, 6, 3, 3, 4, 4, 2, 2, 6],
}

expect replay(Rng.initialize(18446744073709551615.U64), 12) == {
    state: 8799670602752514400.U64, faces: [1, 6, 1, 2, 3, 5, 4, 3, 5, 3, 4, 5],
}

expect {
    head = replay(Rng.initialize(42), 5)
    tail = replay(head.state, 7)
    { state: tail.state, faces: List.concat(head.faces, tail.faces) } == replay(Rng.initialize(42), 12)
}

expect {
    initial = { state: 1.U64, seen: [1.U64], ok: Bool.True }
    result = List.fold(List.repeat(0.U8, 512), initial, |acc, _| {
        got = Rng.roll_six(acc.state)
        {
            state: got.state,
            seen: List.append(acc.seen, got.state),
            ok: acc.ok and got.state != 0 and got.face >= 1 and got.face <= 6 and
                !List.any(acc.seen, |prior| prior == got.state),
        }
    })
    result.ok and List.len(result.seen) == 513
}
