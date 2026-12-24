#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, PresentationPolicy, ReferenceFacts, Rung,
};

fn plain(s: &str) -> ReferenceFacts {
    ReferenceFacts {
        user_upload: false,
        filters: vec![FilterFacts {
            filter: s.parse().unwrap(),
            disguise: false,
            shader: None,
        }],
    }
}

#[test]
fn deny_list_wins_over_allow_list_and_unlisted_is_not_allowed() {
    let policy = PresentationPolicy::from_json(
        r#"{"filters":{"allowed":["fx/*","tint@1"],"denied":["fx/strobe"]}}"#,
    )
    .unwrap();

    assert_eq!(policy.admit(&plain("tint@1")), Admission::Rich);
    assert_eq!(policy.admit(&plain("fx/glow@3")), Admission::Rich);

    let strobe: FilterRef = "fx/strobe@2".parse().unwrap();
    assert_eq!(
        policy.admit(&plain("fx/strobe@2")),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::FilterDenied(strobe)],
        }
    );

    let unlisted: FilterRef = "tint@2".parse().unwrap();
    assert_eq!(
        policy.admit(&plain("tint@2")),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::FilterNotAllowed(unlisted)],
        }
    );
}
