//! Registry signals computed from lists alone (#18466).
//!
//! The v2 public registry design
//! (`doc/2026-11-27_design_id10712_public_registry_endpoint_v2.md` §5)
//! admits exactly three signals about a world. Each must be verifiable
//! from the signed lists, costly or pointless to fake, and computable
//! with no traffic telemetry, no accounts and no per-client state:
//!
//! 1. **Curator inclusion, attributed by signature**
//!    ([`SignalLists::curators`]). Which registries, by key, include the
//!    world now, under which stated policy. Inclusion is always one
//!    registry's opinion, never this module's.
//! 2. **Tombstone history** ([`SignalLists::history`]). Each registry's
//!    listed and delisted states for the world across the snapshots the
//!    reader holds, with reasons, so a delist-and-relist or a delisting
//!    by one registry while another keeps the world is visible.
//! 3. **Republication continuity** ([`SignalLists::continuity`]). The
//!    world's own `seq` chain and `issued_at` times, as seen in the
//!    lists. Every link carries the world key's signature, so faking it
//!    means holding the world key. It is continuity, not endorsement.
//!
//! The only input is a set of signed registry lists. There is no
//! parameter for join counts, view counts or any other popularity
//! figure, and announcement text (name, description, tags) feeds no
//! signal, so a popularity claim written into an announcement changes
//! nothing (§5's exclusion, held by the tests below).
//!
//! [`SignalLists::verified`] checks every list's registry signature and
//! every announcement signature before any signal is computed: an
//! unverified list is not anybody's signed opinion. Several snapshots of
//! one registry are expected (that is how history is seen). A registry
//! republishes unchanged state at the same `seq` with a new
//! `published_at`, so those copies count once, as the latest; two lists
//! signed by one registry at the same `seq` with different contents are
//! refused as contradictory rather than merged.

use std::collections::BTreeMap;

use anyhow::{Result, bail};

use crate::announcement::Visibility;
use crate::registry::SignedRegistryList;

/// A verified set of registry lists, ordered by registry key and then
/// by list `seq`, ready for signal computation.
#[derive(Clone, Debug)]
pub struct SignalLists<'a> {
    /// Snapshots per registry key, oldest list `seq` first.
    by_registry: BTreeMap<[u8; 32], Vec<&'a SignedRegistryList>>,
}

/// One registry's current inclusion of a world (signal 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuratorInclusion {
    /// The including registry's key: the key its list signature verifies against.
    pub registry_key: [u8; 32],
    /// The registry's inclusion policy statement, in its own words.
    pub policy: String,
    /// The `seq` of the registry list this inclusion is read from.
    pub list_seq: u64,
    /// When that list was published, in Unix seconds.
    pub published_at: u64,
    /// When the registry included the world, in Unix seconds.
    pub included_at: u64,
    /// The registry's own sequence number for the inclusion.
    pub registry_seq: u64,
    /// The `seq` of the announcement the registry holds.
    pub announcement_seq: u64,
}

/// A world's state in one registry snapshot (signal 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryState {
    /// The snapshot carries an entry for the world.
    Listed {
        /// When the registry included the world.
        included_at: u64,
        /// The registry's own sequence number for the inclusion.
        registry_seq: u64,
        /// The `seq` of the announcement the registry holds.
        announcement_seq: u64,
    },
    /// The snapshot carries a tombstone for the world.
    Delisted {
        /// When the registry removed the world.
        removed_at: u64,
        /// The registry's stated reason.
        reason: String,
        /// The registry's own sequence number for the removal.
        registry_seq: u64,
    },
    /// The snapshot carries neither, after an earlier one did: the
    /// entry lapsed (an expired announcement is dropped at publish,
    /// which is not a delisting).
    Absent,
}

/// One change in a registry's state for a world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEvent {
    /// The `seq` of the first snapshot that shows this state.
    pub list_seq: u64,
    /// When that snapshot was published, in Unix seconds.
    pub published_at: u64,
    /// The state the snapshot shows.
    pub state: HistoryState,
}

/// One registry's history for a world, as far as the held snapshots show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryHistory {
    /// The registry's key.
    pub registry_key: [u8; 32],
    /// Each change of state, oldest first. Repeated identical states
    /// across snapshots appear once.
    pub events: Vec<HistoryEvent>,
}

