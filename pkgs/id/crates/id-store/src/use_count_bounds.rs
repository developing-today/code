//! Use-count bounds: protocol carries none; the host enforces
//! locally (IDEA-0291, #22349).
//!
//! A capability's use count cannot converge across partitions: two
//! replicas separated by a partition each observe only their own
//! uses, so any count carried as protocol state is either wrong on
//! one side or forces the replicas to block on each other. The
//! design decision (doc/2026-10-11T11-08-42Z design remaining work,
//! task 10 §5) is:
//!
//! - **Drop use-count bounds from the protocol.** A
//!   [`CapabilityGrant`] — the record replicas exchange and store —
//!   has no use-count bound and no use counter. Nothing about how
//!   often a capability has been used is protocol state.
//! - **Keep enforcement local to the hosting node.** A host that
//!   wants a limit keeps a [`LocalUsePolicy`] and a
//!   [`HostUseEnforcer`] of its own. The limit is the host's local
//!   choice, is never serialised into the grant, and never travels
//!   with it.
//! - **Local divergence is accepted, by construction.** Two hosts
//!   may count differently and admit differently for the same
//!   grant; that is the price of partition safety, and it cannot
//!   corrupt protocol state because the counts are not in it.
//!
//! This module is the store-layer vocabulary for that split: the
//! protocol grant record, the host-local policy and enforcer, and
//! the single admission decision a host makes per use.

use serde::{Deserialize, Serialize};

/// A capability grant as protocol state: the record replicas
/// exchange, store, and converge on.
///
/// Deliberately carries **no** use-count bound and **no** use
/// counter (IDEA-0291): counts do not converge across partitions,
/// so they cannot be authoritative protocol state. Enforcement, if
/// a host wants it, lives in [`HostUseEnforcer`], outside this
/// record.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CapabilityGrant {
    /// Stable identifier of the grant.
    pub grant_id: String,
    /// The capability the grant conveys (a stable capability name).
    pub capability: String,
    /// Who holds the grant (a stable actor identifier).
    pub holder: String,
}

impl CapabilityGrant {
    /// A grant with no use-count state, because the protocol has
    /// none to record.
    pub fn new(
        grant_id: impl Into<String>,
        capability: impl Into<String>,
        holder: impl Into<String>,
    ) -> Self {
        Self {
            grant_id: grant_id.into(),
            capability: capability.into(),
            holder: holder.into(),
        }
    }
}

/// A hosting node's local use limit for one grant.
///
/// This is host configuration, not protocol: it is never
/// serialised into a [`CapabilityGrant`], never signed as part of
/// one, and two hosts may hold different policies for the same
/// grant without either being wrong.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalUsePolicy {
    /// Maximum uses this host will admit for the grant, or `None`
    /// for no local limit.
    pub max_uses: Option<u64>,
}

impl LocalUsePolicy {
    /// No local limit: this host admits every use.
    pub fn unlimited() -> Self {
        Self { max_uses: None }
    }

    /// A local limit of `max_uses` admitted uses.
    pub fn limited(max_uses: u64) -> Self {
        Self {
            max_uses: Some(max_uses),
        }
    }
}

/// The outcome of one admission decision at one host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseDecision {
    /// The use is admitted under the host's local policy.
    Admitted {
        /// Uses this host has admitted for the grant, including
        /// this one, saturating at `u64::MAX` for unlimited policies.
        used: u64,
        /// Uses this host will still admit after this one, or
        /// `None` when the local policy is unlimited.
        remaining: Option<u64>,
    },
    /// The use is refused by this host's local policy only. The
    /// refusal says nothing about any other host, and nothing
    /// about the grant's protocol state.
    DeniedLocalLimit {
        /// The local limit that was reached.
        limit: u64,
    },
}

