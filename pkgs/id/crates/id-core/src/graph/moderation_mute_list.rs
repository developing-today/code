//! Shared mute lists for Level 4 moderation apps (#21550, IDEA-0598).
//!
//! Slice 1 of this issue landed the signed `id.label/1` record and local
//! subscriptions ([`super::moderation_label`]); slice 2 landed the
//! `id moderation` CLI over them. This module is the data plane for the
//! next named app in the acceptance criteria: a *shared mute list* that
//! one account publishes and others subscribe to, next to their label
//! subscriptions.
//!
//! A [`MuteList`] is owned by one publisher key (an opaque string here;
//! signing/transport is the label envelope's job, not this module's).
//! Each [`MuteEntry`] names one target (an `id://` URI or account URI),
//! a reason category, the time it was created (`cts`, seconds) and an
//! optional expiry (`exp`, seconds). An entry with `retract = true`
//! withdraws an earlier entry for the same target.
//!
//! Resolution mirrors the label rules, so the two compose predictably:
//!
//! - only the latest entry per target counts, by `cts`;
//! - a retraction and a mute with the same `cts` resolve to the
//!   retraction (the withdrawal wins ties);
//! - an expired entry never mutes, and neither does a retracted one;
//! - resolution is advisory for the subscribing user only: nothing here
//!   deletes, refuses or hides bytes for anyone else, and the landed
//!   accept-all ingest, writer-set trust filters and #2091 federated
//!   deletes are untouched.
//!
//! [`MuteList::merge`] combines two snapshots of the *same* publisher's
//! list (for example a cached copy and a freshly fetched one) into one
//! deterministic list: exact duplicate entries collapse, and the result
//! is sorted by `(target, cts, retract)` so two subscribers merging the
//! same snapshots resolve identically. Merging lists from different
//! publishers is refused — a subscription is per publisher, exactly
//! like a label subscription.

use std::collections::BTreeMap;
use std::fmt;

/// Longest target URI, in bytes (matches the label module's bound).
pub const MAX_MUTE_TARGET_BYTES: usize = 1024;
/// Longest reason category, in bytes.
pub const MAX_MUTE_REASON_BYTES: usize = 128;
/// Most entries one published list may hold.
pub const MAX_MUTE_ENTRIES: usize = 4096;

/// One mute, or one retraction of a mute, in a shared list.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MuteEntry {
    /// The muted target: an `id://` object, world or account URI.
    pub target: String,
    /// Reason category (for example `spam` or `harassment`).
    pub reason: String,
    /// Creation time of this entry, in seconds.
    pub cts: u64,
    /// Optional expiry, in seconds. An entry with `exp <= now` is dead.
    pub exp: Option<u64>,
    /// Whether this entry retracts the mute of `target`.
    pub retract: bool,
}

/// Why a mute list or entry was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MuteListError {
    /// A field is empty or over its bound.
    Malformed(&'static str),
    /// A merge was attempted across two different publishers.
    OwnerMismatch,
}

impl fmt::Display for MuteListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(what) => write!(f, "malformed mute list: {what}"),
            Self::OwnerMismatch => write!(f, "cannot merge mute lists from different owners"),
        }
    }
}

impl std::error::Error for MuteListError {}

/// One publisher's shared mute list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MuteList {
    /// The publisher's key or account URI. Opaque to this module.
    pub owner: String,
    /// The published entries, in publication order.
    pub entries: Vec<MuteEntry>,
}

impl MuteList {
    /// Validate every entry and the list bound.
    ///
    /// # Errors
    ///
    /// [`MuteListError::Malformed`] for an empty owner, an entry with an
    /// empty or over-long target or reason, an entry already expired at
    /// its own creation time, or a list over [`MAX_MUTE_ENTRIES`].
    pub fn validate(&self) -> Result<(), MuteListError> {
        if self.owner.is_empty() {
            return Err(MuteListError::Malformed("empty owner"));
        }
        if self.entries.len() > MAX_MUTE_ENTRIES {
            return Err(MuteListError::Malformed("too many entries"));
        }
        for e in &self.entries {
            if e.target.is_empty() || e.target.len() > MAX_MUTE_TARGET_BYTES {
                return Err(MuteListError::Malformed("bad target length"));
            }
            if e.reason.is_empty() || e.reason.len() > MAX_MUTE_REASON_BYTES {
                return Err(MuteListError::Malformed("bad reason length"));
            }
            if let Some(exp) = e.exp {
                if exp <= e.cts {
                    return Err(MuteListError::Malformed("expiry not after creation"));
                }
            }
        }
        Ok(())
    }

