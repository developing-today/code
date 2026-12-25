//! Exact multi-resource Dominant Resource Fairness (`DrfScheduler`,
//! Ghodsi et al. NSDI 2011, `IDEA-0639`, `#15577`).
//!
//! Uses zero floating-point arithmetic: all dominant-share comparisons use
//! exact `u128` cross-multiplication on [`ExactShare`], ties break
//! deterministically by ascending `tenant_id`, exact resource conservation
//! (`sum(allocated) + pool_remaining == pool_capacity`) holds after every
//! operation, and lease expiry, revocation, or fence advancement immediately
//! halts allocation and reclaims held capacity idempotently.

use std::collections::{BTreeMap, BTreeSet};

use id_core::jini_lease::{LeaseFence, LeaseId, LeaseToken, LocalLeaseWindow};

use super::token::validate_bounded_label;
use super::{
    ExactShare, MAX_QUOTA_TOKEN_ID_BYTES, QuotaCapError, QuotaCapToken, ResourceDimension,
    ResourceVector, verify_chain,
};

/// Record emitted for each allocation granted by [`DrfScheduler`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllocationGrant {
    /// Tenant identifier that received capacity.
    pub tenant_id: String,
    /// Resource vector granted in this step.
    pub granted: ResourceVector,
    /// Tenant's cumulative allocation immediately after this grant.
    pub new_allocated: ResourceVector,
    /// Tenant's dominant dimension after this grant.
    pub dominant_dimension: ResourceDimension,
    /// Tenant's exact dominant share after this grant.
    pub new_dominant_share: ExactShare,
    /// Cumulative number of discrete tasks granted to this tenant.
    pub tasks_allocated: u64,
}

/// Reason a tenant's held capacity was reclaimed by [`DrfScheduler`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReclaimReason {
    /// Effective lease deadline expired at `now_mono_ms`.
    LeaseExpired,
    /// Bound lease was explicitly revoked or cancelled.
    LeaseRevoked,
    /// Monotonic lease fence epoch advanced past the tenant's pinned `lease_epoch`.
    StaleLeaseEpoch,
}

/// Audit record emitted when a tenant's capacity is returned to the pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReclaimedTenant {
    /// Tenant whose capacity was reclaimed.
    pub tenant_id: String,
    /// Bound lease identifier.
    pub lease_id: LeaseId,
    /// Exact resource vector returned to `pool_remaining`.
    pub reclaimed: ResourceVector,
    /// Reason for reclamation.
    pub reason: ReclaimReason,
}

#[derive(Clone, Debug)]
struct TenantState {
    leaf_token: QuotaCapToken,
    lease_window: LocalLeaseWindow,
    effective_deadline_mono_ms: u64,
    task_demand: ResourceVector,
    allocated: ResourceVector,
    tasks_allocated: u64,
    reclaimed: Option<ReclaimReason>,
}

/// Exact six-vector Dominant Resource Fairness scheduler bound to verified
/// [`QuotaCapToken`] chains and Jini [`LeaseToken`] lifecycles.
#[derive(Clone, Debug)]
pub struct DrfScheduler {
    pool_capacity: ResourceVector,
    pool_remaining: ResourceVector,
    tenants: BTreeMap<String, TenantState>,
    revoked_leases: BTreeSet<LeaseId>,
    lease_fences: BTreeMap<LeaseId, LeaseFence>,
}

impl DrfScheduler {
    /// Create a new [`DrfScheduler`] with strictly positive `pool_capacity` on all 6 dims.
    pub const fn new(pool_capacity: ResourceVector) -> Result<Self, QuotaCapError> {
        if let Some(dimension) = pool_capacity.first_zero_dimension() {
            return Err(QuotaCapError::ZeroPoolDimension { dimension });
        }
        Ok(Self {
            pool_capacity,
            pool_remaining: pool_capacity,
            tenants: BTreeMap::new(),
            revoked_leases: BTreeSet::new(),
            lease_fences: BTreeMap::new(),
        })
    }

    /// Total configured pool capacity across all six dimensions.
    pub const fn pool_capacity(&self) -> ResourceVector {
        self.pool_capacity
    }

    /// Currently unallocated pool capacity across all six dimensions.
    pub const fn pool_remaining(&self) -> ResourceVector {
        self.pool_remaining
    }

    /// Total currently allocated capacity (`pool_capacity - pool_remaining`).
    pub const fn pool_allocated(&self) -> ResourceVector {
        self.pool_capacity.saturating_sub(self.pool_remaining)
    }