impl RegistryHistory {
    /// Whether this registry delisted the world and later listed it again.
    #[must_use]
    pub fn relisted(&self) -> bool {
        let mut delisted = false;
        for event in &self.events {
            match event.state {
                HistoryState::Delisted { .. } => delisted = true,
                HistoryState::Listed { .. } if delisted => return true,
                HistoryState::Listed { .. } | HistoryState::Absent => {}
            }
        }
        false
    }

    /// The state the registry's newest held snapshot shows.
    #[must_use]
    pub fn current(&self) -> Option<&HistoryState> {
        self.events.last().map(|event| &event.state)
    }
}

/// One announcement in a world's republication chain (signal 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContinuityLink {
    /// The announcement's BEP44 sequence.
    pub seq: u64,
    /// When the world issued it, in Unix seconds.
    pub issued_at: u64,
    /// When it becomes void, in Unix seconds.
    pub expires_at: u64,
}

/// A world's republication chain as the held lists show it (signal 3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Continuity {
    /// Distinct announcements, by ascending `seq`. Gaps in `seq` are
    /// normal: registries hold only the announcements they took.
    pub links: Vec<ContinuityLink>,
    /// Sequences whose `issued_at` is earlier than the previous
    /// link's: the world's own clock ran backwards between them.
    pub regressions: Vec<u64>,
    /// Sequences the world key signed more than once with different
    /// content. The first one seen, in list order, is kept in `links`.
    pub conflicting_seqs: Vec<u64>,
}

impl Continuity {
    /// Seconds between the first and the last announcement held, by
    /// `issued_at`; 0 with fewer than two links.
    #[must_use]
    pub fn span_seconds(&self) -> u64 {
        let first = self.links.iter().map(|link| link.issued_at).min();
        let last = self.links.iter().map(|link| link.issued_at).max();
        match (first, last) {
            (Some(first), Some(last)) => last - first,
            _ => 0,
        }
    }

    /// The highest-`seq` announcement held.
    #[must_use]
    pub fn latest(&self) -> Option<&ContinuityLink> {
        self.links.last()
    }
}

/// All three signals for one world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldSignals {
    /// The world's key.
    pub world_id: [u8; 32],
    /// Registries that include the world now, by key.
    pub curators: Vec<CuratorInclusion>,
    /// Every registry that has listed or delisted the world, by key.
    pub history: Vec<RegistryHistory>,
    /// The world's own republication chain.
    pub continuity: Continuity,
    /// Whether one registry's newest snapshot delists the world while
    /// another's includes it now.
    pub contested: bool,
}

/// Whether two lists from one registry carry the same state, apart
/// from when they were published.
fn same_state(a: &SignedRegistryList, b: &SignedRegistryList) -> bool {
    a.list.seq == b.list.seq
        && a.list.policy == b.list.policy
        && a.list.entries == b.list.entries
        && a.list.tombstones == b.list.tombstones
}

impl<'a> SignalLists<'a> {
    /// Verifies every list (registry signature, list rules and each
    /// announcement's world-key signature) and groups them by registry.
    /// Copies of one registry state (same `seq`, policy, entries and
    /// tombstones) count once, as the one published last.
    ///
    /// # Errors
    ///
    /// Fails, naming the list's position, when a list does not verify,
    /// and fails when one registry signed two lists at the same `seq`
    /// with different contents.
    pub fn verified(lists: &'a [SignedRegistryList]) -> Result<Self> {
        let mut by_registry: BTreeMap<[u8; 32], Vec<&'a SignedRegistryList>> = BTreeMap::new();
        for (index, list) in lists.iter().enumerate() {
            if let Err(error) = list.verify() {
                bail!("registry list {index} does not verify: {error:#}");
            }
            let snapshots = by_registry.entry(list.list.registry_key).or_default();
            match snapshots
                .iter_mut()
                .find(|held| held.list.seq == list.list.seq)
            {
                Some(held) if same_state(held, list) => {
                    if list.list.published_at > held.list.published_at {
                        *held = list;
                    }
                }
                Some(_) => bail!(
                    "registry {} signed two different lists at seq {}",
                    crate::hex::hex_encode(&list.list.registry_key),
                    list.list.seq
                ),
                None => snapshots.push(list),
            }
        }
        for snapshots in by_registry.values_mut() {
            snapshots.sort_by_key(|list| list.list.seq);
        }
        Ok(Self { by_registry })
    }