/// One host's local use counter for one grant.
///
/// The counter lives and dies with the host's local store. It is
/// not replicated, not merged, and not part of the grant; a second
/// host enforcing the same grant starts from its own count.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostUseEnforcer {
    /// The grant this enforcer counts uses of.
    pub grant_id: String,
    /// This host's local policy for the grant.
    pub policy: LocalUsePolicy,
    /// Uses this host has admitted so far, saturating at `u64::MAX`
    /// under an unlimited policy. Saturation preserves the exhausted
    /// count if the host later applies a finite limit.
    pub used: u64,
}

impl HostUseEnforcer {
    /// A fresh enforcer for `grant` under a local `policy`, with
    /// no uses counted yet.
    pub fn new(grant: &CapabilityGrant, policy: LocalUsePolicy) -> Self {
        Self {
            grant_id: grant.grant_id.clone(),
            policy,
            used: 0,
        }
    }

    /// Admit or refuse one use of the grant at this host.
    ///
    /// Oracle for the policy: a use is admitted exactly when this
    /// host's own admitted count is below its own local limit (or
    /// the local policy is unlimited). A refused use is not
    /// counted, so a denial never consumes budget. Unlimited policies
    /// continue admitting at counter exhaustion, but their count
    /// saturates at `u64::MAX` rather than panicking or wrapping.
    pub fn record_use(&mut self) -> UseDecision {
        match self.policy.max_uses {
            None => {
                self.used = self.used.saturating_add(1);
                UseDecision::Admitted {
                    used: self.used,
                    remaining: None,
                }
            }
            Some(limit) => {
                if self.used < limit {
                    self.used += 1;
                    UseDecision::Admitted {
                        used: self.used,
                        remaining: Some(limit - self.used),
                    }
                } else {
                    UseDecision::DeniedLocalLimit { limit }
                }
            }
        }
    }

