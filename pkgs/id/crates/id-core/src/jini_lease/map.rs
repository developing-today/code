//! [`LeaseMap`] batched renewal, anti-reanchor delegate tracking, and
//! idempotent cancellation (`LE.2.2`, `LE.3.2`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use super::codec::check_bounded_label;
use super::{
    LEASE_WIRE_VERSION, LeaseCancelled, LeaseCancelledRecord, LeaseDomain, LeaseError, LeaseFence,
    LeaseGrant, LeaseId, LeaseNegotiationPolicy, LeaseRenewalDelegate, LeaseRequest, LeaseToken,
    LocalLeaseWindow, MAX_CANCEL_REASON_BYTES, MAX_DELEGATES_PER_LEASE, MAX_RENEW_BATCH_SIZE,
    negotiate_lease, verify_lease_public_key,
};

/// Authority proof supplied for one entry in [`RenewBatchRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum RenewalAuthority {
    /// Direct renewal requested by the lease holder or issuer.
    Direct {
        /// Ed25519 verifying key of the requesting principal.
        requester_pk: [u8; 32],
    },
    /// Delegated renewal requested by a renewal-only relay (`LE.3.2`).
    Delegated {
        /// Ed25519 verifying key of the leaf renewal relay.
        requester_pk: [u8; 32],
        /// Ordered root-to-leaf [`LeaseRenewalDelegate`] chain.
        chain: Vec<LeaseRenewalDelegate>,
    },
}

/// One renewal request inside a [`RenewBatchRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenewEntryRequest {
    /// Target lease identifier.
    pub lease_id: LeaseId,
    /// Desired relative renewal duration in milliseconds (`> 0`).
    pub requested_ttl_ms: u64,
    /// Direct or delegated renewal authority.
    pub authority: RenewalAuthority,
}

/// Bounded batch of renewal requests (`LE.2.2` `LeaseMap::renewAll`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenewBatchRequest {
    /// Ordered renewal entries (`<= MAX_RENEW_BATCH_SIZE`).
    pub entries: Vec<RenewEntryRequest>,
}

/// Per-entry outcome returned in [`RenewBatchResponse`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenewOutcome {
    /// Lease was renewed at a strictly higher epoch with clamped relative TTL.
    Renewed {
        /// Renewed lease identifier.
        lease_id: LeaseId,
        /// Newly signed [`LeaseToken`].
        token: Box<LeaseToken>,
        /// Freshly anchored local monotonic window.
        window: LocalLeaseWindow,
    },
    /// Lease renewal failed closed with a typed reason.
    Rejected {
        /// Target lease identifier.
        lease_id: LeaseId,
        /// Typed rejection reason.
        error: LeaseError,
    },
}

/// Deterministic ordered outcomes of [`LeaseMap::renew_batch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewBatchResponse {
    /// One outcome per entry in the corresponding [`RenewBatchRequest`].
    pub outcomes: Vec<RenewOutcome>,
}

/// Lifecycle state reported by [`LeaseStateSnapshot`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LeaseLifecycleState {
    /// Lease is active and unexpired at the inspected monotonic timestamp.
    Active,
    /// Lease has expired at or before the inspected monotonic timestamp.
    Expired {
        /// Highest fencing epoch reached before expiry.
        final_epoch: u64,
    },
    /// Lease was explicitly cancelled with a signed [`LeaseCancelled`] record.
    Cancelled {
        /// Monotonic fencing epoch recorded at cancellation.
        final_epoch: u64,
    },
}

/// Read-only snapshot of one tracked lease inside [`LeaseMap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseStateSnapshot {
    /// Lease identifier.
    pub lease_id: LeaseId,
    /// Authority domain of the lease.
    pub domain: LeaseDomain,
    /// Current lifecycle state at the queried monotonic timestamp.
    pub state: LeaseLifecycleState,
    /// Current monotonic fence epoch.
    pub active_epoch: u64,
    /// Remaining active duration in milliseconds (`0` when expired or cancelled).
    pub remaining_ms: u64,
}

/// Single-lease outcome entry returned by [`LeaseMap::cancel_all`].
pub type CancelBatchOutcome = (LeaseId, Result<LeaseCancelled, LeaseError>);

