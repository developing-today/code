//! Transport negotiation and fallback ordering with per-peer memory (IDEA-0217, refs #23083).
//!
//! A node can reach a peer several ways: a direct iroh path, an iroh relay, WSS, HTTPS long-poll
//! or SSE. Trying them all on every connect wastes time and shows the peer a burst of probes.
//! This module decides what to try, in what order and for how long, and remembers what worked:
//!
//! - **One ordered policy.** A [`FallbackPolicy`] lists the transports in preference order. Each
//!   probe gets its own deadline, and one negotiation gets a total time budget and a most-probes
//!   count, so a dead peer costs a bounded amount.
//! - **No probing theatre.** When [`PeerMemory`] holds a fresh success for the peer, the plan is
//!   that one transport, alone. Only when it fails does the negotiation fall back to the policy
//!   order.
//! - **Failures back off per transport.** A transport that failed for a peer is skipped until its
//!   backoff, which doubles per consecutive failure up to a cap, has passed. A success clears it.
//!   If every transport is backing off, the plan still holds the single soonest-ready one, so a
//!   peer is never unreachable by bookkeeping alone.
//! - **Pure.** [`Negotiation`] holds no clock and opens no socket. The caller asks for the next
//!   probe, runs it, reports the result with the time, and records the outcome in memory.

use std::collections::BTreeMap;

/// How a negotiation orders and bounds its probes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackPolicy {
    /// Transports in preference order, by name. Duplicates are ignored after the first.
    pub order: Vec<String>,
    /// How long one probe may take, in milliseconds.
    pub probe_deadline_ms: u64,
    /// How long one negotiation may take in all, in milliseconds.
    pub total_budget_ms: u64,
    /// The most probes one negotiation makes.
    pub max_probes: usize,
    /// How long a remembered success stays fresh, in milliseconds.
    pub memory_ttl_ms: u64,
    /// The first backoff after a failure, in milliseconds. It doubles per consecutive failure.
    pub backoff_base_ms: u64,
    /// The longest backoff, in milliseconds.
    pub backoff_cap_ms: u64,
}

impl FallbackPolicy {
    fn ordered(&self) -> Vec<&str> {
        let mut seen: Vec<&str> = Vec::new();
        for name in &self.order {
            if !seen.contains(&name.as_str()) {
                seen.push(name);
            }
        }
        seen
    }

    fn backoff(&self, consecutive: u32) -> u64 {
        let shift = consecutive.saturating_sub(1).min(32);
        self.backoff_base_ms
            .saturating_mul(1_u64 << shift)
            .min(self.backoff_cap_ms)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PeerRecord {
    last_good: Option<(String, u64)>,
    failures: BTreeMap<String, (u32, u64)>,
}

/// What a node remembers about reaching each peer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeerMemory {
    peers: BTreeMap<String, PeerRecord>,
}

impl PeerMemory {
    /// An empty memory.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `transport` reached `peer` at `now`, clearing its failures.
    pub fn remember_success(&mut self, peer: &str, transport: &str, now: u64) {
        let record = self.peers.entry(peer.to_owned()).or_default();
        record.last_good = Some((transport.to_owned(), now));
        record.failures.remove(transport);
    }

    /// Records that `transport` failed to reach `peer` at `now`. A failure of the remembered
    /// transport forgets it, so the next plan falls back to the policy order.
    pub fn remember_failure(&mut self, peer: &str, transport: &str, now: u64) {
        let record = self.peers.entry(peer.to_owned()).or_default();
        let entry = record
            .failures
            .entry(transport.to_owned())
            .or_insert((0, now));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = now;
        if record
            .last_good
            .as_ref()
            .is_some_and(|(good, _)| good == transport)
        {
            record.last_good = None;
        }
    }

    /// The transport remembered for `peer`, if it is still fresh and listed in `policy`.
    #[must_use]
    pub fn fresh_success(&self, peer: &str, policy: &FallbackPolicy, now: u64) -> Option<&str> {
        let (transport, at) = self.peers.get(peer)?.last_good.as_ref()?;
        (now.saturating_sub(*at) <= policy.memory_ttl_ms
            && policy.order.iter().any(|allowed| allowed == transport))
        .then_some(transport.as_str())
    }

