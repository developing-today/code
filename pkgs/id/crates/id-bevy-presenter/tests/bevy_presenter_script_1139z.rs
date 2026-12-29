//! Integration contract tests for `id-bevy-presenter` surface constants and
//! keyboard/gamepad move-script parsing (`Refs #5781`, `Refs #13705`).

use id_bevy_presenter::{
    PRESENTER_LAG_BUDGET, Press, SURFACE_SIZE, TICKS_PER_PRESS, parse_script,
};

#[test]
fn presenter_surface_and_lag_constants_are_pinned() {
    assert_eq!(SURFACE_SIZE, (640, 480));
    assert_eq!(PRESENTER_LAG_BUDGET, 8);
    assert_eq!(TICKS_PER_PRESS, 3);
}

#[test]
fn parse_script_decodes_keyboard_and_gamepad_moves_and_rejects_unknown_chars() {
    assert_eq!(parse_script(""), Ok(Vec::new()));

    let moves = match parse_script("RLUDrlud") {
        Ok(presses) => presses,
        Err(_) => {
            assert!(false, "expected valid move script to parse");
            return;
        }
    };
    assert_eq!(moves.len(), 8);
    assert!(moves[..4].iter().all(|step| matches!(step, Press::Key(_))));
    assert!(moves[4..].iter().all(|step| matches!(step, Press::Pad(_))));

    assert_eq!(parse_script("R?L"), Err('?'));
    assert_eq!(parse_script("x"), Err('x'));
}
