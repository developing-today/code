//! The registry view every surface renders (#18468, #18467).
//!
//! One browse, search and detail model over local copies of subscribed
//! registry lists, built once here so the CLI, the JSON answer and the
//! endpoint page cannot drift apart.
//!
//! The v2 public registry design
//! (`doc/2026-11-27_design_id10712_public_registry_endpoint_v2.md`)
//! fixes what the view holds:
//!
//! - **Filters (§3)**, all optional and conjunctive: `q` is a
//!   case-insensitive substring over `name` and `description` (empty
//!   browses every live world), `tag` an exact case-insensitive match
//!   against the announcement's tags, `occupancy` the coarse level.
//!   Only listed worlds are ever shown.
//! - **Ordering (§3)** is by name, then by `world_id`, with no ranking.
//! - **Attribution (§6)**: every row states every served registry's
//!   standing on its world: listed, delisted with the reason, or silent.
//! - **Display rules (§7)**: every row carries its full `world_id` and
//!   a truncated form; rows whose normalized names collide name each
//!   other as lookalikes; a tag match is labeled an unsigned hint; and
//!   every served list's policy is carried alongside the rows it
//!   attributes.
//! - **Freshness (§4)** is displayed, never scored: each row carries
//!   its announcement's `seq` and age, each list its `published_at` and
//!   copy age, and a list older than the lifetime it contains is
//!   refused with the reason rather than served.

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::announcement::Occupancy;
use crate::discovery_resolver::{contains_ignoring_case, equals_ignoring_case};
use crate::hex::hex_encode;
use crate::registry::{RegistryEntry, SignedRegistryList};
use crate::registry_query::{AttributedRow, Standing, search_where, split_fresh};

/// Hex characters of a `world_id` shown where space is short; the full
/// key is always in the same row.
pub const SHORT_ID_CHARS: usize = 12;

/// The §3 filters, all optional and conjunctive.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryFilter {
    /// Case-insensitive substring over name and description; empty
    /// browses every live world.
    #[serde(default)]
    pub q: String,
    /// Exact case-insensitive match against the announcement's tags,
    /// an unsigned hint.
    #[serde(default)]
    pub tag: Option<String>,
    /// The coarse occupancy level.
    #[serde(default)]
    pub occupancy: Option<Occupancy>,
}

impl RegistryFilter {
    /// Whether the entry a row would show passes every filter.
    #[must_use]
    pub fn keeps(&self, entry: &RegistryEntry) -> bool {
        let announcement = &entry.announcement.announcement;
        if self
            .occupancy
            .is_some_and(|wanted| announcement.occupancy != wanted)
        {
            return false;
        }
        if let Some(tag) = self.wanted_tag()
            && !announcement
                .tags
                .iter()
                .any(|held| equals_ignoring_case(held, &tag))
        {
            return false;
        }
        let q = self.q.trim().to_lowercase();
        q.is_empty()
            || contains_ignoring_case(&announcement.name, &q)
            || contains_ignoring_case(&announcement.description, &q)
    }

    fn wanted_tag(&self) -> Option<String> {
        self.tag
            .as_deref()
            .map(|tag| tag.trim().to_lowercase())
            .filter(|tag| !tag.is_empty())
    }
}

/// What a served registry says about a row's world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "standing", rename_all = "snake_case")]
pub enum StandingView {
    /// Listed live, with the `seq` this registry holds.
    Listed {
        /// The announcement `seq` this registry holds.
        seq: u64,
        /// When this registry included the world.
        included_at: u64,
        /// The registry's own sequence number for the inclusion.
        registry_seq: u64,
    },
    /// Delisted, with the registry's stated reason.
    Delisted {
        /// When the registry removed the world.
        removed_at: u64,
        /// The registry's stated reason.
        reason: String,
        /// The registry's own sequence number for the removal.
        registry_seq: u64,
    },
    /// Neither listed live nor delisted here: never seen, not
    /// disapproval.
    Silent,
}

impl From<&Standing> for StandingView {
    fn from(standing: &Standing) -> Self {
        match standing {
            Standing::Listed {
                seq,
                included_at,
                registry_seq,
            } => Self::Listed {
                seq: *seq,
                included_at: *included_at,
                registry_seq: *registry_seq,
            },
            Standing::Delisted {
                removed_at,
                reason,
                registry_seq,
            } => Self::Delisted {
                removed_at: *removed_at,
                reason: reason.clone(),
                registry_seq: *registry_seq,
            },
            Standing::Silent => Self::Silent,
        }
    }
}

