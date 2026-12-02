//! Attributed registry search (#10712): one row per world, and on every
//! row what each queried registry says about it.
//!
//! The v2 public registry design
//! (`doc/2026-11-27_design_id10712_public_registry_endpoint_v2.md` §6)
//! presents disagreement between registries and never resolves it:
//!
//! - **Union of worlds, one row per world.** A world any queried
//!   registry lists live appears once, keyed by `world_id`. The row
//!   shows the highest `seq` any registry holds (the [`arbitrate`]
//!   rule), and each registry's own `seq` stays visible in the
//!   attribution.
//! - **Per-registry attribution on every row.** For every queried
//!   registry, in the order given: [`Standing::Listed`] with that
//!   list's `included_at` and `registry_seq`, [`Standing::Delisted`]
//!   with the tombstone's `removed_at` and `reason`, or
//!   [`Standing::Silent`] — "never seen", not disapproval.
//! - **No intersection mode, no merged score.** A tombstone is its
//!   registry's stated opinion on the row, never a veto: the row
//!   stands while any queried registry lists the world live.
//!
//! Filters are the §3 set the landed [`search_filtered`] already
//! applies (text over name, description and tags; exact coarse
//! occupancy), matched here against the announcement the row shows,
//! so a row never matches on words its current announcement no longer
//! carries. Ordering is fixed and opinion-free: by name, then by
//! `world_id`. An expired entry is void (§4) and an entry that is not
//! listed is refused (§3); either leaves its registry
//! [`Standing::Silent`] on the row.
//!
//! [`arbitrate`]: crate::discovery_resolver::arbitrate
//! [`search_filtered`]: crate::discovery_resolver::search_filtered

use crate::announcement::{Occupancy, Visibility};
use crate::registry::{RegistryEntry, SignedRegistryList};

/// What one queried registry says about a row's world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The registry lists the world live.
    Listed {
        /// The announcement `seq` this registry holds.
        seq: u64,
        /// When this registry included the world.
        included_at: u64,
        /// The registry's own sequence number for the inclusion.
        registry_seq: u64,
    },
    /// The registry delisted the world and says why.
    Delisted {
        /// When the registry removed the world.
        removed_at: u64,
        /// The registry's stated reason.
        reason: String,
        /// The registry's own sequence number for the removal.
        registry_seq: u64,
    },
    /// The registry holds neither a live listed entry nor a tombstone
    /// for the world: never seen, expired, or refused as not listed.
    Silent,
}

/// One world in an attributed search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributedRow<'a> {
    /// The entry with the highest `seq` any queried registry lists live.
    pub shown: &'a RegistryEntry,
    /// Every queried registry's standing on the world, keyed by the
    /// registry's key, in the order the registries were given.
    pub attribution: Vec<([u8; 32], Standing)>,
}

impl AttributedRow<'_> {
    /// The keys of the registries that list the world live.
    #[must_use]
    pub fn listed_by(&self) -> Vec<[u8; 32]> {
        self.attribution
            .iter()
            .filter(|(_, standing)| matches!(standing, Standing::Listed { .. }))
            .map(|(key, _)| *key)
            .collect()
    }
}

/// A live, listed entry: the only kind a row may show (§3, §4).
fn shows(entry: &RegistryEntry, now: u64) -> bool {
    let announcement = &entry.announcement.announcement;
    now < announcement.expires_at && announcement.visibility == Visibility::Listed
}

fn standing(list: &SignedRegistryList, world_id: &[u8; 32], now: u64) -> Standing {
    if let Some(entry) = list.list.entry(world_id).filter(|entry| shows(entry, now)) {
        return Standing::Listed {
            seq: entry.announcement.announcement.seq,
            included_at: entry.included_at,
            registry_seq: entry.registry_seq,
        };
    }
    match list.list.tombstone(world_id) {
        Some(tombstone) => Standing::Delisted {
            removed_at: tombstone.removed_at,
            reason: tombstone.reason.clone(),
            registry_seq: tombstone.registry_seq,
        },
        None => Standing::Silent,
    }
}

fn matches(entry: &RegistryEntry, query: &str, occupancy: Option<Occupancy>) -> bool {
    let announcement = &entry.announcement.announcement;
    if occupancy.is_some_and(|wanted| announcement.occupancy != wanted) {
        return false;
    }
    query.is_empty()
        || announcement.name.to_lowercase().contains(query)
        || announcement.description.to_lowercase().contains(query)
        || announcement
            .tags
            .iter()
            .any(|tag| tag.to_lowercase() == query)
}

