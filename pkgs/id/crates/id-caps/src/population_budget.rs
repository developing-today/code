//! Standing-population caps and per-role event-rate budgets for
//! agent-majority worlds (#22394, IDEA-0338; later slice of #10052).
//!
//! Oracle: `doc/2026-11-14_design_id6302_shared_agent_worlds_v3_outline.md`
//! §2.5 ("Attention protection") and §4 decision 5.
//!
//! An agent population can produce world events far faster than a human
//! reads, so a world's configuration carries two limits per role:
//!
//! - **A population cap**, extending v2's join arbitration to standing
//!   populations: at most `cap` keys may hold a standing place under the
//!   role at once. [`StandingPopulation::admit`] refuses the next key
//!   with [`PopulationRefusal::CapReached`]; a key already standing is
//!   admitted again without counting twice.
//! - **An event-rate budget on shared surfaces**, charged like quota: at
//!   most `events` surface events per `window_secs` fixed window.
//!   [`EventMeter::charge`] refuses the event that would exceed it with
//!   the time the window resets.
//!
//! Both are plain world configuration ([`PopulationPolicy`]) that only the
//! owner changes, through the profile. A role with no entry is unlimited:
//! the hosted backstop imposes no limits of its own (§1). Exhaustion
//! renders to visitors as an [`ExhaustionNotice`] — which role, how much
//! was used of what limit, and when it resets — so a visitor sees why the
//! world went quiet instead of a silent gap.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::role_config::RoleRegistry;
use crate::world_caps::MAX_NAME_BYTES;

/// Longest event-rate window a world may configure: one week.
pub const MAX_WINDOW_SECS: u64 = 7 * 24 * 60 * 60;

/// An event-rate budget for one role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventBudget {
    /// Surface events the role may produce per window.
    pub events: u32,
    /// Window length, seconds.
    pub window_secs: u64,
}

/// A world's population and rate configuration, keyed by role name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PopulationPolicy {
    /// Most keys that may stand under each role at once. A cap of zero
    /// closes the role to standing members.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub population_caps: BTreeMap<String, u32>,
    /// Surface-event budget per role.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub event_budgets: BTreeMap<String, EventBudget>,
}

/// Why a population policy is malformed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyError {
    /// A role name is empty or too long.
    BadRoleName,
    /// A limited role is not in the world's registry.
    UnknownRole(String),
    /// A budget's window is zero or longer than [`MAX_WINDOW_SECS`].
    BadWindow(String),
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadRoleName => f.write_str("role name is empty or too long"),
            Self::UnknownRole(role) => write!(f, "role `{role}` is not in the world's registry"),
            Self::BadWindow(role) => {
                write!(
                    f,
                    "role `{role}` has an event window of zero or over a week"
                )
            }
        }
    }
}

impl std::error::Error for PolicyError {}

impl PopulationPolicy {
    /// Checks that every limited role is well named and in `registry`,
    /// and that every window is between one second and a week.
    ///
    /// # Errors
    ///
    /// The first problem found, in role-name order.
    pub fn validate(&self, registry: &RoleRegistry) -> Result<(), PolicyError> {
        let roles: BTreeSet<&String> = self
            .population_caps
            .keys()
            .chain(self.event_budgets.keys())
            .collect();
        for role in roles {
            if role.is_empty() || role.len() > MAX_NAME_BYTES {
                return Err(PolicyError::BadRoleName);
            }
            if registry.record(role).is_none() {
                return Err(PolicyError::UnknownRole(role.clone()));
            }
            if let Some(budget) = self.event_budgets.get(role)
                && (budget.window_secs == 0 || budget.window_secs > MAX_WINDOW_SECS)
            {
                return Err(PolicyError::BadWindow(role.clone()));
            }
        }
        Ok(())
    }

    /// Whether no role is limited, the default.
    #[must_use]
    pub fn is_unlimited(&self) -> bool {
        self.population_caps.is_empty() && self.event_budgets.is_empty()
    }

    /// The role's population cap, if it has one.
    #[must_use]
    pub fn cap(&self, role: &str) -> Option<u32> {
        self.population_caps.get(role).copied()
    }

    /// The role's event budget, if it has one.
    #[must_use]
    pub fn budget(&self, role: &str) -> Option<EventBudget> {
        self.event_budgets.get(role).copied()
    }
}

/// Why a key could not take a standing place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "refusal", rename_all = "snake_case", deny_unknown_fields)]
pub enum PopulationRefusal {
    /// The role already holds its cap of standing members.
    CapReached {
        /// The role.
        role: String,
        /// Its cap.
        cap: u32,
    },
}

