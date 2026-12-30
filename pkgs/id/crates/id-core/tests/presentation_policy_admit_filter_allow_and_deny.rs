#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, PresentationPolicy, ReferenceFacts, Rung,
};

fn plain(s: &str) -> FilterFacts {
    FilterFacts {
        filter: s.parse::<FilterRef>().unwrap(),
        disguise: false,
        shader: None,
    }
}

#[test]
fn deny_wins_over_allow_and_does_not_emit_not_allowed() {
    let policy = PresentationPolicy::from_json(
        r#"{"filters":{"allowed":["fx/*","tint@1"],"denied":["fx/strobe@1"]}}"#,
    )
    .unwrap();

    let allowed_ref = ReferenceFacts {
        user_upload: true,
        filters: vec![plain("fx/glow@2"), plain("tint@1")],
    };
    assert_eq!(policy.admit(&allowed_ref), Admission::Rich);

    let denied_ref = ReferenceFacts {
        user_upload: true,
        filters: vec![plain("fx/strobe@1")],
    };
    assert_eq!(
        policy.admit(&denied_ref),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::FilterDenied("fx/strobe@1".parse().unwrap())],
        }
    );
}

#[test]
fn empty_allow_list_rejects_every_filter() {
    let policy = PresentationPolicy::from_json(r#"{"filters":{"allowed":[]}}"#).unwrap();
    let r = ReferenceFacts {
        user_upload: false,
        filters: vec![plain("tint@1")],
    };
    assert_eq!(
        policy.admit(&r),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::FilterNotAllowed("tint@1".parse().unwrap())],
        }
    );
}
