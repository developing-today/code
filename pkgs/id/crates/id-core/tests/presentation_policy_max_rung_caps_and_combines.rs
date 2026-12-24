#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, PresentationPolicy, ReferenceFacts, Rung,
};

#[test]
fn max_rung_caps_result_and_deduplicates_sorted_reasons() {
    let policy = PresentationPolicy::from_json(
        r#"{"assets":{"user_uploads":"deny","max_rung":"glyph"},"filters":{"denied":["tint"]}}"#,
    )
    .unwrap();

    let tint: FilterRef = "tint@1".parse().unwrap();
    let dup_filters = ReferenceFacts {
        user_upload: true,
        filters: vec![
            FilterFacts {
                filter: tint.clone(),
                disguise: false,
                shader: None,
            },
            FilterFacts {
                filter: tint.clone(),
                disguise: false,
                shader: None,
            },
        ],
    };

    assert_eq!(
        policy.admit(&dup_filters),
        Admission::Falls {
            to: Rung::Glyph,
            because: vec![
                Denial::MaxRung(Rung::Glyph),
                Denial::UserUploads,
                Denial::FilterDenied(tint),
            ],
        }
    );
}