    /// Verify exact conservation invariant: `sum(allocated) + pool_remaining == pool_capacity`.
    pub fn conservation_invariant_holds(&self) -> bool {
        let mut total = ResourceVector::ZERO;
        for tenant in self.tenants.values() {
            let Some(next) = total.checked_add(tenant.allocated) else {
                return false;
            };
            total = next;
        }
        total.checked_add(self.pool_remaining) == Some(self.pool_capacity)
    }

    /// Inspect a tenant's current cumulative allocation.
    pub fn tenant_allocated(&self, tenant_id: &str) -> Option<ResourceVector> {
        self.tenants.get(tenant_id).map(|t| t.allocated)
    }

    /// Inspect a tenant's cumulative granted task count.
    pub fn tenant_tasks_allocated(&self, tenant_id: &str) -> Option<u64> {
        self.tenants.get(tenant_id).map(|t| t.tasks_allocated)
    }

    /// Inspect a tenant's current exact dominant share.
    pub fn tenant_dominant_share(&self, tenant_id: &str) -> Option<ExactShare> {
        let tenant = self.tenants.get(tenant_id)?;
        tenant.allocated.dominant_share(&self.pool_capacity).ok()
    }

    /// Inspect a tenant's hard six-vector ceiling from its verified leaf `QuotaCapToken`.
    pub fn tenant_limits(&self, tenant_id: &str) -> Option<ResourceVector> {
        self.tenants.get(tenant_id).map(|t| t.leaf_token.limits)
    }

    /// Deterministic ascending list of registered tenant identifiers.
    pub fn tenant_ids(&self) -> Vec<String> {
        self.tenants.keys().cloned().collect()
    }

    /// Check whether `tenant_id` is currently active (not revoked, not fenced, not reclaimed, and not expired).
    pub fn is_tenant_active(
        &self,
        tenant_id: &str,
        now_mono_ms: u64,
    ) -> Result<bool, QuotaCapError> {
        let tenant = self
            .tenants
            .get(tenant_id)
            .ok_or_else(|| QuotaCapError::UnknownTenant {
                tenant_id: tenant_id.to_owned(),
            })?;
        Ok(self.tenant_lifecycle_check(tenant, now_mono_ms).is_ok())
    }

    /// Register a tenant backed by a verified [`QuotaCapToken`] attenuation chain.
    ///
    /// Monotonically merges `lease_fence` with any already-known fence for the
    /// same `lease_id` so callers can never downgrade a scheduler fence.
    pub fn register_tenant(
        &mut self,
        tenant_id: impl Into<String>,
        chain: &[QuotaCapToken],
        trusted_root_pk: &[u8; 32],
        lease_token: &LeaseToken,
        lease_grantor_pk: &[u8; 32],
        lease_window: LocalLeaseWindow,
        lease_fence: LeaseFence,
        task_demand: ResourceVector,
        now_mono_ms: u64,
    ) -> Result<(), QuotaCapError> {
        let tenant_id = tenant_id.into();
        validate_bounded_label(&tenant_id, "tenant_id", MAX_QUOTA_TOKEN_ID_BYTES)?;
        if self.tenants.contains_key(&tenant_id) {
            return Err(QuotaCapError::DuplicateTenant { tenant_id });
        }
        if task_demand.is_zero() {
            return Err(QuotaCapError::ZeroDemand);
        }

        let lease_id = lease_token.lease_id();
        let effective_epoch = self.lease_fences.get(&lease_id).map_or_else(
            || lease_fence.active_epoch(),
            |existing| existing.active_epoch().max(lease_fence.active_epoch()),
        );
        let effective_fence = LeaseFence::new(effective_epoch);

        let leaf = verify_chain(
            chain,
            trusted_root_pk,
            lease_token,
            lease_grantor_pk,
            &lease_window,
            &effective_fence,
            |id| self.revoked_leases.contains(id),
            now_mono_ms,
        )?;

        let effective_deadline_mono_ms = lease_window.deadline_mono_ms().min(
            lease_window
                .granted_at_mono_ms()
                .saturating_add(leaf.granted_ttl_ms),
        );

        self.lease_fences.insert(lease_id, effective_fence);
        self.tenants.insert(
            tenant_id,
            TenantState {
                leaf_token: leaf.clone(),
                lease_window,
                effective_deadline_mono_ms,
                task_demand,
                allocated: ResourceVector::ZERO,
                tasks_allocated: 0,
                reclaimed: None,
            },
        );
        Ok(())
    }

