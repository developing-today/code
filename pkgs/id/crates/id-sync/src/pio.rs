//! WGPS Confidential Sync: Private Interest Overlap and range-based
//! set reconciliation (#21531, IDEA-0573, first slice).
//!
//! Two peers who might share a world should be able to learn *whether*
//! their interests overlap before either reveals what it holds. Willow's
//! Confidential Sync answers that with Private Interest Overlap (PIO):
//! each side derives a **bind hash** from an interest and the read
//! capability that authorises it, and announces only the hash. The hash
//! is a commitment with three properties this module is careful to
//! keep:
//!
//! - **Same interest, same capability ⇒ same hash.** Two holders of the
//!   same read capability over the same interest derive identical bind
//!   hashes, so overlap is an equality check ([`overlap`]).
//! - **No capability ⇒ no hash.** The capability's hash is mixed into
//!   every bind hash, so an interest's name alone — public knowledge —
//!   is never enough to compute or probe its announcement. An
//!   eavesdropper who learns an announcement cannot test guesses about
//!   which interest produced it without holding the capability.
//! - **The announcement is only the hash.** [`PioAnnouncement`] carries
//!   the bind hash and a sync epoch, nothing else: no namespace, no
//!   topic, no capability material crosses the wire.
//!
//! Once overlap is found, the peers still need the entries one of them
//! is missing. The second half of this module is the 3D range-based
//! set-reconciliation (RBSR) core the sync runs over the overlapping
//! interest: entries are keyed by their content hash, the hash space is
//! split by bit prefix, and each range carries a [`Fingerprint`] (entry
//! count plus the XOR of its entry hashes). Equal fingerprints end a
//! branch; unequal ones split, until a range is small enough to list.
//! [`reconcile`] runs that exchange to completion and reports the exact
//! symmetric difference plus the number of fingerprint rounds the
//! exchange took, so callers can see the protocol's cost before any
//! transport carries it.
//!
//! Not in this slice: the `/id-sync/1` wire framing for announcements,
//! binding a bind hash to an area of the 3D namespace (interests here
//! are `(namespace, topic)` pairs), the CapTP promise-pipelining stream
//! (`/id-captp/1`), and SturdyRef redemption — all remain on #21531.

use std::collections::BTreeSet;

/// Domain separator for bind-hash derivation, versioned with the PIO
/// scheme so a future scheme cannot collide with these announcements.
const BIND_DOMAIN: &[u8] = b"id/pio/bind/v1\0";

/// Domain separator for the read-capability hash mixed into bind
/// hashes. The capability itself never leaves the holder; only this
/// hash of it does, and only inside a bind hash.
const CAP_DOMAIN: &[u8] = b"id/pio/read-cap/v1\0";

/// A sync interest: the unit two peers might overlap on. Deliberately
/// just a namespace and a topic within it — the area binding of full
/// WGPS is a later slice (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Interest {
    /// The namespace the topic lives in (a world, a graph, a feed).
    pub namespace: String,
    /// The topic within the namespace.
    pub topic: String,
}

/// A bind hash: the only thing an announcement reveals. Equality is
/// the whole protocol — two equal bind hashes are an overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BindHash(pub [u8; 32]);

/// Hash a read capability down to the fixed-size value bind hashes
/// mix in. Holders of the same capability bytes derive the same value;
/// the bytes themselves are never announced.
#[must_use]
pub fn read_cap_hash(capability: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(CAP_DOMAIN);
    hasher.update(&(capability.len() as u64).to_le_bytes());
    hasher.update(capability);
    *hasher.finalize().as_bytes()
}

/// Derive the bind hash for one interest under one read capability
/// (already hashed with [`read_cap_hash`]). Length-prefixed fields, so
/// no two distinct `(namespace, topic, cap)` triples can collide by
/// concatenation.
#[must_use]
pub fn bind_hash(interest: &Interest, cap_hash: &[u8; 32]) -> BindHash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(BIND_DOMAIN);
    for field in [interest.namespace.as_bytes(), interest.topic.as_bytes()] {
        hasher.update(&(field.len() as u64).to_le_bytes());
        hasher.update(field);
    }
    hasher.update(cap_hash);
    BindHash(*hasher.finalize().as_bytes())
}

/// One peer's announcement for one interest: a bind hash and the sync
/// epoch it was derived in. Epochs let a peer retire announcements
/// when capabilities rotate; overlap is only ever judged within one
/// epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PioAnnouncement {
    /// The announced bind hash.
    pub bind: BindHash,
    /// The sync epoch this announcement belongs to.
    pub epoch: u64,
}

impl PioAnnouncement {
    /// Announce one interest under one read capability.
    #[must_use]
    pub fn new(interest: &Interest, cap_hash: &[u8; 32], epoch: u64) -> Self {
        Self {
            bind: bind_hash(interest, cap_hash),
            epoch,
        }
    }
}

