import brass.Episode
import brass.Checkpoint
import brass.Harbor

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

harbor_play : List(Str) -> Harbor.State
harbor_play = |lines| List.fold(lines, Harbor.start, |state, line| {
    next = Harbor.command(state, line)
    next.state
})

expect {
    blocked = Harbor.command(Harbor.start, "throw line")
    low_light = harbor_play(["east", "take line", "west", "throw line"])
    west = harbor_play(["east", "take line", "west", "north", "aim east", "aim west", "south", "throw line"])
    !blocked.state.won and low_light.rope and !low_light.won and !west.beam and !west.won
}

expect {
    ready = harbor_play(["east", "take line", "west", "north", "aim east", "south"])
    match Harbor.snapshot(ready) {
        Ok(saved) => match Harbor.restore(saved) {
            Ok(restored) => {
                rescue = Harbor.command(restored, "throw line")
                match Harbor.snapshot(rescue.state) {
                    Ok(won) => saved == "BL2:P110" and won == "BL2:P111" and rescue.state.won
                    Err(_) => Bool.False
                }
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
}

expect match (Harbor.restore("BL1:E0000"), Harbor.restore("BL2:T111"),
    Harbor.restore("BL2:P011"), Harbor.restore("BL2:P112"), Harbor.restore("BL2:P000 ")) {
    (Err(Harbor.Failure.BadFormat), Err(Harbor.Failure.UnreachableState),
        Err(Harbor.Failure.UnreachableState), Err(Harbor.Failure.BadFormat),
        Err(Harbor.Failure.BadFormat)) => Bool.True
    _ => Bool.False
}

expect {
    in_shed = play(["e"])
    help = Episode.command(in_shed, "hint")
    match (Checkpoint.snapshot(in_shed), Checkpoint.snapshot(help.state)) {
        (Ok(before), Ok(after)) => before == after and help.text == "HINT: Go west to look for the lantern in the entry."
        _ => Bool.False
    }
}

expect {
    in_tower = harbor_play(["e", "take rope", "w", "n", "aim west"])
    help = Harbor.command(in_tower, "hint")
    match (Harbor.snapshot(in_tower), Harbor.snapshot(help.state)) {
        (Ok(before), Ok(after)) => before == after and help.text == "HINT: Aim the beacon down the rescue channel named in the shed log."
        _ => Bool.False
    }
}

expect {
    finished = Harbor.command(harbor_play(["e", "take line", "w", "n", "aim east", "s", "throw line"]), "hint")
    bell = Episode.command(play(["take lantern", "e", "take oil", "light lantern", "w", "n", "ring bell"]), "hint")
    finished.state.won and bell.state.won and finished.text == "HINT: The pilot is safe. You have finished the rescue." and
        bell.text == "HINT: The bell is ringing. Use next for the harbor rescue."
}
