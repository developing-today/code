//! Growth and retention views over the author's worlds (#16618).
//!
//! Slice 4 of the creator tooling & insight v4 breakdown (design
//! `doc/2026-11-28T23-46-00Z_design_id6311_creator_ecosystem_v4_outline.md`,
//! sections 1, 2 and 4 question 2, and 6 item 4; parent #6311, Phase
//! 14 plan #6312). It answers "are my worlds growing, and do people
//! come back" for one author, computed and displayed on the author's
//! node only, as bucketed aggregate counts — day granularity, never
//! finer.
//!
//! # A projection, never a second source of truth
//!
//! The views are rebuilt from each world's journal in the
//! [`crate::creator_index`] discipline: header checked, lines bounded,
//! a torn tail labelled rather than guessed past, any malformed line
//! refusing the world whole. Nothing is fetched and nothing new is
//! collected; the only journal facts with times of their own are
//! capability issues (`issued_at`, #11960), so the join series is the
//! growth series the journal can honestly give. A join whose entry
//! records no time is counted as undated — it is never assigned an
//! inferred time and never placed in a bucket.
//!
//! # The no-surveillance line, enforced by construction
//!
//! Retention is counted, never tracked. Inside one fold, participant
//! keys are held in memory just long enough to bucket them: a key
//! counts as *returning* in a day bucket when it already appeared in
//! an earlier bucket. The moment the world is folded, every key is
//! dropped; the projection stores counts only — no key, no name, no
//! digest, no per-visitor timeline exists anywhere in the output.
//!
//! Small returning counts are suppressed at the same moment
//! (minimum-bucket threshold [`RETENTION_MIN_BUCKET`], the design's
//! proposed 5, section 4 question 2): a bucket whose returning count
//! is below the threshold stores [`BucketCount::BelowThreshold`] and
//! the true count is discarded, so the number cannot leak through the
//! stored projection. The threshold is a display rule on the author's
//! node, not a protocol constant.
//!
//! # What is deliberately omitted
//!
//! Program-run events carry no journal timestamp, so there is no
//! per-bucket run series: a metric that cannot be computed under the
//! rules is omitted, not approximated (the dashboard projection,
//! [`crate::creator_dashboard`], carries the run totals). Retention is
//! likewise stated only at the threshold's granularity — no
//! per-person return pattern is computable from what is stored,
//! because nothing per-person is stored.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Read};

use serde::{Deserialize, Serialize};

use crate::creator_index::MAX_JOURNAL_LINE_BYTES;
use crate::creator_placement::DAY_MS;
use crate::program_bundle::parse_hex;
use crate::world::{JournalEntry, MAX_JOURNAL_VERSION};

/// Major version of the growth view's JSON shape. A stored view of
/// any other version is rebuilt, never read.
pub const GROWTH_SCHEMA_VERSION: u32 = 1;

/// Minimum returning-key count a bucket reports as a number. Below
/// it, the bucket reports [`BucketCount::BelowThreshold`] and the
/// count itself is discarded (design section 4, question 2).
pub const RETENTION_MIN_BUCKET: u64 = 5;

/// Why a world could not be projected. The world is refused whole
/// rather than projected in part as if complete.
#[derive(Debug, thiserror::Error)]
pub enum GrowthError {
    /// The author key is not 32 bytes of lower-case hex.
    #[error("the growth author must be 32 bytes of lower-case hex")]
    Author,
    /// The same world was added twice.
    #[error("world {0:?} is already in the growth view")]
    DuplicateWorld(String),
    /// The journal's first entry is not its `created` header.
    #[error("world {world_id:?}: the journal does not start with its header")]
    MissingHeader {
        /// The world.
        world_id: String,
    },
    /// The journal belongs to another world.
    #[error("world {world_id:?}: the journal belongs to world {found:?}")]
    WrongWorld {
        /// The world asked for.
        world_id: String,
        /// The world the journal names.
        found: String,
    },
    /// The journal's format version is not one this build reads.
    #[error("world {world_id:?}: journal version {version} is not supported")]
    UnsupportedJournalVersion {
        /// The world.
        world_id: String,
        /// The version found.
        version: u32,
    },
    /// A journal line is not a journal entry.
    #[error("world {world_id:?}: journal line {line} is malformed")]
    Malformed {
        /// The world.
        world_id: String,
        /// The 1-based line.
        line: u64,
    },
    /// A journal line is longer than [`MAX_JOURNAL_LINE_BYTES`].
    #[error(
        "world {world_id:?}: journal line {line} is longer than {MAX_JOURNAL_LINE_BYTES} bytes"
    )]
    OversizedLine {
        /// The world.
        world_id: String,
        /// The 1-based line.
        line: u64,
    },
    /// Reading the journal failed.
    #[error("reading a journal: {0}")]
    Io(#[from] std::io::Error),
}

