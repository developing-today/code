#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::SocialObjectKind;
use id_core::graph::social_envelope::{ALL_PROFILES, ProfileRule, Requirement};

#[test]
fn profile_tags_and_relation_rules_match_contract() {
    assert_eq!(
        ALL_PROFILES.map(SocialObjectKind::tag),
        ["feed-entry", "profile", "topic", "comment", "reaction"]
    );
    for kind in ALL_PROFILES {
        assert_eq!(SocialObjectKind::from_tag(kind.tag()), Some(kind));
    }
    for bad in ["", "Feed-Entry", "feed_entry", "COMMENT", "board"] {
        assert_eq!(SocialObjectKind::from_tag(bad), None);
    }

    assert_eq!(
        SocialObjectKind::FeedEntry.rule(),
        ProfileRule {
            parent: Requirement::Forbidden,
            target: Requirement::Required,
        }
    );
    assert_eq!(
        SocialObjectKind::Profile.rule(),
        ProfileRule {
            parent: Requirement::Forbidden,
            target: Requirement::Forbidden,
        }
    );
    for kind in [
        SocialObjectKind::Topic,
        SocialObjectKind::Comment,
        SocialObjectKind::Reaction,
    ] {
        assert_eq!(
            kind.rule(),
            ProfileRule {
                parent: Requirement::Required,
                target: Requirement::Forbidden,
            }
        );
    }
}
