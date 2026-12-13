import game.Go9
import game.GoText

TextConsumer := {}.{}

expect match GoText.play(Go9.start, "A9") {
    Err(_) => Bool.False
    Ok(opened) => match GoText.play(opened.state, "pass") {
        Err(_) => Bool.False
        Ok(first_pass) => match GoText.play(first_pass.state, "PASS") {
            Err(_) => Bool.False
            Ok(second_pass) => match GoText.score(second_pass.state, [], 15) {
                Err(_) => Bool.False
                Ok(result) => Str.starts_with(result, "Black: 81 | White: 7.5 (komi 7.5)") and Str.ends_with(result, "Black wins.")
            }
        }
    }
}

round_trip_coordinate : U64 -> Bool
round_trip_coordinate = |offset| {
    x = offset % 9
    y = offset / 9
    matches = match GoText.format_coordinate({ x, y }) {
        Err(_) => Bool.False
        Ok(label) => match GoText.coordinate(label) {
            Err(_) => Bool.False
            Ok(cell) => cell.x == x and cell.y == y
        }
    }
    matches and if offset == 80 { Bool.True } else { round_trip_coordinate(offset + 1) }
}

expect round_trip_coordinate(0)

expect {
    valid = match (
        GoText.format_coordinate({ x: 7, y: 0 }),
        GoText.format_coordinate({ x: 8, y: 8 }),
        GoText.format_coordinate({ x: 0, y: 8 }),
    ) {
        (Ok(h), Ok(j), Ok(a)) => h == "H9" and j == "J1" and a == "A1"
        _ => Bool.False
    }
    outside = match (
        GoText.format_coordinate({ x: 9, y: 0 }),
        GoText.format_coordinate({ x: 0, y: 18446744073709551615 }),
    ) {
        (Err(GoText.Failure.BadCoordinate), Err(GoText.Failure.BadCoordinate)) => Bool.True
        _ => Bool.False
    }
    valid and outside
}