    /// Signal 1: the registries whose newest held snapshot includes
    /// `world_id` live and listed at `now`, ordered by registry key.
    /// A registry whose newest snapshot delists or omits the world does
    /// not include it, whatever an older snapshot said.
    #[must_use]
    pub fn curators(&self, world_id: &[u8; 32], now: u64) -> Vec<CuratorInclusion> {
        self.by_registry
            .iter()
            .filter_map(|(key, snapshots)| {
                let newest = snapshots.last()?;
                let entry = newest.list.entry(world_id)?;
                let announcement = &entry.announcement.announcement;
                if now >= announcement.expires_at || announcement.visibility != Visibility::Listed {
                    return None;
                }
                Some(CuratorInclusion {
                    registry_key: *key,
                    policy: newest.list.policy.clone(),
                    list_seq: newest.list.seq,
                    published_at: newest.list.published_at,
                    included_at: entry.included_at,
                    registry_seq: entry.registry_seq,
                    announcement_seq: announcement.seq,
                })
            })
            .collect()
    }

    /// Signal 2: each registry's states for `world_id` across its held
    /// snapshots, oldest first, ordered by registry key. Registries that
    /// never mention the world are left out.
    #[must_use]
    pub fn history(&self, world_id: &[u8; 32]) -> Vec<RegistryHistory> {
        self.by_registry
            .iter()
            .filter_map(|(key, snapshots)| {
                let mut events: Vec<HistoryEvent> = Vec::new();
                for snapshot in snapshots {
                    let state = if let Some(entry) = snapshot.list.entry(world_id) {
                        HistoryState::Listed {
                            included_at: entry.included_at,
                            registry_seq: entry.registry_seq,
                            announcement_seq: entry.announcement.announcement.seq,
                        }
                    } else if let Some(tombstone) = snapshot.list.tombstone(world_id) {
                        HistoryState::Delisted {
                            removed_at: tombstone.removed_at,
                            reason: tombstone.reason.clone(),
                            registry_seq: tombstone.registry_seq,
                        }
                    } else if events.is_empty() {
                        continue;
                    } else {
                        HistoryState::Absent
                    };
                    if events.last().is_some_and(|last| last.state == state) {
                        continue;
                    }
                    events.push(HistoryEvent {
                        list_seq: snapshot.list.seq,
                        published_at: snapshot.list.published_at,
                        state,
                    });
                }
                (!events.is_empty()).then_some(RegistryHistory {
                    registry_key: *key,
                    events,
                })
            })
            .collect()
    }

    /// Signal 3: every distinct announcement of `world_id` the held
    /// lists carry, by ascending `seq`.
    #[must_use]
    pub fn continuity(&self, world_id: &[u8; 32]) -> Continuity {
        let mut by_seq: BTreeMap<u64, ContinuityLink> = BTreeMap::new();
        let mut first_signed: BTreeMap<u64, &crate::announcement::SignedAnnouncement> =
            BTreeMap::new();
        let mut conflicting: Vec<u64> = Vec::new();
        for snapshots in self.by_registry.values() {
            for snapshot in snapshots {
                let Some(entry) = snapshot.list.entry(world_id) else {
                    continue;
                };
                let signed = &entry.announcement;
                let seq = signed.announcement.seq;
                match first_signed.get(&seq) {
                    Some(held) if **held == *signed => {}
                    Some(_) => {
                        if !conflicting.contains(&seq) {
                            conflicting.push(seq);
                        }
                    }
                    None => {
                        first_signed.insert(seq, signed);
                        by_seq.insert(
                            seq,
                            ContinuityLink {
                                seq,
                                issued_at: signed.announcement.issued_at,
                                expires_at: signed.announcement.expires_at,
                            },
                        );
                    }
                }
            }
        }
        let links: Vec<ContinuityLink> = by_seq.into_values().collect();
        let regressions = links
            .windows(2)
            .filter(|pair| pair[1].issued_at < pair[0].issued_at)
            .map(|pair| pair[1].seq)
            .collect();
        conflicting.sort_unstable();
        Continuity {
            links,
            regressions,
            conflicting_seqs: conflicting,
        }
    }