impl fmt::Display for PopulationRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapReached { role, cap } => {
                write!(f, "role `{role}` is at its population cap of {cap}")
            }
        }
    }
}

impl std::error::Error for PopulationRefusal {}

/// Who stands in the world under each role.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandingPopulation {
    members: BTreeMap<String, BTreeSet<String>>,
}

impl StandingPopulation {
    /// An empty world.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Gives `key` a standing place under `role`, unless the role is at
    /// its cap. A key already standing under the role is admitted again
    /// without counting twice, so a reconnect never trips the cap.
    ///
    /// # Errors
    ///
    /// [`PopulationRefusal::CapReached`] when the role is full.
    pub fn admit(
        &mut self,
        policy: &PopulationPolicy,
        role: &str,
        key: &str,
    ) -> Result<(), PopulationRefusal> {
        if self
            .members
            .get(role)
            .is_some_and(|members| members.contains(key))
        {
            return Ok(());
        }
        if let Some(cap) = policy.cap(role)
            && self.count(role) >= usize::try_from(cap).unwrap_or(usize::MAX)
        {
            return Err(PopulationRefusal::CapReached {
                role: role.to_owned(),
                cap,
            });
        }
        self.members
            .entry(role.to_owned())
            .or_default()
            .insert(key.to_owned());
        Ok(())
    }

    /// Releases `key`'s standing place under `role`. Returns whether it
    /// held one.
    pub fn release(&mut self, role: &str, key: &str) -> bool {
        let Some(members) = self.members.get_mut(role) else {
            return false;
        };
        let removed = members.remove(key);
        if members.is_empty() {
            self.members.remove(role);
        }
        removed
    }

    /// How many keys stand under `role`.
    #[must_use]
    pub fn count(&self, role: &str) -> usize {
        self.members.get(role).map_or(0, BTreeSet::len)
    }

    /// Total standing memberships across all roles.
    #[must_use]
    pub fn total_members(&self) -> usize {
        self.members.values().map(BTreeSet::len).sum()
    }

    /// Number of roles that currently have at least one standing member.
    #[must_use]
    pub fn role_count(&self) -> usize {
        self.members.len()
    }

    /// Whether `key` currently holds a standing place under `role`.
    #[must_use]
    pub fn contains(&self, role: &str, key: &str) -> bool {
        self.members
            .get(role)
            .is_some_and(|members| members.contains(key))
    }

    /// Remaining standing slots available under `role`, or `None` if the
    /// role has no population cap. Saturates at zero when at or over cap.
    #[must_use]
    pub fn remaining_capacity(&self, policy: &PopulationPolicy, role: &str) -> Option<usize> {
        let cap = policy.cap(role)?;
        let cap_usize = usize::try_from(cap).unwrap_or(usize::MAX);
        Some(cap_usize.saturating_sub(self.count(role)))
    }

    /// Roles whose standing count is now above their cap, as after the
    /// owner lowers a cap. Existing members are not evicted; the role
    /// simply admits no one until it drops below the cap.
    #[must_use]
    pub fn over_cap(&self, policy: &PopulationPolicy) -> Vec<(String, usize, u32)> {
        self.members
            .iter()
            .filter_map(|(role, members)| {
                let cap = policy.cap(role)?;
                (members.len() > usize::try_from(cap).unwrap_or(usize::MAX))
                    .then(|| (role.clone(), members.len(), cap))
            })
            .collect()
    }
}

/// What a visitor sees when a role's event budget is spent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExhaustionNotice {
    /// The role whose budget is spent.
    pub role: String,
    /// Events charged in the current window.
    pub used: u32,
    /// The window's limit.
    pub limit: u32,
    /// When the window resets, seconds since the epoch.
    pub resets_at_secs: u64,
}

/// The result of charging one surface event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "charge", rename_all = "snake_case")]
pub enum Charge {
    /// The role has no budget; nothing was counted.
    Unlimited,
    /// The event fits; `remaining` more fit in this window.
    Charged {
        /// Events left in the window.
        remaining: u32,
    },
    /// The event was refused: the window's budget is spent.
    Exhausted(ExhaustionNotice),
}

