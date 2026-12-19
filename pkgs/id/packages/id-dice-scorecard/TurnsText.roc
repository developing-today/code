import Scorecard
import Turns

## Pure five-dice text UI. Exact single ASCII spaces, lowercase commands.
## `roll` draws all dice, `roll 1 3` holds existing positions 1 and 3
## (one-based, distinct, 1..5). `score CATEGORY` uses the names shown
## on the card. `-` on a slot means unused; a recorded zero shows as 0.
TurnsText := {}.{
    InputFailure := [BadCommand, BadHold, BadCategory].{}
    Failure := [Input(InputFailure), Refused(Turns.Failure)].{}
    ReplayFailure := [BadSeed, TooManyCommands, Rejected({ ordinal : U64, reason : Failure })].{}

    parse : Str -> Try(Turns.Action, InputFailure)
    parse = |command| {
        if Str.count_utf8_bytes(command) > 32 { Err(InputFailure.BadCommand) }
        else {
            parts = Str.split_on(command, " ")
            count = List.len(parts)
            verb = List.get(parts, 0) ?? ""
            if verb == "roll" {
                if count > 6 { Err(InputFailure.BadHold) }
                else parse_holds(parts, 1, [])
            } else if verb == "score" and count == 2 {
                parse_category(categories, 0, List.get(parts, 1) ?? "")
            } else { Err(InputFailure.BadCommand) }
        }
    }

    apply : Turns.State, Str -> Try(Turns.Receipt, Failure)
    apply = |state, command| match parse(command) {
        Err(problem) => Err(Failure.Input(problem))
        Ok(action) => match Turns.apply(state, action) {
            Err(problem) => Err(Failure.Refused(problem))
            Ok(receipt) => Ok(receipt)
        }
    }

    ## The first malformed or refused command is reported with 1-based ordinal.
    ## Max 64 commands (a complete game needs at most 52 accepted actions).
    replay : U64, List(Str) -> Try(Turns.Replay, ReplayFailure)
    replay = |seed, commands| {
        if List.len(commands) > 64 { Err(ReplayFailure.TooManyCommands) }
        else match Turns.start(seed) {
            Err(_) => Err(ReplayFailure.BadSeed)
            Ok(state) => walk(state, commands, 0, [])
        }
    }

    CompletedScore := { totals : Scorecard.Totals, accepted_commands : U64 }.{}
    CompletedFailure := [ReplayRejected(ReplayFailure), Incomplete({ accepted_commands : U64, open_categories : U64 })].{}

    ## Recompute the result of a complete game from trusted rules, the seed
    ## and its capped text tape. Does not establish who made the moves.
    completed_score : U64, List(Str) -> Try(CompletedScore, CompletedFailure)
    completed_score = |seed, commands| match replay(seed, commands) {
        Err(problem) => Err(CompletedFailure.ReplayRejected(problem))
        Ok(audit) => {
            summary = Scorecard.totals(audit.state.card)
            accepted_commands = audit.state.sequence
            if summary.complete { Ok({ totals: summary, accepted_commands }) }
            else {
                Err(CompletedFailure.Incomplete({
                    accepted_commands, open_categories: 13 - List.len(audit.state.card.used),
                }))
            }
        }
    }

    ResumeFailure := [TooManyCommands, SequenceExhausted, RejectedReplay(ReplayFailure)].{}

    ## Continue a trusted five-dice checkpoint. Both command budgets apply.
    ## A refused chunk returns no replacement state; ordinals are absolute.
    resume_bounded : Turns.State, List(Str), U64 -> Try(Turns.Replay, ResumeFailure)
    resume_bounded = |state, commands, limit| {
        count = List.len(commands)
        if count > 64 or count > limit { Err(ResumeFailure.TooManyCommands) }
        else if count > 18446744073709551615 - state.sequence { Err(ResumeFailure.SequenceExhausted) }
        else match walk(state, commands, 0, []) {
            Ok(result) => Ok(result)
            Err(reason) => Err(ResumeFailure.RejectedReplay(reason))
        }
    }

    render : Turns.State -> Str
    render = |state| {
        totals = Scorecard.totals(state.card)
        visible_dice = if List.is_empty(state.dice) { "-" }
            else { Str.join_with(List.map(state.dice, |face| face.to_str()), " ") }
        remaining = if totals.complete { 0 } else { 3 - state.rolls }
        status = if totals.complete { "Complete" } else { "Playing" }
        header = [
            Str.join_with(["Dice: ", visible_dice], ""),
            Str.join_with(["Rolls remaining: ", remaining.to_str(), " | ", status], ""),
        ]
        lines = List.map(categories, |category| {
            label = category_name(category)
            value = List.fold(state.card.used, "-", |acc, slot|
                if category_name(slot.category) == label { slot.points.to_str() } else { acc })
            Str.join_with([label, ": ", value], "")
        })
        summary = Str.join_with(["Upper: ", totals.upper.to_str(), " | Lower: ", totals.lower.to_str(),
            " | Bonus: ", totals.bonus.to_str(), " | Total: ", totals.total.to_str()], "")
        Str.join_with(List.concat(header, List.append(lines, summary)), "\n")
    }
}

