import Game
import View

## Pure command adapter for local player-facing input. It is not a host
## admission layer or a serialized protocol.
Command := {}.{
    ParseFailure := [TooLong, Syntax, BadColumn, BadCount].{}
    Failure := [Input(ParseFailure), Refused(Game.Failure)].{}
    Accepted := { move : Game.Move, next : Game.State, shown : View.Player }.{}

    parse : Str -> Try(Game.Move, ParseFailure)
    parse = |text| {
        if Str.count_utf8_bytes(text) > 64 {
            Err(ParseFailure.TooLong)
        } else {
            words = List.keep_if(Str.split_on(text, " "), |piece| piece != "")
            parse_words(words)
        }
    }

    ## Canonical spelling shared by local archives and legal-move listings.
    format : Game.Move -> Try(Str, {})
    format = |command| match command {
        Game.Move.Draw => Ok("draw")
        Game.Move.Recycle => Ok("recycle")
        Game.Move.WasteToFoundation => Ok("waste-foundation")
        Game.Move.WasteToTableau(dest) =>
            if dest < 7 { Ok(Str.join_with(["waste-tableau", (dest + 1).to_str()], " ")) } else { Err({}) }
        Game.Move.TableauToFoundation(source) =>
            if source < 7 { Ok(Str.join_with(["foundation", (source + 1).to_str()], " ")) } else { Err({}) }
        Game.Move.TableauToTableau(move) =>
            if move.source < 7 and move.dest < 7 and move.count >= 1 and move.count <= 13 {
                Ok(Str.join_with(["tableau", (move.source + 1).to_str(), (move.dest + 1).to_str(), move.count.to_str()], " "))
            } else {
                Err({})
            }
    }

    turn : Game.State, Str -> Try(Accepted, Failure)
    turn = |state, text| match parse(text) {
        Err(problem) => Err(Failure.Input(problem))
        Ok(move) => match Game.play(state, move) {
            Err(reason) => Err(Failure.Refused(reason))
            Ok(next) => Ok({ move, next, shown: View.player(next) })
        }
    }
}

parse_words : List(Str) -> Try(Game.Move, Command.ParseFailure)
parse_words = |words| {
    verb = List.first(words) ?? ""
    count = List.len(words)
    if count == 1 {
        match verb {
            "draw" => Ok(Game.Move.Draw)
            "recycle" => Ok(Game.Move.Recycle)
            "waste-foundation" => Ok(Game.Move.WasteToFoundation)
            _ => Err(Command.ParseFailure.Syntax)
        }
    } else if count == 2 and verb == "waste-tableau" {
        match parse_column(List.get(words, 1) ?? "") {
            Err(problem) => Err(problem)
            Ok(dest) => Ok(Game.Move.WasteToTableau(dest))
        }
    } else if count == 2 and verb == "foundation" {
        match parse_column(List.get(words, 1) ?? "") {
            Err(problem) => Err(problem)
            Ok(source) => Ok(Game.Move.TableauToFoundation(source))
        }
    } else if count == 4 and verb == "tableau" {
        match parse_column(List.get(words, 1) ?? "") {
            Err(problem) => Err(problem)
            Ok(source) => match parse_column(List.get(words, 2) ?? "") {
                Err(problem) => Err(problem)
                Ok(dest) => match token_index(stack_counts, List.get(words, 3) ?? "") {
                    Err(_) => Err(Command.ParseFailure.BadCount)
                    Ok(index) => Ok(Game.Move.TableauToTableau({ source, dest, count: index + 1 }))
                }
            }
        }
    } else {
        Err(Command.ParseFailure.Syntax)
    }
}

stack_counts : List(Str)
stack_counts = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13"]

parse_column : Str -> Try(U64, Command.ParseFailure)
parse_column = |text|
    match token_index(List.take_first(stack_counts, 7), text) {
        Ok(index) => Ok(index)
        Err(_) => Err(Command.ParseFailure.BadColumn)
    }

token_index : List(Str), Str -> Try(U64, {})
token_index = |labels, text| List.fold_with_index(labels, Err({}), |found, label, i|
    if label == text { Ok(i) } else { found })

expect match Command.parse(" draw ") {
    Ok(Game.Move.Draw) => Bool.True
    _ => Bool.False
}
expect match Command.parse("recycle") {
    Ok(Game.Move.Recycle) => Bool.True
    _ => Bool.False
}
expect match Command.parse("waste-foundation") {
    Ok(Game.Move.WasteToFoundation) => Bool.True
    _ => Bool.False
}
expect match Command.parse("waste-tableau 7") {
    Ok(Game.Move.WasteToTableau(6)) => Bool.True
    _ => Bool.False
}
expect match Command.parse("foundation 1") {
    Ok(Game.Move.TableauToFoundation(0)) => Bool.True
    _ => Bool.False
}
expect match Command.parse("tableau  1 7 13") {
    Ok(Game.Move.TableauToTableau(move)) => move.source == 0 and move.dest == 6 and move.count == 13
    _ => Bool.False
}

expect match Command.parse(Str.join_with(List.repeat("x", 65), "")) {
    Err(Command.ParseFailure.TooLong) => Bool.True
    _ => Bool.False
}

expect match Command.parse("draw again") {
    Err(Command.ParseFailure.Syntax) => Bool.True
    _ => Bool.False
}
expect match Command.parse("foundation 0") {
    Err(Command.ParseFailure.BadColumn) => Bool.True
    _ => Bool.False
}
expect match Command.parse("tableau 1 7 14") {
    Err(Command.ParseFailure.BadCount) => Bool.True
    _ => Bool.False
}

fixture : Game.State
fixture = {
    piles: [{ hidden: ["C2"], visible: ["CA"] }],
    supply: { stock: ["S3"], waste: [], may_recycle: Bool.True },
    foundations: [0, 0, 0, 0],
    sequence: 0,
    won: Bool.False,
}

expect match Command.turn(fixture, "foundation 1") {
    Err(_) => Bool.False
    Ok(accepted) => match accepted.move {
        Game.Move.TableauToFoundation(0) =>
            accepted.shown.sequence == 1 and accepted.shown.foundations == [1, 0, 0, 0] and
            List.map(accepted.shown.tableau, |pile| pile.visible) == [["C2"]] and accepted.next.sequence == 1
        _ => Bool.False
    }
}

expect match Command.turn(fixture, "foundation 1 extra") {
    Err(Command.Failure.Input(Command.ParseFailure.Syntax)) => Bool.True
    _ => Bool.False
}

expect match Command.turn(fixture, "foundation 7") {
    Err(Command.Failure.Refused(Game.Failure.InvalidMove)) => Bool.True
    _ => Bool.False
}