    /// When `transport` may be tried for `peer` again, under `policy`.
    #[must_use]
    pub fn ready_at(&self, peer: &str, transport: &str, policy: &FallbackPolicy) -> u64 {
        self.peers
            .get(peer)
            .and_then(|record| record.failures.get(transport))
            .map_or(0, |(count, at)| at.saturating_add(policy.backoff(*count)))
    }

    /// The probe order for `peer` at `now`: the fresh remembered transport alone, or the policy
    /// order without the transports still backing off, or, if all are backing off, the one that
    /// is ready soonest.
    #[must_use]
    pub fn plan(&self, peer: &str, policy: &FallbackPolicy, now: u64) -> Vec<String> {
        if let Some(transport) = self.fresh_success(peer, policy, now) {
            return vec![transport.to_owned()];
        }
        let ordered = policy.ordered();
        let ready: Vec<String> = ordered
            .iter()
            .filter(|transport| self.ready_at(peer, transport, policy) <= now)
            .map(|transport| (*transport).to_owned())
            .collect();
        if !ready.is_empty() {
            return ready;
        }
        ordered
            .iter()
            .min_by_key(|transport| self.ready_at(peer, transport, policy))
            .map(|transport| vec![(*transport).to_owned()])
            .unwrap_or_default()
    }
}

/// The next probe to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// The transport to try.
    pub transport: String,
    /// The time by which it must connect, in milliseconds on the caller's clock.
    pub deadline: u64,
}

/// How one probe ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeResult {
    /// The transport connected.
    Connected,
    /// It failed or passed its deadline.
    Failed,
}

/// Where a negotiation stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NegotiationState {
    /// There is a probe to run: call [`Negotiation::next_probe`].
    Probing,
    /// A transport connected.
    Connected(String),
    /// Every planned transport failed, or the budget or probe count ran out.
    Exhausted,
}

/// One negotiation with one peer.
#[derive(Debug, Clone)]
pub struct Negotiation {
    peer: String,
    plan: Vec<String>,
    next: usize,
    started: u64,
    probes: usize,
    policy: FallbackPolicy,
    state: NegotiationState,
    fell_back: bool,
}

impl Negotiation {
    /// Starts a negotiation with `peer` at `now`, planned from `memory`.
    #[must_use]
    pub fn start(peer: &str, policy: &FallbackPolicy, memory: &PeerMemory, now: u64) -> Self {
        let plan = memory.plan(peer, policy, now);
        let state = if plan.is_empty() || policy.max_probes == 0 {
            NegotiationState::Exhausted
        } else {
            NegotiationState::Probing
        };
        Self {
            peer: peer.to_owned(),
            plan,
            next: 0,
            started: now,
            probes: 0,
            policy: policy.clone(),
            state,
            fell_back: false,
        }
    }

    /// Where the negotiation stands.
    #[must_use]
    pub const fn state(&self) -> &NegotiationState {
        &self.state
    }

    /// The transports planned, in order.
    #[must_use]
    pub fn plan(&self) -> &[String] {
        &self.plan
    }

    /// How many probes ran.
    #[must_use]
    pub const fn probes(&self) -> usize {
        self.probes
    }

    /// The next probe at `now`, or `None` when the negotiation is over. The deadline is the
    /// probe deadline or the end of the total budget, whichever comes first.
    pub fn next_probe(&mut self, now: u64) -> Option<Probe> {
        if self.state != NegotiationState::Probing {
            return None;
        }
        let budget_end = self.started.saturating_add(self.policy.total_budget_ms);
        if now >= budget_end
            || self.probes >= self.policy.max_probes
            || self.next >= self.plan.len()
        {
            self.state = NegotiationState::Exhausted;
            return None;
        }
        let transport = self.plan[self.next].clone();
        self.next += 1;
        self.probes += 1;
        Some(Probe {
            transport,
            deadline: now
                .saturating_add(self.policy.probe_deadline_ms)
                .min(budget_end),
        })
    }