    /// The entry that decides `target` at time `now`, if it is muted.
    ///
    /// Returns the deciding entry when the latest live entry for the
    /// target is a mute; `None` when there is no entry, when the latest
    /// entry is a retraction, or when the latest mute has expired.
    #[must_use]
    pub fn resolve(&self, target: &str, now: u64) -> Option<&MuteEntry> {
        let mut best: Option<&MuteEntry> = None;
        for e in &self.entries {
            if e.target != target {
                continue;
            }
            if let Some(exp) = e.exp {
                if exp <= now {
                    continue;
                }
            }
            best = match best {
                None => Some(e),
                Some(b) if e.cts > b.cts => Some(e),
                // A retraction wins a same-cts tie.
                Some(b) if e.cts == b.cts && e.retract && !b.retract => Some(e),
                Some(b) => Some(b),
            };
        }
        match best {
            Some(e) if !e.retract => Some(e),
            _ => None,
        }
    }

    /// Whether `target` is muted for a subscriber at time `now`.
    #[must_use]
    pub fn is_muted(&self, target: &str, now: u64) -> bool {
        self.resolve(target, now).is_some()
    }

    /// Merge two snapshots of this publisher's list into one
    /// deterministic list.
    ///
    /// # Errors
    ///
    /// [`MuteListError::OwnerMismatch`] when the owners differ, or
    /// [`MuteListError::Malformed`] when the merged list is invalid.
    pub fn merge(&self, other: &Self) -> Result<Self, MuteListError> {
        if self.owner != other.owner {
            return Err(MuteListError::OwnerMismatch);
        }
        let mut by_key: BTreeMap<(String, u64, bool, String), MuteEntry> = BTreeMap::new();
        for e in self.entries.iter().chain(other.entries.iter()) {
            by_key
                .entry((e.target.clone(), e.cts, e.retract, e.reason.clone()))
                .or_insert_with(|| e.clone());
        }
        let merged = Self {
            owner: self.owner.clone(),
            entries: by_key.into_values().collect(),
        };
        merged.validate()?;
        Ok(merged)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn entry(target: &str, cts: u64, retract: bool) -> MuteEntry {
        MuteEntry {
            target: target.into(),
            reason: "spam".into(),
            cts,
            exp: None,
            retract,
        }
    }

    fn list(entries: Vec<MuteEntry>) -> MuteList {
        MuteList {
            owner: "owner-key".into(),
            entries,
        }
    }

    #[test]
    fn latest_mute_decides_and_other_targets_are_unaffected() {
        let l = list(vec![entry("id://a", 10, false), entry("id://b", 10, false)]);
        assert!(l.is_muted("id://a", 20));
        assert!(l.is_muted("id://b", 20));
        assert!(!l.is_muted("id://c", 20));
        assert_eq!(l.resolve("id://a", 20).unwrap().reason, "spam");
    }

    #[test]
    fn retraction_withdraws_and_wins_a_cts_tie() {
        let l = list(vec![entry("id://a", 10, false), entry("id://a", 11, true)]);
        assert!(!l.is_muted("id://a", 20));
        let tied = list(vec![entry("id://a", 10, false), entry("id://a", 10, true)]);
        assert!(!tied.is_muted("id://a", 20));
        // A later mute re-mutes.
        let l2 = list(vec![
            entry("id://a", 10, false),
            entry("id://a", 11, true),
            entry("id://a", 12, false),
        ]);
        assert!(l2.is_muted("id://a", 20));
    }

    #[test]
    fn expired_mutes_never_mute() {
        let mut e = entry("id://a", 10, false);
        e.exp = Some(15);
        let l = list(vec![e]);
        assert!(l.is_muted("id://a", 14));
        assert!(!l.is_muted("id://a", 15));
        assert!(!l.is_muted("id://a", 99));
    }

    #[test]
    fn merge_is_deterministic_dedupes_and_refuses_other_owners() {
        let a = list(vec![entry("id://a", 10, false), entry("id://b", 9, false)]);
        let b = list(vec![entry("id://b", 9, false), entry("id://a", 12, true)]);
        let m1 = a.merge(&b).unwrap();
        let m2 = b.merge(&a).unwrap();
        assert_eq!(m1, m2);
        assert_eq!(m1.entries.len(), 3);
        assert!(!m1.is_muted("id://a", 20));
        assert!(m1.is_muted("id://b", 20));
        let other = MuteList {
            owner: "someone-else".into(),
            entries: vec![],
        };
        assert_eq!(a.merge(&other), Err(MuteListError::OwnerMismatch));
    }

    #[test]
    fn validation_refuses_bad_shapes() {
        assert!(list(vec![]).validate().is_ok());
        let mut bad = entry("", 1, false);
        assert!(list(vec![bad.clone()]).validate().is_err());
        bad.target = "id://a".into();
        bad.reason = String::new();
        assert!(list(vec![bad.clone()]).validate().is_err());
        bad.reason = "spam".into();
        bad.exp = Some(1);
        assert!(list(vec![bad]).validate().is_err());
        let no_owner = MuteList::default();
        assert!(no_owner.validate().is_err());
    }
}
