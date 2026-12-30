//! Re-add churn for the group status surfaces (IDEA-0306, #22363).
//!
//! [`super::warnings`] fires a warning once per crossing, for the server log. A status view asks a
//! different question: how does this group stand right now? [`GroupStatus`] answers it with no
//! memory between calls. It gives the member count, the size tier and the re-adds inside the last
//! [`CHURN_WINDOW_SECS`], and says whether that count is at the churn threshold.
//!
//! The re-adds come from the group's own events through [`readd_times`]. Each event carries its
//! author's asserted Unix-seconds timestamp (`at`), so a one-shot command can place a re-add in the
//! window without having watched the log. The serve watcher counts re-adds as it sees them,
//! because it must not rebuild churn from before it started. A status view has no such limit: it
//! reports what the log says.
//!
//! A re-add is an applied device authorization for a device that the group had authorized before
//! and that no account authorizes any longer. A revocation is account-scoped, as in the fold: it
//! ends only the revoking account's authorization, so a device another account still authorizes
//! was never out, and adding it again is not a re-add. Refused events change nothing. An event
//! with no timestamp (written before timestamps existed) cannot be placed in the window, so it
//! is not counted.

use std::collections::{BTreeMap, BTreeSet};

use p2panda_core::Hash;

use super::warnings::{CHURN_THRESHOLD, CHURN_WINDOW_SECS, Warning, size_tier};
use super::{Body, DeviceOp, Event, Key, Outcome, Projection};

/// When each device re-add in `group` happened, in Unix seconds, in the log's order.
///
/// `events` is the whole group log and `projection` its fold, which says which events applied.
pub fn readd_times(projection: &Projection, events: &[Event], group: &Hash) -> Vec<u64> {
    let mut seen: BTreeSet<Key> = BTreeSet::new();
    let mut authorized: BTreeMap<Key, BTreeSet<Key>> = BTreeMap::new();
    let mut times = Vec::new();
    for event in events {
        if event.group.as_ref() != Some(group) {
            continue;
        }
        let Body::Device(op) = &event.body else {
            continue;
        };
        if projection.outcome(&event.id) != Some(&Outcome::Applied) {
            continue;
        }
        match op {
            DeviceOp::Add { device, .. } => {
                let was_seen = !seen.insert(*device);
                let accounts = authorized.entry(*device).or_default();
                if was_seen
                    && accounts.is_empty()
                    && let Some(at) = event.at
                {
                    times.push(at);
                }
                accounts.insert(event.author);
            }
            DeviceOp::Revoke { device } => {
                if let Some(accounts) = authorized.get_mut(device) {
                    accounts.remove(&event.author);
                }
            }
        }
    }
    times
}

/// How a group stands at one moment, for a status line or page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupStatus {
    /// The member count.
    pub members: usize,
    /// The size tier: 0 below 96, then 96, 128 or 1000.
    pub tier: usize,
    /// The device re-adds in the last [`CHURN_WINDOW_SECS`], ending at the status time.
    pub readds: usize,
}

impl GroupStatus {
    /// The status of a group with `members` members and re-adds at `readds`, as of `now`.
    ///
    /// A re-add later than `now` is not counted, so a clock that runs behind an author's does not
    /// report churn that has not happened yet.
    pub fn at(members: usize, readds: &[u64], now: u64) -> Self {
        let readds = readds
            .iter()
            .filter(|at| **at <= now && now - **at < CHURN_WINDOW_SECS)
            .count();
        Self {
            members,
            tier: size_tier(members),
            readds,
        }
    }

    /// Whether the re-adds in the window are at the churn threshold.
    pub const fn churn(&self) -> bool {
        self.readds >= CHURN_THRESHOLD
    }

    /// The warnings that hold now: the highest size tier reached, then churn. A status view shows
    /// the state, so these repeat on every call, unlike the server log's crossings.
    pub fn warnings(&self) -> Vec<Warning> {
        let mut warnings = Vec::new();
        if self.tier > 0 {
            warnings.push(Warning::Size {
                threshold: self.tier,
                members: self.members,
            });
        }
        if self.churn() {
            warnings.push(Warning::Churn {
                readds: self.readds,
            });
        }
        warnings
    }

