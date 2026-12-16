#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{
    DEFAULT_TEXT_WIDTH, MAX_SCREEN_WIDTH, MAX_TEXT_LINES, TextSurface, WorldSurface,
};

#[test]
fn text_surface_wraps_caps_width_and_rejects_controls_or_overflow() {
    assert!(TextSurface::with_width(0, vec!["hi".to_owned()]).is_err());
    assert!(TextSurface::new(vec!["bad\x1b[31m".to_owned()]).is_err());

    let capped = TextSurface::with_width(MAX_SCREEN_WIDTH + 50, vec!["hello".to_owned()]).unwrap();
    assert_eq!(usize::from(capped.width), MAX_SCREEN_WIDTH);

    let default = TextSurface::new(vec!["one".to_owned(), "two".to_owned()]).unwrap();
    assert_eq!(usize::from(default.width), DEFAULT_TEXT_WIDTH);
    assert_eq!(default.render_text(), "one\ntwo");
    assert_eq!(WorldSurface::Text(default).text_projection(), "one\ntwo");

    let wrapped = TextSurface::with_width(5, vec!["hello world".to_owned()]).unwrap();
    assert_eq!(wrapped.lines, vec!["hello", "world"]);

    let too_many: Vec<String> = (0..=MAX_TEXT_LINES).map(|_| "x".to_owned()).collect();
    assert!(TextSurface::new(too_many).is_err());
}
