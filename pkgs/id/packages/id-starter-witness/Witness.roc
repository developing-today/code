import calc.TextEntry
import bits.Radix
import bits.WordExpr
import units.ConversionText
import go.Go9
import go.GoText
import reversi.Reversi
import reversi.ReversiText
import snake.Snake
import snake.SnakeText
import pong.Pong
import pong.PongText
import dice.Scorecard
import dice.TurnsText

Witness := {}.{}

decimal_calculator : Str -> Bool
decimal_calculator = |expression| match TextEntry.submit(expression) {
    Ok(view) => match view.outcome {
        Ok(value) => value == "-42" and view.summary == "Result: -42"
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}
expect decimal_calculator("multiply -6 7")

programmer_expression : Str -> Bool
programmer_expression = |expression| match WordExpr.evaluate(Radix.Base.Hexadecimal, expression) {
    Ok(word) => word.word == 0x8000_0000 and word.rendered == "80000000" and word.signed == -2147483648
    Err(_) => Bool.False
}
expect programmer_expression("7fffffff + 1")

exact_temperature : Str -> Bool
exact_temperature = |line| match ConversionText.convert(line) {
    Ok(value) => value == "491671/1800 K"
    Err(_) => Bool.False
}
expect exact_temperature("32.001 F -> K")

below_zero_refusal : Str -> Bool
below_zero_refusal = |line| match ConversionText.convert(line) {
    Err(ConversionText.Failure.BelowAbsoluteZero) => Bool.True
    _ => Bool.False
}
expect below_zero_refusal("-0.001 K -> C")

go_moves : Go9.State, List(Str), U64 -> Try(Go9.State, GoText.Failure)
go_moves = |state, commands, index| match List.get(commands, index) {
    Err(_) => Ok(state)
    Ok(command) => match GoText.play(state, command) {
        Ok(entry) => go_moves(entry.state, commands, index + 1)
        Err(problem) => Err(problem)
    }
}

go_two_pass_scoring : List(Str) -> Bool
go_two_pass_scoring = |commands| match go_moves(Go9.start, commands, 0) {
    Ok(state) => match (state.status, GoText.score(state, [], 15)) {
        (Go9.Status.ScoringReady, Ok(result)) =>
            state.ply == 4 and Str.ends_with(GoText.render(state), "Consecutive passes: 2\nBoth passed. Ready to score.") and
            result == "Black: 1 | White: 8.5 (komi 7.5)\nStones B1/W1 | Territory B0/W0 | Neutral 79\nWhite wins."
        _ => Bool.False
    }
    Err(_) => Bool.False
}
expect go_two_pass_scoring(["A9", "J1", "pass", "PASS"])

reversi_legal_and_score : Str -> Bool
reversi_legal_and_score = |command| match ReversiText.apply(Reversi.start, command) {
    Ok(reply) => {
        totals = Reversi.score(reply.state)
        shown = ReversiText.render_after(reply)
        totals.black == 4 and totals.white == 1 and List.len(Reversi.legal(reply.state, Reversi.Player.White)) == 3 and
            Str.contains(shown, "\n3 . . * B * . . .\n") and Str.ends_with(shown, "Black 4 | White 1\nWhite to move.")
    }
    Err(_) => Bool.False
}
expect reversi_legal_and_score("D3")

snake_seeded_growth : List(Str) -> Bool
snake_seeded_growth = |moves| match SnakeText.replay(4, 4, 1, moves) {
    Ok(state) => match state.status {
        Snake.Status.Running => state.ticks == 2 and List.len(state.body) == 4 and
            SnakeText.render(state) == "Snake 4x4\n.*..\n.ooo\n...H\n....\nTicks: 2 | Length: 4 | Growth: 1 | Facing: south | Running"
        _ => Bool.False
    }
    Err(_) => Bool.False
}
expect snake_seeded_growth(["east", "south"])

pong_terminal : List(Str) -> Bool
pong_terminal = |commands| match PongText.replay(commands) {
    Ok(record) => match record.state.result {
        Pong.Result.Won(Pong.Side.Left) =>
            record.state.sequence == 20 and List.len(record.accepted) == 20 and
            record.state.left_score == 5 and record.state.right_score == 0 and
            Str.ends_with(PongText.render(record.state), "Left 5 | Right 0\nTicks: 20\nLeft wins.")
        _ => Bool.False
    }
    Err(_) => Bool.False
}
expect pong_terminal(List.repeat("hold up", 20))

dice_scorecard : List(Str) -> Bool
dice_scorecard = |commands| match TurnsText.replay(1, commands) {
    Ok(record) => {
        summary = Scorecard.totals(record.state.card)
        shown = TurnsText.render(record.state)
        record.state.sequence == 4 and summary.total == 22 and !summary.complete and
            Str.contains(shown, "\nones: -\n") and Str.contains(shown, "\nfive-alike: 0\nchance: 22\n")
    }
    Err(_) => Bool.False
}
expect dice_scorecard(["roll", "score five-alike", "roll", "score chance"])
