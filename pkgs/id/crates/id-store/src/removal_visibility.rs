//! Content-on-removal visibility policy (IDEA-0285, #22342).
//!
//! When a member is removed from a group, content they authored that
//! is concurrent with the removal — documents and tags in the
//! removal's causal window — needs a predictable disposition. The
//! design decision (doc/2026-10-11T11-08-42Z design remaining work,
//! task 10 §4) is:
//!
//! - **Keep by default.** Concurrent content stays visible.
//! - **Hide only by explicit flag.** Hiding is a separate, recorded
//!   act: a [`HideDirective`] naming who hid the content and why.
//! - **Independent of membership voidness.** Whether the author's
//!   membership is voided is a different axis. A voided membership
//!   never hides content by itself, and an explicit hide flag hides
//!   content even while the membership stands.
//!
//! This module is the store-layer vocabulary for that policy: the
//! record a host persists per content item, and the single decision
//! function every reader view must go through, so no surface can
//! invent its own removal semantics.

use serde::{Deserialize, Serialize};

/// The kind of content the removal policy applies to.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    /// A document concurrent with a removal.
    Document,
    /// A tag concurrent with a removal.
    Tag,
}

/// The author's membership state, as a separate axis from content
/// visibility. Voidness is about the membership, never the content.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MembershipState {
    /// The membership stands.
    Active,
    /// The membership has been voided by the removal.
    Voided,
}

/// An explicit hide flag: the only thing that can hide content
/// concurrent with a removal. Recorded, never implied.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HideDirective {
    /// Who issued the hide (a stable actor identifier).
    pub issued_by: String,
    /// Why the content is hidden.
    pub reason: String,
}

/// What a reader view may show for one content item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// The content is shown.
    Visible,
    /// The content is withheld from reader views.
    Hidden,
}

/// The persisted removal-visibility record for one content item.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RemovalVisibility {
    /// Stable identifier of the content item.
    pub content_id: String,
    /// What kind of content this is.
    pub kind: ContentKind,
    /// Whether the content is concurrent with the removal (authored
    /// inside the removal's causal window). The policy in this
    /// module governs concurrent content; non-concurrent content is
    /// never affected by a removal.
    pub concurrent_with_removal: bool,
    /// The author's membership state. Recorded for context; it does
    /// not decide visibility.
    pub membership: MembershipState,
    /// The explicit hide flag, when one has been issued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide: Option<HideDirective>,
}

impl RemovalVisibility {
    /// A record for concurrent content under the default policy:
    /// kept, membership as given, no hide flag.
    pub fn kept(
        content_id: impl Into<String>,
        kind: ContentKind,
        membership: MembershipState,
    ) -> Self {
        Self {
            content_id: content_id.into(),
            kind,
            concurrent_with_removal: true,
            membership,
            hide: None,
        }
    }

    /// The reader-view decision for this record.
    ///
    /// Oracle for the policy: the result is [`Visibility::Hidden`]
    /// exactly when the content is concurrent with a removal AND an
    /// explicit [`HideDirective`] is present. Membership voidness
    /// alone never hides; a missing flag never hides.
    pub fn visibility(&self) -> Visibility {
        if self.concurrent_with_removal && self.hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        }
    }

    /// Whether this record's content is shown to readers.
    pub fn is_visible(&self) -> bool {
        self.visibility() == Visibility::Visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directive() -> HideDirective {
        HideDirective {
            issued_by: "moderator-1".to_string(),
            reason: "spam run concurrent with the removal".to_string(),
        }
    }

    /// Oracle: the IDEA-0285 default — concurrent content with no
    /// hide flag stays visible, for both named content kinds.
    #[test]
    fn default_is_keep_for_documents_and_tags() {
        for kind in [ContentKind::Document, ContentKind::Tag] {
            let record = RemovalVisibility::kept("c1", kind, MembershipState::Active);
            assert_eq!(record.visibility(), Visibility::Visible);
            assert!(record.is_visible());
        }
    }

    /// Oracle: membership voidness is a separate axis — a voided
    /// membership with no hide flag still leaves content visible.
    #[test]
    fn voided_membership_alone_never_hides() {
        let record = RemovalVisibility::kept("c2", ContentKind::Document, MembershipState::Voided);
        assert_eq!(record.visibility(), Visibility::Visible);
    }

    /// Oracle: an explicit hide flag is sufficient — concurrent
    /// content with a directive is hidden.
    #[test]
    fn explicit_flag_hides_concurrent_content() {
        let mut record = RemovalVisibility::kept("c3", ContentKind::Tag, MembershipState::Voided);
        record.hide = Some(directive());
        assert_eq!(record.visibility(), Visibility::Hidden);
        assert!(!record.is_visible());
    }

    /// Oracle: the flag acts independently of membership state —
    /// it hides even while the membership is still active, so the
    /// two axes cannot be conflated in either direction.
    #[test]
    fn explicit_flag_hides_even_with_active_membership() {
        let mut record =
            RemovalVisibility::kept("c4", ContentKind::Document, MembershipState::Active);
        record.hide = Some(directive());
        assert_eq!(record.visibility(), Visibility::Hidden);
    }

    /// Oracle: a removal never reaches non-concurrent content —
    /// even a recorded directive attached to a non-concurrent item
    /// does not hide it under this policy.
    #[test]
    fn non_concurrent_content_is_unaffected() {
        let record = RemovalVisibility {
            content_id: "c5".to_string(),
            kind: ContentKind::Document,
            concurrent_with_removal: false,
            membership: MembershipState::Voided,
            hide: Some(directive()),
        };
        assert_eq!(record.visibility(), Visibility::Visible);
    }

    /// Oracle: the persisted form round-trips — a record serialised
    /// and read back decides visibility identically, so hosts can
    /// store the flag durably without changing the outcome.
    #[test]
    #[expect(clippy::expect_used)]
    fn record_round_trips_through_serde() {
        let mut record = RemovalVisibility::kept("c6", ContentKind::Tag, MembershipState::Voided);
        record.hide = Some(directive());
        let json = serde_json::to_string(&record).expect("serialise");
        let back: RemovalVisibility = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back, record);
        assert_eq!(back.visibility(), Visibility::Hidden);
    }

    #[test]
    #[expect(clippy::expect_used)]
    fn serde_rejects_unknown_fields_on_removal_visibility() {
        let mut record =
            RemovalVisibility::kept("c7", ContentKind::Document, MembershipState::Voided);
        record.hide = Some(directive());

        let mut rec_val = serde_json::to_value(&record).expect("serialise record");
        rec_val
            .as_object_mut()
            .expect("record object")
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<RemovalVisibility>(rec_val).is_err());

        let mut dir_val = serde_json::to_value(directive()).expect("serialise directive");
        dir_val
            .as_object_mut()
            .expect("directive object")
            .insert("extra_reason".to_owned(), serde_json::json!("bypass"));
        assert!(serde_json::from_value::<HideDirective>(dir_val).is_err());
    }
}