/// The overlap between my interests and a peer's announcements: the
/// bind hashes we share, in sorted order. Learning this list is the
/// entire information PIO exchanges — the peer learns the same list
/// about me, and neither side learns anything about the interests that
/// did not overlap.
#[must_use]
pub fn overlap(
    my_interests: &[(Interest, [u8; 32])],
    their_announcements: &[PioAnnouncement],
    epoch: u64,
) -> Vec<BindHash> {
    let theirs: BTreeSet<BindHash> = their_announcements
        .iter()
        .filter(|announcement| announcement.epoch == epoch)
        .map(|announcement| announcement.bind)
        .collect();
    let mut shared: Vec<BindHash> = my_interests
        .iter()
        .map(|(interest, cap_hash)| bind_hash(interest, cap_hash))
        .filter(|bind| theirs.contains(bind))
        .collect();
    shared.sort();
    shared.dedup();
    shared
}

/// A range fingerprint: how many entries a hash range holds, and the
/// XOR of their hashes. Two ranges with equal fingerprints are treated
/// as holding the same entries (the standard RBSR assumption: a
/// 256-bit XOR collision across differing sets is not a practical
/// concern); unequal fingerprints always mean the sets differ or one
/// side must split the range to find out where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint {
    /// Entries in the range.
    pub count: u64,
    /// XOR of every entry hash in the range.
    pub xor: [u8; 32],
}

impl Fingerprint {
    /// The fingerprint of the empty range.
    pub const EMPTY: Self = Self {
        count: 0,
        xor: [0u8; 32],
    };

    /// Fingerprint the entries of `set` whose hash starts with the
    /// given bit prefix.
    fn of(set: &BTreeSet<[u8; 32]>, prefix: &Prefix) -> Self {
        let mut fingerprint = Self::EMPTY;
        for entry in set.iter().filter(|entry| prefix.matches(entry)) {
            fingerprint.count += 1;
            for (slot, byte) in fingerprint.xor.iter_mut().zip(entry.iter()) {
                *slot ^= byte;
            }
        }
        fingerprint
    }
}

/// A bit prefix of the 256-bit entry-hash space. Depth 0 is the whole
/// space; each split appends one bit, halving the range.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Prefix {
    /// The prefix bits, most-significant-bit first per byte.
    bits: Vec<bool>,
}

impl Prefix {
    fn root() -> Self {
        Self { bits: Vec::new() }
    }

    fn child(&self, bit: bool) -> Self {
        let mut bits = self.bits.clone();
        bits.push(bit);
        Self { bits }
    }

    fn matches(&self, entry: &[u8; 32]) -> bool {
        self.bits.iter().enumerate().all(|(index, bit)| {
            let byte = entry[index / 8];
            let actual = (byte >> (7 - (index % 8))) & 1 == 1;
            actual == *bit
        })
    }
}

/// The outcome of a completed reconciliation exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciliation {
    /// Entries only the local set holds (the peer is missing these).
    pub only_local: BTreeSet<[u8; 32]>,
    /// Entries only the remote set holds (I am missing these).
    pub only_remote: BTreeSet<[u8; 32]>,
    /// Fingerprint comparisons the exchange performed. One comparison
    /// is one range whose fingerprint crossed the wire, so this is the
    /// protocol's message cost for these two sets.
    pub rounds: u64,
}

