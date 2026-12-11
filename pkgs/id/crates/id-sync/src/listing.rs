//! World and app listings: the verified view a discovery client
//! shows (#18855, IDEA-0512).
//!
//! The design record is
//! `doc/2026-12-04_design_id18855_listing_records.md`. It settles the
//! two questions #18855 left open:
//!
//! - **A listing is a view, not a new record type.** The signed parts
//!   already exist: the world's [`SignedAnnouncement`] (signed by the
//!   world key, carried verbatim by registry lists) and its
//!   [`SignedWorldFacts`] (signed by the operator key, riding the
//!   world's own pkarr packet, bound by the announcement's
//!   `facts_hash`). A [`Listing`] is the pair after both signatures
//!   and the binding have been checked, plus the announcement's
//!   content address so a mirror or a client can cite exactly which
//!   signed packet it showed.
//! - **The private-world rule is absence.** A private world publishes
//!   no announcement and so no facts record; there is nothing to list
//!   and no field to hide. A listing names no members and carries no
//!   world content hash. [`verify_listing`] refuses an unlisted
//!   announcement offered as a registry listing, so a registry that
//!   lists an unlisted world anyway cannot turn it into a listing.
//!
//! Verification failure is a refusal, never a fallback: a facts record
//! that does not match the bound hash, or whose operator signature
//! does not verify, refuses the whole listing instead of showing the
//! world without facts. A world that binds no facts lists without
//! them, and the listing says so.

use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::SignedWorldFacts;

use crate::announcement::{SignedAnnouncement, Subject, Visibility};

/// Where a listing was found. Registries list only `Listed` worlds
/// (design #6287 section 6); a direct lookup (an invite link or the
/// world's own pkarr key) may show an `Unlisted` one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingSource {
    /// From a registry list.
    Registry,
    /// From a lookup by world key or an invite link.
    Direct,
}

/// What the listing is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingSubject {
    /// A world, reached at its host's node.
    World {
        /// The host's iroh node id.
        node_id: [u8; 32],
    },
    /// An app (program), named by its content hash. Install is the
    /// gallery's decision under operator policy; a listing never
    /// overrides it.
    App {
        /// The program's content hash.
        content_hash: [u8; 32],
    },
}

/// The world's pre-join facts as the listing shows them: present only
/// when the record verified against the bound hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListingFacts {
    /// The announcement binds a facts record and the supplied record
    /// verified against it.
    Verified(SignedWorldFacts),
    /// The announcement binds no facts record. Nothing about the
    /// operator is known; the client says so.
    Unbound,
}

/// A verified listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// The announcement, verbatim and verified.
    pub announcement: SignedAnnouncement,
    /// The blake3 hash of the announcement's signed packet: the
    /// content address a mirror or client cites.
    pub content_address: [u8; 32],
    /// World or app.
    pub subject: ListingSubject,
    /// The pre-join facts.
    pub facts: ListingFacts,
}

impl Listing {
    /// The world or app key the listing is for.
    #[must_use]
    pub const fn world_id(&self) -> [u8; 32] {
        self.announcement.announcement.world_id
    }

    /// The operator the verified facts name, if the listing has any.
    #[must_use]
    pub const fn operator(&self) -> Option<&ProviderIdentity> {
        match &self.facts {
            ListingFacts::Verified(record) => Some(&record.facts.operator),
            ListingFacts::Unbound => None,
        }
    }
}

/// Why a listing was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ListingRefusal {
    /// The announcement does not verify against its own key, breaks a
    /// construction rule, or has expired.
    #[error("announcement does not verify: {0}")]
    Announcement(String),
    /// An unlisted world was offered as a registry listing.
    #[error("an unlisted world is never a registry listing")]
    UnlistedInRegistry,
    /// The announcement binds a facts record and none was supplied.
    #[error("the announcement binds a facts record that was not supplied")]
    FactsMissing,
    /// A facts record was supplied that the announcement does not
    /// bind, or whose digest differs from the bound hash.
    #[error("the facts record does not match the announcement's facts_hash")]
    FactsMismatch,
    /// The facts record's operator signature does not verify.
    #[error("the facts record's operator signature does not verify")]
    FactsSignature,
    /// An app announcement binds a facts record; facts are world-only.
    #[error("an app listing binds no world facts")]
    FactsOnApp,
}

impl ListingRefusal {
    /// A stable machine code for the refusal.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Announcement(_) => "listing.announcement",
            Self::UnlistedInRegistry => "listing.unlisted_in_registry",
            Self::FactsMissing => "listing.facts_missing",
            Self::FactsMismatch => "listing.facts_mismatch",
            Self::FactsSignature => "listing.facts_signature",
            Self::FactsOnApp => "listing.facts_on_app",
        }
    }
}

