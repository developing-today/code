import brass.Floodgate

FloodgateConsumer := {}.{}

play : List(Str) -> Floodgate.Reply
play = |commands| List.fold(commands, Floodgate.command(Floodgate.start, "look"),
    |previous, line| Floodgate.command(previous.state, line))

expect play(["look"]).text == "FLOODGATE WATCH: Store east, pump north, keeper west."

expect {
    blocked = play(["w", "raise gate"])
    !blocked.state.open and blocked.text == "Water pressure holds the gate shut."
}

expect {
    blocked = play(["n", "drain"])
    !blocked.state.drained and blocked.text == "Fit its wheel before using the pump."
}

expect {
    fitted = play(["e", "take wheel", "w", "n", "fit wheel"])
    fitted.state.running and !fitted.state.wheel and !fitted.state.drained
}

expect {
    blocked = play(["e", "take wheel", "w", "n", "fit wheel", "drain", "s", "w", "escort keeper"])
    blocked.state.drained and !blocked.state.won and blocked.text == "The keeper cannot cross until the gate is raised."
}

expect {
    complete = play(["e", "read note", "take wheel", "w", "n", "fit wheel", "drain", "s", "w", "raise gate", "escort keeper"])
    complete.state.won and complete.state.open and complete.text == "The keeper crosses safely and thanks you for the watch."
}

expect {
    repeated = play(["e", "take wheel", "w", "n", "fit wheel", "s", "e", "take wheel"])
    repeated.state.running and !repeated.state.wheel and repeated.text == "The spare hook is empty."
}