    /// Update a registered tenant's per-task DRF demand vector.
    pub fn set_tenant_demand(
        &mut self,
        tenant_id: &str,
        task_demand: ResourceVector,
    ) -> Result<(), QuotaCapError> {
        if task_demand.is_zero() {
            return Err(QuotaCapError::ZeroDemand);
        }
        let tenant =
            self.tenants
                .get_mut(tenant_id)
                .ok_or_else(|| QuotaCapError::UnknownTenant {
                    tenant_id: tenant_id.to_owned(),
                })?;
        tenant.task_demand = task_demand;
        Ok(())
    }

    /// Remove a tenant and atomically return its held allocation to `pool_remaining`.
    pub fn unregister_tenant(&mut self, tenant_id: &str) -> Result<ResourceVector, QuotaCapError> {
        let tenant =
            self.tenants
                .remove(tenant_id)
                .ok_or_else(|| QuotaCapError::UnknownTenant {
                    tenant_id: tenant_id.to_owned(),
                })?;
        let returned = tenant.allocated;
        if !returned.is_zero() {
            let Some(new_rem) = self.pool_remaining.checked_add(returned) else {
                // Re-insert so state stays consistent (unreachable under conservation invariant).
                self.tenants.insert(tenant_id.to_owned(), tenant);
                return Err(QuotaCapError::ArithmeticOverflow);
            };
            self.pool_remaining = new_rem;
        }
        Ok(returned)
    }

    /// Schedule one discrete task for the eligible active tenant with the
    /// minimum exact dominant share (ties broken by ascending `tenant_id`).
    pub fn schedule_next(&mut self, now_mono_ms: u64) -> Option<AllocationGrant> {
        let mut chosen: Option<(String, ExactShare)> = None;

        for (tenant_id, tenant) in &self.tenants {
            if self.tenant_lifecycle_check(tenant, now_mono_ms).is_err() {
                continue;
            }
            if tenant.task_demand.is_zero() {
                continue;
            }
            let Some(next_alloc) = tenant.allocated.checked_add(tenant.task_demand) else {
                continue;
            };
            if !next_alloc.is_dominated_by(&tenant.leaf_token.limits) {
                continue;
            }
            if !tenant.task_demand.is_dominated_by(&self.pool_remaining) {
                continue;
            }
            let Ok(current_share) = tenant.allocated.dominant_share(&self.pool_capacity) else {
                continue;
            };
            // Strict `<` guarantees lexicographically smallest `tenant_id` wins ties.
            let is_better = match &chosen {
                None => true,
                Some((_, best_share)) => current_share < *best_share,
            };
            if is_better {
                chosen = Some((tenant_id.clone(), current_share));
            }
        }

        let (winner_id, _) = chosen?;
        let tenant = self.tenants.get_mut(&winner_id)?;
        let granted = tenant.task_demand;
        let new_remaining = self.pool_remaining.checked_sub(granted)?;
        let new_allocated = tenant.allocated.checked_add(granted)?;
        let (dominant_dimension, new_dominant_share) =
            new_allocated.dominant_dimension(&self.pool_capacity).ok()?;

        self.pool_remaining = new_remaining;
        tenant.allocated = new_allocated;
        tenant.tasks_allocated = tenant.tasks_allocated.saturating_add(1);

        Some(AllocationGrant {
            tenant_id: winner_id,
            granted,
            new_allocated,
            dominant_dimension,
            new_dominant_share,
            tasks_allocated: tenant.tasks_allocated,
        })
    }

    /// Run [`Self::schedule_next`] repeatedly up to `max_grants` steps or until saturated.
    pub fn schedule_round(&mut self, now_mono_ms: u64, max_grants: usize) -> Vec<AllocationGrant> {
        let mut grants = Vec::new();
        while grants.len() < max_grants {
            let Some(grant) = self.schedule_next(now_mono_ms) else {
                break;
            };
            grants.push(grant);
        }
        grants
    }

