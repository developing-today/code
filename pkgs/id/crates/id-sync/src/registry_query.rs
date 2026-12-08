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
//!
//! Freshness (§4, §11 breakage 3) is displayed, never scored. Each row
//! carries its announcement's `seq` and the age since its `issued_at`
//! ([`AttributedRow::freshness`]), computed from the announcement
//! alone. Each queried list states its `published_at` and `seq`
//! ([`ListFreshness`]), and [`fresh_search`] refuses a list whose copy
//! is older than the longest announcement lifetime it contains, with
//! the reason stated ([`StaleList`]) rather than smoothed over. No
//! curve, half-life or freshness score exists, and freshness never
//! changes the order of rows.
//!
//! [`arbitrate`]: crate::discovery_resolver::arbitrate
//! [`search_filtered`]: crate::discovery_resolver::search_filtered

use std::collections::HashMap;
use std::fmt;

use crate::announcement::{MAX_LIFETIME_SECONDS, Occupancy, Visibility};
use crate::discovery_resolver::text_matches;
use crate::registry::{RegistryEntry, RegistryList, SignedRegistryList};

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

/// A row's displayed freshness: facts from the shown announcement,
/// never a score (§4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowFreshness {
    /// The shown announcement's `seq`.
    pub seq: u64,
    /// The shown announcement's `issued_at`, in Unix seconds.
    pub issued_at: u64,
    /// Seconds since `issued_at` at the time asked; zero if `issued_at`
    /// is still ahead.
    pub age: u64,
}

impl AttributedRow<'_> {
    /// The row's `seq` and age since `issued_at` at `now`, computed
    /// from the shown announcement alone.
    #[must_use]
    pub const fn freshness(&self, now: u64) -> RowFreshness {
        let announcement = &self.shown.announcement.announcement;
        RowFreshness {
            seq: announcement.seq,
            issued_at: announcement.issued_at,
            age: now.saturating_sub(announcement.issued_at),
        }
    }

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
    text_matches(announcement, query)
}

/// What a view states about one queried list (§11 breakage 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListFreshness {
    /// The registry's key.
    pub registry_key: [u8; 32],
    /// The list's `seq`.
    pub seq: u64,
    /// When the list was published, in Unix seconds.
    pub published_at: u64,
    /// Seconds since `published_at` at the time asked; zero if
    /// `published_at` is still ahead.
    pub copy_age: u64,
}

/// A list refused as stale (§11 breakage 3).
///
/// Its copy is older than the longest announcement lifetime it
/// contains: every entry it could hold has had time to expire, so
/// serving it would show a registry's opinion that no longer stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaleList {
    /// What the list states, as it would have been shown.
    pub list: ListFreshness,
    /// The bound the copy's age passed: see [`staleness_bound`].
    pub bound: u64,
}

impl fmt::Display for StaleList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "registry list seq {} published at {} is {}s old, older than the {}s announcement lifetime it contains; refusing to serve a stale copy",
            self.list.seq, self.list.published_at, self.list.copy_age, self.bound
        )
    }
}

impl std::error::Error for StaleList {}

/// The longest announcement lifetime (`expires_at - issued_at`) a list
/// contains, or the design's maximum lifetime when it holds no entry.
#[must_use]
pub fn staleness_bound(list: &RegistryList) -> u64 {
    list.entries
        .iter()
        .map(|entry| {
            let announcement = &entry.announcement.announcement;
            announcement
                .expires_at
                .saturating_sub(announcement.issued_at)
        })
        .max()
        .unwrap_or(MAX_LIFETIME_SECONDS)
}

/// The list's displayed freshness at `now`, or its refusal when the
/// copy is older than [`staleness_bound`].
///
/// # Errors
///
/// Returns [`StaleList`] when `now - published_at` exceeds the bound.
pub fn list_freshness(list: &SignedRegistryList, now: u64) -> Result<ListFreshness, StaleList> {
    let freshness = ListFreshness {
        registry_key: list.list.registry_key,
        seq: list.list.seq,
        published_at: list.list.published_at,
        copy_age: now.saturating_sub(list.list.published_at),
    };
    let bound = staleness_bound(&list.list);
    if freshness.copy_age > bound {
        return Err(StaleList {
            list: freshness,
            bound,
        });
    }
    Ok(freshness)
}

/// An attributed search with the freshness every view states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreshSearch<'a> {
    /// The lists served, in the order given, with their `published_at`
    /// and `seq`.
    pub lists: Vec<ListFreshness>,
    /// The lists refused as stale, in the order given, with the reason.
    pub refused: Vec<StaleList>,
    /// The rows over the served lists only, attributed to them alone.
    pub rows: Vec<AttributedRow<'a>>,
}

