//! One foreground scheduler for a whole, explicitly shared journal.
//! Each attempt finishes before a route change takes effect. Changing
//! networks never fabricates a receipt for the new destination.

use std::time::Duration;

use anyhow::{Result, bail, ensure};
use id_core::connectivity::{DIAL_TIMEOUT, connect};
use id_events::event_store::sync::ALPN;
use id_events::pull_policy::PullGate;
use iroh::{Endpoint, EndpointAddr, EndpointId};
use tokio::sync::watch;
use tokio::time::{Instant, timeout};

use crate::{ClientJournal, RoutedSyncReport};

/// The caller grants permission to receive this *entire* journal.
/// Use a dedicated journal per share scope.
#[derive(Clone, Debug, Default)]
pub enum JournalMode {
    /// No outbound sync or timer. Wait for an explicit policy change.
    Paused,
    /// Try the primary only. During an outage keep edits local.
    #[default]
    PrimaryOnly,
    /// Try the primary first, with one designated fallback after dial timeout.
    Automatic(EndpointAddr),
    /// Sync exclusively with this designated replica.
    PeerOnly(EndpointAddr),
}

/// Replace the plan on foregrounding, network changes or user choice.
/// The watch channel coalesces changes made during an exchange.
#[derive(Clone, Debug)]
pub struct JournalPlan {
    /// Caller-provided revision for ignoring outdated UI responses.
    pub revision: u64,
    /// Local network endpoint.
    pub endpoint: Endpoint,
    /// Authorized server.
    pub primary: EndpointAddr,
    /// Which destinations the caller permits.
    pub mode: JournalMode,
}

/// Outcome at an acknowledged session boundary.
#[derive(Clone, Debug)]
pub struct JournalUpdate {
    /// Revision of the plan that actually ran.
    pub revision: u64,
    /// Server for which pending receipts should be displayed.
    pub primary: EndpointId,
    /// Empty while paused or when the server dial expired without a peer.
    pub delivery: Option<RoutedSyncReport>,
    /// Time spent dialing and reconciling this attempt.
    pub elapsed: Duration,
    /// Number of timer-driven wakeups since this supervisor started.
    pub timer_wakes: u64,
    /// Next planned probe delay. None while paused.
    pub next: Option<Duration>,
}

#[derive(Default)]
struct Backoff {
    failures: u8,
    recovered_once: bool,
}

impl Backoff {
    // Keep the penalty through one successful probe so a flapping
    // primary cannot immediately return to the shortest interval.
    fn delay(&mut self, primary_clean: bool, base: Duration, jitter: u32) -> Duration {
        if primary_clean {
            if self.recovered_once {
                self.failures = 0;
            }
            self.recovered_once = true;
        } else {
            self.recovered_once = false;
            self.failures = self.failures.saturating_add(1).min(7);
        }
        let delay = base.saturating_mul(1 << self.failures);
        (delay + delay / 100 * jitter.min(25)).min(Duration::from_secs(30))
    }
}

