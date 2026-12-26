//! Local admission accounting for one receiving share (#5800 §5).
//!
//! Pass measurements of a whole verified chunk or update, not a claimed remote
//! total. On pause the caller keeps its last committed position. This helper
//! does not parse a stream, persist a position, or implement resume.

use id_caps::revocation_freshness::FreshnessRefusal;

/// Which local cap would be exceeded by the next complete unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceivePause {
    /// The next unit would exceed the remaining object allowance.
    ObjectLimit,
    /// The next unit would exceed the remaining byte allowance.
    ByteLimit,
}

impl ReceivePause {
    /// A stable machine code for the pause reason.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::ObjectLimit => "object_limit",
            Self::ByteLimit => "byte_limit",
        }
    }
}

/// Zero-allocation fixed-size counters for receive-budget pauses and
/// policy-view freshness refusals observed during snapshot chunk sync.
///
/// Structured debug logs key every event by [`ReceivePause::code`] or
/// [`FreshnessRefusal::code`] (reused directly from `id-caps`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReceiveHeadroomMetrics {
    /// Count of [`ReceivePause::ObjectLimit`] pauses.
    pub object_limit: u64,
    /// Count of [`ReceivePause::ByteLimit`] pauses.
    pub byte_limit: u64,
    /// Count of [`FreshnessRefusal::NeverConfirmed`] refusals.
    pub policy_view_never_confirmed: u64,
    /// Count of [`FreshnessRefusal::Stale`] refusals.
    pub policy_view_stale: u64,
    /// Count of [`FreshnessRefusal::ConfirmedInFuture`] refusals.
    pub policy_view_confirmed_in_future: u64,
    /// Count of [`FreshnessRefusal::Behind`] refusals.
    pub policy_view_behind_required: u64,
    /// Count of [`FreshnessRefusal::Diverged`] refusals.
    pub policy_view_diverged: u64,
}

