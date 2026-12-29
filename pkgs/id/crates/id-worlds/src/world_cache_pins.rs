//! Tier 2 of the compiled-world cache: pins (IDEA-0413, design `doc/2026-11-05_design_id5965.md`
//! §4, refs #23061).
//!
//! Tier 1 of [`crate::world_cache::WorldCache`] evicts the least recently used entry once the
//! cache passes its LRU budget. A pin takes an entry out of that pressure: a pinned entry is not
//! an LRU candidate, and its bytes do not count against the LRU budget. Pins are bounded
//! instead by each pinner's own `pin_bytes` quota. This ledger is the pure bookkeeping, and
//! [`PinLedger::lru_exempt`] is the set the cache skips:
//!
//! - **A pin is quota-checked.** [`PinLedger::pin`] refuses a pinner with no quota, and a pin
//!   that would take the pinner past its quota. Pinning a key already held by another pinner is
//!   refused, so one pin always has one owner to bill.
//! - **Semi-permanent, not permanent.** A pin runs to its term. After the term it stays exempt
//!   through the grace period (30 days by default), and a renewal in that time keeps it.
//!   [`PinLedger::sweep`] demotes a pin past its grace, and a demoted entry falls back to tier 1
//!   rather than being deleted.
//! - **Quota cuts demote the coldest.** [`PinLedger::set_quota`] lowered below a pinner's usage
//!   demotes that pinner's pins, least recently hit first, until it fits.
//! - **Invalidation beats every tier.** [`PinLedger::invalidate`] drops pins whatever their term,
//!   for the entries the cache hard-evicts, and [`PinLedger::revoke`] is the admin's removal.
//!   Pins buy retention against capacity, never against a correctness or safety removal.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The default grace period after a pin's term, in seconds: 30 days.
pub const DEFAULT_PIN_GRACE_SECS: u64 = 30 * 24 * 60 * 60;

/// One pin on one cache entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// Who holds the pin and is billed for it.
    pub pinner: String,
    /// The entry's artifact bytes.
    pub bytes: u64,
    /// When the pin's term ends, in Unix seconds.
    pub until: u64,
    /// When the entry was last hit, in Unix seconds, for choosing what a quota cut demotes.
    pub last_hit: u64,
}

/// Why a pin was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinRefusal {
    /// The pinner's tier has no pin quota.
    NoQuota,
    /// The pin would take the pinner past its quota.
    OverQuota {
        /// Bytes the pinner would hold.
        would_hold: u64,
        /// The quota.
        quota: u64,
    },
    /// Another pinner already holds this entry.
    HeldByAnother(String),
    /// The term ends before `now`.
    TermInPast,
}

impl fmt::Display for PinRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoQuota => f.write_str("pin_quota_none"),
            Self::OverQuota { would_hold, quota } => {
                write!(f, "pin_quota_exceeded: {would_hold} bytes against {quota}")
            }
            Self::HeldByAnother(pinner) => write!(f, "pin_held: pinned by {pinner}"),
            Self::TermInPast => f.write_str("pin_term_in_past"),
        }
    }
}

impl std::error::Error for PinRefusal {}

/// The tier 2 pin ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinLedger {
    pins: BTreeMap<String, Pin>,
    quotas: BTreeMap<String, u64>,
    grace_secs: u64,
}

impl Default for PinLedger {
    fn default() -> Self {
        Self::new(DEFAULT_PIN_GRACE_SECS)
    }
}

impl PinLedger {
    /// An empty ledger with a grace period of `grace_secs`.
    #[must_use]
    pub const fn new(grace_secs: u64) -> Self {
        Self {
            pins: BTreeMap::new(),
            quotas: BTreeMap::new(),
            grace_secs,
        }
    }

    /// The bytes `pinner` holds pinned.
    #[must_use]
    pub fn usage(&self, pinner: &str) -> u64 {
        self.pins
            .values()
            .filter(|pin| pin.pinner == pinner)
            .map(|pin| pin.bytes)
            .fold(0, u64::saturating_add)
    }

    /// The pin on `key`, if any.
    #[must_use]
    pub fn pin_of(&self, key: &str) -> Option<&Pin> {
        self.pins.get(key)
    }