/// [`attributed_search`] over the lists that are fresh enough to serve,
/// stating every list's freshness and refusing stale ones (§4, §11).
/// A refused list takes no part in the rows or their attribution.
#[must_use]
pub fn fresh_search<'a>(
    registries: &'a [SignedRegistryList],
    query: &str,
    occupancy: Option<Occupancy>,
    now: u64,
) -> FreshSearch<'a> {
    let (lists, refused, served) = split_fresh(registries, now);
    FreshSearch {
        lists,
        refused,
        rows: search_over(&served, query, occupancy, now),
    }
}

/// The lists fresh enough to serve, with their freshness, and the
/// refused ones, each in the order given.
pub(crate) fn split_fresh(
    registries: &[SignedRegistryList],
    now: u64,
) -> (Vec<ListFreshness>, Vec<StaleList>, Vec<&SignedRegistryList>) {
    let mut lists = Vec::new();
    let mut refused = Vec::new();
    let mut served = Vec::new();
    for list in registries {
        match list_freshness(list, now) {
            Ok(freshness) => {
                lists.push(freshness);
                served.push(list);
            }
            Err(stale) => refused.push(stale),
        }
    }
    (lists, refused, served)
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
    let registries: Vec<&SignedRegistryList> = registries.iter().collect();
    search_over(&registries, query, occupancy, now)
}

fn search_over<'a>(
    registries: &[&'a SignedRegistryList],
    query: &str,
    occupancy: Option<Occupancy>,
    now: u64,
) -> Vec<AttributedRow<'a>> {
    let query = query.trim().to_lowercase();
    search_where(registries, |entry| matches(entry, &query, occupancy), now)
}