/// A bucket's returning-key count as the view may show it: a number
/// at or above [`RETENTION_MIN_BUCKET`], or the suppression marker.
/// The suppressed count is not stored anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BucketCount {
    /// The count, at or above the reporting threshold.
    Reported(u64),
    /// Below the reporting threshold: shown as "below reporting
    /// threshold", never as a number.
    BelowThreshold,
}

/// One day in one world: how many joined, and how many of the day's
/// keys were returning (subject to suppression).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DayBucket {
    /// The bucket's day, as its opening Unix millisecond (UTC day
    /// boundary). Granularity is one day, never finer.
    pub day_start_ms: u64,
    /// Capabilities issued that day (join grants).
    pub joins: u64,
    /// Of the day's distinct keys, how many had appeared in an
    /// earlier bucket — suppressed below the threshold.
    pub returning: BucketCount,
}

/// One world's growth view: its day buckets in order, and the joins
/// no bucket could honestly claim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldGrowth {
    /// The world's id.
    pub world_id: String,
    /// Journal bytes read when the view was built.
    pub journal_bytes: u64,
    /// Journal entries read.
    pub journal_entries: u64,
    /// The journal's format version.
    pub journal_version: u32,
    /// The journal ended in an unterminated line, which was not read.
    pub torn_tail: bool,
    /// The day buckets with at least one dated join, ascending.
    pub buckets: Vec<DayBucket>,
    /// Joins whose journal entry records no time: counted here, never
    /// bucketed under an inferred time.
    pub undated_joins: u64,
    /// Every join the journal records, dated and undated.
    pub total_joins: u64,
}

/// The author's growth and retention views: one [`WorldGrowth`] per
/// world, rebuilt from the journals alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorGrowth {
    /// [`GROWTH_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// The author's Ed25519 public key, lower-case hex.
    pub author: String,
    /// When the view was built, Unix milliseconds.
    pub built_at_ms: u64,
    /// The worlds, ordered by id.
    pub worlds: Vec<WorldGrowth>,
}

/// Builds an [`AuthorGrowth`] one world at a time.
#[derive(Clone, Debug)]
pub struct GrowthBuilder {
    author: String,
    built_at_ms: u64,
    worlds: BTreeMap<String, WorldGrowth>,
}

impl GrowthBuilder {
    /// Start a growth view for `author` (lower-case hex public key),
    /// built at `built_at_ms`.
    ///
    /// # Errors
    ///
    /// The author key is not 32 bytes of lower-case hex.
    pub fn new(author: &str, built_at_ms: u64) -> Result<Self, GrowthError> {
        if parse_hex::<32>(author).is_none() {
            return Err(GrowthError::Author);
        }
        Ok(Self {
            author: author.to_owned(),
            built_at_ms,
            worlds: BTreeMap::new(),
        })
    }

    /// Add one world from its journal.
    ///
    /// # Errors
    ///
    /// Any [`GrowthError`]: the world is refused whole, and the
    /// builder is unchanged.
    pub fn add_world<R: BufRead>(&mut self, world_id: &str, journal: R) -> Result<(), GrowthError> {
        if self.worlds.contains_key(world_id) {
            return Err(GrowthError::DuplicateWorld(world_id.to_owned()));
        }
        let world = read_journal(world_id, journal)?;
        self.worlds.insert(world_id.to_owned(), world);
        Ok(())
    }