/// One registry's standing on a row, keyed by the registry's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributionView {
    /// The registry's key, in hex.
    pub registry_key: String,
    /// What it says about the world.
    #[serde(flatten)]
    pub standing: StandingView,
}

/// One world, as every surface shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowView {
    /// The world's key in full hex: it signs the announcement.
    pub world_id: String,
    /// The first [`SHORT_ID_CHARS`] hex characters of `world_id`.
    pub world_id_short: String,
    /// The display name: a claim, not an identity.
    pub name: String,
    /// The description, as announced.
    pub description: String,
    /// The coarse occupancy level.
    pub occupancy: Occupancy,
    /// The announcement's tags: unsigned discovery hints.
    pub tags: Vec<String>,
    /// The tag this row matched on, when a tag filter selected it: a
    /// match on an unsigned hint, never a claim about the world.
    pub tag_hint: Option<String>,
    /// The shown announcement's `seq`.
    pub seq: u64,
    /// The shown announcement's `issued_at`, in Unix seconds.
    pub issued_at: u64,
    /// Seconds since `issued_at` when the view was built.
    pub age: u64,
    /// Full `world_id`s of other live worlds in the served lists whose
    /// normalized name is the same as this one's.
    pub lookalikes: Vec<String>,
    /// Every served registry's standing, in the order the lists were
    /// given.
    pub attribution: Vec<AttributionView>,
}

/// A served list: who signed it, when, and under what stated policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListView {
    /// The registry's key, in hex.
    pub registry_key: String,
    /// The list's sequence number.
    pub seq: u64,
    /// When the list was published, in Unix seconds.
    pub published_at: u64,
    /// Seconds since `published_at` when the view was built.
    pub copy_age: u64,
    /// The registry's inclusion policy statement, as signed.
    pub policy: String,
}

/// A list refused as stale, with the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedList {
    /// The registry's key, in hex.
    pub registry_key: String,
    /// The list's sequence number.
    pub seq: u64,
    /// When the list was published, in Unix seconds.
    pub published_at: u64,
    /// Seconds since `published_at` when the view was built.
    pub copy_age: u64,
    /// The longest announcement lifetime the list contains, in seconds.
    pub bound: u64,
    /// Why it was refused, in words.
    pub reason: String,
}

/// A browse, search or detail answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryView {
    /// The time the view was built for, in Unix seconds.
    pub now: u64,
    /// The filters applied.
    pub filter: RegistryFilter,
    /// The lists served, in the order given.
    pub lists: Vec<ListView>,
    /// The lists refused as stale, in the order given.
    pub refused: Vec<RefusedList>,
    /// The rows, by name then `world_id`.
    pub rows: Vec<RowView>,
}

impl RegistryView {
    /// The served list with this key, for its policy.
    #[must_use]
    pub fn list(&self, registry_key: &str) -> Option<&ListView> {
        self.lists
            .iter()
            .find(|list| list.registry_key == registry_key)
    }
}

/// The name two rows must share to be lookalikes: compatibility
/// normalized, lower-cased, whitespace collapsed.
#[must_use]
pub fn normalized_name(name: &str) -> String {
    // ASCII is its own compatibility normal form, so an ASCII name skips
    // the NFKC pass and its extra allocations (every served name is
    // normalized once per view).
    if name.is_ascii() {
        let mut out = String::with_capacity(name.len());
        for word in name.split_whitespace() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.extend(word.chars().map(|c| c.to_ascii_lowercase()));
        }
        return out;
    }
    name.nfkc()
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Browse or search the lists (§3): browsing is a search with no
/// filters.
#[must_use]
pub fn query(registries: &[SignedRegistryList], filter: &RegistryFilter, now: u64) -> RegistryView {
    view_where(registries, filter, now, |_| true)
}

/// Why a detail lookup found no single world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetailError {
    /// The text is not a hex `world_id` or prefix of one.
    NotHex(String),
    /// No live, listed world in the served lists has that key.
    NotFound(String),
    /// More than one world's key starts with the prefix.
    Ambiguous {
        /// The prefix asked for.
        prefix: String,
        /// The full keys it matches.
        matches: Vec<String>,
    },
}

impl fmt::Display for DetailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotHex(text) => write!(f, "{text:?} is not a hex world_id or prefix of one"),
            Self::NotFound(prefix) => write!(
                f,
                "no live, listed world in the served lists has a world_id starting {prefix}"
            ),
            Self::Ambiguous { prefix, matches } => write!(
                f,
                "world_id prefix {prefix} matches {} worlds: {}",
                matches.len(),
                matches.join(", ")
            ),
        }
    }
}

