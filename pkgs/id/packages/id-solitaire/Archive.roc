import Checkpoint
import Command
import Deal
import Game

## Trusted local archive: contains the full ordered deal, including card
## identities that must not go to a player view. Not a host wire protocol.
Archive := {}.{
    Failure := [TooLarge, BadFrame, BadVersion, BadDeal, BadCommand(U64)].{}

    encode : Checkpoint.Record -> Try(Str, Failure)
    encode = |record| {
        if record.version != Checkpoint.rules_version {
            Err(Failure.BadVersion)
        } else if List.len(record.accepted) > max_commands {
            Err(Failure.TooLarge)
        } else {
            match Deal.open(record.deal) {
                Err(_) => Err(Failure.BadDeal)
                Ok(_) =>
                    match List.fold_with_index(record.accepted, Ok([]), add_line) {
                        Err(problem) => Err(problem)
                        Ok(commands) => Ok(Str.join_with(
                            List.concat([header, Str.join_with(record.deal, " ")], List.append(commands, "")),
                            "\n",
                        ))
                    }
            }
        }
    }

    decode : Str -> Try(Checkpoint.Record, Failure)
    decode = |text| {
        if Str.count_utf8_bytes(text) > max_bytes {
            Err(Failure.TooLarge)
        } else {
            rows = Str.split_on(text, "\n")
            if List.len(rows) < 3 or List.last(rows) != Ok("") {
                Err(Failure.BadFrame)
            } else {
                decoded_header = List.first(rows) ?? ""
                if decoded_header != header {
                    if Str.starts_with(decoded_header, header_prefix) {
                        Err(Failure.BadVersion)
                    } else {
                        Err(Failure.BadFrame)
                    }
                } else {
                    deal = Str.split_on(List.get(rows, 1) ?? "", " ")
                    command_rows = List.drop_last(List.drop_first(rows, 2), 1)
                    if List.len(command_rows) > max_commands {
                        Err(Failure.TooLarge)
                    } else {
                        match Deal.open(deal) {
                            Err(_) => Err(Failure.BadDeal)
                            Ok(_) => match List.fold_with_index(command_rows, Ok([]), read_line) {
                                Err(problem) => Err(problem)
                                Ok(accepted) => Ok({ version: Checkpoint.rules_version, deal, accepted })
                            }
                        }
                    }
                }
            }
        }
    }
}

header_prefix : Str
header_prefix = "ID-SOLITAIRE-REPLAY "

header : Str
header = "ID-SOLITAIRE-REPLAY 1"

max_commands : U64
max_commands = 2048

max_bytes : U64
max_bytes = 65536

add_line : Try(List(Str), Archive.Failure), Game.Move, U64 -> Try(List(Str), Archive.Failure)
add_line = |state, move, index| match state {
    Err(problem) => Err(problem)
    Ok(lines) => match move_text(move) {
        Err(_) => Err(Archive.Failure.BadCommand(index + 1))
        Ok(line) => Ok(List.append(lines, line))
    }
}

read_line : Try(List(Game.Move), Archive.Failure), Str, U64 -> Try(List(Game.Move), Archive.Failure)
read_line = |state, line, index| match state {
    Err(problem) => Err(problem)
    Ok(commands) =>
        match Command.parse(line) {
            Err(_) => Err(Archive.Failure.BadCommand(index + 1))
            Ok(move) => match move_text(move) {
                Err(_) => Err(Archive.Failure.BadCommand(index + 1))
                Ok(canonical) =>
                    if canonical == line {
                        Ok(List.append(commands, move))
                    } else {
                        Err(Archive.Failure.BadCommand(index + 1))
                    }
            }
        }
}

move_text : Game.Move -> Try(Str, {})
move_text = |command| match command {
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

fixture_deal : List(Str)
fixture_deal = [
    "CA", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "CJ", "CQ", "CK",
    "DA", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "DJ", "DQ", "DK",
    "HA", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "HJ", "HQ", "HK",
    "SA", "S2", "S3", "S4", "S5", "S6", "S7", "S8", "S9", "S10", "SJ", "SQ", "SK",
]

base : Checkpoint.Record
base = {
    version: Checkpoint.rules_version,
    deal: fixture_deal,
    accepted: [Game.Move.Draw, Game.Move.TableauToFoundation(0)],
}

expect match Archive.encode(base) {
    Err(_) => Bool.False
    Ok(text) => match Archive.decode(text) {
        Err(_) => Bool.False
        Ok(record) => match Checkpoint.restore(fixture_deal, record) {
            Err(_) => Bool.False
            Ok(position) =>
                Str.ends_with(text, "\ndraw\nfoundation 1\n") and
                record.deal == fixture_deal and position.sequence == 2 and
                position.supply.waste == ["H3"] and position.foundations == [1, 0, 0, 0]
        }
    }
}

expect {
    rows = [header, Str.join_with(fixture_deal, " "),
        "draw", "recycle", "waste-foundation", "waste-tableau 7", "foundation 1", "tableau 1 7 13", ""]
    text = Str.join_with(rows, "\n")
    match Archive.decode(text) {
        Err(_) => Bool.False
        Ok(record) => match Archive.encode(record) {
            Err(_) => Bool.False
            Ok(canonical) => List.len(record.accepted) == 6 and canonical == text
        }
    }
}

expect match Archive.decode("ID-SOLITAIRE-REPLAY 2\nCA\n") {
    Err(Archive.Failure.BadVersion) => Bool.True
    _ => Bool.False
}

expect match Archive.decode("ID-SOLITAIRE-REPLAY 1\nCA\n") {
    Err(Archive.Failure.BadDeal) => Bool.True
    _ => Bool.False
}

expect {
    text = Str.join_with([header, Str.join_with(fixture_deal, " "), "draw", " foundation 1", ""], "\n")
    match Archive.decode(text) {
        Err(Archive.Failure.BadCommand(2)) => Bool.True
        _ => Bool.False
    }
}

expect match Archive.encode({ ..base, accepted: [Game.Move.WasteToTableau(7)] }) {
    Err(Archive.Failure.BadCommand(1)) => Bool.True
    _ => Bool.False
}

expect match Archive.encode({ ..base, accepted: List.repeat(Game.Move.Draw, 2049) }) {
    Err(Archive.Failure.TooLarge) => Bool.True
    _ => Bool.False
}

expect match Archive.encode(base) {
    Err(_) => Bool.False
    Ok(text) => match Archive.decode(text) {
        Err(_) => Bool.False
        Ok(record) => match Checkpoint.restore(List.append(List.drop_first(fixture_deal, 1), "CA"), record) {
            Err(Checkpoint.Failure.DealMismatch) => Bool.True
            _ => Bool.False
        }
    }
}