/// Search the queried registries and attribute every row (§6).
///
/// `query` and `occupancy` are the [`search_filtered`] filters, both
/// optional and conjunctive; an empty query browses every live world.
///
/// [`search_filtered`]: crate::discovery_resolver::search_filtered
#[must_use]
pub fn attributed_search<'a>(
    registries: &'a [SignedRegistryList],
    query: &str,
    occupancy: Option<Occupancy>,
    now: u64,
) -> Vec<AttributedRow<'a>> {
    let query = query.trim().to_lowercase();
    // The union of worlds: for each, the highest seq listed live.
    let mut shown: Vec<&RegistryEntry> = Vec::new();
    for list in registries {
        for entry in list.list.entries.iter().filter(|entry| shows(entry, now)) {
            let world_id = entry.announcement.announcement.world_id;
            match shown
                .iter_mut()
                .find(|held| held.announcement.announcement.world_id == world_id)
            {
                Some(held) => {
                    if entry.announcement.announcement.seq > held.announcement.announcement.seq {
                        *held = entry;
                    }
                }
                None => shown.push(entry),
            }
        }
    }
    shown.retain(|entry| matches(entry, &query, occupancy));
    shown.sort_by(|a, b| {
        let (a, b) = (&a.announcement.announcement, &b.announcement.announcement);
        a.name.cmp(&b.name).then(a.world_id.cmp(&b.world_id))
    });
    shown
        .into_iter()
        .map(|entry| {
            let world_id = entry.announcement.announcement.world_id;
            AttributedRow {
                shown: entry,
                attribution: registries
                    .iter()
                    .map(|list| (list.list.registry_key, standing(list, &world_id, now)))
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::announcement::{Announcement, SignedAnnouncement, Subject};
    use crate::registry::Registry;

    const NOW: u64 = 1_763_500_000;

    fn world(seed: u8, name: &str, seq: u64, occupancy: Occupancy) -> SignedAnnouncement {
        world_with(seed, name, seq, occupancy, Visibility::Listed, NOW + 3_600)
    }

    fn world_with(
        seed: u8,
        name: &str,
        seq: u64,
        occupancy: Occupancy,
        visibility: Visibility,
        expires_at: u64,
    ) -> SignedAnnouncement {
        let key = SigningKey::from_bytes(&[seed; 32]);
        SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id: key.verifying_key().to_bytes(),
                name: name.to_owned(),
                description: format!("{name} world"),
                subject: Subject::Endpoint {
                    node_id: [8; 32],
                    relay: None,
                },
                occupancy,
                tags: vec!["sailing".to_owned()],
                visibility,
                issued_at: NOW - 60,
                expires_at,
                seq,
            },
        )
        .unwrap()
    }

    fn world_id(seed: u8) -> [u8; 32] {
        SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes()
    }

    fn registry(byte: u8) -> Registry {
        Registry::new(SigningKey::from_bytes(&[byte; 32]), "worlds we like").unwrap()
    }

    fn key(byte: u8) -> [u8; 32] {
        SigningKey::from_bytes(&[byte; 32])
            .verifying_key()
            .to_bytes()
    }

    #[test]
    fn one_row_per_world_shows_the_highest_seq_and_every_registry_held_seq() {
        let mut a = registry(1);
        a.include(world(11, "harbor", 3, Occupancy::HasRoom), NOW - 50)
            .unwrap();
        let mut b = registry(2);
        b.include(world(11, "harbor", 5, Occupancy::HasRoom), NOW - 40)
            .unwrap();
        let lists = vec![a.publish(NOW - 10).unwrap(), b.publish(NOW - 10).unwrap()];

        let rows = attributed_search(&lists, "", None, NOW);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].shown.announcement.announcement.seq, 5);
        let seqs: Vec<_> = rows[0]
            .attribution
            .iter()
            .map(|(registry, standing)| match standing {
                Standing::Listed { seq, .. } => (*registry, *seq),
                other => panic!("expected listed, got {other:?}"),
            })
            .collect();
        assert_eq!(seqs, vec![(key(1), 3), (key(2), 5)]);
    }

    #[test]
    fn a_tombstone_is_an_opinion_on_the_row_never_a_veto() {
        let mut a = registry(1);
        a.include(world(11, "harbor", 1, Occupancy::HasRoom), NOW - 50)
            .unwrap();
        a.delist(world_id(11), "spam reports", NOW - 20).unwrap();
        let mut b = registry(2);
        b.include(world(11, "harbor", 1, Occupancy::HasRoom), NOW - 40)
            .unwrap();
        let mut c = registry(3);
        let lists = vec![
            a.publish(NOW - 10).unwrap(),
            b.publish(NOW - 10).unwrap(),
            c.publish(NOW - 10).unwrap(),
        ];

        let rows = attributed_search(&lists, "harbor", None, NOW);
        assert_eq!(rows.len(), 1, "the row stands while one registry lists it");
        let row = &rows[0];
        assert!(matches!(
            &row.attribution[0],
            (k, Standing::Delisted { reason, .. }) if *k == key(1) && reason == "spam reports"
        ));
        assert!(matches!(row.attribution[1], (k, Standing::Listed { .. }) if k == key(2)));
        assert_eq!(row.attribution[2], (key(3), Standing::Silent));
        assert_eq!(row.listed_by(), vec![key(2)]);

        // Delisted everywhere it was listed: no row, nothing to show.
        assert_eq!(
            attributed_search(&lists[..1], "harbor", None, NOW),
            Vec::new()
        );
    }

    #[test]
    fn expired_and_unlisted_entries_leave_their_registry_silent() {
        let mut a = registry(1);
        a.include(world(11, "harbor", 1, Occupancy::HasRoom), NOW - 50)
            .unwrap();
        let mut b = registry(2);
        b.include(
            world_with(
                11,
                "harbor",
                2,
                Occupancy::HasRoom,
                Visibility::Listed,
                NOW + 10,
            ),
            NOW - 40,
        )
        .unwrap();
        let lists = vec![a.publish(NOW - 10).unwrap(), b.publish(NOW - 10).unwrap()];

        // Before b's entry expires it is the freshest; after, a's stands
        // alone and b says nothing.
        let before = attributed_search(&lists, "", None, NOW);
        assert_eq!(before[0].shown.announcement.announcement.seq, 2);
        let later = NOW + 20;
        let after = attributed_search(&lists, "", None, later);
        assert_eq!(after[0].shown.announcement.announcement.seq, 1);
        assert_eq!(after[0].attribution[1], (key(2), Standing::Silent));
        assert_eq!(attributed_search(&lists, "", None, NOW + 3_600), Vec::new());
    }

    #[test]
    fn filters_match_the_shown_announcement_and_order_is_by_name() {
        let mut a = registry(1);
        a.include(world(11, "harbor", 1, Occupancy::Full), NOW - 50)
            .unwrap();
        a.include(world(12, "forge", 1, Occupancy::Full), NOW - 50)
            .unwrap();
        a.include(world(13, "loft", 1, Occupancy::HasRoom), NOW - 50)
            .unwrap();
        let mut b = registry(2);
        // A newer announcement renames world 13; the old name no longer
        // matches, because the row shows the newer one.
        b.include(world(13, "attic", 2, Occupancy::HasRoom), NOW - 40)
            .unwrap();
        let lists = vec![a.publish(NOW - 10).unwrap(), b.publish(NOW - 10).unwrap()];

        let names = |rows: Vec<AttributedRow<'_>>| -> Vec<String> {
            rows.iter()
                .map(|row| row.shown.announcement.announcement.name.clone())
                .collect()
        };
        assert_eq!(
            names(attributed_search(&lists, "", None, NOW)),
            ["attic", "forge", "harbor"]
        );
        assert_eq!(
            names(attributed_search(&lists, "", Some(Occupancy::Full), NOW)),
            ["forge", "harbor"]
        );
        assert_eq!(attributed_search(&lists, "loft", None, NOW), Vec::new());
        assert_eq!(
            names(attributed_search(&lists, "ATTIC", None, NOW)),
            ["attic"]
        );
        assert_eq!(
            names(attributed_search(&lists, "forge world", None, NOW)),
            ["forge"]
        );
        assert_eq!(attributed_search(&lists, "SAILING", None, NOW).len(), 3);
    }
}