    /// Reports how `probe` ended at `now`, and records it in `memory`. A connection reported
    /// after the issued deadline counts as a failure. When a remembered transport fails, the
    /// rest of the policy order is planned behind it, once.
    pub fn report(
        &mut self,
        probe: &Probe,
        result: ProbeResult,
        now: u64,
        memory: &mut PeerMemory,
    ) {
        match result {
            ProbeResult::Connected if now <= probe.deadline => {
                memory.remember_success(&self.peer, &probe.transport, now);
                self.state = NegotiationState::Connected(probe.transport.clone());
            }
            ProbeResult::Failed | ProbeResult::Connected => {
                memory.remember_failure(&self.peer, &probe.transport, now);
                if !self.fell_back && self.plan.len() == 1 {
                    self.fell_back = true;
                    let rest = memory.plan(&self.peer, &self.policy, now);
                    self.plan
                        .extend(rest.into_iter().filter(|t| *t != probe.transport));
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn policy() -> FallbackPolicy {
        FallbackPolicy {
            order: ["iroh-direct", "iroh-relay", "wss", "https-long-poll", "wss"]
                .map(str::to_owned)
                .to_vec(),
            probe_deadline_ms: 2_000,
            total_budget_ms: 5_000,
            max_probes: 3,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 8_000,
        }
    }

    fn run(
        negotiation: &mut Negotiation,
        memory: &mut PeerMemory,
        results: &[ProbeResult],
    ) -> Vec<String> {
        let mut tried = Vec::new();
        let mut now = 0;
        for result in results {
            let Some(probe) = negotiation.next_probe(now) else {
                break;
            };
            tried.push(probe.transport.clone());
            now += 100;
            negotiation.report(&probe, *result, now, memory);
            if matches!(negotiation.state(), NegotiationState::Connected(_)) {
                break;
            }
        }
        tried
    }

    #[test]
    fn a_new_peer_follows_the_policy_order_without_duplicates() {
        let memory = PeerMemory::new();
        assert_eq!(
            memory.plan("peer", &policy(), 0),
            vec!["iroh-direct", "iroh-relay", "wss", "https-long-poll"]
        );
    }

    #[test]
    fn a_fresh_success_is_tried_alone_and_goes_stale() {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer", "wss", 1_000);
        assert_eq!(memory.plan("peer", &policy(), 61_000), vec!["wss"]);
        assert_eq!(
            memory.plan("peer", &policy(), 61_001).len(),
            4,
            "stale memory"
        );
        let mut negotiation = Negotiation::start("peer", &policy(), &memory, 2_000);
        let probe = negotiation.next_probe(2_000).unwrap();
        assert_eq!(probe.transport, "wss");
        negotiation.report(&probe, ProbeResult::Connected, 2_050, &mut memory);
        assert_eq!(
            negotiation.state(),
            &NegotiationState::Connected("wss".to_owned())
        );
        assert_eq!(negotiation.probes(), 1, "no probing theatre");
    }

    #[test]
    fn a_policy_change_does_not_reuse_a_removed_transport() {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer", "wss", 100);
        let mut policy = policy();
        policy.order = vec!["iroh-relay".to_owned(), "iroh-direct".to_owned()];

        assert_eq!(memory.fresh_success("peer", &policy, 101), None);
        assert_eq!(
            memory.plan("peer", &policy, 101),
            vec!["iroh-relay", "iroh-direct"]
        );
        let mut negotiation = Negotiation::start("peer", &policy, &memory, 101);
        assert_eq!(negotiation.next_probe(101).unwrap().transport, "iroh-relay");

        policy.order.clear();
        let mut negotiation = Negotiation::start("peer", &policy, &memory, 102);
        assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
        assert_eq!(negotiation.next_probe(102), None);
    }

    #[test]
    fn a_failed_remembered_transport_falls_back_to_the_policy_order() {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer", "wss", 0);
        let mut negotiation = Negotiation::start("peer", &policy(), &memory, 0);
        let tried = run(
            &mut negotiation,
            &mut memory,
            &[
                ProbeResult::Failed,
                ProbeResult::Failed,
                ProbeResult::Connected,
            ],
        );
        assert_eq!(tried, vec!["wss", "iroh-direct", "iroh-relay"]);
        assert_eq!(
            negotiation.state(),
            &NegotiationState::Connected("iroh-relay".to_owned())
        );
        assert_eq!(
            memory.fresh_success("peer", &policy(), 300),
            Some("iroh-relay")
        );
    }

    #[test]
    fn probes_and_time_are_bounded() {
        let mut memory = PeerMemory::new();
        let mut negotiation = Negotiation::start("peer", &policy(), &memory, 0);
        let tried = run(&mut negotiation, &mut memory, &[ProbeResult::Failed; 4]);
        assert_eq!(tried.len(), 3, "max_probes");
        assert_eq!(negotiation.state(), &NegotiationState::Exhausted);

        let mut slow = Negotiation::start("other", &policy(), &PeerMemory::new(), 0);
        let first = slow.next_probe(0).unwrap();
        assert_eq!(first.deadline, 2_000);
        slow.report(&first, ProbeResult::Failed, 2_000, &mut memory);
        let second = slow.next_probe(4_000).unwrap();
        assert_eq!(second.deadline, 5_000, "the budget's end caps the deadline");
        slow.report(&second, ProbeResult::Failed, 5_000, &mut memory);
        assert_eq!(slow.next_probe(5_000), None);
        assert_eq!(slow.state(), &NegotiationState::Exhausted);
    }

    #[test]
    fn a_late_connection_is_not_remembered() {
        let policy = policy();
        let mut memory = PeerMemory::new();
        memory.remember_success("peer", "wss", 0);
        let mut negotiation = Negotiation::start("peer", &policy, &memory, 0);
        let first = negotiation.next_probe(0).unwrap();
        assert_eq!(first.transport, "wss");

        let late = first.deadline + 1;
        negotiation.report(&first, ProbeResult::Connected, late, &mut memory);
        assert_eq!(negotiation.state(), &NegotiationState::Probing);
        assert_eq!(memory.fresh_success("peer", &policy, late), None);
        assert!(memory.ready_at("peer", "wss", &policy) > late);

        let fallback = negotiation.next_probe(late).unwrap();
        assert_eq!(fallback.transport, "iroh-direct");
        negotiation.report(
            &fallback,
            ProbeResult::Connected,
            fallback.deadline,
            &mut memory,
        );
        assert_eq!(
            negotiation.state(),
            &NegotiationState::Connected("iroh-direct".to_owned())
        );
        assert_eq!(
            memory.fresh_success("peer", &policy, fallback.deadline),
            Some("iroh-direct")
        );
    }

    #[test]
    fn failures_back_off_per_transport_and_never_strand_a_peer() {
        let policy = policy();
        let mut memory = PeerMemory::new();
        memory.remember_failure("peer", "iroh-direct", 0);
        assert_eq!(memory.ready_at("peer", "iroh-direct", &policy), 1_000);
        memory.remember_failure("peer", "iroh-direct", 1_000);
        assert_eq!(
            memory.ready_at("peer", "iroh-direct", &policy),
            3_000,
            "doubles"
        );
        for _ in 0..10 {
            memory.remember_failure("peer", "iroh-direct", 1_000);
        }
        assert_eq!(
            memory.ready_at("peer", "iroh-direct", &policy),
            9_000,
            "capped"
        );
        assert_eq!(
            memory.plan("peer", &policy, 1_500),
            vec!["iroh-relay", "wss", "https-long-poll"]
        );

        for transport in ["iroh-relay", "wss", "https-long-poll"] {
            memory.remember_failure("peer", transport, 1_000);
        }
        assert_eq!(
            memory.plan("peer", &policy, 1_500),
            vec!["iroh-relay"],
            "all backing off: the soonest ready, in policy order on a tie"
        );
        memory.remember_success("peer", "wss", 2_000);
        assert_eq!(
            memory.ready_at("peer", "wss", &policy),
            0,
            "a success clears the backoff"
        );
    }
}
