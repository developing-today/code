import brass.Episode
import brass.Checkpoint

Consumer := {}.{}

play : List(Str) -> Episode.State
play = |lines| List.fold(lines, Episode.start, |state, line| {
    next = Episode.command(state, line)
    next.state
})

expect {
    blocked = Episode.command(Episode.start, "n")
    still_at_entry = Episode.command(blocked.state, "look")
    blocked.text == "The stair is too dark. Bring a light." and
    still_at_entry.text == "A brass lantern hangs in the entry. A workshop lies east; an unlit stair leads north."
}

expect {
    state = play(["e", "take oil", "light lantern"])
    bag = Episode.command(state, "i")
    state.oil and !state.lit and !state.lantern and bag.text == "You carry an oil flask."
}

expect {
    state = play(["take lantern", "e", "take oil", "light lantern", "w", "e", "take oil"])
    state.lit and state.lantern and !state.oil and !state.won
}

expect {
    state = play(["take lantern", "east", "take oil", "west", "light lantern", "north", "ring bell"])
    exit_attempt = Episode.command(state, "south")
    look = Episode.command(exit_attempt.state, "look")
    state.won and exit_attempt.state.won and look.text == "The bell rings above the fog. The harbor answers."
}

expect {
    state = play(["ring bell", "take oil", "invalid command"])
    !state.won and !state.oil and !state.lit and !state.lantern
}

expect match Checkpoint.snapshot(Episode.start) {
    Ok(saved) => saved == "BL1:E0000"
    Err(_) => Bool.False
}

expect {
    original = play(["take lantern", "e", "take oil", "w", "light lantern", "n"])
    match Checkpoint.snapshot(original) {
        Err(_) => Bool.False
        Ok(saved) => match Checkpoint.restore(saved) {
            Err(_) => Bool.False
            Ok(restored) => {
                resumed = Episode.command(restored, "ring bell")
                match Checkpoint.snapshot(resumed.state) {
                    Ok(won) => saved == "BL1:V1010" and won == "BL1:V1011" and resumed.state.won
                    Err(_) => Bool.False
                }
            }
        }
    }
}

expect match (
    Checkpoint.restore("BL2:E0000"),
    Checkpoint.restore("BL1:X0000"),
    Checkpoint.restore("BL1:E0002"),
    Checkpoint.restore("BL1:E0000 "),
) {
    (Err(Checkpoint.Failure.BadFormat), Err(Checkpoint.Failure.BadFormat), Err(Checkpoint.Failure.BadFormat), Err(Checkpoint.Failure.BadFormat)) => Bool.True
    _ => Bool.False
}

expect match (
    Checkpoint.restore("BL1:E0010"),
    Checkpoint.restore("BL1:V1000"),
    Checkpoint.restore("BL1:W1110"),
    Checkpoint.restore("BL1:E1011"),
    Checkpoint.snapshot({ ..Episode.start, won: Bool.True }),
) {
    (Err(Checkpoint.Failure.UnreachableState), Err(Checkpoint.Failure.UnreachableState),
        Err(Checkpoint.Failure.UnreachableState), Err(Checkpoint.Failure.UnreachableState),
        Err(Checkpoint.Failure.UnreachableState)) => Bool.True
    _ => Bool.False
}