#[derive(Clone, Debug)]
enum LeaseEntryStatus {
    Active,
    Expired { final_epoch: u64 },
    Cancelled(Box<LeaseCancelled>),
}

#[derive(Clone, Debug)]
struct LeaseMapEntry {
    token: LeaseToken,
    window: LocalLeaseWindow,
    fence: LeaseFence,
    policy: LeaseNegotiationPolicy,
    max_delegation_depth: u8,
    status: LeaseEntryStatus,
    /// Anti-reanchor delegate tracker keyed by `LeaseRenewalDelegate::delegate_digest()`.
    /// Once anchored at first registration or inline use, a delegate's outer window
    /// is never extended.
    seen_delegates: BTreeMap<[u8; 32], LocalLeaseWindow>,
}

/// Grantor-side registry managing issued leases, epoch fences, batched renewals,
/// anti-reanchor delegate windows, and idempotent cancellations.
#[derive(Clone, Debug)]
pub struct LeaseMap {
    issuer_pk: [u8; 32],
    entries: BTreeMap<LeaseId, LeaseMapEntry>,
}

impl LeaseMap {
    /// Create an empty [`LeaseMap`] owned by a validated `issuer_pk`.
    pub fn new(issuer_pk: [u8; 32]) -> Result<Self, LeaseError> {
        let _ = verify_lease_public_key(&issuer_pk, "issuer_pk")?;
        Ok(Self {
            issuer_pk,
            entries: BTreeMap::new(),
        })
    }

    /// Grantor Ed25519 verifying key owning this [`LeaseMap`].
    pub const fn issuer_pk(&self) -> [u8; 32] {
        self.issuer_pk
    }