impl std::error::Error for DetailError {}

/// One world's detail (§9): the row whose `world_id` is, or starts
/// with, `world`, with every served list's policy alongside.
///
/// # Errors
///
/// [`DetailError`] when `world` is not hex, or matches no live, listed
/// world, or more than one.
pub fn detail(
    registries: &[SignedRegistryList],
    world: &str,
    now: u64,
) -> Result<RegistryView, DetailError> {
    let prefix = world.trim().to_ascii_lowercase();
    if prefix.is_empty() || !prefix.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DetailError::NotHex(world.to_owned()));
    }
    let view = view_where(registries, &RegistryFilter::default(), now, |entry| {
        hex_encode(&entry.announcement.announcement.world_id).starts_with(&prefix)
    });
    match view.rows.len() {
        0 => Err(DetailError::NotFound(prefix)),
        1 => Ok(view),
        _ => Err(DetailError::Ambiguous {
            prefix,
            matches: view.rows.into_iter().map(|row| row.world_id).collect(),
        }),
    }
}

/// The served lists, with their keys, freshness and policies, and the
/// lists refused as stale with the reason, each in the order given.
#[must_use]
pub fn statements(
    registries: &[SignedRegistryList],
    now: u64,
) -> (Vec<ListView>, Vec<RefusedList>) {
    let (fresh, stale, served) = split_fresh(registries, now);
    let lists = fresh
        .iter()
        .zip(&served)
        .map(|(freshness, list)| ListView {
            registry_key: hex_encode(&freshness.registry_key),
            seq: freshness.seq,
            published_at: freshness.published_at,
            copy_age: freshness.copy_age,
            policy: list.list.policy.clone(),
        })
        .collect();
    let refused = stale
        .iter()
        .map(|refusal| RefusedList {
            registry_key: hex_encode(&refusal.list.registry_key),
            seq: refusal.list.seq,
            published_at: refusal.list.published_at,
            copy_age: refusal.list.copy_age,
            bound: refusal.bound,
            reason: refusal.to_string(),
        })
        .collect();
    (lists, refused)
}

fn view_where(
    registries: &[SignedRegistryList],
    filter: &RegistryFilter,
    now: u64,
    also: impl Fn(&RegistryEntry) -> bool,
) -> RegistryView {
    let (lists, refused) = statements(registries, now);
    let (_, _, served) = split_fresh(registries, now);
    // Lookalikes are judged over every live world served, so a filter
    // never hides the other half of a collision.
    // Grouped by normalized name in one pass, so each row finds its
    // lookalikes in its own group rather than by a scan of every world
    // served (which made a browse quadratic in the namespace). Only the
    // names the view shows get a group. Within a group, worlds keep the
    // served order: by name, then `world_id`.
    let shown = search_where(&served, |entry| filter.keeps(entry) && also(entry), now);
    let mut everyone: HashMap<String, Vec<[u8; 32]>> = shown
        .iter()
        .map(|row| {
            (
                normalized_name(&row.shown.announcement.announcement.name),
                Vec::new(),
            )
        })
        .collect();
    if !everyone.is_empty() {
        for row in search_where(&served, |_| true, now) {
            let announcement = &row.shown.announcement.announcement;
            if let Some(group) = everyone.get_mut(&normalized_name(&announcement.name)) {
                group.push(announcement.world_id);
            }
        }
    }
    let tag_hint = filter.wanted_tag();
    let rows = shown
        .iter()
        .map(|row| row_view(row, &everyone, tag_hint.as_ref(), now))
        .collect();
    RegistryView {
        now,
        filter: filter.clone(),
        lists,
        refused,
        rows,
    }
}