impl ClientJournal {
    /// Run a single sync loop until the control channel closes or sync fails.
    /// Use a fresh plan revision for every network or policy change. Wait
    /// for that revision's update before treating a mode change as complete.
    /// Drop the plan sender to stop after the current attempt. An exchange
    /// already in progress may finish on its original destination.
    ///
    /// # Errors
    ///
    /// Returns on refusal, explicit connection error, changed membership,
    /// ambiguous route, invalid timing or concurrent supervisor. Restart
    /// only after checking authorization. Never retry an unknown write by
    /// creating another event. A new session reconciles the original IDs.
    pub async fn supervise(
        &self,
        mut plans: watch::Receiver<JournalPlan>,
        updates: watch::Sender<Option<JournalUpdate>>,
        gate: &PullGate,
        dial_budget: Duration,
        interval: Duration,
    ) -> Result<()> {
        let _owner = self
            .supervisor
            .try_lock()
            .map_err(|_| anyhow::anyhow!("journal already has a supervisor"))?;
        ensure!(
            !dial_budget.is_zero() && dial_budget < DIAL_TIMEOUT,
            "invalid primary dial budget"
        );
        ensure!(
            (Duration::from_millis(100)..=Duration::from_secs(30)).contains(&interval),
            "invalid probe interval"
        );
        let mut backoff = Backoff::default();
        let mut timer_wakes: u64 = 0;
        loop {
            if plans.has_changed().is_err() || updates.is_closed() {
                return Ok(());
            }
            let plan = plans.borrow_and_update().clone();
            let start = Instant::now();
            let delivery = self.attempt(&plan, gate, dial_budget).await?;
            let next = match plan.mode {
                JournalMode::Paused => None,
                JournalMode::PeerOnly(_) => Some(interval),
                _ => {
                    let healthy = delivery.as_ref().is_some_and(|report| {
                        report.destination == plan.primary.id && report.sync.clean
                    });
                    Some(backoff.delay(healthy, interval, rand::random_range(0..=25)))
                }
            };
            let update = JournalUpdate {
                revision: plan.revision,
                primary: plan.primary.id,
                delivery,
                elapsed: start.elapsed(),
                timer_wakes,
                next,
            };
            if updates.send(Some(update)).is_err() {
                return Ok(());
            }
            // The only timer belongs to this loop. There is no backlog
            // of missed ticks when a slow connection or sleep resumes.
            match next {
                None => {
                    if plans.changed().await.is_err() {
                        return Ok(());
                    }
                }
                Some(delay) => match timeout(delay, plans.changed()).await {
                    Ok(Err(_)) => return Ok(()),
                    Ok(Ok(())) => {}
                    Err(_) => timer_wakes = timer_wakes.saturating_add(1),
                },
            }
        }
    }

    async fn attempt(
        &self,
        plan: &JournalPlan,
        gate: &PullGate,
        budget: Duration,
    ) -> Result<Option<RoutedSyncReport>> {
        let endpoint = &plan.endpoint;
        let primary = &plan.primary;
        let (target, first, fell_back) = match &plan.mode {
            JournalMode::Paused => return Ok(None),
            JournalMode::PeerOnly(peer) => (peer, None, false),
            JournalMode::PrimaryOnly | JournalMode::Automatic(_) => {
                if let JournalMode::Automatic(peer) = &plan.mode {
                    ensure!(
                        primary.id != peer.id,
                        "fallback must be an independent replica"
                    );
                    ensure!(gate.admits(&peer.id), "fallback permission changed");
                }
                ensure!(gate.admits(&primary.id), "primary permission changed");
                match timeout(budget, connect(endpoint, primary.clone(), ALPN)).await {
                    Ok(conn) => (primary, Some(conn?), false),
                    Err(_) => match &plan.mode {
                        JournalMode::Automatic(peer) => (peer, None, true),
                        _ => return Ok(None),
                    },
                }
            }
        };
        if !gate.admits(&target.id) {
            bail!("target permission changed");
        }
        let sync = self
            .reconnect_inner(endpoint, target.clone(), gate, 4, first)
            .await?;
        Ok(Some(RoutedSyncReport {
            destination: target.id,
            fell_back,
            sync,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_backoff_caps_jitter_and_requires_two_clean_probes_to_reset() {
        let base = Duration::from_secs(1);
        let mut clock = Duration::ZERO;
        let mut backoff = Backoff::default();
        for (success, jitter, elapsed_ms) in [
            (false, 25, 2500),
            (true, 0, 4500),
            (false, 0, 8500),
            (true, 0, 12500),
            (true, 0, 13500),
        ] {
            clock += backoff.delay(success, base, jitter);
            assert_eq!(clock.as_millis(), elapsed_ms);
        }
        for _ in 0..20 {
            clock += backoff.delay(false, base, 25);
        }
        assert_eq!(backoff.delay(false, base, 25), Duration::from_secs(30));
    }
}