    /// Number of tracked lease entries (active, expired, and cancelled).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no leases are tracked.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Negotiate, sign, anchor, and insert a new lease atomically.
    pub fn issue(
        &mut self,
        request: &LeaseRequest,
        policy: LeaseNegotiationPolicy,
        max_delegation_depth: u8,
        now_mono_ms: u64,
        issuer_key: &SigningKey,
    ) -> Result<(LeaseToken, LocalLeaseWindow), LeaseError> {
        if issuer_key.verifying_key().to_bytes() != self.issuer_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }
        request.lease_id.validate()?;
        if self.entries.contains_key(&request.lease_id) {
            return Err(LeaseError::LeaseAlreadyExists {
                lease_id: request.lease_id,
            });
        }
        let mut fence = LeaseFence::new(0);
        let grant = negotiate_lease(request, self.issuer_pk, &mut fence, policy)?;
        let token = LeaseToken::sign(grant, issuer_key)?;
        let window = LocalLeaseWindow::from_token(&token, now_mono_ms)?;
        let lease_id = token.grant.lease_id;
        self.entries.insert(
            lease_id,
            LeaseMapEntry {
                token: token.clone(),
                window,
                fence,
                policy,
                max_delegation_depth,
                status: LeaseEntryStatus::Active,
                seen_delegates: BTreeMap::new(),
            },
        );
        Ok((token, window))
    }

    /// Insert an externally signed, already-negotiated [`LeaseToken`] after full verification.
    pub fn insert_verified(
        &mut self,
        token: LeaseToken,
        policy: LeaseNegotiationPolicy,
        max_delegation_depth: u8,
        now_mono_ms: u64,
    ) -> Result<LocalLeaseWindow, LeaseError> {
        token.verify_from_issuer(&self.issuer_pk)?;
        policy.validate()?;
        let lease_id = token.grant.lease_id;
        if self.entries.contains_key(&lease_id) {
            return Err(LeaseError::LeaseAlreadyExists { lease_id });
        }
        let window = LocalLeaseWindow::from_token(&token, now_mono_ms)?;
        let fence = LeaseFence::new(token.grant.epoch);
        self.entries.insert(
            lease_id,
            LeaseMapEntry {
                token,
                window,
                fence,
                policy,
                max_delegation_depth,
                status: LeaseEntryStatus::Active,
                seen_delegates: BTreeMap::new(),
            },
        );
        Ok(window)
    }

    /// Pre-register a verified [`LeaseRenewalDelegate`] chain and anchor any
    /// previously unseen links against `now_mono_ms` without extending existing links.
    pub fn register_delegate(
        &mut self,
        chain: &[LeaseRenewalDelegate],
        now_mono_ms: u64,
    ) -> Result<[u8; 32], LeaseError> {
        let first = chain.first().ok_or(LeaseError::EmptyDelegationChain)?;
        let lease_id = first.spec.lease_id;
        let entry = self
            .entries
            .get_mut(&lease_id)
            .ok_or(LeaseError::LeaseNotFound { lease_id })?;

        check_entry_active_for_renewal(entry, now_mono_ms)?;
        if !entry.token.grant.renewable
            || !entry.policy.allow_renewal
            || entry.policy.max_renew_ttl_ms == 0
        {
            return Err(LeaseError::LeaseNotRenewable { lease_id });
        }
        if !entry.policy.allow_delegated_renewal {
            return Err(LeaseError::DelegatedRenewalNotAllowed);
        }
        let leaf =
            LeaseRenewalDelegate::verify_chain(chain, &entry.token, entry.max_delegation_depth)?;
        let leaf_digest = leaf.delegate_digest()?;

        let new_windows = plan_delegate_windows(entry, chain, now_mono_ms)?;
        for (digest, win) in new_windows {
            entry.seen_delegates.entry(digest).or_insert(win);
        }
        Ok(leaf_digest)
    }

    /// Process a bounded batch of renewals (`<= MAX_RENEW_BATCH_SIZE`).
    ///
    /// Rejects oversized batches and wrong `issuer_key` upfront; evaluates each
    /// entry independently with duplicate `lease_id` detection, anti-reanchor
    /// delegate tracking, strict TTL clamping, and atomic monotonic epoch bumps.
    pub fn renew_batch(
        &mut self,
        request: &RenewBatchRequest,
        now_mono_ms: u64,
        issuer_key: &SigningKey,
    ) -> Result<RenewBatchResponse, LeaseError> {
        if request.entries.len() > MAX_RENEW_BATCH_SIZE {
            return Err(LeaseError::RenewBatchTooLarge {
                len: request.entries.len(),
                max: MAX_RENEW_BATCH_SIZE,
            });
        }
        if issuer_key.verifying_key().to_bytes() != self.issuer_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }

        let mut seen_ids = BTreeSet::new();
        let mut outcomes = Vec::with_capacity(request.entries.len());

        for item in &request.entries {
            if !seen_ids.insert(item.lease_id) {
                outcomes.push(RenewOutcome::Rejected {
                    lease_id: item.lease_id,
                    error: LeaseError::DuplicateLeaseInBatch {
                        lease_id: item.lease_id,
                    },
                });
                continue;
            }
            match self.renew_single(item, now_mono_ms, issuer_key) {
                Ok((token, window)) => outcomes.push(RenewOutcome::Renewed {
                    lease_id: item.lease_id,
                    token: Box::new(token),
                    window,
                }),
                Err(error) => outcomes.push(RenewOutcome::Rejected {
                    lease_id: item.lease_id,
                    error,
                }),
            }
        }

        Ok(RenewBatchResponse { outcomes })
    }

    fn renew_single(
        &mut self,
        item: &RenewEntryRequest,
        now_mono_ms: u64,
        issuer_key: &SigningKey,
    ) -> Result<(LeaseToken, LocalLeaseWindow), LeaseError> {
        let entry = self
            .entries
            .get_mut(&item.lease_id)
            .ok_or(LeaseError::LeaseNotFound {
                lease_id: item.lease_id,
            })?;

        check_entry_active_for_renewal(entry, now_mono_ms)?;

        if !entry.token.grant.renewable
            || !entry.policy.allow_renewal
            || entry.policy.max_renew_ttl_ms == 0
        {
            return Err(LeaseError::LeaseNotRenewable {
                lease_id: item.lease_id,
            });
        }
        if item.requested_ttl_ms == 0 {
            return Err(LeaseError::ZeroTtl);
        }

        let (delegate_cap_ms, pending_delegate_windows) = match &item.authority {
            RenewalAuthority::Direct { requester_pk } => {
                let _ = verify_lease_public_key(requester_pk, "requester_pk")?;
                if *requester_pk != entry.token.grant.holder_pk
                    && *requester_pk != entry.token.grant.issuer_pk
                {
                    return Err(LeaseError::UnauthorizedRenewal {
                        lease_id: item.lease_id,
                    });
                }
                (None, Vec::new())
            }
            RenewalAuthority::Delegated {
                requester_pk,
                chain,
            } => {
                let _ = verify_lease_public_key(requester_pk, "requester_pk")?;
                if !entry.policy.allow_delegated_renewal {
                    return Err(LeaseError::DelegatedRenewalNotAllowed);
                }
                let leaf = LeaseRenewalDelegate::verify_chain(
                    chain,
                    &entry.token,
                    entry.max_delegation_depth,
                )?;
                if *requester_pk != leaf.spec.delegate_pk {
                    return Err(LeaseError::UnauthorizedRenewal {
                        lease_id: item.lease_id,
                    });
                }
                let planned = plan_delegate_windows(entry, chain, now_mono_ms)?;
                (Some(leaf.spec.max_renew_ttl_ms), planned)
            }
        };

        let mut ttl_cap = entry
            .token
            .grant
            .max_renew_ttl_ms
            .min(entry.policy.max_ttl_ms)
            .min(entry.policy.max_renew_ttl_ms);
        if let Some(dcap) = delegate_cap_ms {
            ttl_cap = ttl_cap.min(dcap);
        }
        let clamped = item.requested_ttl_ms.min(ttl_cap);
        let granted_ttl_ms = clamped
            .checked_sub(entry.policy.rtt_safety_margin_ms)
            .filter(|&ttl| ttl > 0)
            .ok_or(LeaseError::TtlExhaustedByRttMargin {
                clamped_ttl_ms: clamped,
                rtt_safety_margin_ms: entry.policy.rtt_safety_margin_ms,
            })?;

        let next_epoch = entry.fence.peek_next_epoch()?;
        let new_grant = LeaseGrant {
            version: LEASE_WIRE_VERSION,
            lease_id: entry.token.grant.lease_id,
            domain: entry.token.grant.domain,
            resource_id: entry.token.grant.resource_id.clone(),
            scope_id: entry.token.grant.scope_id.clone(),
            scope_digest: entry.token.grant.scope_digest,
            issuer_pk: entry.token.grant.issuer_pk,
            holder_pk: entry.token.grant.holder_pk,
            epoch: next_epoch,
            granted_ttl_ms,
            renewable: entry.token.grant.renewable,
            max_renew_ttl_ms: entry.token.grant.max_renew_ttl_ms,
            renewer_delegate_pk: entry.token.grant.renewer_delegate_pk,
        };
        let new_token = LeaseToken::sign(new_grant, issuer_key)?;
        let new_window = entry.window.renew_window(granted_ttl_ms, now_mono_ms)?;

        // Commit atomically only after every validation and signing step succeeded.
        for (digest, win) in pending_delegate_windows {
            entry.seen_delegates.entry(digest).or_insert(win);
        }
        entry.fence.advance_to(next_epoch)?;
        entry.token = new_token.clone();
        entry.window = new_window;
        Ok((new_token, new_window))
    }

    /// Explicitly cancel a lease idempotently and return a signed [`LeaseCancelled`] audit record.
    ///
    /// Only the lease issuer or holder (`actor_pk`) may cancel; renewal delegates
    /// and outsiders are rejected with [`LeaseError::UnauthorizedCancel`].
    /// Repeat cancellations return the exact identical signed [`LeaseCancelled`]
    /// without advancing the epoch again. Cancellation at `u64::MAX` still
    /// succeeds cleanly (keeping `final_epoch = u64::MAX`) so a saturated lease
    /// can never become uncancellable.
    pub fn cancel(
        &mut self,
        lease_id: LeaseId,
        actor_pk: [u8; 32],
        reason: Option<String>,
        issuer_key: &SigningKey,
    ) -> Result<LeaseCancelled, LeaseError> {
        if issuer_key.verifying_key().to_bytes() != self.issuer_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }
        let _ = verify_lease_public_key(&actor_pk, "actor_pk")?;
        if let Some(ref text) = reason {
            check_bounded_label(text, "reason", MAX_CANCEL_REASON_BYTES)?;
        }

        let entry = self
            .entries
            .get_mut(&lease_id)
            .ok_or(LeaseError::LeaseNotFound { lease_id })?;

        if actor_pk != entry.token.grant.issuer_pk && actor_pk != entry.token.grant.holder_pk {
            return Err(LeaseError::UnauthorizedCancel { lease_id });
        }

        if let LeaseEntryStatus::Cancelled(existing) = &entry.status {
            return Ok((**existing).clone());
        }

        let final_epoch = if entry.fence.active_epoch() == u64::MAX {
            u64::MAX
        } else {
            entry.fence.peek_next_epoch()?
        };

        let record = LeaseCancelledRecord {
            version: LEASE_WIRE_VERSION,
            lease_id: entry.token.grant.lease_id,
            domain: entry.token.grant.domain,
            resource_id: entry.token.grant.resource_id.clone(),
            issuer_pk: entry.token.grant.issuer_pk,
            holder_pk: entry.token.grant.holder_pk,
            cancelled_by_pk: self.issuer_pk,
            final_epoch,
            reason,
        };
        let cancelled = LeaseCancelled::sign(record, issuer_key)?;

        if entry.fence.active_epoch() < final_epoch {
            entry.fence.advance_to(final_epoch)?;
        }
        entry.seen_delegates.clear();
        entry.status = LeaseEntryStatus::Cancelled(Box::new(cancelled.clone()));
        Ok(cancelled)
    }

    /// Cancel a bounded batch of leases (`<= MAX_RENEW_BATCH_SIZE`).
    pub fn cancel_all(
        &mut self,
        lease_ids: &[LeaseId],
        actor_pk: [u8; 32],
        reason: Option<&str>,
        issuer_key: &SigningKey,
    ) -> Result<Vec<CancelBatchOutcome>, LeaseError> {
        if lease_ids.len() > MAX_RENEW_BATCH_SIZE {
            return Err(LeaseError::RenewBatchTooLarge {
                len: lease_ids.len(),
                max: MAX_RENEW_BATCH_SIZE,
            });
        }
        if issuer_key.verifying_key().to_bytes() != self.issuer_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }
        let _ = verify_lease_public_key(&actor_pk, "actor_pk")?;
        if let Some(text) = reason {
            check_bounded_label(text, "reason", MAX_CANCEL_REASON_BYTES)?;
        }

        let mut results = Vec::with_capacity(lease_ids.len());
        for &lease_id in lease_ids {
            let outcome = self.cancel(lease_id, actor_pk, reason.map(str::to_owned), issuer_key);
            results.push((lease_id, outcome));
        }
        Ok(results)
    }

    /// Returns `true` iff `lease_id` exists, is active, and is unexpired at `now_mono_ms`.
    pub fn is_active(&self, lease_id: LeaseId, now_mono_ms: u64) -> bool {
        let Some(entry) = self.entries.get(&lease_id) else {
            return false;
        };
        matches!(entry.status, LeaseEntryStatus::Active) && entry.window.is_active_at(now_mono_ms)
    }

    /// Enforce full access checks (existence, cancellation, monotonic clock,
    /// expiry, and epoch fence) for an operation presenting `presented_epoch`.
    pub fn check_access(
        &self,
        lease_id: LeaseId,
        presented_epoch: u64,
        now_mono_ms: u64,
    ) -> Result<(), LeaseError> {
        let entry = self
            .entries
            .get(&lease_id)
            .ok_or(LeaseError::LeaseNotFound { lease_id })?;
        match &entry.status {
            LeaseEntryStatus::Cancelled(cancelled) => Err(LeaseError::LeaseAlreadyCancelled {
                lease_id,
                final_epoch: cancelled.record.final_epoch,
            }),
            LeaseEntryStatus::Expired { .. } => Err(LeaseError::LeaseExpired {
                lease_id,
                deadline_mono_ms: entry.window.deadline_mono_ms,
                now_mono_ms,
            }),
            LeaseEntryStatus::Active => {
                if now_mono_ms < entry.window.granted_at_mono_ms {
                    return Err(LeaseError::MonotonicClockRegression {
                        anchor_mono_ms: entry.window.granted_at_mono_ms,
                        now_mono_ms,
                    });
                }
                if entry.window.is_expired(now_mono_ms) {
                    return Err(LeaseError::LeaseExpired {
                        lease_id,
                        deadline_mono_ms: entry.window.deadline_mono_ms,
                        now_mono_ms,
                    });
                }
                entry.fence.check_epoch(presented_epoch)
            }
        }
    }

    /// Sweep all active entries expired at `now_mono_ms` into `Expired` state,
    /// clearing delegate caches while preserving monotonic fence epochs.
    pub fn mark_expired(&mut self, now_mono_ms: u64) -> Vec<LeaseId> {
        let mut expired_ids = Vec::new();
        for (&lease_id, entry) in &mut self.entries {
            if matches!(entry.status, LeaseEntryStatus::Active)
                && entry.window.is_expired(now_mono_ms)
            {
                entry.status = LeaseEntryStatus::Expired {
                    final_epoch: entry.fence.active_epoch(),
                };
                entry.seen_delegates.clear();
                expired_ids.push(lease_id);
            }
        }
        expired_ids
    }

    /// Inspect the current [`LeaseFence`] for `lease_id`.
    pub fn active_fence(&self, lease_id: LeaseId) -> Option<LeaseFence> {
        self.entries.get(&lease_id).map(|entry| entry.fence)
    }

    /// Inspect the latest signed [`LeaseToken`] stored for `lease_id`.
    pub fn get_token(&self, lease_id: LeaseId) -> Option<&LeaseToken> {
        self.entries.get(&lease_id).map(|entry| &entry.token)
    }

    /// Inspect a deterministic snapshot of `lease_id` at `now_mono_ms`.
    ///
    /// This method is read-only and advisory. For an active entry queried with
    /// a regressed clock (`now_mono_ms < window.granted_at_mono_ms`), `status`
    /// still reports [`LeaseLifecycleState::Active`] with `remaining_ms`
    /// clamped to `granted_ttl_ms` (via [`LocalLeaseWindow::remaining_ms`]),
    /// whereas [`Self::is_active`] returns `false` and [`Self::check_access`]
    /// fails closed with [`LeaseError::MonotonicClockRegression`]. Once
    /// [`Self::mark_expired`] or [`Self::cancel`] transitions an entry out of
    /// `Active`, `status` permanently reports `Expired` or `Cancelled` with
    /// `remaining_ms == 0` regardless of `now_mono_ms`.
    pub fn status(&self, lease_id: LeaseId, now_mono_ms: u64) -> Option<LeaseStateSnapshot> {
        let entry = self.entries.get(&lease_id)?;
        let (state, remaining_ms) = match &entry.status {
            LeaseEntryStatus::Cancelled(cancelled) => (
                LeaseLifecycleState::Cancelled {
                    final_epoch: cancelled.record.final_epoch,
                },
                0,
            ),
            LeaseEntryStatus::Expired { final_epoch } => (
                LeaseLifecycleState::Expired {
                    final_epoch: *final_epoch,
                },
                0,
            ),
            LeaseEntryStatus::Active => {
                if entry.window.is_expired(now_mono_ms) {
                    (
                        LeaseLifecycleState::Expired {
                            final_epoch: entry.fence.active_epoch(),
                        },
                        0,
                    )
                } else {
                    (
                        LeaseLifecycleState::Active,
                        entry.window.remaining_ms(now_mono_ms),
                    )
                }
            }
        };
        Some(LeaseStateSnapshot {
            lease_id,
            domain: entry.token.grant.domain,
            state,
            active_epoch: entry.fence.active_epoch(),
            remaining_ms,
        })
    }
}

