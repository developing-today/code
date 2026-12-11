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