impl ReceiveHeadroomMetrics {
    /// Creates zeroed headroom and refusal counters.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            object_limit: 0,
            byte_limit: 0,
            policy_view_never_confirmed: 0,
            policy_view_stale: 0,
            policy_view_confirmed_in_future: 0,
            policy_view_behind_required: 0,
            policy_view_diverged: 0,
        }
    }

    /// Record a [`ReceivePause`] and emit a structured `tracing::debug!` event
    /// keyed by [`ReceivePause::code`].
    pub fn record_receive_pause(&mut self, pause: &ReceivePause) {
        let slot = match pause {
            ReceivePause::ObjectLimit => &mut self.object_limit,
            ReceivePause::ByteLimit => &mut self.byte_limit,
        };
        *slot = slot.saturating_add(1);
        tracing::debug!(code = pause.code(), count = *slot, "receive pause recorded");
    }

    /// Record a [`ReceivePause`] along with the budget's remaining headroom.
    pub fn record_receive_pause_with_headroom(
        &mut self,
        pause: &ReceivePause,
        budget: &ReceiveBudget,
    ) {
        let slot = match pause {
            ReceivePause::ObjectLimit => &mut self.object_limit,
            ReceivePause::ByteLimit => &mut self.byte_limit,
        };
        *slot = slot.saturating_add(1);
        tracing::debug!(
            code = pause.code(),
            count = *slot,
            remaining_objects = budget.remaining_objects(),
            remaining_bytes = budget.remaining_bytes(),
            "receive pause recorded"
        );
    }

    /// Record a [`FreshnessRefusal`] and emit a structured `tracing::debug!`
    /// event keyed by [`FreshnessRefusal::code`].
    pub fn record_freshness_refusal(&mut self, refusal: &FreshnessRefusal) {
        let slot = match refusal {
            FreshnessRefusal::NeverConfirmed => &mut self.policy_view_never_confirmed,
            FreshnessRefusal::Stale { .. } => &mut self.policy_view_stale,
            FreshnessRefusal::ConfirmedInFuture { .. } => &mut self.policy_view_confirmed_in_future,
            FreshnessRefusal::Behind { .. } => &mut self.policy_view_behind_required,
            FreshnessRefusal::Diverged { .. } => &mut self.policy_view_diverged,
        };
        *slot = slot.saturating_add(1);
        tracing::debug!(
            code = refusal.code(),
            count = *slot,
            "receive freshness refusal recorded"
        );
    }

    /// Return a value snapshot of the counters without allocation.
    #[must_use]
    pub const fn snapshot(&self) -> Self {
        *self
    }

    /// Return the recorded count for a given [`ReceivePause`].
    #[must_use]
    pub const fn receive_pause_count(&self, pause: ReceivePause) -> u64 {
        match pause {
            ReceivePause::ObjectLimit => self.object_limit,
            ReceivePause::ByteLimit => self.byte_limit,
        }
    }

    /// Return the recorded count for a given [`FreshnessRefusal`].
    #[must_use]
    pub const fn freshness_refusal_count(&self, refusal: &FreshnessRefusal) -> u64 {
        match refusal {
            FreshnessRefusal::NeverConfirmed => self.policy_view_never_confirmed,
            FreshnessRefusal::Stale { .. } => self.policy_view_stale,
            FreshnessRefusal::ConfirmedInFuture { .. } => self.policy_view_confirmed_in_future,
            FreshnessRefusal::Behind { .. } => self.policy_view_behind_required,
            FreshnessRefusal::Diverged { .. } => self.policy_view_diverged,
        }
    }

    /// Total receive-budget pauses across both dimensions.
    #[must_use]
    pub const fn total_pauses(&self) -> u64 {
        self.object_limit.saturating_add(self.byte_limit)
    }

    /// Total freshness refusals across all five [`FreshnessRefusal`] codes.
    #[must_use]
    pub const fn total_freshness_refusals(&self) -> u64 {
        self.policy_view_never_confirmed
            .saturating_add(self.policy_view_stale)
            .saturating_add(self.policy_view_confirmed_in_future)
            .saturating_add(self.policy_view_behind_required)
            .saturating_add(self.policy_view_diverged)
    }

    /// Total pauses and freshness refusals combined.
    #[must_use]
    pub const fn total_events(&self) -> u64 {
        self.total_pauses()
            .saturating_add(self.total_freshness_refusals())
    }

    /// Returns `true` if any receive pause or freshness refusal has been recorded.
    ///
    /// This is the general "did anything happen" predicate: it covers both
    /// [`ReceivePause`] pauses and [`FreshnessRefusal`] refusals, matching
    /// [`Self::total_events`].
    #[must_use]
    pub const fn has_recorded_events(&self) -> bool {
        self.total_events() > 0
    }

    /// Back-compat alias for [`Self::has_recorded_events`].
    #[must_use]
    pub const fn has_refusals(&self) -> bool {
        self.has_recorded_events()
    }

    /// Resets all counters to zero for a new telemetry interval.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

/// The locally chosen remaining allowance for one transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveBudget {
    remaining_objects: u64,
    remaining_bytes: u64,
}

impl ReceiveBudget {
    /// Creates a new receiving-side budget with the given object and byte caps.
    #[must_use]
    pub const fn new(max_objects: u64, max_bytes: u64) -> Self {
        Self {
            remaining_objects: max_objects,
            remaining_bytes: max_bytes,
        }
    }

    /// Returns the remaining object allowance for this transfer.
    #[must_use]
    pub const fn remaining_objects(&self) -> u64 {
        self.remaining_objects
    }

    /// Returns the remaining byte allowance for this transfer.
    #[must_use]
    pub const fn remaining_bytes(&self) -> u64 {
        self.remaining_bytes
    }

    /// Returns `true` when either the object or byte allowance has reached zero.
    #[must_use]
    pub const fn is_exhausted(&self) -> bool {
        self.remaining_objects == 0 || self.remaining_bytes == 0
    }

    /// Returns `true` when a unit of `(objects, bytes)` fits within both
    /// remaining allowances without mutating the budget.
    #[must_use]
    pub const fn can_accept(&self, objects: u64, bytes: u64) -> bool {
        objects <= self.remaining_objects && bytes <= self.remaining_bytes
    }

