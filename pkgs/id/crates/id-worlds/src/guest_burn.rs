//! Admission for synchronous guest burns (#1067, F12.10 slice 2;
//! design: `doc/2026-11-22_design_id1067-admission.md`).
//!
//! A guest call may burn its whole fuel budget in one synchronous
//! execution. Unbounded, as many worlds burn at once as there are
//! callers, and on a shared runtime that saturates every core: the
//! slice-1 profile showed the victim world's spinning-phase p99 was
//! wake starvation, not service. This module is the bound: a
//! semaphore-class budget over concurrent guest calls, shared
//! process-wide (the hub is the process).
//!
//! A call past the bound *queues*; it is never refused. Refusal is
//! the vocabulary for requests a world is not allowed to make — a
//! guest call is an execution the world is already entitled to, and
//! rejecting it because *other* worlds are burning would invert the
//! fairness criterion. Queueing cannot deadlock: every admitted
//! call is fuel-bounded, so every permit returns within one fuel
//! budget of work.
//!
//! Permits are granted fairly, not FIFO: the waiting call whose
//! charge key has the least attained service (settled fuel, decayed
//! with a one-second half-life) goes first. A world that just burned
//! a full fuel budget queues behind a world that has burned almost
//! nothing, so a light world's wait is about one permit turnover
//! rather than a rotation through every heavy world.
//!
//! The bound on a light call's wait is one full permit turnover:
//! every admitted call is fuel-bounded, so every in-flight permit
//! returns after at most one fuel budget of work, and the release
//! path re-evaluates the least-attained waiter before granting
//! again. A heavy key that settles and immediately requeues carries
//! its just-settled spend as attained debt, so it orders behind a
//! waiting light key every round — sustained contention delays a
//! light call by at most one turnover per permit, never starves it.
//! The scheduling quantum is therefore one fuel-bounded guest call:
//! Wasm calls run synchronously to fuel exhaustion and cannot be
//! preempted mid-call, so fairness is enforced between calls, at
//! admission, rather than inside them. The same rule holds per
//! account: a heavy account that requeues orders behind a waiting
//! light account.
//!
//! The per-key counters behind [`GuestBurnBudget::snapshot`] are
//! the charge record the per-account quota criterion hangs off:
//! when world→account ownership is decided (see the issue), keys
//! aggregate by account without touching this admission path.
//!
//! Ownership is now decided, and the account dimension is here
//! (design: `doc/2026-11-23_design_id1067-account-quotas.md`): a
//! call is charged to a key *and* an account — the account resolved
//! by [`crate::account_charge`] — and a budget may carry a
//! per-account concurrency bound beside the process-wide one. The
//! bound queues, never refuses, exactly like the global one, and
//! grant eligibility is per waiter, so one account at its bound
//! queues only its own calls. Grant order is least attained
//! service by account first, then by key: across accounts, a heavy
//! account queues behind a light one; within one account the
//! per-key order above is unchanged.
//!
//! A permit is also a turn, not only a whole call (#15577). An
//! admitted call that burns for a long time offers its permit back
//! at each scheduling quantum ([`GuestBurnPermit::yield_turn`],
//! driven by the sandbox's epoch tick): the fuel it spent so far is
//! settled, the call rejoins the queue under the same grant rule,
//! and it carries on at once if it is still first in line. So a
//! spinner that holds a permit no longer makes a light world wait
//! for its whole fuel budget; the light world waits about one
//! quantum. The scheduler stays work-conserving — a yield with no
//! one waiting ahead of it costs a lock and nothing else — and
//! starvation-free, since every turn charges the yielder and the
//! least-attained waiter goes next.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Half-life of attained service for grant ordering: a key's settled
/// fuel counts half as much after this long. One second forgives a
/// burn burst quickly enough that a world which behaved for a few
/// seconds competes as fresh, while within a burst the heavy keys
/// stay ordered behind the light ones.
const ATTAINED_HALF_LIFE: Duration = Duration::from_secs(1);

/// Default concurrency bound for the shared budget: every core but
/// two — one reserved for the async runtime and the actors, one for
/// drivers, journal, and the OS — so a full burn pool still leaves
/// a core for a victim's driver and actor to wake on.
pub fn default_max_concurrent() -> usize {
    std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .saturating_sub(2)
        .max(1)
}

/// Per-key charge counters, as read by [`GuestBurnBudget::snapshot`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuestBurnKeySnapshot {
    /// Calls of this key executing right now.
    pub in_flight: usize,
    /// Calls admitted since the budget was created.
    pub admitted: u64,
    /// Calls that had to wait for a permit.
    pub waits: u64,
    /// Total fuel settled by this key's calls (actual spend; the
    /// full allowance for a call that never settled).
    pub settled_fuel: u64,
    /// Times a call of this key gave its permit to a waiter at a
    /// quantum boundary and queued to finish ([`GuestBurnPermit::yield_turn`]).
    pub yields: u64,
}

/// A point-in-time read of one budget's counters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestBurnSnapshot {
    /// The concurrency bound.
    pub max_concurrent: usize,
    /// The per-account concurrency bound, when one is configured.
    pub max_concurrent_per_account: Option<usize>,
    /// Calls executing right now, across all keys.
    pub in_flight: usize,
    /// High-water mark of `in_flight`.
    pub in_flight_max: usize,
    /// Charge counters by key.
    pub keys: BTreeMap<String, GuestBurnKeySnapshot>,
    /// Charge counters by charged account (see
    /// [`crate::account_charge`]); a call through the pre-account
    /// [`GuestBurnBudget::acquire`] counts its key as its account.
    pub accounts: BTreeMap<String, GuestBurnKeySnapshot>,
}

#[derive(Default)]
struct KeyCharge {
    in_flight: usize,
    admitted: u64,
    waits: u64,
    settled_fuel: u64,
    yields: u64,
    /// Decayed attained service (fuel) as of `attained_at`.
    attained: f64,
    attained_at: Option<Instant>,
}

