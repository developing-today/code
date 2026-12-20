import brass.Episode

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