/// Verify `announcement` and the facts record that came with it (from
/// the same pkarr packet) into a [`Listing`], valid at `now` (Unix
/// seconds).
///
/// # Errors
///
/// Returns a [`ListingRefusal`] for every failed check; a listing is
/// never shown with a failed part dropped.
pub fn verify_listing(
    announcement: &SignedAnnouncement,
    facts: Option<&SignedWorldFacts>,
    source: ListingSource,
    now: u64,
) -> Result<Listing, ListingRefusal> {
    announcement
        .verify_at(now)
        .map_err(|error| ListingRefusal::Announcement(format!("{error:#}")))?;
    let body = &announcement.announcement;
    if source == ListingSource::Registry && body.visibility != Visibility::Listed {
        return Err(ListingRefusal::UnlistedInRegistry);
    }
    let subject = match body.subject {
        Subject::Endpoint { node_id, .. } => ListingSubject::World { node_id },
        Subject::Program { content_hash } => ListingSubject::App { content_hash },
    };
    let facts = match (body.facts_hash, facts, subject) {
        (Some(_), _, ListingSubject::App { .. }) => return Err(ListingRefusal::FactsOnApp),
        (None, None, _) => ListingFacts::Unbound,
        (None, Some(_), _) => return Err(ListingRefusal::FactsMismatch),
        (Some(_), None, _) => return Err(ListingRefusal::FactsMissing),
        (Some(bound), Some(record), ListingSubject::World { .. }) => {
            if record.facts.digest_bytes() != bound {
                return Err(ListingRefusal::FactsMismatch);
            }
            record
                .verify_signature()
                .map_err(|_| ListingRefusal::FactsSignature)?;
            ListingFacts::Verified(record.clone())
        }
    };
    let packet = announcement
        .to_bytes()
        .map_err(|error| ListingRefusal::Announcement(format!("{error:#}")))?;
    Ok(Listing {
        announcement: announcement.clone(),
        content_address: *blake3::hash(&packet).as_bytes(),
        subject,
        facts,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::announcement::{Announcement, Occupancy};
    use ed25519_dalek::SigningKey;
    use id_caps::world_facts::{
        FACTS_HASH_ALGORITHM, PersistencePolicy, WORLD_FACTS_FORMAT_VERSION, WorldFacts,
    };

    const NOW: u64 = 1_763_500_000;

    fn world_key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn operator_key() -> SigningKey {
        SigningKey::from_bytes(&[11; 32])
    }

    fn facts() -> SignedWorldFacts {
        let operator = operator_key();
        SignedWorldFacts::sign(
            WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world: "harbor".to_owned(),
                operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
                epoch: 1,
                ruleset: "harbor-rules".to_owned(),
                exercised_capabilities: vec!["chat.say".to_owned()],
                persistence_policy: PersistencePolicy::LocalDurable,
                platform_digest: "00".repeat(32),
                issued_at: NOW,
                expires_at: None,
            },
            &operator,
        )
    }

    fn body(
        visibility: Visibility,
        subject: Subject,
        facts_hash: Option<[u8; 32]>,
    ) -> Announcement {
        Announcement {
            world_id: world_key().verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "a quiet test world".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash,
        }
    }

    fn world() -> Subject {
        Subject::Endpoint {
            node_id: SigningKey::from_bytes(&[8; 32]).verifying_key().to_bytes(),
            relay: None,
        }
    }

    fn signed(announcement: Announcement) -> SignedAnnouncement {
        SignedAnnouncement::sign(&world_key(), announcement).unwrap()
    }

    #[test]
    fn a_listed_world_with_bound_facts_names_its_operator() {
        let record = facts();
        let announcement = signed(body(
            Visibility::Listed,
            world(),
            Some(record.facts.digest_bytes()),
        ));
        let listing =
            verify_listing(&announcement, Some(&record), ListingSource::Registry, NOW).unwrap();
        assert_eq!(listing.world_id(), world_key().verifying_key().to_bytes());
        assert_eq!(
            listing.operator(),
            Some(&ProviderIdentity::from_verifying_key(
                &operator_key().verifying_key()
            ))
        );
        assert_eq!(listing.facts, ListingFacts::Verified(record));
        assert!(matches!(listing.subject, ListingSubject::World { .. }));
    }

    #[test]
    fn the_content_address_is_the_hash_of_the_signed_packet() {
        let announcement = signed(body(Visibility::Listed, world(), None));
        let listing = verify_listing(&announcement, None, ListingSource::Registry, NOW).unwrap();
        let packet = announcement.to_bytes().unwrap();
        assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());

        let mut later = body(Visibility::Listed, world(), None);
        later.seq = 2;
        let relisted = verify_listing(&signed(later), None, ListingSource::Registry, NOW).unwrap();
        assert_ne!(relisted.content_address, listing.content_address);
    }

    #[test]
    fn a_world_that_binds_no_facts_lists_without_an_operator() {
        let announcement = signed(body(Visibility::Listed, world(), None));
        let listing = verify_listing(&announcement, None, ListingSource::Registry, NOW).unwrap();
        assert_eq!(listing.facts, ListingFacts::Unbound);
        assert_eq!(listing.operator(), None);
    }

    #[test]
    fn a_facts_record_that_does_not_match_refuses_the_listing() {
        let record = facts();
        let mut other = facts();
        other.facts.epoch = 2;
        let other = SignedWorldFacts::sign(other.facts, &operator_key());
        let announcement = signed(body(
            Visibility::Listed,
            world(),
            Some(record.facts.digest_bytes()),
        ));
        let refusal =
            verify_listing(&announcement, Some(&other), ListingSource::Registry, NOW).unwrap_err();
        assert_eq!(refusal, ListingRefusal::FactsMismatch);

        let unbound = signed(body(Visibility::Listed, world(), None));
        let refusal =
            verify_listing(&unbound, Some(&record), ListingSource::Registry, NOW).unwrap_err();
        assert_eq!(refusal, ListingRefusal::FactsMismatch);
    }

    #[test]
    fn a_bound_record_that_is_missing_refuses_the_listing() {
        let record = facts();
        let announcement = signed(body(
            Visibility::Listed,
            world(),
            Some(record.facts.digest_bytes()),
        ));
        let refusal =
            verify_listing(&announcement, None, ListingSource::Registry, NOW).unwrap_err();
        assert_eq!(refusal, ListingRefusal::FactsMissing);
    }

    #[test]
    fn a_facts_record_signed_by_another_key_refuses_the_listing() {
        let mut record = facts();
        record.signature =
            SignedWorldFacts::sign(record.facts.clone(), &SigningKey::from_bytes(&[12; 32]))
                .signature;
        let announcement = signed(body(
            Visibility::Listed,
            world(),
            Some(record.facts.digest_bytes()),
        ));
        let refusal =
            verify_listing(&announcement, Some(&record), ListingSource::Registry, NOW).unwrap_err();
        assert_eq!(refusal, ListingRefusal::FactsSignature);
        assert_eq!(refusal.code(), "listing.facts_signature");
    }

    #[test]
    fn an_announcement_that_does_not_verify_refuses_the_listing() {
        let mut announcement = signed(body(Visibility::Listed, world(), None));
        announcement.announcement.name = "harb0r".to_owned();
        let refusal =
            verify_listing(&announcement, None, ListingSource::Registry, NOW).unwrap_err();
        assert!(
            matches!(refusal, ListingRefusal::Announcement(_)),
            "{refusal}"
        );

        let fresh = signed(body(Visibility::Listed, world(), None));
        let refusal =
            verify_listing(&fresh, None, ListingSource::Registry, NOW + 7_200).unwrap_err();
        assert!(
            matches!(refusal, ListingRefusal::Announcement(_)),
            "{refusal}"
        );
    }

    #[test]
    fn an_unlisted_world_is_a_direct_listing_and_never_a_registry_one() {
        let announcement = signed(body(Visibility::Unlisted, world(), None));
        let refusal =
            verify_listing(&announcement, None, ListingSource::Registry, NOW).unwrap_err();
        assert_eq!(refusal, ListingRefusal::UnlistedInRegistry);
        assert!(verify_listing(&announcement, None, ListingSource::Direct, NOW).is_ok());
    }

    #[test]
    fn an_app_listing_carries_its_content_hash_and_no_world_facts() {
        let app = Subject::Program {
            content_hash: [5; 32],
        };
        let listing = verify_listing(
            &signed(body(Visibility::Listed, app.clone(), None)),
            None,
            ListingSource::Registry,
            NOW,
        )
        .unwrap();
        assert_eq!(
            listing.subject,
            ListingSubject::App {
                content_hash: [5; 32]
            }
        );

        let record = facts();
        let bound = signed(body(
            Visibility::Listed,
            app,
            Some(record.facts.digest_bytes()),
        ));
        let refusal =
            verify_listing(&bound, Some(&record), ListingSource::Registry, NOW).unwrap_err();
        assert_eq!(refusal, ListingRefusal::FactsOnApp);
    }
}