impl KeyCharge {
    /// Fold a settled spend into attained service.
    fn settle(&mut self, fuel: u64, now: Instant) {
        let attained = match self.attained_at {
            Some(at) => {
                let elapsed = now.saturating_duration_since(at).as_secs_f64();
                self.attained * 0.5_f64.powf(elapsed / ATTAINED_HALF_LIFE.as_secs_f64())
            }
            None => self.attained,
        };
        self.attained = attained + fuel as f64;
        self.attained_at = Some(now);
        self.settled_fuel = self.settled_fuel.saturating_add(fuel);
    }

    /// This charge's place in grant order, which does not move with
    /// time (#19350). Every charge decays by the same factor between
    /// two instants, so comparing decayed attained service at any
    /// `now` is comparing `log2(attained) + at / half_life`: the
    /// order changes only when a charge settles, and the queue can
    /// be kept sorted instead of re-ranked on every grant. No
    /// attained service sorts first, as zero did.
    fn score(&self) -> Score {
        let Some(at) = self.attained_at else {
            return Score::NONE;
        };
        if self.attained <= 0.0 {
            return Score::NONE;
        }
        let since_epoch = at.saturating_duration_since(score_epoch()).as_secs_f64();
        Score(self.attained.log2() + since_epoch / ATTAINED_HALF_LIFE.as_secs_f64())
    }
}

/// The instant grant-order scores are measured from; any fixed
/// instant before the first settle serves.
fn score_epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// A grant-order score ([`KeyCharge::score`]), totally ordered.
#[derive(Clone, Copy, Debug)]
struct Score(f64);

impl Score {
    /// No attained service: ahead of every charge that has some.
    const NONE: Self = Self(f64::NEG_INFINITY);
}

impl PartialEq for Score {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Score {}

impl PartialOrd for Score {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Score {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

struct Waiter {
    key: String,
    account: String,
    /// The key score this waiter is filed under in its account's
    /// queue, kept so the entry can be found when the key settles.
    key_score: Score,
    /// This waiter's own wake signal. Grants wake exactly the
    /// waiter they entitle rather than every waiter at once: with a
    /// shared condition variable, each release woke all W waiters
    /// to re-run the O(W) grant scan under the lock, an O(W²)
    /// herd per permit turnover that collapsed `many_worlds`
    /// throughput past ~270 active worlds (#19335).
    wake: Arc<Condvar>,
}

/// Where an account's queue sorts among accounts: its own score,
/// then its first call's key score and ticket, so accounts that tie
/// on attained service go in the order of their best waiting call,
/// as one flat ranking of every waiter would put them. The name
/// keeps entries unique.
type AccountRank = (Score, Score, u64, String);

/// One account's queued calls, in key order then arrival.
struct AccountQueue {
    /// The rank this queue is filed under in the account order.
    filed: AccountRank,
    waiters: BTreeSet<(Score, u64)>,
}

#[derive(Default)]
struct BudgetState {
    in_flight: usize,
    in_flight_max: usize,
    next_ticket: u64,
    max_concurrent_per_account: Option<usize>,
    keys: BTreeMap<String, KeyCharge>,
    accounts: BTreeMap<String, KeyCharge>,
    /// Every queued call by ticket.
    waiters: BTreeMap<u64, Waiter>,
    /// Accounts with a queued call, in grant order. Grant order is
    /// this, then each account's own queue, so finding the next
    /// grant is a walk to the first account with room rather than a
    /// scan of every waiter (#19350): the scan ran under the
    /// budget's lock on every release and every wake, so its cost
    /// grew with the queue exactly when the queue was long.
    account_order: BTreeSet<AccountRank>,
    account_queues: BTreeMap<String, AccountQueue>,
    /// The tickets queued under each key, to refile when it settles.
    key_tickets: BTreeMap<String, Vec<u64>>,
}

impl BudgetState {
    fn key_mut(&mut self, key: &str) -> &mut KeyCharge {
        self.keys.entry(key.to_owned()).or_default()
    }

    fn account_mut(&mut self, account: &str) -> &mut KeyCharge {
        self.accounts.entry(account.to_owned()).or_default()
    }

    fn key_score(&self, key: &str) -> Score {
        self.keys.get(key).map_or(Score::NONE, KeyCharge::score)
    }

    fn account_score(&self, account: &str) -> Score {
        self.accounts
            .get(account)
            .map_or(Score::NONE, KeyCharge::score)
    }

    /// Charge `fuel` to `key` and `account` and refile any of their
    /// queued calls under the new scores.
    fn settle(&mut self, key: &str, account: &str, fuel: u64, now: Instant) {
        self.key_mut(key).settle(fuel, now);
        self.account_mut(account).settle(fuel, now);
        self.refile_key(key);
        self.refile_account(account);
    }

    /// Refile the calls queued under `key` at its current score.
    fn refile_key(&mut self, key: &str) {
        let score = self.key_score(key);
        let Some(tickets) = self.key_tickets.get(key) else {
            return;
        };
        let mut touched = Vec::new();
        for ticket in tickets {
            let Some(waiter) = self.waiters.get_mut(ticket) else {
                continue;
            };
            if waiter.key_score == score {
                continue;
            }
            if let Some(queue) = self.account_queues.get_mut(&waiter.account) {
                queue.waiters.remove(&(waiter.key_score, *ticket));
                queue.waiters.insert((score, *ticket));
            }
            waiter.key_score = score;
            touched.push(waiter.account.clone());
        }
        for account in touched {
            self.refile_account(&account);
        }
    }

    /// Refile `account`'s queue in the account order at its current
    /// score and first call; drop it if it has no calls left.
    fn refile_account(&mut self, account: &str) {
        let score = self.account_score(account);
        let Some(queue) = self.account_queues.get_mut(account) else {
            return;
        };
        let Some(&(key_score, ticket)) = queue.waiters.first() else {
            self.account_order.remove(&queue.filed);
            self.account_queues.remove(account);
            return;
        };
        let rank = (score, key_score, ticket, account.to_owned());
        if queue.filed != rank {
            self.account_order.remove(&queue.filed);
            self.account_order.insert(rank.clone());
            queue.filed = rank;
        }
    }