    /// Whether this host would admit one more use right now.
    pub fn would_admit(&self) -> bool {
        match self.policy.max_uses {
            None => true,
            Some(limit) => self.used < limit,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn grant() -> CapabilityGrant {
        CapabilityGrant::new("g1", "storage.write", "alice")
    }

    /// Oracle: the IDEA-0291 protocol decision — the grant record
    /// carries no use-count bound and no use counter, so its
    /// serialised form names neither.
    #[test]
    fn protocol_grant_carries_no_use_count_state() {
        let json = serde_json::to_string(&grant()).expect("serialise");
        for forbidden in ["use_count", "uses", "bound", "limit", "max_uses"] {
            assert!(
                !json.contains(forbidden),
                "grant serialisation must not carry {forbidden}: {json}"
            );
        }
        let back: CapabilityGrant = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back, grant());
    }

    /// Oracle: local enforcement admits up to the host's own
    /// limit, reporting the remaining local budget as it goes.
    #[test]
    fn local_limit_admits_up_to_the_limit() {
        let mut host = HostUseEnforcer::new(&grant(), LocalUsePolicy::limited(2));
        assert_eq!(
            host.record_use(),
            UseDecision::Admitted {
                used: 1,
                remaining: Some(1)
            }
        );
        assert_eq!(
            host.record_use(),
            UseDecision::Admitted {
                used: 2,
                remaining: Some(0)
            }
        );
        assert!(!host.would_admit());
    }

    /// Oracle: at the local limit the host denies, and the denial
    /// is local — it is recorded as this host's limit being
    /// reached, and the denied use is not counted.
    #[test]
    fn denial_is_local_and_does_not_consume_budget() {
        let mut host = HostUseEnforcer::new(&grant(), LocalUsePolicy::limited(1));
        assert!(matches!(host.record_use(), UseDecision::Admitted { .. }));
        assert_eq!(
            host.record_use(),
            UseDecision::DeniedLocalLimit { limit: 1 }
        );
        assert_eq!(host.used, 1);
    }

    /// Oracle: a zero local limit denies the first use — the
    /// strictest local policy a host may choose.
    #[test]
    fn zero_limit_denies_the_first_use() {
        let mut host = HostUseEnforcer::new(&grant(), LocalUsePolicy::limited(0));
        assert_eq!(
            host.record_use(),
            UseDecision::DeniedLocalLimit { limit: 0 }
        );
        assert_eq!(host.used, 0);
    }

    /// Oracle: an unlimited local policy admits every use and
    /// never reports a remaining budget.
    #[test]
    fn unlimited_policy_admits_every_use() {
        let mut host = HostUseEnforcer::new(&grant(), LocalUsePolicy::unlimited());
        for expected in 1..=5u64 {
            assert_eq!(
                host.record_use(),
                UseDecision::Admitted {
                    used: expected,
                    remaining: None
                }
            );
        }
        assert!(host.would_admit());
    }

    /// Oracle: persisted unlimited counters stay at MAX across repeated
    /// admissions; an unlimited policy never invents a remaining budget.
    #[test]
    fn test_deserialized_unlimited_counter_saturates() {
        let mut host: HostUseEnforcer = serde_json::from_str(
            r#"{"grant_id":"g1","policy":{"max_uses":null},"used":18446744073709551615}"#,
        )
        .expect("valid persisted maximum counter");
        for _ in 0..3 {
            assert!(host.would_admit());
            assert_eq!(
                host.record_use(),
                UseDecision::Admitted {
                    used: u64::MAX,
                    remaining: None,
                }
            );
            assert_eq!(host.used, u64::MAX);
        }
        let json = serde_json::to_string(&host).expect("serialize saturated counter");
        let restored: HostUseEnforcer = serde_json::from_str(&json).expect("restore counter");
        assert_eq!(restored, host);

        // A finite policy must not see fresh budget after overflow.
        host.policy = LocalUsePolicy::limited(u64::MAX);
        assert!(!host.would_admit());
        assert_eq!(
            host.record_use(),
            UseDecision::DeniedLocalLimit { limit: u64::MAX }
        );
        assert_eq!(host.used, u64::MAX);
    }

    proptest! {
        /// Oracle: u128 accounting clamps to the u64 representation;
        /// finite policies admit iff the pre-use count is below the limit.
        #[test]
        fn test_counter_matches_wide_model(
            start in prop_oneof![any::<u64>(), (u64::MAX - 3)..=u64::MAX],
            limit in prop_oneof![Just(None), any::<u64>().prop_map(Some), Just(Some(u64::MAX))],
            uses in 1usize..16,
        ) {
            let mut host = HostUseEnforcer::new(&grant(), LocalUsePolicy { max_uses: limit });
            host.used = start;
            let mut model = u128::from(start);
            for _ in 0..uses {
                let admits = limit.is_none_or(|max| model < u128::from(max));
                prop_assert_eq!(host.would_admit(), admits);
                let expected = if admits {
                    model = (model + 1).min(u128::from(u64::MAX));
                    UseDecision::Admitted {
                        used: model as u64,
                        remaining: limit.map(|max| max - model as u64),
                    }
                } else {
                    UseDecision::DeniedLocalLimit { limit: limit.expect("finite denial") }
                };
                prop_assert_eq!(host.record_use(), expected);
                prop_assert_eq!(u128::from(host.used), model);
            }
        }
    }

    /// Oracle: partition safety — two hosts enforcing the same
    /// grant under the same local limit count independently: one
    /// host exhausting its local budget does not deny the other,
    /// and the grant's protocol record is identical (and
    /// count-free) on both sides, so the replicas still converge.
    #[test]
    fn hosts_diverge_locally_while_the_grant_converges() {
        let grant_here = grant();
        let grant_there = grant();
        assert_eq!(grant_here, grant_there);

        let mut here = HostUseEnforcer::new(&grant_here, LocalUsePolicy::limited(1));
        let mut there = HostUseEnforcer::new(&grant_there, LocalUsePolicy::limited(1));

        assert!(matches!(here.record_use(), UseDecision::Admitted { .. }));
        assert_eq!(
            here.record_use(),
            UseDecision::DeniedLocalLimit { limit: 1 }
        );
        // The other side of the partition is unaffected: its own
        // local count still has budget.
        assert_eq!(
            there.record_use(),
            UseDecision::Admitted {
                used: 1,
                remaining: Some(0)
            }
        );
    }
}