impl Charge {
    /// Whether the event was permitted (`Unlimited` or `Charged`).
    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        !self.is_exhausted()
    }

    /// Whether the event was refused due to budget exhaustion.
    #[must_use]
    pub const fn is_exhausted(&self) -> bool {
        matches!(self, Self::Exhausted(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WindowUse {
    window_start_secs: u64,
    used: u32,
}

/// Per-role surface-event counters over fixed windows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventMeter {
    windows: BTreeMap<String, WindowUse>,
}

impl EventMeter {
    /// A meter with nothing charged.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Charges one surface event by `role` at `now_secs`. Windows are
    /// aligned to multiples of the budget's length, so every host agrees
    /// on where a window starts without sharing a clock origin.
    pub fn charge(&mut self, policy: &PopulationPolicy, role: &str, now_secs: u64) -> Charge {
        let Some(budget) = policy.budget(role) else {
            return Charge::Unlimited;
        };
        let window = budget.window_secs.max(1);
        let start = now_secs - now_secs % window;
        let slot = self.windows.entry(role.to_owned()).or_insert(WindowUse {
            window_start_secs: start,
            used: 0,
        });
        if slot.window_start_secs != start {
            *slot = WindowUse {
                window_start_secs: start,
                used: 0,
            };
        }
        if slot.used >= budget.events {
            return Charge::Exhausted(ExhaustionNotice {
                role: role.to_owned(),
                used: slot.used,
                limit: budget.events,
                resets_at_secs: start.saturating_add(window),
            });
        }
        slot.used += 1;
        Charge::Charged {
            remaining: budget.events - slot.used,
        }
    }

    /// Remaining events `role` may still charge in its current aligned
    /// window at `now_secs`, or `None` when `role` has no event budget.
    #[must_use]
    pub fn remaining(&self, policy: &PopulationPolicy, role: &str, now_secs: u64) -> Option<u32> {
        let budget = policy.budget(role)?;
        let window = budget.window_secs.max(1);
        let start = now_secs - now_secs % window;
        let used = self
            .windows
            .get(role)
            .filter(|slot| slot.window_start_secs == start)
            .map_or(0, |slot| slot.used);
        Some(budget.events.saturating_sub(used))
    }

    /// Number of role window counters currently retained in memory.
    #[must_use]
    pub fn tracked_roles(&self) -> usize {
        self.windows.len()
    }

    /// Evict window counters that are no longer active at `now_secs` or whose
    /// role no longer carries an event budget in `policy`. Returns how many
    /// entries were removed so long-lived hosts can bound meter memory.
    pub fn prune_expired(&mut self, policy: &PopulationPolicy, now_secs: u64) -> usize {
        let before = self.windows.len();
        self.windows.retain(|role, slot| {
            let Some(budget) = policy.budget(role) else {
                return false;
            };
            let window = budget.window_secs.max(1);
            let start = now_secs - now_secs % window;
            slot.window_start_secs == start
        });
        before - self.windows.len()
    }

    /// The notices a visitor should see at `now_secs`: every role whose
    /// budget is spent in its current window, in role order.
    #[must_use]
    pub fn exhausted(&self, policy: &PopulationPolicy, now_secs: u64) -> Vec<ExhaustionNotice> {
        self.windows
            .iter()
            .filter_map(|(role, slot)| {
                let budget = policy.budget(role)?;
                let window = budget.window_secs.max(1);
                let start = now_secs - now_secs % window;
                (slot.window_start_secs == start && slot.used >= budget.events).then(|| {
                    ExhaustionNotice {
                        role: role.clone(),
                        used: slot.used,
                        limit: budget.events,
                        resets_at_secs: start.saturating_add(window),
                    }
                })
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::agent_majority::starter_visitor_role;

    fn registry() -> RoleRegistry {
        let mut registry = RoleRegistry::new("world");
        registry.install_starters("owner", 1_800_000_000);
        assert!(
            registry
                .upsert(starter_visitor_role(), "owner", 1_800_000_000)
                .decision
                .is_ok()
        );
        registry
    }

    fn policy(cap: Option<u32>, budget: Option<(u32, u64)>) -> PopulationPolicy {
        let mut policy = PopulationPolicy::default();
        if let Some(cap) = cap {
            policy.population_caps.insert("visitor".to_owned(), cap);
        }
        if let Some((events, window_secs)) = budget {
            policy.event_budgets.insert(
                "visitor".to_owned(),
                EventBudget {
                    events,
                    window_secs,
                },
            );
        }
        policy
    }

    #[test]
    fn validate_checks_roles_and_windows() {
        let registry = registry();
        assert_eq!(PopulationPolicy::default().validate(&registry), Ok(()));
        assert_eq!(policy(Some(2), Some((5, 60))).validate(&registry), Ok(()));
        assert_eq!(
            policy(None, Some((5, 0))).validate(&registry),
            Err(PolicyError::BadWindow("visitor".to_owned()))
        );
        assert_eq!(
            policy(None, Some((5, MAX_WINDOW_SECS + 1))).validate(&registry),
            Err(PolicyError::BadWindow("visitor".to_owned()))
        );
        let mut unknown = PopulationPolicy::default();
        unknown.population_caps.insert("ghost".to_owned(), 1);
        assert_eq!(
            unknown.validate(&registry),
            Err(PolicyError::UnknownRole("ghost".to_owned()))
        );
        let mut empty = PopulationPolicy::default();
        empty.population_caps.insert(String::new(), 1);
        assert_eq!(empty.validate(&registry), Err(PolicyError::BadRoleName));
    }

    #[test]
    fn cap_refuses_the_next_key_but_not_a_reconnect() {
        let policy = policy(Some(2), None);
        let mut population = StandingPopulation::new();
        population.admit(&policy, "visitor", "a").unwrap();
        population.admit(&policy, "visitor", "b").unwrap();
        population.admit(&policy, "visitor", "a").unwrap();
        assert_eq!(population.count("visitor"), 2);
        assert_eq!(
            population.admit(&policy, "visitor", "c"),
            Err(PopulationRefusal::CapReached {
                role: "visitor".to_owned(),
                cap: 2
            })
        );
        assert!(population.release("visitor", "a"));
        assert!(!population.release("visitor", "a"));
        population.admit(&policy, "visitor", "c").unwrap();
        assert_eq!(population.count("visitor"), 2);
    }

    #[test]
    fn zero_cap_closes_a_role_and_no_entry_is_unlimited() {
        let closed = policy(Some(0), None);
        let mut population = StandingPopulation::new();
        assert!(population.admit(&closed, "visitor", "a").is_err());
        assert_eq!(population.count("visitor"), 0);
        let open = PopulationPolicy::default();
        for key in 0..100 {
            population
                .admit(&open, "visitor", &key.to_string())
                .unwrap();
        }
        assert_eq!(population.count("visitor"), 100);
    }

    #[test]
    fn lowering_a_cap_reports_over_cap_without_eviction() {
        let mut population = StandingPopulation::new();
        let open = PopulationPolicy::default();
        for key in ["a", "b", "c"] {
            population.admit(&open, "visitor", key).unwrap();
        }
        let lowered = policy(Some(1), None);
        assert_eq!(
            population.over_cap(&lowered),
            vec![("visitor".to_owned(), 3, 1)]
        );
        assert_eq!(population.count("visitor"), 3);
        assert!(population.admit(&lowered, "visitor", "d").is_err());
    }

    #[test]
    fn budget_charges_then_refuses_until_the_window_resets() {
        let policy = policy(None, Some((2, 60)));
        let mut meter = EventMeter::new();
        assert_eq!(
            meter.charge(&policy, "visitor", 125),
            Charge::Charged { remaining: 1 }
        );
        assert_eq!(
            meter.charge(&policy, "visitor", 130),
            Charge::Charged { remaining: 0 }
        );
        let notice = ExhaustionNotice {
            role: "visitor".to_owned(),
            used: 2,
            limit: 2,
            resets_at_secs: 180,
        };
        assert_eq!(
            meter.charge(&policy, "visitor", 179),
            Charge::Exhausted(notice.clone())
        );
        assert_eq!(meter.exhausted(&policy, 150), vec![notice]);
        assert_eq!(
            meter.charge(&policy, "visitor", 180),
            Charge::Charged { remaining: 1 }
        );
        assert_eq!(meter.exhausted(&policy, 181), Vec::new());
    }

    #[test]
    fn roles_without_a_budget_are_not_counted() {
        let policy = PopulationPolicy::default();
        let mut meter = EventMeter::new();
        assert_eq!(meter.charge(&policy, "agent", 1), Charge::Unlimited);
        assert_eq!(meter, EventMeter::new());
    }

    #[test]
    fn policy_and_charges_have_stable_json() {
        let json = serde_json::to_value(policy(Some(3), Some((10, 60)))).unwrap();
        let back: PopulationPolicy = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back, policy(Some(3), Some((10, 60))));
        assert_eq!(
            json,
            serde_json::json!({
                "population_caps": {"visitor": 3},
                "event_budgets": {"visitor": {"events": 10, "window_secs": 60}}
            })
        );
        assert_eq!(
            serde_json::to_value(PopulationPolicy::default()).unwrap(),
            serde_json::json!({})
        );
        let exhausted = Charge::Exhausted(ExhaustionNotice {
            role: "visitor".to_owned(),
            used: 1,
            limit: 1,
            resets_at_secs: 60,
        });
        let json = serde_json::to_value(&exhausted).unwrap();
        assert_eq!(json["charge"], "exhausted");
        assert_eq!(serde_json::from_value::<Charge>(json).unwrap(), exhausted);
        let charge = serde_json::to_value(Charge::Charged { remaining: 4 }).unwrap();
        assert_eq!(
            charge,
            serde_json::json!({"charge": "charged", "remaining": 4})
        );
        let refusal = serde_json::to_value(PopulationRefusal::CapReached {
            role: "visitor".to_owned(),
            cap: 1,
        })
        .unwrap();
        assert_eq!(refusal["refusal"], "cap_reached");
        assert_eq!(
            PopulationRefusal::CapReached {
                role: "visitor".to_owned(),
                cap: 1
            }
            .to_string(),
            "role `visitor` is at its population cap of 1"
        );
    }

    #[test]
    fn observability_helpers_and_meter_pruning() {
        let pol = policy(Some(2), Some((3, 60)));
        let mut pop = StandingPopulation::new();
        assert_eq!(pop.total_members(), 0);
        assert_eq!(pop.role_count(), 0);
        assert_eq!(pop.remaining_capacity(&pol, "visitor"), Some(2));
        assert_eq!(pop.remaining_capacity(&pol, "agent"), None);

        pop.admit(&pol, "visitor", "k1").unwrap();
        pop.admit(&pol, "agent", "a1").unwrap();
        assert!(pop.contains("visitor", "k1"));
        assert!(!pop.contains("visitor", "k2"));
        assert_eq!(pop.total_members(), 2);
        assert_eq!(pop.role_count(), 2);
        assert_eq!(pop.remaining_capacity(&pol, "visitor"), Some(1));

        let mut meter = EventMeter::new();
        assert_eq!(meter.remaining(&pol, "visitor", 10), Some(3));
        assert_eq!(meter.remaining(&pol, "agent", 10), None);
        assert!(meter.charge(&pol, "visitor", 10).is_allowed());
        assert_eq!(meter.remaining(&pol, "visitor", 15), Some(2));
        assert_eq!(meter.tracked_roles(), 1);
        assert_eq!(meter.prune_expired(&pol, 59), 0);
        assert_eq!(meter.tracked_roles(), 1);

        // Next window starts at 60: remaining resets and stale window prunes cleanly.
        assert_eq!(meter.remaining(&pol, "visitor", 60), Some(3));
        assert_eq!(meter.prune_expired(&pol, 60), 1);
        assert_eq!(meter.tracked_roles(), 0);

        // Removing a budget from policy also prunes its counter.
        assert!(meter.charge(&pol, "visitor", 61).is_allowed());
        assert_eq!(meter.prune_expired(&PopulationPolicy::default(), 62), 1);
        assert_eq!(meter.tracked_roles(), 0);
    }

    #[test]
    fn population_budget_state_and_notices_reject_unknown_fields() {
        let refusal = PopulationRefusal::CapReached {
            role: "visitor".to_owned(),
            cap: 2,
        };
        let mut ref_val = serde_json::to_value(&refusal).unwrap();
        assert_eq!(
            serde_json::from_value::<PopulationRefusal>(ref_val.clone()).unwrap(),
            refusal
        );
        ref_val
            .as_object_mut()
            .unwrap()
            .insert("waived".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<PopulationRefusal>(ref_val).is_err());

        let pop = StandingPopulation::new();
        let mut pop_val = serde_json::to_value(&pop).unwrap();
        assert_eq!(
            serde_json::from_value::<StandingPopulation>(pop_val.clone()).unwrap(),
            pop
        );
        pop_val
            .as_object_mut()
            .unwrap()
            .insert("bypass_cap".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<StandingPopulation>(pop_val).is_err());

        let notice = ExhaustionNotice {
            role: "visitor".to_owned(),
            used: 3,
            limit: 3,
            resets_at_secs: 60,
        };
        let mut notice_val = serde_json::to_value(&notice).unwrap();
        assert_eq!(
            serde_json::from_value::<ExhaustionNotice>(notice_val.clone()).unwrap(),
            notice
        );
        notice_val
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<ExhaustionNotice>(notice_val).is_err());

        let charge = Charge::Exhausted(notice);
        let charge_val = serde_json::to_value(&charge).unwrap();
        assert_eq!(
            serde_json::from_value::<Charge>(charge_val).unwrap(),
            charge
        );

        let meter = EventMeter::new();
        let mut meter_val = serde_json::to_value(&meter).unwrap();
        assert_eq!(
            serde_json::from_value::<EventMeter>(meter_val.clone()).unwrap(),
            meter
        );
        meter_val
            .as_object_mut()
            .unwrap()
            .insert("unlimited_override".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<EventMeter>(meter_val).is_err());
    }
}