    /// File a new queued call; returns its ticket and wake signal.
    fn push_waiter(&mut self, key: &str, account: &str) -> (u64, Arc<Condvar>) {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        let key_score = self.key_score(key);
        let wake = Arc::new(Condvar::new());
        self.account_queues
            .entry(account.to_owned())
            .or_insert_with(|| {
                // Filed under a rank no live entry has; the refile
                // below replaces it with the real one.
                AccountQueue {
                    filed: (Score::NONE, Score::NONE, u64::MAX, String::new()),
                    waiters: BTreeSet::new(),
                }
            })
            .waiters
            .insert((key_score, ticket));
        self.key_tickets
            .entry(key.to_owned())
            .or_default()
            .push(ticket);
        self.waiters.insert(
            ticket,
            Waiter {
                key: key.to_owned(),
                account: account.to_owned(),
                key_score,
                wake: Arc::clone(&wake),
            },
        );
        self.refile_account(account);
        (ticket, wake)
    }

    /// Take a granted call off the queue.
    fn remove_waiter(&mut self, ticket: u64) {
        let Some(waiter) = self.waiters.remove(&ticket) else {
            return;
        };
        if let Some(queue) = self.account_queues.get_mut(&waiter.account) {
            queue.waiters.remove(&(waiter.key_score, ticket));
        }
        self.refile_account(&waiter.account);
        if let Some(tickets) = self.key_tickets.get_mut(&waiter.key) {
            tickets.retain(|queued| *queued != ticket);
            if tickets.is_empty() {
                self.key_tickets.remove(&waiter.key);
            }
        }
    }

    /// Whether one more call charged to `account` fits the
    /// per-account bound (always true when none is configured).
    fn account_has_room(&self, account: &str) -> bool {
        self.max_concurrent_per_account.map_or(true, |bound| {
            self.accounts
                .get(account)
                .map_or(0, |charge| charge.in_flight)
                < bound
        })
    }

    /// The ticket entitled to the next permit: among waiters whose
    /// account has room under the per-account bound, least attained
    /// service first — by account, then by key — with arrival order
    /// breaking ties. A waiter whose account is at its bound is
    /// skipped, never granted and never blocking the others.
    fn next_grant(&self) -> Option<u64> {
        self.account_order
            .iter()
            .filter(|(_, _, _, account)| self.account_has_room(account))
            .find_map(|(_, _, _, account)| {
                self.account_queues
                    .get(account)
                    .and_then(|queue| queue.waiters.first())
                    .map(|(_, ticket)| *ticket)
            })
    }