/// Reconcile two entry sets by the RBSR exchange: compare the root
/// range's fingerprints, split every differing range by its next hash
/// bit, and list the entries of any differing range at or below
/// `leaf_size` entries (counted across both sides) instead of
/// splitting further. Runs both sides in-process — the transport that
/// carries the fingerprints is a later slice — but the recursion, the
/// fingerprints, and the round count are the protocol's own.
///
/// The result is exact, not probabilistic in structure: leaf ranges
/// are compared entry by entry, so the reported difference is the true
/// symmetric difference whenever fingerprints do not collide.
#[must_use]
pub fn reconcile(
    local: &BTreeSet<[u8; 32]>,
    remote: &BTreeSet<[u8; 32]>,
    leaf_size: u64,
) -> Reconciliation {
    let mut outcome = Reconciliation {
        only_local: BTreeSet::new(),
        only_remote: BTreeSet::new(),
        rounds: 0,
    };
    let mut stack = vec![Prefix::root()];
    while let Some(prefix) = stack.pop() {
        let local_fp = Fingerprint::of(local, &prefix);
        let remote_fp = Fingerprint::of(remote, &prefix);
        outcome.rounds += 1;
        if local_fp == remote_fp {
            continue;
        }
        if local_fp.count + remote_fp.count <= leaf_size || prefix.bits.len() >= 256 {
            for entry in local.iter().filter(|entry| prefix.matches(entry)) {
                if !remote.contains(entry) {
                    outcome.only_local.insert(*entry);
                }
            }
            for entry in remote.iter().filter(|entry| prefix.matches(entry)) {
                if !local.contains(entry) {
                    outcome.only_remote.insert(*entry);
                }
            }
            continue;
        }
        stack.push(prefix.child(true));
        stack.push(prefix.child(false));
    }
    outcome
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn interest(namespace: &str, topic: &str) -> Interest {
        Interest {
            namespace: namespace.to_string(),
            topic: topic.to_string(),
        }
    }

    // The oracle is the PIO contract from the issue: overlap is
    // discoverable, non-overlap and capability material stay private.
    #[test]
    fn same_interest_and_capability_overlap() {
        let cap = read_cap_hash(b"world-read-cap");
        let mine = vec![(interest("world-a", "chat"), cap)];
        let theirs = vec![PioAnnouncement::new(&interest("world-a", "chat"), &cap, 3)];
        assert_eq!(
            overlap(&mine, &theirs, 3),
            vec![bind_hash(&mine[0].0, &cap)]
        );
    }

    #[test]
    fn different_capability_means_no_overlap_and_no_probe() {
        let mine_cap = read_cap_hash(b"cap-one");
        let their_cap = read_cap_hash(b"cap-two");
        let shared_interest = interest("world-a", "chat");
        let mine = vec![(shared_interest.clone(), mine_cap)];
        let theirs = vec![PioAnnouncement::new(&shared_interest, &their_cap, 1)];
        assert!(overlap(&mine, &theirs, 1).is_empty());
        // Without the capability, the interest alone derives a third,
        // unrelated hash: knowing the topic buys a prober nothing.
        let prober = bind_hash(&shared_interest, &read_cap_hash(b"guessed-cap"));
        assert_ne!(prober, bind_hash(&shared_interest, &mine_cap));
        assert_ne!(prober, bind_hash(&shared_interest, &their_cap));
    }

    #[test]
    fn announcements_carry_no_interest_or_capability_material() {
        let cap = read_cap_hash(b"secret-cap-bytes");
        let announcement = PioAnnouncement::new(&interest("world-a", "chat"), &cap, 9);
        // The announcement is exactly a hash and an epoch; the hash is
        // not the cap hash, the raw cap, or either name field's hash
        // under any trivial reading.
        assert_ne!(announcement.bind.0, cap);
        assert_ne!(
            announcement.bind,
            bind_hash(&interest("world-a", "chat"), &[0u8; 32])
        );
        assert_eq!(announcement.epoch, 9);
    }

    #[test]
    fn stale_epoch_announcements_do_not_overlap() {
        let cap = read_cap_hash(b"cap");
        let mine = vec![(interest("w", "t"), cap)];
        let theirs = vec![PioAnnouncement::new(&interest("w", "t"), &cap, 1)];
        assert!(overlap(&mine, &theirs, 2).is_empty());
        assert_eq!(overlap(&mine, &theirs, 1).len(), 1);
    }

    #[test]
    fn field_boundaries_cannot_be_shifted() {
        let cap = read_cap_hash(b"cap");
        // ("ab", "c") and ("a", "bc") are different interests and must
        // not derive the same bind hash.
        assert_ne!(
            bind_hash(&interest("ab", "c"), &cap),
            bind_hash(&interest("a", "bc"), &cap)
        );
    }

    fn entry(byte: u8) -> [u8; 32] {
        let mut hash = [0u8; 32];
        hash[0] = byte;
        hash[31] = byte ^ 0xff;
        hash
    }

    // The oracle for reconciliation is set algebra: the reported
    // difference must be the exact symmetric difference of the inputs.
    #[test]
    fn identical_sets_reconcile_in_one_round() {
        let set: BTreeSet<[u8; 32]> = (0..50).map(entry).collect();
        let outcome = reconcile(&set, &set, 8);
        assert!(outcome.only_local.is_empty());
        assert!(outcome.only_remote.is_empty());
        assert_eq!(outcome.rounds, 1);
    }

    #[test]
    fn differences_are_exact() {
        let local: BTreeSet<[u8; 32]> = (0..100).map(entry).collect();
        let mut remote = local.clone();
        remote.remove(&entry(10));
        remote.remove(&entry(200 - 150));
        remote.insert(entry(201));
        remote.insert(entry(202));
        let outcome = reconcile(&local, &remote, 4);
        assert_eq!(outcome.only_local, BTreeSet::from([entry(10), entry(50)]));
        assert_eq!(
            outcome.only_remote,
            BTreeSet::from([entry(201), entry(202)])
        );
        assert!(outcome.rounds > 1, "differing sets must cost splits");
    }

    #[test]
    fn empty_against_full_lists_everything() {
        let remote: BTreeSet<[u8; 32]> = (0..10).map(entry).collect();
        let outcome = reconcile(&BTreeSet::new(), &remote, 4);
        assert_eq!(outcome.only_remote, remote);
        assert!(outcome.only_local.is_empty());
    }

    #[test]
    fn larger_leaf_size_costs_fewer_rounds() {
        let local: BTreeSet<[u8; 32]> = (0..200).map(entry).collect();
        let mut remote = local.clone();
        remote.insert(entry(255));
        let fine = reconcile(&local, &remote, 2);
        let coarse = reconcile(&local, &remote, 64);
        assert_eq!(fine.only_remote, coarse.only_remote);
        assert!(coarse.rounds <= fine.rounds);
    }
}