categories : List(Scorecard.Category)
categories = [Scorecard.Category.Ones, Scorecard.Category.Twos, Scorecard.Category.Threes, Scorecard.Category.Fours, Scorecard.Category.Fives, Scorecard.Category.Sixes, Scorecard.Category.ThreeKind, Scorecard.Category.FourKind, Scorecard.Category.FullHouse, Scorecard.Category.SmallStraight, Scorecard.Category.LargeStraight, Scorecard.Category.FiveAlike, Scorecard.Category.Chance]

category_name : Scorecard.Category -> Str
category_name = |category| match category {
    Scorecard.Category.Ones => "ones"
    Scorecard.Category.Twos => "twos"
    Scorecard.Category.Threes => "threes"
    Scorecard.Category.Fours => "fours"
    Scorecard.Category.Fives => "fives"
    Scorecard.Category.Sixes => "sixes"
    Scorecard.Category.ThreeKind => "three-kind"
    Scorecard.Category.FourKind => "four-kind"
    Scorecard.Category.FullHouse => "full-house"
    Scorecard.Category.SmallStraight => "small-straight"
    Scorecard.Category.LargeStraight => "large-straight"
    Scorecard.Category.FiveAlike => "five-alike"
    Scorecard.Category.Chance => "chance"
}

parse_category : List(Scorecard.Category), U64, Str -> Try(Turns.Action, TurnsText.InputFailure)
parse_category = |slots, index, word| match List.get(slots, index) {
    Err(_) => Err(TurnsText.InputFailure.BadCategory)
    Ok(category) => if category_name(category) == word { Ok(Turns.Action.Score(category)) }
        else { parse_category(slots, index + 1, word) }
}

position_of : Str -> Try(U64, TurnsText.InputFailure)
position_of = |word| match word {
    "1" => Ok(0)
    "2" => Ok(1)
    "3" => Ok(2)
    "4" => Ok(3)
    "5" => Ok(4)
    _ => Err(TurnsText.InputFailure.BadHold)
}

parse_holds : List(Str), U64, List(U64) -> Try(Turns.Action, TurnsText.InputFailure)
parse_holds = |parts, index, held| match List.get(parts, index) {
    Err(_) => Ok(Turns.Action.Roll(held))
    Ok(word) => match position_of(word) {
        Err(problem) => Err(problem)
        Ok(position) => if List.any(held, |prior| prior == position) { Err(TurnsText.InputFailure.BadHold) }
            else { parse_holds(parts, index + 1, List.append(held, position)) }
    }
}