    /// The waiter [`Self::next_grant`] names.
    fn next_waiter(&self) -> Option<&Waiter> {
        self.next_grant()
            .and_then(|ticket| self.waiters.get(&ticket))
    }
}

/// A bounded-concurrency budget for synchronous guest calls,
/// charged per key. See the module docs for the fairness rule.
pub struct GuestBurnBudget {
    max_concurrent: usize,
    state: Mutex<BudgetState>,
}

impl std::fmt::Debug for GuestBurnBudget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuestBurnBudget")
            .field("max_concurrent", &self.max_concurrent)
            .finish_non_exhaustive()
    }
}

impl GuestBurnBudget {
    /// A budget admitting at most `max_concurrent` guest calls at
    /// once. The bound is a hard resource limit, so it is clamped
    /// to at least one: a zero bound would refuse-by-deadlock every
    /// call, which this mechanism exists to avoid.
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            max_concurrent: max_concurrent.max(1),
            state: Mutex::new(BudgetState::default()),
        }
    }

    /// A budget with a per-account concurrency bound beside the
    /// process-wide one: at most `max_concurrent_per_account` calls
    /// charged to any one account execute at once. The per-account
    /// bound is clamped to at least one for the same reason as the
    /// global bound — a zero bound would refuse-by-deadlock.
    pub fn new_with_account_bound(
        max_concurrent: usize,
        max_concurrent_per_account: usize,
    ) -> Self {
        let budget = Self::new(max_concurrent);
        budget.set_account_bound(Some(max_concurrent_per_account));
        budget
    }

    /// Set (or clear, with `None`) the per-account concurrency
    /// bound on a live budget — the serve path's configuration
    /// point for the shared budget, whose construction it does not
    /// own. A bound of `0` clamps to one, as in
    /// [`Self::new_with_account_bound`]. Raising the bound wakes
    /// every waiter, since calls queued behind the old bound may
    /// now be grantable.
    pub fn set_account_bound(&self, max_concurrent_per_account: Option<usize>) {
        let mut state = self.lock_state();
        state.max_concurrent_per_account = max_concurrent_per_account.map(|bound| bound.max(1));
        for waiter in state.waiters.values() {
            waiter.wake.notify_one();
        }
    }

    /// The configured per-account concurrency bound, if any.
    pub fn account_bound(&self) -> Option<usize> {
        self.lock_state().max_concurrent_per_account
    }

    /// The process-wide default budget, sized by
    /// [`default_max_concurrent`]. One hub is one process, so one
    /// shared budget is the hub's burn pool.
    pub fn shared() -> Arc<Self> {
        static SHARED: OnceLock<Arc<GuestBurnBudget>> = OnceLock::new();
        SHARED
            .get_or_init(|| Arc::new(Self::new(default_max_concurrent())))
            .clone()
    }

    /// The process-wide budget for an explicitly configured bound
    /// (the serve path's `RuntimeLimits::guest_burn_concurrency`).
    /// The first configured value wins — one hub, one budget — and
    /// `0` means the auto-sized [`Self::shared`] budget.
    pub fn shared_for(max_concurrent: usize) -> Arc<Self> {
        if max_concurrent == 0 {
            return Self::shared();
        }
        static CONFIGURED: OnceLock<Arc<GuestBurnBudget>> = OnceLock::new();
        CONFIGURED
            .get_or_init(|| Arc::new(Self::new(max_concurrent)))
            .clone()
    }

    /// The concurrency bound.
    pub const fn max_concurrent(&self) -> usize {
        self.max_concurrent
    }

    /// Lock the counters, recovering from poisoning: the state is
    /// plain counters updated in short non-panicking stretches, and
    /// a poisoned budget that stalled every guest call forever
    /// would be strictly worse than recovering the counts.
    fn lock_state(&self) -> MutexGuard<'_, BudgetState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Admit one guest call charged to `key`, waiting for a permit
    /// if the bound is reached. `fuel_allowance` is the call's
    /// worst-case burn (its fuel limit), charged if the call never
    /// settles with a measured spend.
    ///
    /// The pre-account entry point: the key is its own account, so
    /// the per-account counters mirror the per-key ones and a
    /// per-account bound, if one is configured, applies per key.
    pub fn acquire(self: &Arc<Self>, key: &str, fuel_allowance: u64) -> GuestBurnPermit {
        self.acquire_charged(key, key, fuel_allowance)
    }

    /// Admit one guest call charged to `key` and to `account` (the
    /// account [`crate::account_charge::resolve_charge_account`]
    /// resolved for the call), waiting for a permit if either the
    /// process-wide bound or the caller's per-account bound is
    /// reached. Waiting is per account: an account at its bound
    /// queues its own calls and no one else's.
    pub fn acquire_charged(
        self: &Arc<Self>,
        key: &str,
        account: &str,
        fuel_allowance: u64,
    ) -> GuestBurnPermit {
        let mut state = self.lock_state();
        if state.waiters.is_empty()
            && state.in_flight < self.max_concurrent
            && state.account_has_room(account)
        {
            Self::admit(&mut state, key, account);
        } else {
            state.key_mut(key).waits += 1;
            state.account_mut(account).waits += 1;
            let (ticket, wake) = state.push_waiter(key, account);
            let mut state = self.wait_for_grant(state, account, ticket, &wake);
            Self::admit(&mut state, key, account);
            self.wake_next(&state);
        }
        GuestBurnPermit {
            budget: Arc::clone(self),
            key: key.to_owned(),
            account: account.to_owned(),
            fuel_allowance,
            charged: 0,
            settled: false,
        }
    }

    /// Wake the one waiter entitled to the next permit, if a permit
    /// is free. Every change that can make a waiter grantable — a
    /// release, a yield, an admission that leaves room, a raised
    /// account bound — ends here, so no free permit is left with an
    /// entitled waiter asleep.
    fn wake_next(&self, state: &BudgetState) {
        if state.in_flight >= self.max_concurrent {
            return;
        }
        if let Some(waiter) = state.next_waiter() {
            waiter.wake.notify_one();
        }
    }

    /// Block until the queued `ticket` is entitled to a permit, then
    /// take it off the queue. The caller admits it. A waiter woken
    /// but not (or no longer) entitled passes the wake on to the
    /// waiter that is, so a grant is never lost to a stale wake.
    fn wait_for_grant<'a>(
        &'a self,
        mut state: MutexGuard<'a, BudgetState>,
        account: &str,
        ticket: u64,
        wake: &Condvar,
    ) -> MutexGuard<'a, BudgetState> {
        let mut woken = false;
        loop {
            if state.in_flight < self.max_concurrent
                && state.account_has_room(account)
                && state.next_grant() == Some(ticket)
            {
                state.remove_waiter(ticket);
                return state;
            }
            if woken {
                self.wake_next(&state);
            }
            state = wake
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            woken = true;
        }
    }

    /// End one turn of an admitted call at a quantum boundary: charge
    /// `fuel` (spent since the turn began), give the permit up, and
    /// take it back under the grant rule. Returns whether another
    /// call ran in between. With no waiter ahead, the call keeps its
    /// permit without waiting.
    fn yield_turn(&self, key: &str, account: &str, fuel: u64) -> bool {
        let mut state = self.lock_state();
        state.in_flight = state.in_flight.saturating_sub(1);
        let charge = state.key_mut(key);
        charge.in_flight = charge.in_flight.saturating_sub(1);
        let charge = state.account_mut(account);
        charge.in_flight = charge.in_flight.saturating_sub(1);
        state.settle(key, account, fuel, Instant::now());
        let (ticket, wake) = state.push_waiter(key, account);
        let yielded = state.next_grant() != Some(ticket);
        if yielded {
            state.key_mut(key).yields += 1;
            state.account_mut(account).yields += 1;
            self.wake_next(&state);
        }
        let mut state = self.wait_for_grant(state, account, ticket, &wake);
        state.in_flight += 1;
        state.in_flight_max = state.in_flight_max.max(state.in_flight);
        state.key_mut(key).in_flight += 1;
        state.account_mut(account).in_flight += 1;
        self.wake_next(&state);
        yielded
    }

    fn admit(state: &mut BudgetState, key: &str, account: &str) {
        state.in_flight += 1;
        state.in_flight_max = state.in_flight_max.max(state.in_flight);
        let charge = state.key_mut(key);
        charge.in_flight += 1;
        charge.admitted += 1;
        let charge = state.account_mut(account);
        charge.in_flight += 1;
        charge.admitted += 1;
    }

    fn release(&self, key: &str, account: &str, fuel_charged: u64) {
        let mut state = self.lock_state();
        state.in_flight = state.in_flight.saturating_sub(1);
        let charge = state.key_mut(key);
        charge.in_flight = charge.in_flight.saturating_sub(1);
        let charge = state.account_mut(account);
        charge.in_flight = charge.in_flight.saturating_sub(1);
        state.settle(key, account, fuel_charged, Instant::now());
        self.wake_next(&state);
    }

    /// The current counters, for tests, metrics, and the future
    /// quota layer.
    pub fn snapshot(&self) -> GuestBurnSnapshot {
        let state = self.lock_state();
        let counters = |charges: &BTreeMap<String, KeyCharge>| {
            charges
                .iter()
                .map(|(key, charge)| {
                    (
                        key.clone(),
                        GuestBurnKeySnapshot {
                            in_flight: charge.in_flight,
                            admitted: charge.admitted,
                            waits: charge.waits,
                            settled_fuel: charge.settled_fuel,
                            yields: charge.yields,
                        },
                    )
                })
                .collect()
        };
        GuestBurnSnapshot {
            max_concurrent: self.max_concurrent,
            max_concurrent_per_account: state.max_concurrent_per_account,
            in_flight: state.in_flight,
            in_flight_max: state.in_flight_max,
            keys: counters(&state.keys),
            accounts: counters(&state.accounts),
        }
    }

    /// Calls currently waiting for a permit. Observability for the
    /// same readers as [`Self::snapshot`]; tests use it to order
    /// concurrent waiters deterministically.
    pub fn waiting(&self) -> usize {
        self.lock_state().waiters.len()
    }
}

