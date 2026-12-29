#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    Admission, Denial, Permit, PresentationPolicy, ReferenceFacts, Rung,
};

#[test]
fn denied_user_upload_falls_to_tileset_while_builtin_remains_rich() {
    let mut policy = PresentationPolicy::default();
    policy.assets.user_uploads = Permit::Deny;

    let builtin = ReferenceFacts {
        user_upload: false,
        filters: Vec::new(),
    };
    assert_eq!(policy.admit(&builtin), Admission::Rich);

    let upload = ReferenceFacts {
        user_upload: true,
        filters: Vec::new(),
    };
    assert_eq!(
        policy.admit(&upload),
        Admission::Falls {
            to: Rung::Tileset,
            because: vec![Denial::UserUploads],
        }
    );
}

#[test]
fn max_rung_caps_both_rich_and_denied_uploads() {
    let mut policy = PresentationPolicy::default();
    policy.assets.user_uploads = Permit::Deny;
    policy.assets.max_rung = Rung::Glyph;

    let upload = ReferenceFacts {
        user_upload: true,
        filters: Vec::new(),
    };
    assert_eq!(
        policy.admit(&upload),
        Admission::Falls {
            to: Rung::Glyph,
            because: vec![Denial::MaxRung(Rung::Glyph), Denial::UserUploads],
        }
    );
}
