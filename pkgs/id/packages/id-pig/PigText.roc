import Pig

## Playable local two-player Pig text and audit output. Exact lowercase
## "roll"/"bank" use the current core actor; no host clock, RNG or stakes.
PigText := {}.{
    Failure := [UnknownCommand, Refused(Pig.Failure)].{}
    Evidence := [
        Rolled({ player : Pig.Player, face : U64 }),
        Banked({ player : Pig.Player, points : U64 }),
    ].{}
    Entry := { core : Pig.Accepted, evidence : Evidence }.{}
    Replay := { state : Pig.State, accepted : List(Entry) }.{}
    ReplayFailure := [TooManyCommands, BadStart(Pig.Failure), Rejected({ ordinal : U64, reason : Failure })].{}

    step : Pig.State, Str -> Try(Entry, Failure)
    step = |state, line| match line {
        "roll" => run(state, Pig.Action.Roll(state.turn))
        "bank" => run(state, Pig.Action.Bank(state.turn))
        _ => Err(Failure.UnknownCommand)
    }

    ## The first invalid action is reported one-based, with no partial success.
    replay : U64, List(Str) -> Try(Replay, ReplayFailure)
    replay = |seed, lines| {
        if List.len(lines) > 512 { Err(ReplayFailure.TooManyCommands) }
        else { match Pig.start(seed) {
            Err(reason) => Err(ReplayFailure.BadStart(reason))
            Ok(state) => replay_from(state, lines, 0, [])
        } }
    }

    render : Pig.State -> Str
    render = |state| {
        outcome = match state.outcome {
            Pig.Outcome.InPlay => Str.concat(player_name(state.turn), " to move.")
            Pig.Outcome.Won(player) => Str.concat(player_name(player), " wins.")
        }
        Str.join_with([
            "First ", state.first_score.to_str(), " | Second ", state.second_score.to_str(),
            " | Held ", state.held.to_str(), " | Actions ", state.sequence.to_str(), "\n", outcome,
        ], "")
    }

    audit_line : Entry -> Str
    audit_line = |entry| {
        prefix = Str.concat(entry.core.ordinal.to_str(), ": ")
        phrase = match entry.evidence {
            Evidence.Rolled(rolled) =>
                Str.join_with([
                    player_name(rolled.player), " rolled ", rolled.face.to_str(),
                    if rolled.face == 1 { " (bust)." } else { "." },
                ], "")
            Evidence.Banked(banked) => Str.join_with([player_name(banked.player), " banked ", banked.points.to_str(), "."], "")
        }
        Str.concat(prefix, phrase)
    }

    render_audit : Replay -> Str
    render_audit = |record| Str.join_with(List.append(List.map(record.accepted, audit_line), render(record.state)), "\n")
}

player_name : Pig.Player -> Str
player_name = |player| match player {
    Pig.Player.First => "First"
    Pig.Player.Second => "Second"
}

run : Pig.State, Pig.Action -> Try(PigText.Entry, PigText.Failure)
run = |state, action| match Pig.apply(state, action) {
    Err(reason) => Err(PigText.Failure.Refused(reason))
    Ok(core) => {
        evidence = match core.result {
            Pig.Result.Rolled(face) => PigText.Evidence.Rolled({ player: state.turn, face })
            Pig.Result.NoRoll => PigText.Evidence.Banked({ player: state.turn, points: state.held })
        }
        Ok({ core, evidence })
    }
}

replay_from : Pig.State, List(Str), U64, List(PigText.Entry) -> Try(PigText.Replay, PigText.ReplayFailure)
replay_from = |state, lines, cursor, entries| match List.get(lines, cursor) {
    Err(_) => Ok({ state, accepted: entries })
    Ok(command) => match PigText.step(state, command) {
        Err(reason) => Err(PigText.ReplayFailure.Rejected({ ordinal: cursor + 1, reason }))
        Ok(entry) => replay_from(entry.core.state, lines, cursor + 1, List.append(entries, entry))
    }
}

winning_trace : List(Str)
winning_trace = [
    "roll", "roll", "roll", "roll", "roll", "roll", "bank", "roll",
    "roll", "roll", "roll", "roll", "roll", "roll", "bank", "roll",
    "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll",
    "roll", "bank", "roll", "roll", "roll", "roll", "roll", "roll",
    "bank", "roll", "roll", "roll", "roll", "bank", "roll", "roll",
    "roll", "roll", "roll", "bank",
]

expect match PigText.replay(37, winning_trace) {
    Err(_) => Bool.False
    Ok(record) => {
        audit = PigText.render_audit(record)
        List.len(record.accepted) == 44 and record.state.rng == 2119970044 and
            Str.starts_with(audit, "1: First rolled 1 (bust).\n2: Second rolled 3.\n") and
            Str.contains(audit, "\n7: Second banked 18.\n8: First rolled 5.\n9: First rolled 1 (bust).\n") and
            Str.ends_with(audit, "\n44: Second banked 20.\nFirst 19 | Second 103 | Held 0 | Actions 44\nSecond wins.")
    }
}

expect match PigText.replay(2, ["roll", "bank"]) {
    Err(_) => Bool.False
    Ok(record) => PigText.render_audit(record) ==
        "1: First rolled 2.\n2: First banked 2.\nFirst 2 | Second 0 | Held 0 | Actions 2\nSecond to move."
}

expect match PigText.replay(37, List.append(winning_trace, "roll")) {
    Err(PigText.ReplayFailure.Rejected(problem)) => match problem.reason {
        PigText.Failure.Refused(Pig.Failure.Finished) => problem.ordinal == 45
        _ => Bool.False
    }
    _ => Bool.False
}

expect match PigText.replay(2, ["roll", "Bank", "roll"]) {
    Err(PigText.ReplayFailure.Rejected(problem)) => match problem.reason {
        PigText.Failure.UnknownCommand => problem.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match PigText.replay(2, ["bank"]) {
    Err(PigText.ReplayFailure.Rejected(problem)) => match problem.reason {
        PigText.Failure.Refused(Pig.Failure.EmptyBank) => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match PigText.replay(0, ["roll"]) {
    Err(PigText.ReplayFailure.BadStart(Pig.Failure.InvalidSeed)) => Bool.True
    _ => Bool.False
}

expect match PigText.replay(2, List.repeat("roll", 513)) {
    Err(PigText.ReplayFailure.TooManyCommands) => Bool.True
    _ => Bool.False
}