/// One admitted guest call. Settle it with the call's measured fuel
/// spend via [`Self::settle`]; dropping it unsettled charges the
/// full allowance and still releases the permit.
pub struct GuestBurnPermit {
    budget: Arc<GuestBurnBudget>,
    key: String,
    account: String,
    fuel_allowance: u64,
    /// Fuel already settled at earlier turn boundaries
    /// ([`Self::yield_turn`]); the final settlement charges the rest.
    charged: u64,
    settled: bool,
}

impl std::fmt::Debug for GuestBurnPermit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuestBurnPermit")
            .field("key", &self.key)
            .field("account", &self.account)
            .field("fuel_allowance", &self.fuel_allowance)
            .field("settled", &self.settled)
            .finish_non_exhaustive()
    }
}

impl GuestBurnPermit {
    /// Record the call's actual spent fuel and release the permit.
    /// Fuel already charged at turn boundaries is not charged again.
    pub fn settle(mut self, fuel_spent: u64) {
        self.budget.release(
            &self.key,
            &self.account,
            fuel_spent.saturating_sub(self.charged),
        );
        self.settled = true;
    }

    /// A quantum boundary inside the call: `fuel_spent` is the call's
    /// spend so far. The spend since the last boundary is charged,
    /// and the permit goes to a waiter the grant rule puts ahead of
    /// this call, which then queues to finish (#15577). Returns
    /// whether it gave way. The call's own work is untouched: it
    /// resumes exactly where it stopped, with the same fuel.
    pub fn yield_turn(&mut self, fuel_spent: u64) -> bool {
        let fuel = fuel_spent.saturating_sub(self.charged);
        self.charged = self.charged.max(fuel_spent);
        self.budget.yield_turn(&self.key, &self.account, fuel)
    }
}