    /// The finished view.
    #[must_use]
    pub fn finish(self) -> AuthorGrowth {
        AuthorGrowth {
            schema_version: GROWTH_SCHEMA_VERSION,
            author: self.author,
            built_at_ms: self.built_at_ms,
            worlds: self.worlds.into_values().collect(),
        }
    }
}

/// Read one journal into its growth view. Participant keys live only
/// inside this fold: they are bucketed, the returning counts are
/// taken (and suppressed) here, and the keys are dropped before the
/// view exists.
fn read_journal<R: BufRead>(world_id: &str, mut journal: R) -> Result<WorldGrowth, GrowthError> {
    let mut journal_bytes = 0_u64;
    let mut journal_entries = 0_u64;
    let mut journal_version = 0_u32;
    let mut torn_tail = false;
    let mut total_joins = 0_u64;
    let mut undated_joins = 0_u64;
    // Day bucket → the keys that joined that day. Fold-local only.
    let mut keys_by_day: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    let mut joins_by_day: BTreeMap<u64, u64> = BTreeMap::new();
    let mut header = false;
    let mut buf = Vec::new();
    let mut line = 0_u64;
    let cap = u64::try_from(MAX_JOURNAL_LINE_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    loop {
        line = line.saturating_add(1);
        buf.clear();
        let read = journal.by_ref().take(cap).read_until(b'\n', &mut buf)?;
        if read == 0 {
            break;
        }
        let terminated = buf.last() == Some(&b'\n');
        if buf.len() > MAX_JOURNAL_LINE_BYTES || (!terminated && read as u64 == cap) {
            return Err(GrowthError::OversizedLine {
                world_id: world_id.to_owned(),
                line,
            });
        }
        if !terminated {
            torn_tail = true;
            break;
        }
        journal_bytes = journal_bytes.saturating_add(read as u64);
        let text = buf.strip_suffix(b"\n").unwrap_or(&buf);
        if text.is_empty() {
            continue;
        }
        let entry: JournalEntry =
            serde_json::from_slice(text).map_err(|_parse_error| GrowthError::Malformed {
                world_id: world_id.to_owned(),
                line,
            })?;
        journal_entries = journal_entries.saturating_add(1);
        if !header {
            let JournalEntry::Created {
                world_id: found,
                version,
            } = entry
            else {
                return Err(GrowthError::MissingHeader {
                    world_id: world_id.to_owned(),
                });
            };
            if found != world_id {
                return Err(GrowthError::WrongWorld {
                    world_id: world_id.to_owned(),
                    found,
                });
            }
            if !(1..=MAX_JOURNAL_VERSION).contains(&version) {
                return Err(GrowthError::UnsupportedJournalVersion {
                    world_id: world_id.to_owned(),
                    version,
                });
            }
            journal_version = version;
            header = true;
            continue;
        }
        if let JournalEntry::Issued {
            participant,
            issued_at,
            ..
        } = entry
        {
            total_joins = total_joins.saturating_add(1);
            match issued_at {
                Some(at) => {
                    let day = at - (at % DAY_MS);
                    let count = joins_by_day.entry(day).or_default();
                    *count = count.saturating_add(1);
                    keys_by_day.entry(day).or_default().insert(participant.id);
                }
                None => undated_joins = undated_joins.saturating_add(1),
            }
        }
    }
    if !header {
        return Err(GrowthError::MissingHeader {
            world_id: world_id.to_owned(),
        });
    }
    // Bucket in day order: a key is returning in a bucket when it
    // appeared in any earlier bucket. The key sets are consumed by
    // this loop and dropped with the fold; only counts — with small
    // returning counts suppressed and discarded — reach the view.
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut buckets = Vec::new();
    for (day, keys) in keys_by_day {
        let returning = keys.intersection(&seen).count() as u64;
        buckets.push(DayBucket {
            day_start_ms: day,
            joins: joins_by_day.get(&day).copied().unwrap_or(0),
            returning: if returning < RETENTION_MIN_BUCKET {
                BucketCount::BelowThreshold
            } else {
                BucketCount::Reported(returning)
            },
        });
        seen.extend(keys);
    }
    Ok(WorldGrowth {
        world_id: world_id.to_owned(),
        journal_bytes,
        journal_entries,
        journal_version,
        torn_tail,
        buckets,
        undated_joins,
        total_joins,
    })
}

impl AuthorGrowth {
    /// The view as JSON, for a caller that keeps it between runs.
    ///
    /// # Errors
    ///
    /// The view cannot be encoded.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    /// A stored view, if it is this schema version and well formed.
    #[must_use]
    pub fn from_json(json: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let version = value.get("schema_version")?.as_u64()?;
        if version != u64::from(GROWTH_SCHEMA_VERSION) {
            return None;
        }
        serde_json::from_value(value).ok()
    }

    /// The growth view for `world_id`.
    #[must_use]
    pub fn world(&self, world_id: &str) -> Option<&WorldGrowth> {
        self.worlds.iter().find(|w| w.world_id == world_id)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::world_session::encode_hex;

    /// A UTC day boundary at or before the fixture times.
    const DAY_ZERO: u64 = 1_794_873_600_000;

    fn day(n: u64) -> u64 {
        DAY_ZERO + n * DAY_MS
    }

    fn my_key() -> String {
        encode_hex(
            &SigningKey::from_bytes(&[7_u8; 32])
                .verifying_key()
                .to_bytes(),
        )
    }

    fn header(world_id: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({"entry": "created", "world_id": world_id, "version": MAX_JOURNAL_VERSION})
        )
    }

    fn joined(id: u64, name: &str, at: Option<u64>) -> String {
        let mut entry = serde_json::json!({
            "entry": "issued",
            "participant": {"id": id, "display_name": name},
            "digest": "cd".repeat(32),
            "scopes": 1
        });
        if let Some(at) = at {
            entry["issued_at"] = serde_json::json!(at);
        }
        format!("{entry}\n")
    }

    /// The hand-computed fixture journal (the named oracle for the
    /// bucket tests), all in world "quiz-hall":
    ///
    /// - day 0: keys 1–6 join (6 joins; none can be returning — there
    ///   is no earlier bucket — so returning 0, below threshold);
    /// - day 1: keys 1–5 join again, plus new key 7 (6 joins;
    ///   returning keys are 1–5 = 5, exactly the threshold, so the
    ///   count is reported);
    /// - day 2: keys 1–2 join again, plus new key 8 (3 joins;
    ///   returning 2, below the threshold of 5, so suppressed);
    /// - one join with no recorded time (undated, never bucketed).
    ///
    /// By hand: buckets (day 0: 6 joins, below threshold),
    /// (day 1: 6 joins, reported 5), (day 2: 3 joins, below
    /// threshold); undated 1; total 16; entries 17 (header + 16).
    fn fixture_journal() -> String {
        let mut journal = header("quiz-hall");
        for id in 1..=6 {
            journal.push_str(&joined(id, &format!("visitor-{id}"), Some(day(0) + 1_000)));
        }
        for id in [1, 2, 3, 4, 5, 7] {
            journal.push_str(&joined(id, &format!("visitor-{id}"), Some(day(1) + 2_000)));
        }
        for id in [1, 2, 8] {
            journal.push_str(&joined(id, &format!("visitor-{id}"), Some(day(2) + 3_000)));
        }
        journal.push_str(&joined(9, "visitor-9", None));
        journal
    }

    fn build() -> AuthorGrowth {
        let mut builder = GrowthBuilder::new(&my_key(), day(3)).unwrap();
        builder
            .add_world("quiz-hall", fixture_journal().as_bytes())
            .unwrap();
        builder.finish()
    }

    #[test]
    fn buckets_match_the_hand_computed_fixture() {
        // Oracle: the fixture counted by hand in its doc comment.
        let growth = build();
        let world = growth.world("quiz-hall").unwrap();
        assert_eq!(world.journal_entries, 17);
        assert_eq!(world.total_joins, 16);
        assert_eq!(world.undated_joins, 1);
        assert_eq!(
            world.buckets,
            vec![
                DayBucket {
                    day_start_ms: day(0),
                    joins: 6,
                    returning: BucketCount::BelowThreshold,
                },
                DayBucket {
                    day_start_ms: day(1),
                    joins: 6,
                    returning: BucketCount::Reported(5),
                },
                DayBucket {
                    day_start_ms: day(2),
                    joins: 3,
                    returning: BucketCount::BelowThreshold,
                },
            ]
        );
    }

    #[test]
    fn a_suppressed_count_is_nowhere_in_the_stored_view() {
        // Day 2's true returning count is 2. Suppression discards it:
        // the encoded view carries the marker, and no field anywhere
        // holds the suppressed number as a returning count. (The
        // bucket's joins, 3, are a different, unsuppressed count.)
        let growth = build();
        let world = growth.world("quiz-hall").unwrap();
        assert_eq!(world.buckets[2].returning, BucketCount::BelowThreshold);
        let json = growth.to_json().unwrap();
        assert!(json.contains("below_threshold"));
        assert!(!json.contains("\"returning\":{\"reported\":2}"));
    }

    #[test]
    fn no_per_visitor_record_is_produced_or_stored() {
        // Acceptance: aggregates only. The fixture's visitor names and
        // capability digest appear nowhere in the view, and the view
        // has no participant field at all.
        let growth = build();
        let json = growth.to_json().unwrap();
        for id in 1..=9 {
            assert!(!json.contains(&format!("visitor-{id}")));
        }
        assert!(!json.contains(&"cd".repeat(32)));
        assert!(!json.contains("participant"));
    }

    #[test]
    fn rebuild_from_the_same_journal_is_identical() {
        let first = build();
        let second = build();
        assert_eq!(first, second);
        let stored = AuthorGrowth::from_json(&first.to_json().unwrap()).unwrap();
        assert_eq!(stored, first);
    }

    #[test]
    fn a_repeat_within_one_bucket_is_not_a_return() {
        // Key 1 joins twice on day 0: two joins, but a return is a
        // cross-bucket event, so day 0 still has no returning key;
        // when key 1 joins again on day 1 it is returning (1, below
        // the threshold, suppressed).
        let mut journal = header("quiz-hall");
        journal.push_str(&joined(1, "visitor-1", Some(day(0) + 100)));
        journal.push_str(&joined(1, "visitor-1", Some(day(0) + 200)));
        journal.push_str(&joined(1, "visitor-1", Some(day(1) + 100)));
        let mut builder = GrowthBuilder::new(&my_key(), day(3)).unwrap();
        builder.add_world("quiz-hall", journal.as_bytes()).unwrap();
        let growth = builder.finish();
        let world = growth.world("quiz-hall").unwrap();
        assert_eq!(world.buckets.len(), 2);
        assert_eq!(world.buckets[0].joins, 2);
        assert_eq!(world.buckets[0].returning, BucketCount::BelowThreshold);
        assert_eq!(world.buckets[1].joins, 1);
        assert_eq!(world.buckets[1].returning, BucketCount::BelowThreshold);
        assert_eq!(world.total_joins, 3);
    }

    #[test]
    fn a_world_is_refused_whole_when_its_journal_is_not_its_own() {
        let mut builder = GrowthBuilder::new(&my_key(), day(3)).unwrap();
        let journal = fixture_journal();
        let err = builder
            .add_world("chat-den", journal.as_bytes())
            .unwrap_err();
        assert!(matches!(err, GrowthError::WrongWorld { .. }));
    }

    #[test]
    fn a_malformed_journal_line_refuses_the_world() {
        let mut builder = GrowthBuilder::new(&my_key(), day(3)).unwrap();
        let mut journal = header("quiz-hall");
        journal.push_str("this is not a journal entry\n");
        let err = builder
            .add_world("quiz-hall", journal.as_bytes())
            .unwrap_err();
        assert!(matches!(err, GrowthError::Malformed { line: 2, .. }));
    }

    #[test]
    fn a_stored_view_of_another_schema_is_not_read() {
        let growth = build();
        let mut value: serde_json::Value =
            serde_json::from_str(&growth.to_json().unwrap()).unwrap();
        value["schema_version"] = serde_json::json!(999);
        assert!(AuthorGrowth::from_json(&value.to_string()).is_none());
    }

    mod property_tests {
        use proptest::prelude::*;

        use super::*;

        proptest! {
            #[test]
            fn growth_builder_conserves_joins_aligns_buckets_and_suppresses_small_returns(
                events in proptest::collection::vec(
                    (1_u64..=12_u64, proptest::option::of((0_u64..=5_u64, 0_u64..DAY_MS))),
                    0..=40,
                ),
                add_torn_tail in any::<bool>(),
            ) {
                let mut journal = header("prop-world");
                let mut expected_undated = 0_u64;
                for (pid, maybe_time) in &events {
                    let at = maybe_time.map(|(d, offset)| day(d) + offset);
                    if at.is_none() {
                        expected_undated += 1;
                    }
                    journal.push_str(&joined(*pid, &format!("visitor-{pid}"), at));
                }
                if add_torn_tail {
                    journal.push_str("{\"entry\":\"issued\",\"partial\":true");
                }

                let mut builder = GrowthBuilder::new(&my_key(), day(10)).unwrap();
                builder.add_world("prop-world", journal.as_bytes()).unwrap();
                // Duplicate world is rejected without mutating the builder.
                prop_assert!(matches!(
                    builder.add_world("prop-world", journal.as_bytes()),
                    Err(GrowthError::DuplicateWorld(_))
                ));

                let growth = builder.finish();
                let world = growth.world("prop-world").unwrap();
                prop_assert_eq!(world.torn_tail, add_torn_tail);
                prop_assert_eq!(world.total_joins, events.len() as u64);
                prop_assert_eq!(world.undated_joins, expected_undated);
                prop_assert_eq!(world.journal_entries, 1 + events.len() as u64);

                let bucket_join_sum: u64 = world.buckets.iter().map(|b| b.joins).sum();
                prop_assert_eq!(bucket_join_sum + world.undated_joins, world.total_joins);

                // Buckets are strictly ascending, UTC day-aligned, and never report counts < RETENTION_MIN_BUCKET.
                let mut prev_day = None;
                for bucket in &world.buckets {
                    prop_assert_eq!(bucket.day_start_ms % DAY_MS, 0);
                    prop_assert!(bucket.joins > 0);
                    if let Some(prev) = prev_day {
                        prop_assert!(bucket.day_start_ms > prev);
                    }
                    prev_day = Some(bucket.day_start_ms);
                    if let BucketCount::Reported(count) = bucket.returning {
                        prop_assert!(count >= RETENTION_MIN_BUCKET);
                    }
                }

                // JSON round-trip and no-surveillance check.
                let json = growth.to_json().unwrap();
                prop_assert!(!json.contains("visitor-"));
                prop_assert_eq!(AuthorGrowth::from_json(&json), Some(growth));
            }

            #[test]
            fn growth_builder_rejects_invalid_author_hex_and_schema_mismatch(
                bad_author in "[A-Za-z0-9]{0,63}",
                wrong_schema in (0_u32..=100_u32).prop_filter("not current schema", |&v| v != GROWTH_SCHEMA_VERSION),
            ) {
                prop_assert!(matches!(GrowthBuilder::new(&bad_author, 0), Err(GrowthError::Author)));

                let growth = build();
                let mut value: serde_json::Value = serde_json::from_str(&growth.to_json().unwrap()).unwrap();
                value["schema_version"] = serde_json::json!(wrong_schema);
                prop_assert!(AuthorGrowth::from_json(&value.to_string()).is_none());
            }
        }
    }
}
