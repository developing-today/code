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

impl JournalMode {
    /// True when outbound sync and periodic probing are paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        matches!(self, Self::Paused)
    }

    /// True when the mode dials the primary server (`PrimaryOnly` or `Automatic`).
    #[must_use]
    pub const fn uses_primary(&self) -> bool {
        matches!(self, Self::PrimaryOnly | Self::Automatic(_))
    }

    /// Designated fallback peer when in [`JournalMode::Automatic`].
    #[must_use]
    pub const fn fallback_peer(&self) -> Option<&EndpointAddr> {
        match self {
            Self::Automatic(addr) => Some(addr),
            Self::Paused | Self::PrimaryOnly | Self::PeerOnly(_) => None,
        }
    }

    /// Exclusive replica address when in [`JournalMode::PeerOnly`].
    #[must_use]
    pub const fn peer_only(&self) -> Option<&EndpointAddr> {
        match self {
            Self::PeerOnly(addr) => Some(addr),
            Self::Paused | Self::PrimaryOnly | Self::Automatic(_) => None,
        }
    }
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

impl JournalUpdate {
    /// True when the supervisor has no next probe scheduled.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.next.is_none()
    }

    /// True when this update delivered a clean session with the primary server.
    #[must_use]
    pub fn is_primary_clean(&self) -> bool {
        self.delivery
            .as_ref()
            .is_some_and(|report| report.destination == self.primary && report.sync.clean)
    }

    /// True when this update fell back from the primary server to a peer replica.
    #[must_use]
    pub fn fell_back(&self) -> bool {
        self.delivery
            .as_ref()
            .is_some_and(|report| report.fell_back)
    }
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

    #[test]
    fn journal_mode_predicates_and_peer_accessors() {
        let peer_id = iroh::SecretKey::from_bytes(&[7u8; 32]).public();
        let peer_addr = EndpointAddr::from_parts(peer_id, std::iter::empty());

        let paused = JournalMode::Paused;
        assert!(paused.is_paused());
        assert!(!paused.uses_primary());
        assert!(paused.fallback_peer().is_none());
        assert!(paused.peer_only().is_none());

        let primary = JournalMode::PrimaryOnly;
        assert!(!primary.is_paused());
        assert!(primary.uses_primary());
        assert!(primary.fallback_peer().is_none());
        assert!(primary.peer_only().is_none());

        let automatic = JournalMode::Automatic(peer_addr.clone());
        assert!(!automatic.is_paused());
        assert!(automatic.uses_primary());
        assert_eq!(automatic.fallback_peer().map(|a| a.id), Some(peer_id));
        assert!(automatic.peer_only().is_none());

        let peer_only = JournalMode::PeerOnly(peer_addr);
        assert!(!peer_only.is_paused());
        assert!(!peer_only.uses_primary());
        assert!(peer_only.fallback_peer().is_none());
        assert_eq!(peer_only.peer_only().map(|a| a.id), Some(peer_id));
    }

    #[test]
    fn journal_update_predicates_distinguish_paused_clean_and_fallback() {
        let primary_id = iroh::SecretKey::from_bytes(&[1u8; 32]).public();
        let peer_id = iroh::SecretKey::from_bytes(&[2u8; 32]).public();

        let paused = JournalUpdate {
            revision: 1,
            primary: primary_id,
            delivery: None,
            elapsed: Duration::ZERO,
            timer_wakes: 0,
            next: None,
        };
        assert!(paused.is_paused());
        assert!(!paused.is_primary_clean());
        assert!(!paused.fell_back());

        let clean_primary = JournalUpdate {
            revision: 2,
            primary: primary_id,
            delivery: Some(RoutedSyncReport {
                destination: primary_id,
                fell_back: false,
                sync: crate::journal::SyncReport {
                    sessions: 1,
                    sent: 1,
                    received: 0,
                    clean: true,
                },
            }),
            elapsed: Duration::from_millis(20),
            timer_wakes: 1,
            next: Some(Duration::from_secs(5)),
        };
        assert!(!clean_primary.is_paused());
        assert!(clean_primary.is_primary_clean());
        assert!(!clean_primary.fell_back());

        let fallback = JournalUpdate {
            revision: 3,
            primary: primary_id,
            delivery: Some(RoutedSyncReport {
                destination: peer_id,
                fell_back: true,
                sync: crate::journal::SyncReport {
                    sessions: 1,
                    sent: 0,
                    received: 1,
                    clean: true,
                },
            }),
            elapsed: Duration::from_millis(50),
            timer_wakes: 2,
            next: Some(Duration::from_secs(5)),
        };
        assert!(!fallback.is_paused());
        assert!(!fallback.is_primary_clean());
        assert!(fallback.fell_back());
    }
}