impl Drop for GuestBurnPermit {
    fn drop(&mut self) {
        if !self.settled {
            self.budget.release(
                &self.key,
                &self.account,
                self.fuel_allowance.saturating_sub(self.charged),
            );
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    /// Spin until `condition` holds, bounded so a broken budget
    /// fails the test instead of hanging the suite.
    fn wait_until(condition: impl Fn() -> bool) {
        for _ in 0..10_000 {
            if condition() {
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("condition not met within the polling bound");
    }

    #[test]
    fn the_bound_is_never_exceeded_and_every_call_completes() {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let running = Arc::new(AtomicUsize::new(0));
        let running_max = Arc::new(AtomicUsize::new(0));
        let mut threads = Vec::new();
        for n in 0..8 {
            let budget = Arc::clone(&budget);
            let running = Arc::clone(&running);
            let running_max = Arc::clone(&running_max);
            threads.push(thread::spawn(move || {
                let permit = budget.acquire(&format!("world-{n}"), 100);
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                running_max.fetch_max(now, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(10));
                running.fetch_sub(1, Ordering::SeqCst);
                permit.settle(100);
            }));
        }
        for thread in threads {
            thread.join().unwrap();
        }
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight_max, 2, "bound held at every instant");
        assert_eq!(snapshot.in_flight, 0, "every permit released");
        assert_eq!(snapshot.keys.len(), 8);
        assert!(
            snapshot
                .keys
                .values()
                .all(|key| key.admitted == 1 && key.settled_fuel == 100),
            "each key charged its settled spend: {snapshot:?}"
        );
    }

    #[test]
    fn many_waiters_yielding_turns_under_an_account_bound_all_complete() {
        // Targeted wakes (#19335): each release wakes only the
        // entitled waiter, so this checks no grant is lost when many
        // waiters queue, yield and hit per-account bounds at once.
        let budget = Arc::new(GuestBurnBudget::new_with_account_bound(2, 1));
        let mut threads = Vec::new();
        for n in 0..48 {
            let budget = Arc::clone(&budget);
            threads.push(thread::spawn(move || {
                let account = format!("account-{}", n % 4);
                let mut permit = budget.acquire_charged(&format!("world-{n}"), &account, 1_000);
                for turn in 1..=5_u64 {
                    permit.yield_turn(turn * 10);
                }
                permit.settle(60);
            }));
        }
        for thread in threads {
            thread.join().unwrap();
        }
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight, 0, "every permit released");
        assert!(snapshot.in_flight_max <= 2, "bound held: {snapshot:?}");
        assert_eq!(budget.waiting(), 0, "no waiter left queued");
        assert_eq!(snapshot.keys.len(), 48);
        assert!(
            snapshot
                .keys
                .values()
                .all(|key| key.admitted == 1 && key.settled_fuel == 60),
            "each key settled its whole spend once: {snapshot:?}"
        );
    }

    /// Grants per second through a bound-2 budget as the number of
    /// waiting threads grows, each call spinning `work` before it
    /// settles (#19350). A budget whose grant path costs O(waiters)
    /// under its lock loses rate as waiters are added; one that does
    /// not holds near `bound / work`. Measurement only: run with
    /// `--ignored --nocapture` on a quiet machine.
    #[test]
    #[ignore = "measurement; prints grant rates"]
    fn grant_rate_by_waiter_count() {
        let work = Duration::from_micros(100);
        let window = Duration::from_secs(2);
        for shared_account in [false, true] {
            for waiters in [8_usize, 50, 100, 200, 400, 800] {
                let budget = Arc::new(GuestBurnBudget::new(2));
                let grants = Arc::new(AtomicUsize::new(0));
                let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let mut threads = Vec::new();
                for n in 0..waiters {
                    let budget = Arc::clone(&budget);
                    let grants = Arc::clone(&grants);
                    let stop = Arc::clone(&stop);
                    threads.push(thread::spawn(move || {
                        let key = format!("world-{n}");
                        let account = if shared_account {
                            "account".to_owned()
                        } else {
                            key.clone()
                        };
                        while !stop.load(Ordering::Relaxed) {
                            let permit = budget.acquire_charged(&key, &account, 1_000);
                            let started = Instant::now();
                            while started.elapsed() < work {
                                std::hint::spin_loop();
                            }
                            permit.settle(1_000);
                            grants.fetch_add(1, Ordering::Relaxed);
                        }
                    }));
                }
                thread::sleep(Duration::from_millis(200));
                let before = grants.load(Ordering::Relaxed);
                thread::sleep(window);
                let after = grants.load(Ordering::Relaxed);
                stop.store(true, Ordering::Relaxed);
                for thread in threads {
                    thread.join().unwrap();
                }
                let counted = u32::try_from(after - before).unwrap_or(u32::MAX);
                let rate = f64::from(counted) / window.as_secs_f64();
                println!(
                    "burn_grant_rate shared_account={shared_account} waiters={waiters} grants_per_sec={rate:.0}"
                );
            }
        }
    }

    #[test]
    fn charges_are_attributed_per_key_and_an_unsettled_permit_charges_its_allowance() {
        let budget = Arc::new(GuestBurnBudget::new(4));
        budget.acquire("victim", 10_000_000).settle(120);
        budget.acquire("victim", 10_000_000).settle(80);
        budget.acquire("spinner", 20_000_000).settle(20_000_000);
        // Dropped without settling: the allowance is the charge.
        drop(budget.acquire("spinner", 20_000_000));

        let snapshot = budget.snapshot();
        let victim = &snapshot.keys["victim"];
        assert_eq!(victim.admitted, 2);
        assert_eq!(victim.settled_fuel, 200);
        let spinner = &snapshot.keys["spinner"];
        assert_eq!(spinner.admitted, 2);
        assert_eq!(spinner.settled_fuel, 40_000_000);
        assert_eq!(snapshot.in_flight, 0);
    }

    #[test]
    fn a_call_past_the_bound_waits_and_then_runs() {
        let budget = Arc::new(GuestBurnBudget::new(1));
        let held = budget.acquire("holder", 10);
        let waiter_budget = Arc::clone(&budget);
        let waiter = thread::spawn(move || {
            let permit = waiter_budget.acquire("waiter", 10);
            permit.settle(10);
        });
        wait_until(|| budget.waiting() == 1);
        assert_eq!(budget.snapshot().keys["waiter"].admitted, 0);
        held.settle(10);
        waiter.join().unwrap();
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.keys["waiter"].admitted, 1);
        assert_eq!(snapshot.keys["waiter"].waits, 1);
        assert_eq!(snapshot.in_flight, 0);
    }

    #[test]
    fn a_turn_with_no_one_waiting_keeps_the_permit() {
        // #15577: a quantum boundary is free when nobody queues: the
        // call keeps its permit, its spend so far is charged once, and
        // the final settlement charges only the rest.
        let budget = Arc::new(GuestBurnBudget::new(1));
        let mut permit = budget.acquire("spinner", 1_000);
        assert!(!permit.yield_turn(100));
        assert!(!permit.yield_turn(250));
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight, 1);
        assert_eq!(snapshot.keys["spinner"].settled_fuel, 250);
        assert_eq!(snapshot.keys["spinner"].yields, 0);
        permit.settle(400);
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight, 0);
        assert_eq!(snapshot.keys["spinner"].settled_fuel, 400);
        assert_eq!(snapshot.keys["spinner"].admitted, 1);
    }

    #[test]
    fn a_turn_boundary_hands_the_permit_to_a_lighter_waiter() {
        // #15577: a spinner holding the only permit gives it to a
        // waiting light call at its next quantum boundary, instead of
        // keeping it for its whole fuel budget, and then finishes.
        let budget = Arc::new(GuestBurnBudget::new(1));
        let mut spinner = budget.acquire("spinner", 1_000_000);
        let victim_budget = Arc::clone(&budget);
        let victim = thread::spawn(move || {
            victim_budget.acquire("victim", 10).settle(10);
        });
        wait_until(|| budget.waiting() == 1);
        let spinner = thread::spawn(move || {
            let gave_way = spinner.yield_turn(5_000);
            spinner.settle(9_000);
            gave_way
        });
        victim.join().unwrap();
        assert!(spinner.join().unwrap(), "the spinner gave way");
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight, 0);
        assert_eq!(snapshot.in_flight_max, 1, "the bound held throughout");
        assert_eq!(snapshot.keys["spinner"].yields, 1);
        assert_eq!(snapshot.keys["spinner"].settled_fuel, 9_000);
        assert_eq!(snapshot.keys["spinner"].admitted, 1);
        assert_eq!(snapshot.keys["victim"].settled_fuel, 10);
    }

    #[test]
    fn a_heavier_waiter_does_not_take_the_turn_of_a_lighter_holder() {
        // #15577: the boundary uses the grant rule, not round-robin: a
        // waiter with more attained service than the holder waits for
        // the holder's call to end.
        let budget = Arc::new(GuestBurnBudget::new(1));
        budget.acquire("heavy", 0).settle(10_000_000);
        let mut light = budget.acquire("light", 1_000);
        let heavy_budget = Arc::clone(&budget);
        let heavy = thread::spawn(move || {
            heavy_budget.acquire("heavy", 10).settle(10);
        });
        wait_until(|| budget.waiting() == 1);
        assert!(!light.yield_turn(10));
        assert_eq!(budget.waiting(), 1, "the heavy call still waits");
        light.settle(20);
        heavy.join().unwrap();
        assert_eq!(budget.snapshot().keys["light"].yields, 0);
    }

    #[test]
    fn grant_order_prefers_the_least_attained_key_over_an_earlier_heavy_waiter() {
        let budget = Arc::new(GuestBurnBudget::new(1));
        // The "heavy" key first completes a full-budget burn, so it
        // carries 20M of attained service into the contention below.
        budget.acquire("heavy", 20_000_000).settle(20_000_000);
        // A blocker then holds the only permit while both waiters queue.
        let held = budget.acquire("holder", 20_000_000);

        let grants = Arc::new(Mutex::new(Vec::new()));
        let spawn_waiter = |key: &'static str| {
            let budget = Arc::clone(&budget);
            let grants = Arc::clone(&grants);
            thread::spawn(move || {
                let permit = budget.acquire(key, 20_000_000);
                grants.lock().unwrap().push(key);
                permit.settle(20_000_000);
            })
        };
        // The heavy waiter queues first; the light waiter second.
        // FIFO would grant heavy first — the fairness rule must not.
        let heavy = spawn_waiter("heavy");
        wait_until(|| budget.waiting() == 1);
        let light = spawn_waiter("light");
        wait_until(|| budget.waiting() == 2);

        held.settle(20_000_000);
        heavy.join().unwrap();
        light.join().unwrap();
        assert_eq!(
            *grants.lock().unwrap(),
            ["light", "heavy"],
            "the least-attained key is granted before the earlier heavy waiter"
        );
    }

    #[test]
    fn an_account_at_its_bound_queues_while_another_account_is_admitted() {
        // Oracle (#1067 per-account quotas): the per-account bound
        // isolates accounts — acct-a holding its one permit queues
        // acct-a's next call, but acct-b's call is admitted against
        // the still-free global pool instead of queueing behind it.
        let budget = Arc::new(GuestBurnBudget::new_with_account_bound(4, 1));
        let held_a = budget.acquire_charged("world-a1", "acct-a", 100);

        let (a2_tx, a2_rx) = std::sync::mpsc::channel();
        let budget_a2 = Arc::clone(&budget);
        let a2 = thread::spawn(move || {
            let permit = budget_a2.acquire_charged("world-a2", "acct-a", 100);
            a2_tx.send(()).unwrap();
            permit.settle(100);
        });
        wait_until(|| budget.waiting() == 1);

        let (b_tx, b_rx) = std::sync::mpsc::channel();
        let budget_b = Arc::clone(&budget);
        let b = thread::spawn(move || {
            let permit = budget_b.acquire_charged("world-b", "acct-b", 100);
            b_tx.send(()).unwrap();
            permit.settle(100);
        });
        b_rx.recv_timeout(Duration::from_secs(10))
            .expect("acct-b admitted while acct-a was at its bound");
        b.join().unwrap();
        assert!(
            a2_rx.try_recv().is_err(),
            "acct-a's second call still waits for its own account bound"
        );
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.accounts["acct-a"].in_flight, 1);
        assert_eq!(snapshot.accounts["acct-a"].waits, 1);
        assert_eq!(snapshot.accounts["acct-b"].admitted, 1);

        held_a.settle(100);
        a2_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("acct-a's queued call admitted once its account freed a permit");
        a2.join().unwrap();
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.accounts["acct-a"].admitted, 2);
        assert_eq!(snapshot.in_flight, 0);
    }

    #[test]
    fn grant_order_prefers_the_least_attained_account_over_an_earlier_heavy_account() {
        // Oracle (#1067): fairness is per account — a waiter from
        // an account that has burned heavily queues behind a waiter
        // from a fresh account, even though it arrived first and
        // its own key is new.
        let budget = Arc::new(GuestBurnBudget::new(1));
        budget
            .acquire_charged("world-heavy-1", "acct-heavy", 20_000_000)
            .settle(20_000_000);
        let held = budget.acquire_charged("world-holder", "acct-holder", 20_000_000);

        let grants = Arc::new(Mutex::new(Vec::new()));
        let spawn_waiter = |key: &'static str, account: &'static str| {
            let budget = Arc::clone(&budget);
            let grants = Arc::clone(&grants);
            thread::spawn(move || {
                let permit = budget.acquire_charged(key, account, 20_000_000);
                grants.lock().unwrap().push(account);
                permit.settle(20_000_000);
            })
        };
        let heavy = spawn_waiter("world-heavy-2", "acct-heavy");
        wait_until(|| budget.waiting() == 1);
        let light = spawn_waiter("world-light", "acct-light");
        wait_until(|| budget.waiting() == 2);

        held.settle(20_000_000);
        heavy.join().unwrap();
        light.join().unwrap();
        assert_eq!(
            *grants.lock().unwrap(),
            ["acct-light", "acct-heavy"],
            "the least-attained account is granted before the earlier heavy account"
        );
    }

    #[test]
    fn fresh_accounts_tied_on_attained_service_go_in_arrival_order() {
        // Kept order (#19350): accounts with no attained service tie,
        // and the tie goes to the earlier call, not to the account
        // whose name sorts first.
        let budget = Arc::new(GuestBurnBudget::new(1));
        let held = budget.acquire_charged("world-holder", "acct-holder", 1_000);
        let grants = Arc::new(Mutex::new(Vec::new()));
        let spawn_waiter = |key: &'static str, account: &'static str| {
            let budget = Arc::clone(&budget);
            let grants = Arc::clone(&grants);
            thread::spawn(move || {
                let permit = budget.acquire_charged(key, account, 1_000);
                grants.lock().unwrap().push(account);
                permit.settle(1_000);
            })
        };
        let first = spawn_waiter("world-z", "acct-z");
        wait_until(|| budget.waiting() == 1);
        let second = spawn_waiter("world-a", "acct-a");
        wait_until(|| budget.waiting() == 2);

        held.settle(1_000);
        first.join().unwrap();
        second.join().unwrap();
        assert_eq!(*grants.lock().unwrap(), ["acct-z", "acct-a"]);
    }

    #[test]
    fn a_queued_call_moves_back_when_its_account_settles_while_it_waits() {
        // Refiling (#19350): the queue is kept in grant order, so a
        // settle by an account with a call already queued must move
        // that call behind a lighter account's.
        let budget = Arc::new(GuestBurnBudget::new(2));
        let heavy_holder = budget.acquire_charged("world-x-holder", "acct-x", 20_000_000);
        let other_holder = budget.acquire_charged("world-y-holder", "acct-y", 1_000);
        let grants = Arc::new(Mutex::new(Vec::new()));
        let spawn_waiter = |key: &'static str, account: &'static str| {
            let budget = Arc::clone(&budget);
            let grants = Arc::clone(&grants);
            thread::spawn(move || {
                let permit = budget.acquire_charged(key, account, 1_000);
                grants.lock().unwrap().push(account);
                permit.settle(1_000);
            })
        };
        let x_waiter = spawn_waiter("world-x", "acct-x");
        wait_until(|| budget.waiting() == 1);
        let y_waiter = spawn_waiter("world-y", "acct-y");
        wait_until(|| budget.waiting() == 2);

        // acct-x settles heavily while its call is queued; the freed
        // permit goes to acct-y's later call.
        heavy_holder.settle(20_000_000);
        x_waiter.join().unwrap();
        y_waiter.join().unwrap();
        other_holder.settle(1_000);
        assert_eq!(*grants.lock().unwrap(), ["acct-y", "acct-x"]);
    }

    #[test]
    fn account_charges_settle_by_actual_fuel_and_an_unsettled_permit_charges_its_allowance() {
        let budget = Arc::new(GuestBurnBudget::new(4));
        budget
            .acquire_charged("world-1", "acct-a", 10_000)
            .settle(120);
        budget
            .acquire_charged("world-2", "acct-a", 10_000)
            .settle(80);
        // Dropped without settling: the allowance is the charge.
        drop(budget.acquire_charged("world-3", "acct-a", 500));

        let snapshot = budget.snapshot();
        let account = &snapshot.accounts["acct-a"];
        assert_eq!(account.admitted, 3);
        assert_eq!(account.settled_fuel, 700);
        assert_eq!(snapshot.in_flight, 0);
        assert_eq!(snapshot.max_concurrent_per_account, None);
    }

    #[test]
    fn the_account_bound_clamps_to_at_least_one_and_clears() {
        let budget = GuestBurnBudget::new_with_account_bound(2, 0);
        assert_eq!(budget.account_bound(), Some(1));
        assert_eq!(
            budget.snapshot().max_concurrent_per_account,
            Some(1),
            "the snapshot reports the effective bound"
        );
        budget.set_account_bound(None);
        assert_eq!(budget.account_bound(), None);
    }

    /// Oracle (#15577 slice 1): a heavy key that requeues immediately
    /// after every grant never passes a waiting light key. Each of
    /// five rounds queues the heavy waiter first and the light waiter
    /// second behind a blocker; releasing the blocker must grant
    /// light before heavy every round, bounding the light call's wait
    /// at one permit turnover per round despite sustained contention.
    #[test]
    fn a_heavy_key_that_requeues_every_round_never_passes_a_waiting_light_key() {
        const ROUNDS: usize = 5;
        let budget = Arc::new(GuestBurnBudget::new(1));
        // The heavy key carries a full-budget burn of attained debt
        // into the contention below; the light key carries none.
        budget.acquire("heavy", 20_000_000).settle(20_000_000);
        let mut blocker = Some(budget.acquire("blocker", 20_000_000));
        for round in 0..ROUNDS {
            let grants = Arc::new(Mutex::new(Vec::new()));
            let spawn_waiter = |key: &'static str| {
                let budget = Arc::clone(&budget);
                let grants = Arc::clone(&grants);
                thread::spawn(move || {
                    let permit = budget.acquire(key, 20_000_000);
                    grants.lock().unwrap().push(key);
                    permit.settle(20_000_000);
                })
            };
            // The heavy waiter queues first every round; arrival
            // order must not beat least-attained service.
            let heavy = spawn_waiter("heavy");
            wait_until(|| budget.waiting() == 1);
            let light = spawn_waiter("light");
            wait_until(|| budget.waiting() == 2);

            blocker.take().expect("blocker held").settle(20_000_000);
            heavy.join().unwrap();
            light.join().unwrap();
            assert_eq!(
                *grants.lock().unwrap(),
                ["light", "heavy"],
                "round {round}: the waiting light key is granted before the earlier heavy requeue"
            );
            // Re-arm the blocker while no waiter holds a permit, so
            // the next round starts from the same queued contention.
            blocker = Some(budget.acquire("blocker", 20_000_000));
        }
        if let Some(blocker) = blocker.take() {
            blocker.settle(20_000_000);
        }
        assert_eq!(budget.snapshot().in_flight, 0);
    }

    /// Oracle (#15577 slice 1): the per-account form of the same
    /// bound — a heavy account that requeues immediately after every
    /// grant never passes a waiting light account, over five rounds
    /// of identically staged contention.
    #[test]
    fn a_heavy_account_that_requeues_every_round_never_passes_a_waiting_light_account() {
        const ROUNDS: usize = 5;
        let budget = Arc::new(GuestBurnBudget::new(1));
        budget
            .acquire_charged("world-heavy-0", "acct-heavy", 20_000_000)
            .settle(20_000_000);
        let mut blocker = Some(budget.acquire_charged("world-blocker", "acct-blocker", 20_000_000));
        for round in 0..ROUNDS {
            let grants = Arc::new(Mutex::new(Vec::new()));
            let spawn_waiter = |key: &'static str, account: &'static str| {
                let budget = Arc::clone(&budget);
                let grants = Arc::clone(&grants);
                thread::spawn(move || {
                    let permit = budget.acquire_charged(key, account, 20_000_000);
                    grants.lock().unwrap().push(account);
                    permit.settle(20_000_000);
                })
            };
            let heavy = spawn_waiter("world-heavy", "acct-heavy");
            wait_until(|| budget.waiting() == 1);
            let light = spawn_waiter("world-light", "acct-light");
            wait_until(|| budget.waiting() == 2);

            blocker.take().expect("blocker held").settle(20_000_000);
            heavy.join().unwrap();
            light.join().unwrap();
            assert_eq!(
                *grants.lock().unwrap(),
                ["acct-light", "acct-heavy"],
                "round {round}: the waiting light account is granted before the earlier heavy requeue"
            );
            blocker = Some(budget.acquire_charged("world-blocker", "acct-blocker", 20_000_000));
        }
        if let Some(blocker) = blocker.take() {
            blocker.settle(20_000_000);
        }
        assert_eq!(budget.snapshot().in_flight, 0);
    }
}