    /// Direct ad-hoc admission of `demand` for a named tenant with full
    /// lifecycle, ceiling, and pool-capacity checks.
    pub fn allocate_for_demand(
        &mut self,
        tenant_id: &str,
        demand: ResourceVector,
        now_mono_ms: u64,
    ) -> Result<AllocationGrant, QuotaCapError> {
        let tenant = self
            .tenants
            .get(tenant_id)
            .ok_or_else(|| QuotaCapError::UnknownTenant {
                tenant_id: tenant_id.to_owned(),
            })?;

        self.tenant_lifecycle_check(tenant, now_mono_ms)?;

        if demand.is_zero() {
            return Err(QuotaCapError::ZeroDemand);
        }
        let next_allocated = tenant
            .allocated
            .checked_add(demand)
            .ok_or(QuotaCapError::ArithmeticOverflow)?;
        if let Some((dimension, requested_total, ceiling)) =
            next_allocated.first_exceeding_dimension(&tenant.leaf_token.limits)
        {
            return Err(QuotaCapError::QuotaCeilingExceeded {
                dimension,
                requested_total,
                ceiling,
            });
        }
        if let Some((dimension, requested, available)) =
            demand.first_exceeding_dimension(&self.pool_remaining)
        {
            return Err(QuotaCapError::PoolCapacityExhausted {
                dimension,
                requested,
                available,
            });
        }

        let new_remaining = self
            .pool_remaining
            .checked_sub(demand)
            .ok_or(QuotaCapError::ArithmeticOverflow)?;
        let (dominant_dimension, new_dominant_share) =
            next_allocated.dominant_dimension(&self.pool_capacity)?;

        self.pool_remaining = new_remaining;
        let tenant_mut =
            self.tenants
                .get_mut(tenant_id)
                .ok_or_else(|| QuotaCapError::UnknownTenant {
                    tenant_id: tenant_id.to_owned(),
                })?;
        tenant_mut.allocated = next_allocated;
        tenant_mut.tasks_allocated = tenant_mut.tasks_allocated.saturating_add(1);

        Ok(AllocationGrant {
            tenant_id: tenant_id.to_owned(),
            granted: demand,
            new_allocated: next_allocated,
            dominant_dimension,
            new_dominant_share,
            tasks_allocated: tenant_mut.tasks_allocated,
        })
    }

    /// Release `released` resources from `tenant_id` back to `pool_remaining`.
    ///
    /// **Fail-closed on over-release:** if ANY dimension has `released > allocated`,
    /// returns [`QuotaCapError::OverRelease`] with zero mutation (never saturates,
    /// protecting the exact conservation invariant).
    pub fn release_allocation(
        &mut self,
        tenant_id: &str,
        released: ResourceVector,
    ) -> Result<ResourceVector, QuotaCapError> {
        let tenant = self
            .tenants
            .get(tenant_id)
            .ok_or_else(|| QuotaCapError::UnknownTenant {
                tenant_id: tenant_id.to_owned(),
            })?;

        if let Some((dimension, rel_val, alloc_val)) =
            released.first_exceeding_dimension(&tenant.allocated)
        {
            return Err(QuotaCapError::OverRelease {
                dimension,
                allocated: alloc_val,
                released: rel_val,
            });
        }

        let new_allocated = tenant
            .allocated
            .checked_sub(released)
            .ok_or(QuotaCapError::ArithmeticOverflow)?;
        let new_remaining = self
            .pool_remaining
            .checked_add(released)
            .ok_or(QuotaCapError::ArithmeticOverflow)?;

        self.pool_remaining = new_remaining;
        if let Some(tenant_mut) = self.tenants.get_mut(tenant_id) {
            tenant_mut.allocated = new_allocated;
        }
        Ok(new_allocated)
    }

    /// Revoke `lease_id`, immediately halting and idempotently reclaiming held
    /// capacity for every tenant bound to that lease.
    pub fn revoke_lease(&mut self, lease_id: &LeaseId) -> Vec<ReclaimedTenant> {
        self.revoked_leases.insert(*lease_id);
        let mut reclaimed_list = Vec::new();
        for (tenant_id, tenant) in &mut self.tenants {
            if tenant.leaf_token.lease_id == *lease_id && tenant.reclaimed.is_none() {
                let held = tenant.allocated;
                if let Some(new_rem) = self.pool_remaining.checked_add(held) {
                    self.pool_remaining = new_rem;
                }
                tenant.allocated = ResourceVector::ZERO;
                tenant.tasks_allocated = 0;
                tenant.reclaimed = Some(ReclaimReason::LeaseRevoked);
                reclaimed_list.push(ReclaimedTenant {
                    tenant_id: tenant_id.clone(),
                    lease_id: *lease_id,
                    reclaimed: held,
                    reason: ReclaimReason::LeaseRevoked,
                });
            }
        }
        reclaimed_list
    }

