#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, PresentationPolicy, ReferenceFacts, Rung,
};

fn plain(s: &str) -> FilterFacts {
    FilterFacts {
        filter: s.parse().unwrap(),
        disguise: false,
        shader: None,
    }
}

#[test]
fn deny_list_beats_allow_list_and_unlisted_filter_is_not_allowed() {
    let policy = PresentationPolicy::from_json(
        r#"{"filters": {"allowed": ["fx/*"], "denied": ["fx/strobe@1"]}}"#,
    )
    .unwrap();

    assert_eq!(
        policy.admit(&ReferenceFacts {
            user_upload: false,
            filters: vec![plain("fx/glow@1")],
        }),
        Admission::Rich
    );

    assert_eq!(
        policy.admit(&ReferenceFacts {
            user_upload: false,
            filters: vec![plain("fx/strobe@1")],
        }),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::FilterDenied("fx/strobe@1".parse().unwrap())],
        }
    );

    assert_eq!(
        policy.admit(&ReferenceFacts {
            user_upload: false,
            filters: vec![plain("tint@1")],
        }),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::FilterNotAllowed("tint@1".parse().unwrap())],
        }
    );
}