    /// Sets `pinner`'s quota in bytes, and demotes that pinner's pins, least recently hit first,
    /// until its usage fits. Returns the keys demoted, in the order demoted.
    pub fn set_quota(&mut self, pinner: impl Into<String>, quota: u64) -> Vec<String> {
        let pinner = pinner.into();
        self.quotas.insert(pinner.clone(), quota);
        let mut held: Vec<(u64, String, u64)> = self
            .pins
            .iter()
            .filter(|(_, pin)| pin.pinner == pinner)
            .map(|(key, pin)| (pin.last_hit, key.clone(), pin.bytes))
            .collect();
        held.sort();
        let mut usage = self.usage(&pinner);
        let mut demoted = Vec::new();
        for (_, key, bytes) in held {
            if usage <= quota {
                break;
            }
            self.pins.remove(&key);
            usage = usage.saturating_sub(bytes);
            demoted.push(key);
        }
        demoted
    }

    /// Pins `key` (an entry of `bytes`) for `pinner` until `until`, or renews the pinner's pin on
    /// it. A renewal keeps the later of the two terms.
    ///
    /// # Errors
    ///
    /// A [`PinRefusal`] when the pinner has no quota, the pin would pass it, another pinner
    /// holds the entry, or the term ends before `now`.
    pub fn pin(
        &mut self,
        pinner: &str,
        key: impl Into<String>,
        bytes: u64,
        until: u64,
        now: u64,
    ) -> Result<(), PinRefusal> {
        let key = key.into();
        if until < now {
            return Err(PinRefusal::TermInPast);
        }
        let quota = match self.quotas.get(pinner) {
            Some(quota) if *quota > 0 => *quota,
            _ => return Err(PinRefusal::NoQuota),
        };
        let existing = self.pins.get(&key);
        if let Some(pin) = existing
            && pin.pinner != pinner
        {
            return Err(PinRefusal::HeldByAnother(pin.pinner.clone()));
        }
        let already = existing.map_or(0, |pin| pin.bytes);
        let would_hold = self
            .usage(pinner)
            .saturating_sub(already)
            .saturating_add(bytes);
        if would_hold > quota {
            return Err(PinRefusal::OverQuota { would_hold, quota });
        }
        let until = existing.map_or(until, |pin| pin.until.max(until));
        let last_hit = existing.map_or(now, |pin| pin.last_hit);
        self.pins.insert(
            key,
            Pin {
                pinner: pinner.to_owned(),
                bytes,
                until,
                last_hit,
            },
        );
        Ok(())
    }

    /// Records a hit on `key`, for choosing what a quota cut demotes.
    pub fn note_hit(&mut self, key: &str, now: u64) {
        if let Some(pin) = self.pins.get_mut(key) {
            pin.last_hit = pin.last_hit.max(now);
        }
    }

    /// Whether `key` is exempt from LRU eviction at `now`: pinned, within its term or its grace.
    #[must_use]
    pub fn is_exempt(&self, key: &str, now: u64) -> bool {
        self.pins
            .get(key)
            .is_some_and(|pin| now <= pin.until.saturating_add(self.grace_secs))
    }

    /// Every key exempt from LRU eviction at `now`.
    #[must_use]
    pub fn lru_exempt(&self, now: u64) -> BTreeSet<String> {
        self.pins
            .keys()
            .filter(|key| self.is_exempt(key, now))
            .cloned()
            .collect()
    }

    /// Demotes every pin past its term and grace at `now`. Returns the keys demoted.
    pub fn sweep(&mut self, now: u64) -> Vec<String> {
        let lapsed: Vec<String> = self
            .pins
            .keys()
            .filter(|key| !self.is_exempt(key, now))
            .cloned()
            .collect();
        for key in &lapsed {
            self.pins.remove(key);
        }
        lapsed
    }

    /// An admin's removal of the pin on `key`. Returns whether there was one.
    pub fn revoke(&mut self, key: &str) -> bool {
        self.pins.remove(key).is_some()
    }

