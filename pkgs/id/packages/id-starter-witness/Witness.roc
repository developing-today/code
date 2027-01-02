import cal.Icalendar
import pig.Pig
import pig.PigText
import brick.Breaker
import brick.BreakerText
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

# Public witness predicates are callable by a separate consumer package.
Witness := {}.{
    decimal_calculator : Str -> Bool
    decimal_calculator = |expression| match TextEntry.submit(expression) {
        Ok(view) => match view.outcome {
            Ok(value) => value == "-42" and view.summary == "Result: -42"
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }

    programmer_expression : Str -> Bool
    programmer_expression = |expression| match WordExpr.evaluate(Radix.Base.Hexadecimal, expression) {
        Ok(word) => word.word == 0x8000_0000 and word.rendered == "80000000" and word.signed == -2147483648
        Err(_) => Bool.False
    }

    exact_temperature : Str -> Bool
    exact_temperature = |line| match ConversionText.convert(line) {
        Ok(value) => value == "491671/1800 K"
        Err(_) => Bool.False
    }

    below_zero_refusal : Str -> Bool
    below_zero_refusal = |line| match ConversionText.convert(line) {
        Err(ConversionText.Failure.BelowAbsoluteZero) => Bool.True
        _ => Bool.False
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

    snake_seeded_growth : List(Str) -> Bool
    snake_seeded_growth = |moves| match SnakeText.replay(4, 4, 1, moves) {
        Ok(state) => match state.status {
            Snake.Status.Running => state.ticks == 2 and List.len(state.body) == 4 and
                SnakeText.render(state) == "Snake 4x4\n.*..\n.ooo\n...H\n....\nTicks: 2 | Length: 4 | Growth: 1 | Facing: south | Running"
            _ => Bool.False
        }
        Err(_) => Bool.False
    }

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

    dice_scorecard : List(Str) -> Bool
    dice_scorecard = |commands| match TurnsText.replay(1, commands) {
        Ok(record) => {
            summary = Scorecard.totals(record.state.card)
            shown = TurnsText.render(record.state)
            record.state.sequence == 4 and summary.total == 16 and !summary.complete and
                Str.contains(shown, "\nones: -\n") and Str.contains(shown, "\nfive-alike: 0\nchance: 16\n")
        }
        Err(_) => Bool.False
    }

    icalendar_folded_semantics : Str -> Bool
    icalendar_folded_semantics = |title| {
        stamp = { date: { year: 2026, month: 12, day: 5 }, hour: 1, minute: 2, second: 3 }
        event = {
            uid: "starter+fold@example", title, start: { year: 2028, month: 2, day: 29 },
            end: Icalendar.End.Exclusive({ year: 2028, month: 3, day: 1 }),
        }
        match Icalendar.export(stamp, [event]) {
            Err(_) => Bool.False
            Ok(wire) => match Icalendar.parse(wire) {
                Err(_) => Bool.False
                Ok(snapshot) => match List.first(snapshot.events) {
                    Err(_) => Bool.False
                    Ok(restored) => match restored.end {
                        Icalendar.End.Exclusive(boundary) =>
                            List.len(snapshot.events) == 1 and restored.uid == event.uid and restored.title == title and
                            restored.start.year == 2028 and restored.start.month == 2 and restored.start.day == 29 and
                            boundary.year == 2028 and boundary.month == 3 and boundary.day == 1 and
                            snapshot.stamp.date.year == 2026 and snapshot.stamp.date.month == 12 and snapshot.stamp.date.day == 5 and
                            snapshot.stamp.hour == 1 and snapshot.stamp.minute == 2 and snapshot.stamp.second == 3 and
                            Str.contains(wire, "DTSTAMP:20261205T010203Z\r\n") and
                            Str.contains(wire, "DTEND;VALUE=DATE:20280301\r\n") and
                            Str.contains(wire, "SUMMARY:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n é")
                        _ => Bool.False
                    }
                }
            }
        }
    }

    pig_moves : List(Str)
    pig_moves = [
        "roll", "roll", "roll", "roll", "roll", "roll", "bank", "roll",
        "roll", "roll", "roll", "roll", "roll", "roll", "bank", "roll",
        "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll",
        "roll", "bank", "roll", "roll", "roll", "roll", "roll", "roll",
        "bank", "roll", "roll", "roll", "roll", "bank", "roll", "roll",
        "roll", "roll", "roll", "bank",
    ]

    pig_audited_win : List(Str) -> Bool
    pig_audited_win = |commands| match PigText.replay(37, commands) {
        Err(_) => Bool.False
        Ok(session) => match (session.state.outcome, List.first(session.accepted), List.last(session.accepted)) {
            (Pig.Outcome.Won(Pig.Player.Second), Ok(first), Ok(last)) => {
                audit = PigText.render_audit(session)
                List.len(session.accepted) == 44 and first.core.ordinal == 1 and last.core.ordinal == 44 and
                    session.state.first_score == 19 and session.state.second_score == 103 and
                    Str.starts_with(audit, "1: First rolled 1 (bust).\n") and
                    Str.ends_with(audit, "\n44: Second banked 20.\nFirst 19 | Second 103 | Held 0 | Actions 44\nSecond wins.")
            }
            _ => Bool.False
        }
    }

    pig_terminal_refusal : List(Str) -> Bool
    pig_terminal_refusal = |commands| match PigText.replay(37, commands) {
        Err(PigText.ReplayFailure.Rejected({ ordinal, reason: PigText.Failure.Refused(Pig.Failure.Finished) })) => ordinal == 45
        _ => Bool.False
    }

    breaker_two_bricks : List(Str) -> Bool
    breaker_two_bricks = |commands| match BreakerText.replay([{ x: 7, y: 2 }, { x: 2, y: 2 }], 2, commands) {
        Err(_) => Bool.False
        Ok(session) => match (session.state.status, List.get(session.accepted, 2), List.last(session.accepted)) {
            (Breaker.Status.Won, Ok(first_hit), Ok(last_hit)) => match (first_hit.event, last_hit.event) {
                (Breaker.Event.Brick(first_cell), Breaker.Event.Brick(last_cell)) =>
                    first_cell.x == 7 and first_cell.y == 2 and last_cell.x == 2 and last_cell.y == 2 and
                    List.is_empty(session.state.bricks) and session.state.points == 2 and session.state.lives == 2 and
                    Str.ends_with(BreakerText.render_after(last_hit), "Points 2 | Lives 2 | Ticks 10\nWon.\nBrick cleared at 2,2.")
                _ => Bool.False
            }
            _ => Bool.False
        }
    }
}

go_moves : Go9.State, List(Str), U64 -> Try(Go9.State, GoText.Failure)
go_moves = |state, commands, index| match List.get(commands, index) {
    Err(_) => Ok(state)
    Ok(command) => match GoText.play(state, command) {
        Ok(entry) => go_moves(entry.state, commands, index + 1)
        Err(problem) => Err(problem)
    }
}

expect Witness.decimal_calculator("multiply -6 7")
expect Witness.programmer_expression("7fffffff + 1")
expect Witness.exact_temperature("32.001 F -> K")
expect Witness.below_zero_refusal("-0.001 K -> C")
expect Witness.go_two_pass_scoring(["A9", "J1", "pass", "PASS"])
expect Witness.reversi_legal_and_score("D3")
expect Witness.snake_seeded_growth(["east", "south"])
expect Witness.pong_terminal(List.repeat("hold up", 20))
expect Witness.dice_scorecard(["roll", "score five-alike", "roll", "score chance"])
expect Witness.icalendar_folded_semantics("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaé, note;")
expect Witness.pig_audited_win(Witness.pig_moves)
expect Witness.pig_terminal_refusal(List.append(Witness.pig_moves, "roll"))
expect Witness.breaker_two_bricks(List.repeat("right", 10))