    /// The warnings as one status-line text, or `None` when nothing holds.
    pub fn message(&self) -> Option<String> {
        let texts: Vec<String> = self.warnings().iter().map(Warning::message).collect();
        (!texts.is_empty()).then(|| texts.join("; "))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::super::log::GroupLog;
    use super::super::{Create, Policy, Role, Template};
    use super::*;

    const OWNER: Key = [1; 32];
    const OTHER: Key = [2; 32];
    const DEVICE: Key = [200; 32];

    fn group_with_two_members(log: &mut GroupLog) -> Hash {
        let created = log
            .record(
                OWNER,
                None,
                Body::Create(Create {
                    template: Template::Custom,
                    policy: Policy::default(),
                    members: vec![(OTHER, Role::Read)],
                    admins_on_create: false,
                }),
            )
            .unwrap();
        assert_eq!(created.outcome, Outcome::Applied);
        created.event
    }

    fn times(log: &GroupLog, group: &Hash) -> Vec<u64> {
        readd_times(&log.projection().unwrap(), log.events(), group)
    }

    #[test]
    fn a_first_add_is_not_a_readd_and_each_cycle_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = GroupLog::open(&dir.path().join("groups.jsonl")).unwrap();
        let group = group_with_two_members(&mut log);
        log.device_add(OWNER, group, DEVICE, Role::Read).unwrap();
        assert_eq!(
            times(&log, &group),
            Vec::<u64>::new(),
            "first authorization"
        );
        for cycle in 1..=3 {
            log.device_revoke(OWNER, group, DEVICE).unwrap();
            log.device_add(OWNER, group, DEVICE, Role::Read).unwrap();
            assert_eq!(times(&log, &group).len(), cycle);
        }
        let last = log.events().last().unwrap();
        assert_eq!(times(&log, &group).last().copied(), last.at);
    }

    #[test]
    fn a_device_another_account_still_authorizes_was_never_out() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = GroupLog::open(&dir.path().join("groups.jsonl")).unwrap();
        let group = group_with_two_members(&mut log);
        log.device_add(OWNER, group, DEVICE, Role::Read).unwrap();
        log.device_add(OTHER, group, DEVICE, Role::Read).unwrap();
        log.device_revoke(OWNER, group, DEVICE).unwrap();
        log.device_add(OWNER, group, DEVICE, Role::Read).unwrap();
        assert_eq!(times(&log, &group), Vec::<u64>::new());
    }

    #[test]
    fn readds_in_another_group_do_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = GroupLog::open(&dir.path().join("groups.jsonl")).unwrap();
        let group = group_with_two_members(&mut log);
        let other = group_with_two_members(&mut log);
        log.device_add(OWNER, other, DEVICE, Role::Read).unwrap();
        log.device_revoke(OWNER, other, DEVICE).unwrap();
        log.device_add(OWNER, other, DEVICE, Role::Read).unwrap();
        assert_eq!(times(&log, &group), Vec::<u64>::new());
        assert_eq!(times(&log, &other).len(), 1);
    }

    #[test]
    fn status_counts_only_the_window_and_flags_churn_at_the_threshold() {
        let now = 10 * CHURN_WINDOW_SECS;
        let old = now - CHURN_WINDOW_SECS;
        let future = now + 1;
        let status = GroupStatus::at(3, &[old, now - 3, now - 2, now - 1, future], now);
        assert_eq!(status.readds, 3);
        assert!(!status.churn());
        assert_eq!(status.message(), None);

        let status = GroupStatus::at(3, &[now - 3, now - 2, now - 1, now], now);
        assert_eq!(status.readds, CHURN_THRESHOLD);
        assert!(status.churn());
        assert_eq!(status.warnings(), vec![Warning::Churn { readds: 4 }]);
    }

    #[test]
    fn status_repeats_the_highest_tier_and_joins_both_warnings() {
        let now = 1_000;
        let status = GroupStatus::at(130, &[996, 997, 998, 999], now);
        assert_eq!(status.tier, 128);
        assert_eq!(
            status.warnings(),
            vec![
                Warning::Size {
                    threshold: 128,
                    members: 130
                },
                Warning::Churn { readds: 4 }
            ]
        );
        let message = status.message().unwrap();
        assert!(message.contains("reached 128 members"), "{message}");
        assert!(message.contains("4 device re-adds"), "{message}");
        assert_eq!(
            GroupStatus::at(130, &[], now),
            GroupStatus::at(130, &[], now)
        );
    }
}
