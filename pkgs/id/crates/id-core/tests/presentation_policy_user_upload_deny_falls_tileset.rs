#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    Admission, Denial, PresentationPolicy, ReferenceFacts, Rung,
};

#[test]
fn denied_user_upload_falls_to_tileset_but_world_art_stays_rich() {
    let policy =
        PresentationPolicy::from_json(r#"{"assets":{"user_uploads":"deny"}}"#).unwrap();

    let user_art = ReferenceFacts {
        user_upload: true,
        filters: vec![],
    };
    assert_eq!(
        policy.admit(&user_art),
        Admission::Falls {
            to: Rung::Tileset,
            because: vec![Denial::UserUploads],
        }
    );

    let world_art = ReferenceFacts {
        user_upload: false,
        filters: vec![],
    };
    assert_eq!(policy.admit(&world_art), Admission::Rich);
}