fn row_view(
    row: &AttributedRow<'_>,
    everyone: &HashMap<String, Vec<[u8; 32]>>,
    tag_hint: Option<&String>,
    now: u64,
) -> RowView {
    let announcement = &row.shown.announcement.announcement;
    let world_id = hex_encode(&announcement.world_id);
    let name = normalized_name(&announcement.name);
    let freshness = row.freshness(now);
    RowView {
        world_id_short: world_id.chars().take(SHORT_ID_CHARS).collect(),
        lookalikes: everyone
            .get(&name)
            .into_iter()
            .flatten()
            .filter(|other| **other != announcement.world_id)
            .map(|other| hex_encode(other))
            .collect(),
        world_id,
        name: announcement.name.clone(),
        description: announcement.description.clone(),
        occupancy: announcement.occupancy,
        tags: announcement.tags.clone(),
        tag_hint: tag_hint.cloned(),
        seq: freshness.seq,
        issued_at: freshness.issued_at,
        age: freshness.age,
        attribution: row
            .attribution
            .iter()
            .map(|(key, standing)| AttributionView {
                registry_key: hex_encode(key),
                standing: standing.into(),
            })
            .collect(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::announcement::{Announcement, SignedAnnouncement, Subject, Visibility};
    use crate::registry::Registry;

    const NOW: u64 = 1_763_500_000;

    fn world(seed: u8, name: &str, tags: &[&str], occupancy: Occupancy) -> SignedAnnouncement {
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
                tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
                visibility: Visibility::Listed,
                issued_at: NOW - 60,
                expires_at: NOW + 3_600,
                seq: 1,
                facts_hash: None,
            },
        )
        .unwrap()
    }

    fn id(seed: u8) -> String {
        hex_encode(
            &SigningKey::from_bytes(&[seed; 32])
                .verifying_key()
                .to_bytes(),
        )
    }

    fn lists() -> Vec<SignedRegistryList> {
        let mut a = Registry::new(SigningKey::from_bytes(&[100; 32]), "calm worlds only").unwrap();
        a.include(
            world(1, "Harbor", &["Sailing"], Occupancy::HasRoom),
            NOW - 30,
        )
        .unwrap();
        a.include(world(2, "HARBOR", &["fishing"], Occupancy::Full), NOW - 30)
            .unwrap();
        a.include(world(3, "Atlas", &["maps"], Occupancy::NearFull), NOW - 30)
            .unwrap();
        let mut b = Registry::new(SigningKey::from_bytes(&[101; 32]), "anything legal").unwrap();
        b.include(world(3, "Atlas", &["maps"], Occupancy::NearFull), NOW - 20)
            .unwrap();
        b.include(
            world(4, "Quarry", &["sailing"], Occupancy::HasRoom),
            NOW - 20,
        )
        .unwrap();
        b.include(
            world(1, "Harbor", &["Sailing"], Occupancy::HasRoom),
            NOW - 20,
        )
        .unwrap();
        b.delist(id_bytes(1), "spam", NOW - 10).unwrap();
        vec![a.publish(NOW - 5).unwrap(), b.publish(NOW - 5).unwrap()]
    }

    fn id_bytes(seed: u8) -> [u8; 32] {
        SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes()
    }

    fn names(view: &RegistryView) -> Vec<&str> {
        view.rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[test]
    fn browsing_shows_every_live_world_by_name_then_world_id() {
        let view = query(&lists(), &RegistryFilter::default(), NOW);
        assert_eq!(view.rows.len(), 4);
        let order: Vec<(&str, &str)> = view
            .rows
            .iter()
            .map(|row| (row.name.as_str(), row.world_id.as_str()))
            .collect();
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(order, sorted);
    }

    #[test]
    fn q_matches_name_and_description_but_not_tags() {
        let lists = lists();
        let by_name = query(
            &lists,
            &RegistryFilter {
                q: "QUARRY".to_owned(),
                ..RegistryFilter::default()
            },
            NOW,
        );
        assert_eq!(names(&by_name), ["Quarry"]);
        let by_description = query(
            &lists,
            &RegistryFilter {
                q: "atlas world".to_owned(),
                ..RegistryFilter::default()
            },
            NOW,
        );
        assert_eq!(names(&by_description), ["Atlas"]);
        let tag_as_text = query(
            &lists,
            &RegistryFilter {
                q: "maps".to_owned(),
                ..RegistryFilter::default()
            },
            NOW,
        );
        assert_eq!(tag_as_text.rows, Vec::<RowView>::new());
    }

    #[test]
    fn a_tag_match_is_exact_case_insensitive_and_badged_as_a_hint() {
        let view = query(
            &lists(),
            &RegistryFilter {
                tag: Some("SAILING".to_owned()),
                ..RegistryFilter::default()
            },
            NOW,
        );
        assert_eq!(names(&view), ["Harbor", "Quarry"]);
        assert!(
            view.rows
                .iter()
                .all(|row| row.tag_hint.as_deref() == Some("sailing"))
        );
        let partial = query(
            &lists(),
            &RegistryFilter {
                tag: Some("sail".to_owned()),
                ..RegistryFilter::default()
            },
            NOW,
        );
        assert_eq!(partial.rows, Vec::<RowView>::new());
        let untagged = query(&lists(), &RegistryFilter::default(), NOW);
        assert!(untagged.rows.iter().all(|row| row.tag_hint.is_none()));
    }

    #[test]
    fn filters_are_conjunctive() {
        let view = query(
            &lists(),
            &RegistryFilter {
                q: "harbor".to_owned(),
                tag: None,
                occupancy: Some(Occupancy::Full),
            },
            NOW,
        );
        assert_eq!(view.rows.len(), 1);
        assert_eq!(view.rows[0].world_id, id(2));
    }

    #[test]
    fn same_name_worlds_point_at_each_other_even_when_one_is_filtered_out() {
        let view = query(
            &lists(),
            &RegistryFilter {
                occupancy: Some(Occupancy::HasRoom),
                ..RegistryFilter::default()
            },
            NOW,
        );
        let harbor = view.rows.iter().find(|row| row.world_id == id(1)).unwrap();
        assert_eq!(harbor.lookalikes, [id(2)]);
        let quarry = view.rows.iter().find(|row| row.world_id == id(4)).unwrap();
        assert_eq!(quarry.lookalikes, Vec::<String>::new());
    }

    #[test]
    fn every_row_carries_its_key_attribution_and_the_policies() {
        let view = query(&lists(), &RegistryFilter::default(), NOW);
        let harbor = view.rows.iter().find(|row| row.world_id == id(1)).unwrap();
        assert_eq!(harbor.world_id_short, id(1)[..SHORT_ID_CHARS]);
        assert_eq!(harbor.attribution.len(), 2);
        assert!(matches!(
            harbor.attribution[0].standing,
            StandingView::Listed { .. }
        ));
        assert_eq!(
            harbor.attribution[1].standing,
            StandingView::Delisted {
                removed_at: NOW - 10,
                reason: "spam".to_owned(),
                registry_seq: 4,
            }
        );
        for attribution in &harbor.attribution {
            assert!(view.list(&attribution.registry_key).is_some());
        }
        assert_eq!(view.lists[0].policy, "calm worlds only");
        assert_eq!(view.lists[1].policy, "anything legal");
        let quarry = view.rows.iter().find(|row| row.world_id == id(4)).unwrap();
        assert_eq!(quarry.attribution[0].standing, StandingView::Silent);
    }

    #[test]
    fn detail_takes_a_unique_prefix_and_names_ambiguity() {
        let lists = lists();
        let one = detail(&lists, &id(3)[..10].to_uppercase(), NOW).unwrap();
        assert_eq!(names(&one), ["Atlas"]);
        assert_eq!(one.lists.len(), 2);
        assert!(matches!(
            detail(&lists, "zz", NOW),
            Err(DetailError::NotHex(_))
        ));
        let full = detail(&lists, &id(4), NOW).unwrap();
        assert_eq!(full.rows[0].world_id, id(4));
        let missing = detail(&lists, &id(9), NOW).unwrap_err();
        assert!(matches!(missing, DetailError::NotFound(_)));
        let every = detail(&lists, "", NOW).unwrap_err();
        assert!(matches!(every, DetailError::NotHex(_)));
    }

    #[test]
    fn a_stale_list_is_refused_with_its_reason_and_attributes_nothing() {
        let lists = lists();
        let later = NOW + 30 * 24 * 60 * 60;
        let view = query(&lists, &RegistryFilter::default(), later);
        assert_eq!(view.rows, Vec::<RowView>::new());
        assert_eq!(view.refused.len(), 2);
        assert!(
            view.refused[0]
                .reason
                .contains("refusing to serve a stale copy")
        );
    }

    #[test]
    fn statements_are_the_views_lists_and_refusals() {
        let lists = lists();
        let view = query(&lists, &RegistryFilter::default(), NOW);
        assert_eq!(statements(&lists, NOW), (view.lists, view.refused));
    }

    #[test]
    fn the_view_round_trips_through_json() {
        let view = query(&lists(), &RegistryFilter::default(), NOW);
        let json = serde_json::to_string(&view).unwrap();
        assert!(json.contains("\"standing\":\"delisted\""));
        let back: RegistryView = serde_json::from_str(&json).unwrap();
        assert_eq!(back, view);
    }

    #[test]
    fn normalized_names_ignore_case_width_and_spacing() {
        assert_eq!(normalized_name("  Ｈarbor   Town "), "harbor town");
    }

    #[test]
    fn an_ascii_name_normalizes_as_the_unicode_path_would() {
        for name in [
            "",
            "   ",
            "Harbor",
            "  HARBOR\tTown\n",
            "harbor\u{0B}town\u{0C}\r",
            "Mixed  CASE  with   gaps",
            "x\u{1F}y",
        ] {
            let slow: String = name
                .nfkc()
                .collect::<String>()
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(normalized_name(name), slow, "{name:?}");
        }
    }
}