    /// Non-mutating preflight check returning the exact [`ReceivePause`]
    /// reason (object count before bytes) if the unit would exceed headroom.
    ///
    /// # Errors
    /// Returns the first exhausted dimension, object count before bytes.
    pub const fn check(&self, objects: u64, bytes: u64) -> Result<(), ReceivePause> {
        if objects > self.remaining_objects {
            return Err(ReceivePause::ObjectLimit);
        }
        if bytes > self.remaining_bytes {
            return Err(ReceivePause::ByteLimit);
        }
        Ok(())
    }

    /// Adds additional object and byte headroom with saturating arithmetic
    /// when a caller grants more budget for a resumed transfer.
    pub fn replenish(&mut self, objects: u64, bytes: u64) {
        self.remaining_objects = self.remaining_objects.saturating_add(objects);
        self.remaining_bytes = self.remaining_bytes.saturating_add(bytes);
    }

    /// Charges the complete unit or leaves the budget unchanged.
    ///
    /// An exact fit is accepted. A denied unit is neither truncated nor
    /// partially charged. The pause reason is for local use, not the wire.
    ///
    /// # Errors
    /// Returns the first exhausted dimension, object count before bytes.
    pub fn accept(&mut self, objects: u64, bytes: u64) -> Result<(), ReceivePause> {
        let remaining_objects = self
            .remaining_objects
            .checked_sub(objects)
            .ok_or(ReceivePause::ObjectLimit)?;
        let remaining_bytes = self
            .remaining_bytes
            .checked_sub(bytes)
            .ok_or(ReceivePause::ByteLimit)?;
        self.remaining_objects = remaining_objects;
        self.remaining_bytes = remaining_bytes;
        Ok(())
    }