walk : Turns.State, List(Str), U64, List(Turns.Receipt) -> Try(Turns.Replay, TurnsText.ReplayFailure)
walk = |state, commands, index, accepted| match List.get(commands, index) {
    Err(_) => Ok({ state, accepted })
    Ok(command) => match TurnsText.apply(state, command) {
        Err(reason) => Err(TurnsText.ReplayFailure.Rejected({ ordinal: state.sequence + 1, reason }))
        Ok(receipt) => walk(receipt.state, commands, index + 1, List.append(accepted, receipt))
    }
}

expect match TurnsText.replay(1, ["roll", "roll 2 4", "score chance", "roll"]) {
    Ok(audit) => List.map(audit.accepted, |entry| entry.state.dice) ==
        [[1, 1, 5, 2, 4], [2, 1, 6, 2, 2], [], [5, 1, 6, 5, 6]] and
        Scorecard.totals(audit.state.card).total == 13
    Err(_) => Bool.False
}

expect match TurnsText.replay(1, ["roll", "score five-alike"]) {
    Ok(audit) => TurnsText.render(audit.state) == "Dice: -\nRolls remaining: 3 | Playing\nones: -\ntwos: -\nthrees: -\nfours: -\nfives: -\nsixes: -\nthree-kind: -\nfour-kind: -\nfull-house: -\nsmall-straight: -\nlarge-straight: -\nfive-alike: 0\nchance: -\nUpper: 0 | Lower: 0 | Bonus: 0 | Total: 0"
    Err(_) => Bool.False
}

expect match TurnsText.replay(1, ["roll", "roll 2 2"]) {
    Err(TurnsText.ReplayFailure.Rejected({ ordinal, reason: TurnsText.Failure.Input(TurnsText.InputFailure.BadHold) })) => ordinal == 2
    _ => Bool.False
}
expect match TurnsText.replay(1, ["roll", "score three kind"]) {
    Err(TurnsText.ReplayFailure.Rejected({ ordinal, reason: TurnsText.Failure.Input(TurnsText.InputFailure.BadCommand) })) => ordinal == 2
    _ => Bool.False
}
expect match TurnsText.replay(1, ["roll 1"]) {
    Err(TurnsText.ReplayFailure.Rejected({ ordinal, reason: TurnsText.Failure.Refused(Turns.Failure.FirstRollCannotHold) })) => ordinal == 1
    _ => Bool.False
}
expect match TurnsText.replay(1, ["score chance"]) {
    Err(TurnsText.ReplayFailure.Rejected({ ordinal, reason: TurnsText.Failure.Refused(Turns.Failure.NoRoll) })) => ordinal == 1
    _ => Bool.False
}

game : List(Str)
game = ["roll", "score ones", "roll", "score twos", "roll", "score threes", "roll", "score fours", "roll", "score fives", "roll", "score sixes", "roll", "score three-kind", "roll", "score four-kind", "roll", "score full-house", "roll", "score small-straight", "roll", "score large-straight", "roll", "score five-alike", "roll", "score chance"]
expect match TurnsText.replay(37, game) {
    Ok(audit) => audit.state.sequence == 26 and TurnsText.render(audit.state) == "Dice: -\nRolls remaining: 0 | Complete\nones: 1\ntwos: 0\nthrees: 0\nfours: 4\nfives: 0\nsixes: 18\nthree-kind: 0\nfour-kind: 0\nfull-house: 0\nsmall-straight: 0\nlarge-straight: 0\nfive-alike: 0\nchance: 15\nUpper: 23 | Lower: 15 | Bonus: 0 | Total: 38"
    Err(_) => Bool.False
}
expect match TurnsText.replay(37, List.append(game, "roll")) {
    Err(TurnsText.ReplayFailure.Rejected({ ordinal, reason: TurnsText.Failure.Refused(Turns.Failure.Completed) })) => ordinal == 27
    _ => Bool.False
}

commands_to : U64, List(Str) -> List(Str)
commands_to = |left, seen| {
    if left == 0 { seen }
    else { commands_to(left - 1, List.append(seen, "roll")) }
}
expect match TurnsText.replay(1, commands_to(65, [])) {
    Err(TurnsText.ReplayFailure.TooManyCommands) => Bool.True
    _ => Bool.False
}