    /// All three signals for `world_id` at `now`.
    #[must_use]
    pub fn signals(&self, world_id: &[u8; 32], now: u64) -> WorldSignals {
        let curators = self.curators(world_id, now);
        let history = self.history(world_id);
        let contested = !curators.is_empty()
            && history
                .iter()
                .any(|registry| matches!(registry.current(), Some(HistoryState::Delisted { .. })));
        WorldSignals {
            world_id: *world_id,
            curators,
            history,
            continuity: self.continuity(world_id),
            contested,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use ed25519_dalek::{Signer as _, SigningKey};

    use super::*;
    use crate::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject};
    use crate::registry::Registry;

    const NOW: u64 = 1_763_500_000;
    const WORLD: u8 = 7;

    fn announce(seq: u64, issued_at: u64, description: &str, tags: &[&str]) -> SignedAnnouncement {
        let key = SigningKey::from_bytes(&[WORLD; 32]);
        SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id: key.verifying_key().to_bytes(),
                name: "Harbor".to_owned(),
                description: description.to_owned(),
                subject: Subject::Endpoint {
                    node_id: [8; 32],
                    relay: None,
                },
                occupancy: Occupancy::HasRoom,
                tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
                visibility: Visibility::Listed,
                issued_at,
                expires_at: NOW + 3_600,
                seq,
                facts_hash: None,
            },
        )
        .unwrap()
    }

    fn plain(seq: u64, issued_at: u64) -> SignedAnnouncement {
        announce(seq, issued_at, "a quiet harbor", &["sailing"])
    }

    fn world_id() -> [u8; 32] {
        SigningKey::from_bytes(&[WORLD; 32])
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

    /// Re-signs an edited list with registry `byte`'s key, as a registry
    /// that tampers with its own list would.
    fn resign(mut list: SignedRegistryList, byte: u8) -> SignedRegistryList {
        let signing = SigningKey::from_bytes(&[byte; 32]);
        list.signature = signing.sign(&list.list.encode_body().unwrap()).to_bytes();
        list
    }

    #[test]
    fn curators_known_answer_reads_each_registrys_newest_snapshot() {
        let mut a = registry(1);
        a.include(plain(3, NOW - 100), NOW - 90).unwrap();
        let a_old = a.publish(NOW - 80).unwrap();
        a.delist(world_id(), "off-topic", NOW - 70).unwrap();
        let a_new = a.publish(NOW - 60).unwrap();
        let mut b = registry(2);
        b.include(plain(4, NOW - 50), NOW - 40).unwrap();
        let b_list = b.publish(NOW - 30).unwrap();

        let lists = vec![a_old, a_new, b_list];
        let signals = SignalLists::verified(&lists).unwrap();
        assert_eq!(
            signals.curators(&world_id(), NOW),
            vec![CuratorInclusion {
                registry_key: key(2),
                policy: "worlds we like".to_owned(),
                list_seq: 1,
                published_at: NOW - 30,
                included_at: NOW - 40,
                registry_seq: 1,
                announcement_seq: 4,
            }],
            "registry 1's newest snapshot delists the world, so only registry 2 includes it"
        );
        // An announcement past its expiry is void at that moment.
        assert_eq!(signals.curators(&world_id(), NOW + 3_600), Vec::new());
    }

    #[test]
    fn history_known_answer_shows_a_delist_and_relist() {
        let mut a = registry(1);
        a.include(plain(1, NOW - 500), NOW - 490).unwrap(); // registry seq 1
        let s1 = a.publish(NOW - 480).unwrap();
        let s1_again = a.publish(NOW - 470).unwrap(); // same seq, re-published
        a.delist(world_id(), "spam reports", NOW - 400).unwrap(); // seq 2
        let s2 = a.publish(NOW - 390).unwrap();
        a.include(plain(2, NOW - 300), NOW - 290).unwrap(); // seq 3
        let s3 = a.publish(NOW - 280).unwrap();

        // A state change at the same registry seq is a contradiction.
        let mut forked = s1.clone();
        forked.list.policy = "a different policy".to_owned();
        let forked = resign(forked, 1);
        let err = SignalLists::verified(&[s1.clone(), forked]).unwrap_err();
        assert!(err.to_string().contains("two different lists at seq 1"));

        // Republished copies of one state count once, as the latest.
        let lists = vec![s3, s1.clone(), s1_again, s1, s2];
        let signals = SignalLists::verified(&lists).unwrap();
        let history = signals.history(&world_id());
        assert_eq!(
            history,
            vec![RegistryHistory {
                registry_key: key(1),
                events: vec![
                    HistoryEvent {
                        list_seq: 1,
                        published_at: NOW - 470,
                        state: HistoryState::Listed {
                            included_at: NOW - 490,
                            registry_seq: 1,
                            announcement_seq: 1,
                        },
                    },
                    HistoryEvent {
                        list_seq: 2,
                        published_at: NOW - 390,
                        state: HistoryState::Delisted {
                            removed_at: NOW - 400,
                            reason: "spam reports".to_owned(),
                            registry_seq: 2,
                        },
                    },
                    HistoryEvent {
                        list_seq: 3,
                        published_at: NOW - 280,
                        state: HistoryState::Listed {
                            included_at: NOW - 290,
                            registry_seq: 3,
                            announcement_seq: 2,
                        },
                    },
                ],
            }]
        );
        assert!(history[0].relisted());
    }

    #[test]
    fn continuity_known_answer_dedupes_seqs_and_flags_clock_regressions() {
        let mut a = registry(1);
        a.include(plain(2, NOW - 300), NOW - 290).unwrap();
        let a1 = a.publish(NOW - 280).unwrap();
        a.include(plain(5, NOW - 400), NOW - 270).unwrap();
        let a2 = a.publish(NOW - 260).unwrap();
        let mut b = registry(2);
        b.include(plain(2, NOW - 300), NOW - 250).unwrap();
        b.include(plain(9, NOW - 100), NOW - 240).unwrap();
        let b1 = b.publish(NOW - 230).unwrap();

        let lists = vec![a1, a2, b1];
        let continuity = SignalLists::verified(&lists)
            .unwrap()
            .continuity(&world_id());
        assert_eq!(
            continuity.links,
            vec![
                ContinuityLink {
                    seq: 2,
                    issued_at: NOW - 300,
                    expires_at: NOW + 3_600,
                },
                ContinuityLink {
                    seq: 5,
                    issued_at: NOW - 400,
                    expires_at: NOW + 3_600,
                },
                ContinuityLink {
                    seq: 9,
                    issued_at: NOW - 100,
                    expires_at: NOW + 3_600,
                },
            ]
        );
        assert_eq!(continuity.regressions, vec![5]);
        assert_eq!(continuity.conflicting_seqs, Vec::<u64>::new());
        assert_eq!(continuity.span_seconds(), 300);
        assert_eq!(continuity.latest().map(|link| link.seq), Some(9));
    }

    #[test]
    fn forged_popularity_in_an_announcement_changes_no_signal() {
        // §5: join and view counts are excluded. The signal API has no
        // parameter for them, and the only place an operator could
        // write one is announcement text. Two registries hold the same
        // world at the same seq and time, one copy plain and one
        // claiming huge popularity; every signal comes out the same.
        let honest = plain(3, NOW - 100);
        let boasting = announce(
            3,
            NOW - 100,
            "the most joined world: 1,000,000 joins, 9,999,999 views",
            &["sailing", "joins:1000000", "views:9999999", "trending"],
        );
        let build = |announcement: SignedAnnouncement| {
            let mut a = registry(1);
            a.include(announcement, NOW - 90).unwrap();
            vec![a.publish(NOW - 80).unwrap()]
        };
        let honest_lists = build(honest);
        let boasting_lists = build(boasting);
        let from_honest = SignalLists::verified(&honest_lists)
            .unwrap()
            .signals(&world_id(), NOW);
        let from_boasting = SignalLists::verified(&boasting_lists)
            .unwrap()
            .signals(&world_id(), NOW);
        assert_eq!(from_honest, from_boasting);
        assert_eq!(from_honest.curators.len(), 1);
    }

    #[test]
    fn curator_gaming_a_list_not_signed_by_its_named_registry_is_refused() {
        // Claiming registry 1's endorsement without its key: an attacker
        // writes registry 1's key into a list and signs it with its own.
        let mut real = registry(1);
        real.include(plain(1, NOW - 100), NOW - 90).unwrap();
        let mut forged = real.publish(NOW - 80).unwrap();
        forged = resign(forged, 66);
        let err = SignalLists::verified(&[forged]).unwrap_err();
        assert!(err.to_string().contains("registry list 0 does not verify"));

        // A world operator running its own registry is attributed to
        // that registry's own key, never to anyone else's.
        let mut own = registry(WORLD);
        own.include(plain(1, NOW - 100), NOW - 90).unwrap();
        let lists = vec![own.publish(NOW - 80).unwrap()];
        let curators = SignalLists::verified(&lists)
            .unwrap()
            .curators(&world_id(), NOW);
        assert_eq!(curators.len(), 1);
        assert_eq!(curators[0].registry_key, key(WORLD));
    }

    #[test]
    fn tombstone_gaming_one_delisting_never_hides_the_world_elsewhere() {
        // A rival registry delists to suppress; the world stays included
        // by the registry that keeps it, and the dispute is visible.
        let mut keeper = registry(1);
        keeper.include(plain(1, NOW - 100), NOW - 90).unwrap();
        let mut rival = registry(2);
        rival.delist(world_id(), "we dislike it", NOW - 85).unwrap();
        let lists = vec![
            keeper.publish(NOW - 80).unwrap(),
            rival.publish(NOW - 80).unwrap(),
        ];
        let signals = SignalLists::verified(&lists)
            .unwrap()
            .signals(&world_id(), NOW);
        assert_eq!(signals.curators.len(), 1);
        assert_eq!(signals.curators[0].registry_key, key(1));
        assert!(signals.contested);
        assert_eq!(signals.history.len(), 2);

        // A tombstone slipped into someone else's list without
        // re-signing it does not verify.
        let mut tampered = keeper.publish(NOW - 70).unwrap();
        tampered.list.entries.clear();
        tampered.list.tombstones.push(crate::registry::Tombstone {
            world_id: world_id(),
            removed_at: NOW - 70,
            reason: "forged".to_owned(),
            registry_seq: tampered.list.seq,
        });
        assert!(SignalLists::verified(&[tampered]).is_err());
    }

    #[test]
    fn continuity_gaming_needs_the_world_key() {
        // A registry that bumps a world's seq to fake liveness, even
        // re-signing its own list, breaks the world-key signature.
        let mut a = registry(1);
        a.include(plain(1, NOW - 100), NOW - 90).unwrap();
        let mut edited = a.publish(NOW - 80).unwrap();
        edited.list.entries[0].announcement.announcement.seq = 50;
        edited.list.entries[0].announcement.announcement.issued_at = NOW - 1;
        let edited = resign(edited, 1);
        assert!(SignalLists::verified(&[edited]).is_err());

        // Re-publishing the same announcement over and over (a refresh
        // loop) adds no link to the chain.
        let mut b = registry(2);
        b.include(plain(1, NOW - 100), NOW - 90).unwrap();
        let mut lists = Vec::new();
        for step in 0..5 {
            b.include(plain(1, NOW - 100), NOW - 80 + step).unwrap();
            lists.push(b.publish(NOW - 80 + step).unwrap());
        }
        let continuity = SignalLists::verified(&lists)
            .unwrap()
            .continuity(&world_id());
        assert_eq!(continuity.links.len(), 1);
        assert_eq!(continuity.span_seconds(), 0);
    }

    #[test]
    fn a_world_key_that_signs_two_announcements_at_one_seq_is_flagged() {
        let mut a = registry(1);
        a.include(announce(4, NOW - 100, "first", &[]), NOW - 90)
            .unwrap();
        let mut b = registry(2);
        b.include(announce(4, NOW - 100, "second", &[]), NOW - 90)
            .unwrap();
        let lists = vec![a.publish(NOW - 80).unwrap(), b.publish(NOW - 80).unwrap()];
        let continuity = SignalLists::verified(&lists)
            .unwrap()
            .continuity(&world_id());
        assert_eq!(continuity.links.len(), 1);
        assert_eq!(continuity.conflicting_seqs, vec![4]);
    }
}
