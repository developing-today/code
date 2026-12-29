#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    Admission, Denial, Permit, PresentationPolicy, ReferenceFacts, Rung,
};

#[test]
fn denied_user_uploads_fall_to_tileset_while_world_art_stays_rich() {
    let mut policy = PresentationPolicy::default();
    policy.assets.user_uploads = Permit::Deny;

    let upload = ReferenceFacts {
        user_upload: true,
        filters: vec![],
    };
    assert_eq!(
        policy.admit(&upload),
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

#[test]
fn max_rung_caps_only_when_poorer_than_effective_rung() {
    let mut policy = PresentationPolicy::default();
    policy.assets.user_uploads = Permit::Deny;
    policy.assets.max_rung = Rung::Static;

    let upload = ReferenceFacts {
        user_upload: true,
        filters: vec![],
    };
    // Tileset is already poorer than Static, so MaxRung(Static) is not emitted.
    assert_eq!(
        policy.admit(&upload),
        Admission::Falls {
            to: Rung::Tileset,
            because: vec![Denial::UserUploads],
        }
    );

    // Glyph is poorer than Tileset, so both UserUploads and MaxRung(Glyph) are emitted.
    policy.assets.max_rung = Rung::Glyph;
    assert_eq!(
        policy.admit(&upload),
        Admission::Falls {
            to: Rung::Glyph,
            because: vec![Denial::MaxRung(Rung::Glyph), Denial::UserUploads],
        }
    );
}