const fn check_entry_active_for_renewal(
    entry: &LeaseMapEntry,
    now_mono_ms: u64,
) -> Result<(), LeaseError> {
    let lease_id = entry.token.grant.lease_id;
    match &entry.status {
        LeaseEntryStatus::Cancelled(cancelled) => Err(LeaseError::LeaseAlreadyCancelled {
            lease_id,
            final_epoch: cancelled.record.final_epoch,
        }),
        LeaseEntryStatus::Expired { .. } => Err(LeaseError::LeaseExpired {
            lease_id,
            deadline_mono_ms: entry.window.deadline_mono_ms,
            now_mono_ms,
        }),
        LeaseEntryStatus::Active => {
            if now_mono_ms < entry.window.granted_at_mono_ms {
                return Err(LeaseError::MonotonicClockRegression {
                    anchor_mono_ms: entry.window.granted_at_mono_ms,
                    now_mono_ms,
                });
            }
            if entry.window.is_expired(now_mono_ms) {
                return Err(LeaseError::LeaseExpired {
                    lease_id,
                    deadline_mono_ms: entry.window.deadline_mono_ms,
                    now_mono_ms,
                });
            }
            Ok(())
        }
    }
}

/// Validate every link in `chain` against `entry.seen_delegates` without mutating
/// `entry`, returning the new `(digest, LocalLeaseWindow)` pairs to anchor if all
/// checks succeed.
fn plan_delegate_windows(
    entry: &LeaseMapEntry,
    chain: &[LeaseRenewalDelegate],
    now_mono_ms: u64,
) -> Result<Vec<([u8; 32], LocalLeaseWindow)>, LeaseError> {
    let mut new_windows: Vec<([u8; 32], LocalLeaseWindow)> = Vec::new();
    let mut pending_digests = BTreeSet::new();
    let mut parent_deadline: Option<u64> = None;

    for link in chain {
        let digest = link.delegate_digest()?;
        if let Some(existing_window) = entry.seen_delegates.get(&digest) {
            if now_mono_ms < existing_window.granted_at_mono_ms {
                return Err(LeaseError::MonotonicClockRegression {
                    anchor_mono_ms: existing_window.granted_at_mono_ms,
                    now_mono_ms,
                });
            }
            if existing_window.is_expired(now_mono_ms) {
                return Err(LeaseError::DelegateExpired {
                    deadline_mono_ms: existing_window.deadline_mono_ms,
                    now_mono_ms,
                });
            }
            parent_deadline = Some(match parent_deadline {
                Some(pd) => pd.min(existing_window.deadline_mono_ms),
                None => existing_window.deadline_mono_ms,
            });
        } else if pending_digests.insert(digest) {
            let effective_ttl_ms = match parent_deadline {
                Some(pd) => link
                    .spec
                    .delegate_ttl_ms
                    .min(pd.saturating_sub(now_mono_ms)),
                None => link.spec.delegate_ttl_ms,
            };
            let win = LocalLeaseWindow::new(now_mono_ms, effective_ttl_ms)?;
            parent_deadline = Some(match parent_deadline {
                Some(pd) => pd.min(win.deadline_mono_ms),
                None => win.deadline_mono_ms,
            });
            new_windows.push((digest, win));
        }
    }

    if entry.seen_delegates.len() + new_windows.len() > MAX_DELEGATES_PER_LEASE {
        return Err(LeaseError::TooManyDelegates {
            max: MAX_DELEGATES_PER_LEASE,
        });
    }

    Ok(new_windows)
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::super::{
        LeaseDomain, LeaseError, LeaseId, LeaseNegotiationPolicy, LeaseRenewalDelegate,
        LeaseRequest,
    };
    use super::LeaseMap;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn sample_req(holder_pk: [u8; 32]) -> LeaseRequest {
        LeaseRequest {
            lease_id: LeaseId([3u8; 16]),
            domain: LeaseDomain::Capability,
            resource_id: "res-map".to_owned(),
            scope_id: "scope-map".to_owned(),
            scope_digest: [5u8; 32],
            holder_pk,
            requested_ttl_ms: 60_000,
            renewable: true,
            renewer_delegate_pk: None,
        }
    }

    #[test]
    fn register_delegate_rejects_when_renewal_policy_disables_renewal() {
        let issuer = key(31);
        let holder = key(32);
        let relay = key(33);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let relay_pk = relay.verifying_key().to_bytes();

        let mut map = LeaseMap::new(issuer_pk).unwrap();
        let policy = LeaseNegotiationPolicy {
            max_ttl_ms: 60_000,
            max_renew_ttl_ms: 30_000,
            allow_renewal: true,
            allow_delegated_renewal: true,
            rtt_safety_margin_ms: 0,
        };
        let (tok, _) = map
            .issue(&sample_req(holder_pk), policy, 2, 1_000, &issuer)
            .unwrap();
        let d1 = LeaseRenewalDelegate::sign_root(&tok, relay_pk, 10_000, 10_000, &holder).unwrap();

        // Simulate a lease whose policy disables renewal (allow_renewal = false)
        // while leaving allow_delegated_renewal = true.
        if let Some(entry) = map.entries.get_mut(&tok.lease_id()) {
            entry.policy.allow_renewal = false;
        }
        assert_eq!(
            map.register_delegate(std::slice::from_ref(&d1), 1_500),
            Err(LeaseError::LeaseNotRenewable {
                lease_id: tok.lease_id(),
            })
        );
        assert!(map.entries[&tok.lease_id()].seen_delegates.is_empty());
    }

    #[test]
    fn child_delegate_window_is_clamped_to_parent_anchored_deadline() {
        let issuer = key(41);
        let holder = key(42);
        let relay1 = key(43);
        let relay2 = key(44);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let relay1_pk = relay1.verifying_key().to_bytes();
        let relay2_pk = relay2.verifying_key().to_bytes();

        let mut map = LeaseMap::new(issuer_pk).unwrap();
        let policy = LeaseNegotiationPolicy {
            max_ttl_ms: 60_000,
            max_renew_ttl_ms: 30_000,
            allow_renewal: true,
            allow_delegated_renewal: true,
            rtt_safety_margin_ms: 0,
        };
        let (tok, _) = map
            .issue(&sample_req(holder_pk), policy, 2, 1_000, &issuer)
            .unwrap();

        // Anchor parent d1 at t = 1_000 with delegate_ttl_ms = 10_000 -> deadline 11_000.
        let d1 = LeaseRenewalDelegate::sign_root(&tok, relay1_pk, 20_000, 10_000, &holder).unwrap();
        let d1_digest = map
            .register_delegate(std::slice::from_ref(&d1), 1_000)
            .unwrap();

        // Present child d2 (delegate_ttl_ms = 8_000) at t = 9_000.
        // Without parent-deadline clamping, d2 would be anchored to 17_000 > parent's 11_000.
        let d2 = d1.attenuate(relay2_pk, 10_000, 8_000, 2, &relay1).unwrap();
        let d2_digest = map.register_delegate(&[d1, d2], 9_000).unwrap();

        let entry = &map.entries[&tok.lease_id()];
        assert_eq!(entry.seen_delegates[&d1_digest].deadline_mono_ms, 11_000);
        assert_eq!(entry.seen_delegates[&d2_digest].deadline_mono_ms, 11_000);
        assert_eq!(entry.seen_delegates[&d2_digest].granted_ttl_ms, 2_000);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn test_renew_batch_and_authority_json_roundtrip_and_rejects_unknown_fields() {
        let req = RenewBatchRequest {
            entries: vec![RenewEntryRequest {
                lease_id: LeaseId([1u8; 16]),
                requested_ttl_ms: 5_000,
                authority: RenewalAuthority::Direct {
                    requester_pk: [2u8; 32],
                },
            }],
        };
        let value = serde_json::to_value(&req).unwrap();
        let roundtrip: RenewBatchRequest = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(roundtrip, req);

        let mut outer = value;
        outer
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<RenewBatchRequest>(outer).unwrap_err();
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );

        let mut auth = serde_json::to_value(&req.entries[0].authority).unwrap();
        auth.as_object_mut()
            .unwrap()
            .get_mut("Direct")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let err_auth = serde_json::from_value::<RenewalAuthority>(auth).unwrap_err();
        assert!(
            err_auth.to_string().contains("unknown field"),
            "unexpected auth error: {err_auth}"
        );
    }

    #[test]
    fn test_lease_snapshot_and_state_reject_unknown_fields() {
        let snap = LeaseStateSnapshot {
            lease_id: LeaseId([9u8; 16]),
            domain: LeaseDomain::Capability,
            state: LeaseLifecycleState::Expired { final_epoch: 3 },
            active_epoch: 3,
            remaining_ms: 0,
        };
        let mut value = serde_json::to_value(&snap).unwrap();
        let roundtrip: LeaseStateSnapshot = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(roundtrip, snap);

        value
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<LeaseStateSnapshot>(value).unwrap_err();
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );

        let err_entry =
            serde_json::from_str::<RenewEntryRequest>(r#"{"injected":true}"#).unwrap_err();
        assert!(
            err_entry.to_string().contains("unknown field"),
            "unexpected entry error: {err_entry}"
        );

        let err_state = serde_json::from_str::<LeaseLifecycleState>(
            r#"{"Expired":{"final_epoch":1,"injected":true}}"#,
        )
        .unwrap_err();
        assert!(
            err_state.to_string().contains("unknown field"),
            "unexpected state error: {err_state}"
        );
    }
}