/// The attributed union of the live, listed worlds in `registries` that
/// `keep` accepts, ordered by name then `world_id` (§3, §6). `keep`
/// sees the entry the row would show, never an older copy.
pub(crate) fn search_where<'a>(
    registries: &[&'a SignedRegistryList],
    keep: impl Fn(&RegistryEntry) -> bool,
    now: u64,
) -> Vec<AttributedRow<'a>> {
    // The union of worlds: for each, the highest seq listed live.
    // Each world's row in `shown`, so merging a world that many lists
    // hold costs constant time, not a scan of every row so far.
    let mut shown: Vec<&RegistryEntry> = Vec::new();
    let mut at: HashMap<[u8; 32], usize> = HashMap::new();
    for list in registries.iter().copied() {
        for entry in list.list.entries.iter().filter(|entry| shows(entry, now)) {
            let world_id = entry.announcement.announcement.world_id;
            match at.get(&world_id) {
                Some(&row) => {
                    if entry.announcement.announcement.seq
                        > shown[row].announcement.announcement.seq
                    {
                        shown[row] = entry;
                    }
                }
                None => {
                    at.insert(world_id, shown.len());
                    shown.push(entry);
                }
            }
        }
    }
    shown.retain(|entry| keep(entry));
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
        world_issued(seed, name, seq, occupancy, visibility, NOW - 60, expires_at)
    }

    fn world_issued(
        seed: u8,
        name: &str,
        seq: u64,
        occupancy: Occupancy,
        visibility: Visibility,
        issued_at: u64,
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
                issued_at,
                expires_at,
                seq,
                facts_hash: None,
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

    #[test]
    fn rows_carry_seq_and_issued_at_age_from_the_announcement_alone() {
        let mut a = registry(1);
        a.include(
            world_issued(
                11,
                "harbor",
                7,
                Occupancy::HasRoom,
                Visibility::Listed,
                NOW - 900,
                NOW + 3_600,
            ),
            NOW - 50,
        )
        .unwrap();
        let lists = vec![a.publish(NOW - 10).unwrap()];
        let rows = attributed_search(&lists, "", None, NOW);
        assert_eq!(
            rows[0].freshness(NOW),
            RowFreshness {
                seq: 7,
                issued_at: NOW - 900,
                age: 900,
            }
        );
        // The age is a plain difference: later is older, and a clock
        // behind `issued_at` reads zero rather than wrapping.
        assert_eq!(rows[0].freshness(NOW + 100).age, 1_000);
        assert_eq!(rows[0].freshness(NOW - 1_000).age, 0);
    }

    #[test]
    fn a_list_older_than_the_lifetime_it_contains_is_refused_with_a_reason() {
        let mut a = registry(1);
        // World 11 is delisted here; world 12 is listed with a 160s
        // lifetime (issued NOW - 60, expiring NOW + 100).
        a.include(world(11, "harbor", 1, Occupancy::HasRoom), NOW - 55)
            .unwrap();
        a.delist(world_id(11), "spam reports", NOW - 20).unwrap();
        a.include(
            world_with(
                12,
                "forge",
                1,
                Occupancy::HasRoom,
                Visibility::Listed,
                NOW + 100,
            ),
            NOW - 50,
        )
        .unwrap();
        let mut b = registry(2);
        b.include(
            world_with(
                11,
                "harbor",
                2,
                Occupancy::HasRoom,
                Visibility::Listed,
                NOW + 10_000,
            ),
            NOW - 40,
        )
        .unwrap();
        let lists = vec![a.publish(NOW - 10).unwrap(), b.publish(NOW - 10).unwrap()];
        assert_eq!(staleness_bound(&lists[0].list), 160);

        // Fresh: both lists are stated and both attribute the row.
        let fresh = fresh_search(&lists, "harbor", None, NOW);
        assert_eq!(fresh.refused, Vec::new());
        assert_eq!(
            fresh.lists,
            vec![
                ListFreshness {
                    registry_key: key(1),
                    seq: lists[0].list.seq,
                    published_at: NOW - 10,
                    copy_age: 10,
                },
                ListFreshness {
                    registry_key: key(2),
                    seq: lists[1].list.seq,
                    published_at: NOW - 10,
                    copy_age: 10,
                },
            ]
        );
        assert!(matches!(
            fresh.rows[0].attribution[0].1,
            Standing::Delisted { .. }
        ));

        // At exactly the bound the copy is still served.
        assert_eq!(
            fresh_search(&lists, "", None, NOW + 150).refused,
            Vec::new()
        );

        // Past it, list a is refused with its stated reason, and its
        // old tombstone no longer speaks on the row.
        let later = NOW + 200;
        let stale = fresh_search(&lists, "harbor", None, later);
        assert_eq!(stale.lists.len(), 1);
        assert_eq!(stale.lists[0].registry_key, key(2));
        assert_eq!(stale.refused.len(), 1);
        let refusal = stale.refused[0];
        assert_eq!(refusal.list.registry_key, key(1));
        assert_eq!(refusal.list.copy_age, 210);
        assert_eq!(refusal.bound, 160);
        let reason = refusal.to_string();
        assert!(reason.contains("210s old"), "{reason}");
        assert!(reason.contains("160s announcement lifetime"), "{reason}");
        assert_eq!(stale.rows.len(), 1);
        assert_eq!(stale.rows[0].attribution.len(), 1);
        assert!(matches!(
            stale.rows[0].attribution[0],
            (k, Standing::Listed { seq: 2, .. }) if k == key(2)
        ));
        assert_eq!(list_freshness(&lists[0], later), Err(refusal));
    }

    #[test]
    fn an_empty_list_is_bounded_by_the_maximum_lifetime() {
        let mut c = registry(3);
        let lists = [c.publish(NOW).unwrap()];
        assert_eq!(staleness_bound(&lists[0].list), MAX_LIFETIME_SECONDS);
        assert!(list_freshness(&lists[0], NOW + MAX_LIFETIME_SECONDS).is_ok());
        assert!(list_freshness(&lists[0], NOW + MAX_LIFETIME_SECONDS + 1).is_err());
    }

    #[test]
    fn freshness_never_changes_the_order_of_rows() {
        let mut a = registry(1);
        // An ageing, low-seq world named first; a fresh, high-seq world
        // named last; two same-named worlds of opposite freshness.
        a.include(
            world_issued(
                11,
                "alpha",
                1,
                Occupancy::HasRoom,
                Visibility::Listed,
                NOW - 86_000,
                NOW + 3_600,
            ),
            NOW - 50,
        )
        .unwrap();
        a.include(
            world_issued(
                12,
                "zulu",
                99,
                Occupancy::HasRoom,
                Visibility::Listed,
                NOW - 1,
                NOW + 3_600,
            ),
            NOW - 50,
        )
        .unwrap();
        for (seed, seq, issued_at) in [(21, 1, NOW - 80_000), (22, 50, NOW - 2)] {
            a.include(
                world_issued(
                    seed,
                    "mid",
                    seq,
                    Occupancy::HasRoom,
                    Visibility::Listed,
                    issued_at,
                    NOW + 3_600,
                ),
                NOW - 50,
            )
            .unwrap();
        }
        let lists = vec![a.publish(NOW - 10).unwrap()];
        let rows = fresh_search(&lists, "", None, NOW).rows;
        let mut mids = [world_id(21), world_id(22)];
        mids.sort_unstable();
        let order: Vec<[u8; 32]> = rows
            .iter()
            .map(|row| row.shown.announcement.announcement.world_id)
            .collect();
        assert_eq!(order, vec![world_id(11), mids[0], mids[1], world_id(12)]);
        assert_eq!(rows, attributed_search(&lists, "", None, NOW));
    }
}
