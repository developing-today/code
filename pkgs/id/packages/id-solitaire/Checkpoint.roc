import Deal
import Game

## Typed, in-memory replay boundary. Only the ordered deal and accepted
## commands are inputs; callers never supply an alleged restored position.
Checkpoint := {}.{
    Record := { version : U64, deal : List(Str), accepted : List(Game.Move) }.{}
    Failure := [
        UnsupportedVersion(U64), DealMismatch, InvalidDeal(Deal.Failure),
        Rejected({ ordinal : U64, cause : Game.Failure }),
    ].{}

    rules_version : U64
    rules_version = 1

    restore : List(Str), Record -> Try(Game.State, Failure)
    restore = |expected_deal, record| {
        if record.version != rules_version {
            Err(Failure.UnsupportedVersion(record.version))
        } else if record.deal != expected_deal {
            Err(Failure.DealMismatch)
        } else {
            match Game.start(record.deal) {
                Err(problem) => Err(Failure.InvalidDeal(problem))
                Ok(start) => List.fold(record.accepted, Ok(start), |outcome, command|
                    match outcome {
                        Err(problem) => Err(problem)
                        Ok(state) => match Game.play(state, command) {
                            Ok(next) => Ok(next)
                            Err(cause) => Err(Failure.Rejected({ ordinal: state.sequence + 1, cause }))
                        }
                    })
            }
        }
    }
}

fixture_deal : List(Str)
fixture_deal = [
    "CA", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "CJ", "CQ", "CK",
    "DA", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "DJ", "DQ", "DK",
    "HA", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "HJ", "HQ", "HK",
    "SA", "S2", "S3", "S4", "S5", "S6", "S7", "S8", "S9", "S10", "SJ", "SQ", "SK",
]

checkpoint : Checkpoint.Record
checkpoint = {
    version: Checkpoint.rules_version,
    deal: fixture_deal,
    accepted: [Game.Move.Draw, Game.Move.TableauToFoundation(0)],
}

expect match Checkpoint.restore(fixture_deal, checkpoint) {
    Err(_) => Bool.False
    Ok(position) => match Game.play(position, Game.Move.Draw) {
        Err(_) => Bool.False
        Ok(continued) =>
            position.sequence == 2 and position.foundations == [1, 0, 0, 0] and
            position.supply.waste == ["H3"] and continued.sequence == 3 and
            continued.supply.waste == ["H3", "H4"] and !continued.won
    }
}

expect match Checkpoint.restore(fixture_deal, { ..checkpoint, version: 2 }) {
    Err(Checkpoint.Failure.UnsupportedVersion(2)) => Bool.True
    _ => Bool.False
}

expect {
    # Same cards and count, different first-deal position.
    wrong_order = List.append(List.drop_first(fixture_deal, 1), "CA")
    match Checkpoint.restore(wrong_order, checkpoint) {
        Err(Checkpoint.Failure.DealMismatch) => Bool.True
        _ => Bool.False
    }
}

expect {
    short_deal = List.drop_last(fixture_deal, 1)
    match Checkpoint.restore(short_deal, { ..checkpoint, deal: short_deal }) {
        Err(Checkpoint.Failure.InvalidDeal(Deal.Failure.BadSize(51))) => Bool.True
        _ => Bool.False
    }
}

expect {
    # The first ace move is legal. Its repetition is not; the later
    # valid draw must not repair or obscure the rejected position.
    history = [Game.Move.TableauToFoundation(0), Game.Move.TableauToFoundation(0), Game.Move.Draw]
    match Checkpoint.restore(fixture_deal, { ..checkpoint, accepted: history }) {
        Err(Checkpoint.Failure.Rejected(problem)) => match problem.cause {
            Game.Failure.InvalidMove => problem.ordinal == 2
            _ => Bool.False
        }
        _ => Bool.False
    }
}