    /// Drops the pins on entries the cache hard-evicted, whatever their term. Returns how many.
    pub fn invalidate<'a>(&mut self, keys: impl IntoIterator<Item = &'a str>) -> usize {
        keys.into_iter()
            .filter(|key| self.pins.remove(*key).is_some())
            .count()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60;

    fn ledger() -> PinLedger {
        let mut ledger = PinLedger::default();
        ledger.set_quota("patron", 100);
        ledger.set_quota("free", 0);
        ledger
    }

    #[test]
    fn a_pin_needs_a_quota_and_must_fit_it() {
        let mut ledger = ledger();
        assert_eq!(ledger.pin("free", "a", 1, 10, 0), Err(PinRefusal::NoQuota));
        assert_eq!(
            ledger.pin("stranger", "a", 1, 10, 0),
            Err(PinRefusal::NoQuota)
        );
        ledger.pin("patron", "a", 60, 10, 0).unwrap();
        assert_eq!(
            ledger.pin("patron", "b", 50, 10, 0),
            Err(PinRefusal::OverQuota {
                would_hold: 110,
                quota: 100
            })
        );
        ledger.pin("patron", "b", 40, 10, 0).unwrap();
        assert_eq!(ledger.usage("patron"), 100);
        assert_eq!(
            ledger.pin("patron", "c", 1, 0, 5),
            Err(PinRefusal::TermInPast)
        );
    }

    #[test]
    fn one_entry_has_one_pinner_and_a_renewal_keeps_the_later_term() {
        let mut ledger = ledger();
        ledger.set_quota("admin", 1_000);
        ledger.pin("patron", "a", 10, 100, 0).unwrap();
        assert_eq!(
            ledger.pin("admin", "a", 10, 100, 0),
            Err(PinRefusal::HeldByAnother("patron".to_owned()))
        );
        ledger.pin("patron", "a", 10, 50, 1).unwrap();
        assert_eq!(
            ledger.pin_of("a").unwrap().until,
            100,
            "a shorter renewal does not cut the term"
        );
        ledger.pin("patron", "a", 30, 300, 2).unwrap();
        assert_eq!(ledger.pin_of("a").unwrap().until, 300);
        assert_eq!(
            ledger.usage("patron"),
            30,
            "re-pinning counts the entry once"
        );
    }

    #[test]
    fn a_pin_stays_exempt_through_its_grace_then_is_demoted() {
        let mut ledger = PinLedger::new(30 * DAY);
        ledger.set_quota("patron", 100);
        ledger.pin("patron", "a", 10, 10 * DAY, 0).unwrap();
        assert!(ledger.is_exempt("a", 10 * DAY));
        assert!(ledger.is_exempt("a", 40 * DAY), "inside the grace period");
        assert_eq!(ledger.sweep(40 * DAY), Vec::<String>::new());
        assert!(!ledger.is_exempt("a", 40 * DAY + 1));
        assert_eq!(ledger.lru_exempt(40 * DAY + 1), BTreeSet::new());
        assert_eq!(ledger.sweep(40 * DAY + 1), vec!["a".to_owned()]);
        assert_eq!(ledger.pin_of("a"), None);
    }

    #[test]
    fn a_quota_cut_demotes_the_coldest_pins_first() {
        let mut ledger = ledger();
        for (key, hit) in [("warm", 30), ("cold", 10), ("hot", 50)] {
            ledger.pin("patron", key, 30, 1_000, 0).unwrap();
            ledger.note_hit(key, hit);
        }
        assert_eq!(ledger.usage("patron"), 90);
        assert_eq!(
            ledger.set_quota("patron", 40),
            vec!["cold".to_owned(), "warm".to_owned()]
        );
        assert_eq!(ledger.usage("patron"), 30);
        assert!(ledger.pin_of("hot").is_some());
    }

    #[test]
    fn invalidation_and_revocation_beat_any_term() {
        let mut ledger = ledger();
        ledger.pin("patron", "a", 10, u64::MAX, 0).unwrap();
        ledger.pin("patron", "b", 10, u64::MAX, 0).unwrap();
        assert!(
            ledger.is_exempt("a", u64::MAX),
            "no overflow at the far end of time"
        );
        assert_eq!(ledger.invalidate(["a", "missing"]), 1);
        assert!(ledger.revoke("b"));
        assert!(!ledger.revoke("b"));
        assert_eq!(ledger.lru_exempt(0), BTreeSet::new());
    }
}
