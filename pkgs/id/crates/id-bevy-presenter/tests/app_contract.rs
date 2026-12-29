#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bevy_presenter::app::{
    AVATAR, InFlight, LocalAvatar, MoveRequest, PIXELS_PER_UNIT, STEP, presenter_schema,
};

#[test]
fn presenter_constants_resources_and_schema_are_valid() {
    assert_eq!(AVATAR, "avatar-you");
    assert!(STEP > 0.0);
    assert!(PIXELS_PER_UNIT > 0.0);

    let avatar = LocalAvatar(AVATAR.to_owned());
    assert_eq!(avatar.0, "avatar-you");
    assert_eq!(MoveRequest::default(), MoveRequest(None));
    let _in_flight = InFlight::default();

    let schema = presenter_schema();
    assert!(schema.rule("name").is_some());
    assert!(schema.rule("position").is_some());
}