    /// Charges the complete unit like [`Self::accept`] and records any pause
    /// with remaining headroom in `metrics`.
    ///
    /// # Errors
    /// Returns the first exhausted dimension, object count before bytes.
    pub fn accept_recorded(
        &mut self,
        objects: u64,
        bytes: u64,
        metrics: &mut ReceiveHeadroomMetrics,
    ) -> Result<(), ReceivePause> {
        if let Err(pause) = self.accept(objects, bytes) {
            metrics.record_receive_pause_with_headroom(&pause, self);
            return Err(pause);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_unit_can_use_the_exact_remaining_budget() {
        let mut budget = ReceiveBudget::new(3, 90);
        assert_eq!(budget.accept(1, 10), Ok(()));
        assert_eq!(budget.accept(2, 80), Ok(()));
        assert_eq!(budget.accept(1, 0), Err(ReceivePause::ObjectLimit));
        assert_eq!(budget.accept(0, 1), Err(ReceivePause::ByteLimit));
    }

    #[test]
    fn paused_units_do_not_spend_either_dimension() {
        let mut budget = ReceiveBudget::new(2, 40);
        let before = budget;
        assert_eq!(budget.accept(3, 10), Err(ReceivePause::ObjectLimit));
        assert_eq!(budget, before);
        assert_eq!(budget.accept(1, 41), Err(ReceivePause::ByteLimit));
        assert_eq!(budget, before);
        assert_eq!(budget.accept(2, 40), Ok(()));
    }

    #[test]
    fn extreme_values_do_not_wrap_and_reopen_capacity() {
        let mut budget = ReceiveBudget::new(u64::MAX, u64::MAX);
        assert_eq!(budget.accept(0, u64::MAX), Ok(()));
        assert_eq!(budget.accept(u64::MAX, 1), Err(ReceivePause::ByteLimit));
        assert_eq!(budget.accept(u64::MAX, 0), Ok(()));
        assert_eq!(budget, ReceiveBudget::new(0, 0));
    }

    #[test]
    fn accessors_report_remaining_headroom_and_exhaustion() {
        let mut budget = ReceiveBudget::new(3, 128);
        assert_eq!(budget.remaining_objects(), 3);
        assert_eq!(budget.remaining_bytes(), 128);
        assert!(!budget.is_exhausted());

        assert_eq!(budget.accept(1, 28), Ok(()));
        assert_eq!(budget.remaining_objects(), 2);
        assert_eq!(budget.remaining_bytes(), 100);
        assert!(!budget.is_exhausted());

        // A denied unit leaves headroom unchanged.
        assert_eq!(budget.accept(0, 101), Err(ReceivePause::ByteLimit));
        assert_eq!(budget.remaining_objects(), 2);
        assert_eq!(budget.remaining_bytes(), 100);
        assert!(!budget.is_exhausted());

        // Exhausting bytes alone marks the budget exhausted for non-empty chunks.
        assert_eq!(budget.accept(1, 100), Ok(()));
        assert_eq!(budget.remaining_objects(), 1);
        assert_eq!(budget.remaining_bytes(), 0);
        assert!(budget.is_exhausted());
    }

    #[test]
    fn receive_pause_codes_are_stable() {
        assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
    }

    #[test]
    fn headroom_metrics_track_pauses_and_freshness_refusals() {
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut budget = ReceiveBudget::new(2, 100);

        assert_eq!(
            budget.accept_recorded(3, 10, &mut metrics),
            Err(ReceivePause::ObjectLimit)
        );
        assert_eq!(
            budget.accept_recorded(1, 101, &mut metrics),
            Err(ReceivePause::ByteLimit)
        );
        metrics.record_receive_pause(&ReceivePause::ByteLimit);

        let never = FreshnessRefusal::NeverConfirmed;
        let stale = FreshnessRefusal::Stale {
            age_secs: 60,
            max_age_secs: 30,
        };
        let future = FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: 20,
            now: 10,
        };
        let behind = FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        };
        let diverged = FreshnessRefusal::Diverged { inputs: Vec::new() };

        metrics.record_freshness_refusal(&never);
        metrics.record_freshness_refusal(&stale);
        metrics.record_freshness_refusal(&stale);
        metrics.record_freshness_refusal(&future);
        metrics.record_freshness_refusal(&behind);
        metrics.record_freshness_refusal(&diverged);

        let snap = metrics.snapshot();
        assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), 1);
        assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), 2);
        assert_eq!(snap.total_pauses(), 3);

        assert_eq!(never.code(), "policy_view_never_confirmed");
        assert_eq!(snap.freshness_refusal_count(&never), 1);
        assert_eq!(snap.freshness_refusal_count(&stale), 2);
        assert_eq!(snap.freshness_refusal_count(&future), 1);
        assert_eq!(snap.freshness_refusal_count(&behind), 1);
        assert_eq!(snap.freshness_refusal_count(&diverged), 1);
        assert_eq!(snap.total_freshness_refusals(), 6);
        assert_eq!(snap.total_events(), 9);
        assert!(snap.has_refusals());

        metrics.reset();
        assert_eq!(metrics.total_events(), 0);
        assert!(!metrics.has_refusals());
    }

    #[test]
    fn preflight_check_and_replenish_preserve_invariants() {
        let mut budget = ReceiveBudget::new(2, 64);
        assert!(budget.can_accept(2, 64));
        assert_eq!(budget.check(2, 64), Ok(()));
        assert!(!budget.can_accept(3, 10));
        assert_eq!(budget.check(3, 10), Err(ReceivePause::ObjectLimit));
        assert_eq!(budget.check(1, 65), Err(ReceivePause::ByteLimit));
        // Preflight checks do not mutate headroom.
        assert_eq!(budget.remaining_objects(), 2);
        assert_eq!(budget.remaining_bytes(), 64);

        budget.replenish(3, 36);
        assert_eq!(budget.remaining_objects(), 5);
        assert_eq!(budget.remaining_bytes(), 100);
        assert!(budget.can_accept(5, 100));

        // Saturating arithmetic prevents wraparound on extreme replenish.
        budget.replenish(u64::MAX, u64::MAX);
        assert_eq!(budget.remaining_objects(), u64::MAX);
        assert_eq!(budget.remaining_bytes(), u64::MAX);
    }
}