    /// Monotonically advance the fencing epoch for `lease_id`, immediately
    /// halting and reclaiming every tenant whose pinned `lease_epoch < new_epoch`.
    pub fn advance_fence_epoch(
        &mut self,
        lease_id: &LeaseId,
        new_epoch: u64,
    ) -> Result<Vec<ReclaimedTenant>, QuotaCapError> {
        let current = self
            .lease_fences
            .get(lease_id)
            .map_or(0, LeaseFence::active_epoch);
        if new_epoch < current {
            return Err(QuotaCapError::FenceEpochRegression {
                current_epoch: current,
                requested_epoch: new_epoch,
            });
        }
        self.lease_fences
            .insert(*lease_id, LeaseFence::new(new_epoch));

        let mut reclaimed_list = Vec::new();
        for (tenant_id, tenant) in &mut self.tenants {
            if tenant.leaf_token.lease_id == *lease_id
                && tenant.leaf_token.lease_epoch < new_epoch
                && tenant.reclaimed.is_none()
            {
                let held = tenant.allocated;
                if let Some(new_rem) = self.pool_remaining.checked_add(held) {
                    self.pool_remaining = new_rem;
                }
                tenant.allocated = ResourceVector::ZERO;
                tenant.tasks_allocated = 0;
                tenant.reclaimed = Some(ReclaimReason::StaleLeaseEpoch);
                reclaimed_list.push(ReclaimedTenant {
                    tenant_id: tenant_id.clone(),
                    lease_id: *lease_id,
                    reclaimed: held,
                    reason: ReclaimReason::StaleLeaseEpoch,
                });
            }
        }
        Ok(reclaimed_list)
    }

    /// Idempotently reclaim held capacity for every tenant expired at `now_mono_ms`.
    ///
    /// Once reclaimed, a tenant stays permanently inactive even if a subsequent
    /// caller supplies an earlier `now_mono_ms`.
    pub fn reclaim_expired(&mut self, now_mono_ms: u64) -> Vec<ReclaimedTenant> {
        let mut reclaimed_list = Vec::new();
        for (tenant_id, tenant) in &mut self.tenants {
            let expired = tenant.lease_window.is_expired(now_mono_ms)
                || now_mono_ms >= tenant.effective_deadline_mono_ms;
            if expired && tenant.reclaimed.is_none() {
                let held = tenant.allocated;
                if let Some(new_rem) = self.pool_remaining.checked_add(held) {
                    self.pool_remaining = new_rem;
                }
                tenant.allocated = ResourceVector::ZERO;
                tenant.tasks_allocated = 0;
                tenant.reclaimed = Some(ReclaimReason::LeaseExpired);
                reclaimed_list.push(ReclaimedTenant {
                    tenant_id: tenant_id.clone(),
                    lease_id: tenant.leaf_token.lease_id,
                    reclaimed: held,
                    reason: ReclaimReason::LeaseExpired,
                });
            }
        }
        reclaimed_list
    }

    fn tenant_lifecycle_check(
        &self,
        tenant: &TenantState,
        now_mono_ms: u64,
    ) -> Result<(), QuotaCapError> {
        let lease_id = tenant.leaf_token.lease_id;
        if self.revoked_leases.contains(&lease_id) {
            return Err(QuotaCapError::LeaseRevoked { lease_id });
        }
        if let Some(fence) = self.lease_fences.get(&lease_id)
            && tenant.leaf_token.lease_epoch < fence.active_epoch()
        {
            return Err(QuotaCapError::StaleLeaseEpoch {
                presented: tenant.leaf_token.lease_epoch,
                active: fence.active_epoch(),
            });
        }
        if let Some(reason) = tenant.reclaimed {
            return Err(match reason {
                ReclaimReason::LeaseRevoked => QuotaCapError::LeaseRevoked { lease_id },
                ReclaimReason::StaleLeaseEpoch => {
                    let active = self
                        .lease_fences
                        .get(&lease_id)
                        .map_or(tenant.leaf_token.lease_epoch, LeaseFence::active_epoch);
                    QuotaCapError::StaleLeaseEpoch {
                        presented: tenant.leaf_token.lease_epoch,
                        active,
                    }
                }
                ReclaimReason::LeaseExpired => QuotaCapError::LeaseExpired {
                    now_mono_ms,
                    deadline_mono_ms: tenant.effective_deadline_mono_ms,
                },
            });
        }
        if now_mono_ms < tenant.lease_window.granted_at_mono_ms() {
            return Err(QuotaCapError::ClockBeforeWindowAnchor {
                anchor_mono_ms: tenant.lease_window.granted_at_mono_ms(),
                now_mono_ms,
            });
        }
        if tenant.lease_window.is_expired(now_mono_ms)
            || now_mono_ms >= tenant.effective_deadline_mono_ms
        {
            return Err(QuotaCapError::LeaseExpired {
                now_mono_ms,
                deadline_mono_ms: tenant.effective_deadline_mono_ms,
            });
        }
        Ok(())
    }
}
