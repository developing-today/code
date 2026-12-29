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
//! Permits are granted by call class and attained service. A short
//! update goes before a long burn; within a class the waiting key
//! with the least settled fuel (decayed with a 100 ms half-life)
//! goes first. A waiter aged 100 ms is promoted ahead of younger
//! calls, so sustained short work cannot starve long work.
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
//!
//! Waiters use per-waiter condition variables. When a permit becomes
//! available, the budget wakes only the waiter selected by the grant
//! rule; it does not wake every spinner to contend for the state lock.
//! Changing the account bound wakes all waiters because it can make
//! several previously ineligible accounts grantable.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Half-life of attained service for grant ordering: a key's settled
/// fuel counts half as much after this long. The shorter window lets
/// an account that has been quiet regain priority while recent heavy
/// callers remain ordered behind newly active light callers.
const ATTAINED_HALF_LIFE: Duration = Duration::from_millis(100);
const MAX_FAIR_WAIT_AGE: Duration = Duration::from_millis(100);

/// Guest updates below this spend have completed as short calls in
/// the reference workload (about 2.3M fuel); once a key exceeds it,
/// keep slicing that key's later calls.
pub(crate) const SHORT_GUEST_CALL_FUEL: u64 = 3_000_000;

/// Fuel delta used by the direct adaptive-yield tests. Production timeslicing
/// uses the sandbox's epoch boundary because Wasmtime's in-callback fuel read
/// is not a reliable cumulative counter.
#[cfg(test)]
pub(crate) const GUEST_YIELD_FUEL_PER_TURN: u64 = 2_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CallClass {
    #[default]
    Unknown,
    Short,
    Long,
}

impl CallClass {
    const fn priority(self) -> u8 {
        match self {
            Self::Short => 0,
            Self::Unknown => 1,
            Self::Long => 2,
        }
    }
}

/// Default concurrency bound for the shared budget. Use one eighth of
/// the logical CPUs, rounded down and clamped to one, for guest calls;
/// the remaining capacity serves async actors, input drivers, journal
/// work and the OS. This tighter cap follows the reference-host p99
/// measurements: the quarter-core cap left the isolation ratio at 5.58x.
pub fn default_max_concurrent() -> usize {
    let logical_cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    default_max_concurrent_for(logical_cpus)
}

/// Derive the default guest burn pool bound from the logical CPU count.
/// Keep this pure so the reserved-capacity invariant can be tested across
/// small and large machines without depending on the CI host's CPU count.
fn default_max_concurrent_for(logical_cpus: usize) -> usize {
    (logical_cpus / 8).max(1)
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
    /// Epoch-deadline callbacks observed by this key's active permits.
    pub turn_checks: u64,
    /// Highest fuel-spent delta observed at one epoch deadline.
    pub max_turn_fuel_spent: u64,
    /// This key has completed an update that crossed the long-call
    /// fuel threshold and will keep using short scheduler turns.
    pub long_call: bool,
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

impl GuestBurnSnapshot {
    /// Whether every concurrency slot is currently occupied.
    #[must_use]
    pub const fn is_saturated(&self) -> bool {
        self.in_flight >= self.max_concurrent
    }

    /// Concurrency slots currently free (`max_concurrent - in_flight`, saturating at zero).
    #[must_use]
    pub const fn available_slots(&self) -> usize {
        self.max_concurrent.saturating_sub(self.in_flight)
    }

    /// Current slot utilization in permille (`0..=1_000`), or `0` when `max_concurrent` is zero.
    #[must_use]
    pub fn utilization_permille(&self) -> u64 {
        let cap = u128::try_from(self.max_concurrent).unwrap_or(u128::MAX);
        if cap == 0 {
            return 0;
        }
        let used = u128::try_from(self.in_flight).unwrap_or(u128::MAX);
        let ratio = used.saturating_mul(1_000) / cap;
        u64::try_from(ratio.min(1_000)).unwrap_or(1_000)
    }

    /// Sum of admitted calls across all keys, saturating on overflow.
    #[must_use]
    pub fn total_admitted(&self) -> u64 {
        self.keys
            .values()
            .fold(0_u64, |acc, key| acc.saturating_add(key.admitted))
    }

    /// Sum of wait events across all keys, saturating on overflow.
    #[must_use]
    pub fn total_waits(&self) -> u64 {
        self.keys
            .values()
            .fold(0_u64, |acc, key| acc.saturating_add(key.waits))
    }

    /// Sum of settled fuel across all keys, saturating on overflow.
    #[must_use]
    pub fn total_settled_fuel(&self) -> u64 {
        self.keys
            .values()
            .fold(0_u64, |acc, key| acc.saturating_add(key.settled_fuel))
    }

    /// Sum of cooperative turn yields across all keys, saturating on overflow.
    #[must_use]
    pub fn total_yields(&self) -> u64 {
        self.keys
            .values()
            .fold(0_u64, |acc, key| acc.saturating_add(key.yields))
    }

    /// Number of keys currently classified as long-call workloads.
    #[must_use]
    pub fn long_call_key_count(&self) -> usize {
        self.keys.values().filter(|key| key.long_call).count()
    }
}

#[derive(Default)]
struct KeyCharge {
    in_flight: usize,
    admitted: u64,
    waits: u64,
    settled_fuel: u64,
    yields: u64,
    turn_checks: u64,
    max_turn_fuel_spent: u64,
    /// Sticky classification from completed guest updates. A long
    /// update opts the key into turn slicing for later updates.
    call_class: CallClass,
    /// Decayed attained service (fuel) as of `attained_at`.
    attained: f64,
    attained_at: Option<Instant>,
}

impl KeyCharge {
    /// Attained service at `now`, with decay applied.
    fn attained_at(&self, now: Instant) -> f64 {
        let Some(at) = self.attained_at else {
            return self.attained;
        };
        let elapsed = now.saturating_duration_since(at).as_secs_f64();
        self.attained * 0.5_f64.powf(elapsed / ATTAINED_HALF_LIFE.as_secs_f64())
    }

    /// Fold a settled spend into attained service.
    fn settle(&mut self, fuel: u64, now: Instant) {
        self.attained = self.attained_at(now) + fuel as f64;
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

/// The instant grant-order scores are measured from; any fixed
/// instant before the first settle serves.
fn score_epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

struct Waiter {
    key: String,
    account: String,
    /// The call class priority and key score this waiter is filed
    /// under in its account's queue, kept so the entry can be found
    /// when the key settles or is reclassified.
    class: u8,
    key_score: Score,
    /// This waiter's own signal, so a grant wakes only the selected
    /// waiter rather than waking the whole contended queue (#19336).
    wake: Arc<Condvar>,
    enqueued_at: Instant,
}

/// One account's queued calls of one call class, named by
/// (class priority, account).
type QueueId = (u8, String);

/// Where a queue sorts in grant order: its class, its account's
/// score, then its first call's key score and ticket, so queues that
/// tie on attained service go in the order of their best waiting
/// call, as one flat ranking of every waiter would put them. The
/// account name keeps entries unique.
type QueueRank = (u8, Score, Score, u64, String);

/// One account's queued calls of one class, in key order then arrival.
struct AccountQueue {
    /// The rank this queue is filed under in the queue order.
    filed: QueueRank,
    waiters: BTreeSet<(Score, u64)>,
}

impl AccountQueue {
    const fn unfiled() -> Self {
        // Filed under a rank no live entry has; the caller's refile
        // replaces it with the real one.
        Self {
            filed: (u8::MAX, Score::NONE, Score::NONE, u64::MAX, String::new()),
            waiters: BTreeSet::new(),
        }
    }
}

/// Call class priorities, in grant order.
const CLASS_PRIORITIES: [u8; 3] = [
    CallClass::Short.priority(),
    CallClass::Unknown.priority(),
    CallClass::Long.priority(),
];

#[derive(Default)]
struct BudgetState {
    in_flight: usize,
    in_flight_max: usize,
    next_ticket: u64,
    max_concurrent_per_account: Option<usize>,
    keys: BTreeMap<String, KeyCharge>,
    accounts: BTreeMap<String, KeyCharge>,
    /// Every queued call by ticket. Tickets are issued under the
    /// lock in arrival order, so ticket order is age order.
    waiters: BTreeMap<u64, Waiter>,
    /// Queues with a waiting call, in grant order. Finding the next
    /// grant is a walk to the first queue whose account has room
    /// rather than a scan of every waiter (#19350): the scan ran
    /// under this lock on every release and every wake, so its cost
    /// grew with the queue exactly when the queue was long.
    queue_order: BTreeSet<QueueRank>,
    queues: BTreeMap<QueueId, AccountQueue>,
    /// Each account's oldest waiting ticket, in age order, for the
    /// aged-call rule; and every ticket waiting per account.
    account_heads: BTreeSet<(u64, String)>,
    account_tickets: BTreeMap<String, BTreeSet<u64>>,
    /// The tickets queued under each key, to refile when it settles
    /// or is reclassified.
    key_tickets: BTreeMap<String, Vec<u64>>,
}

impl BudgetState {
    fn key_mut(&mut self, key: &str) -> &mut KeyCharge {
        self.keys.entry(key.to_owned()).or_default()
    }

    fn account_mut(&mut self, account: &str) -> &mut KeyCharge {
        self.accounts.entry(account.to_owned()).or_default()
    }

    fn key_class(&self, key: &str) -> u8 {
        self.keys
            .get(key)
            .map_or(CallClass::Unknown, |charge| charge.call_class)
            .priority()
    }

    fn key_score(&self, key: &str) -> Score {
        self.keys.get(key).map_or(Score::NONE, KeyCharge::score)
    }

    fn account_score(&self, account: &str) -> Score {
        self.accounts
            .get(account)
            .map_or(Score::NONE, KeyCharge::score)
    }

    /// Refile the queued calls of `key` and `account` after either
    /// was charged or the key was reclassified.
    fn refile(&mut self, key: &str, account: &str) {
        self.refile_key(key);
        self.refile_account(account);
    }

    /// Refile the calls queued under `key` at its current class and
    /// score.
    fn refile_key(&mut self, key: &str) {
        let class = self.key_class(key);
        let score = self.key_score(key);
        let Some(tickets) = self.key_tickets.get(key) else {
            return;
        };
        let mut touched = Vec::new();
        for ticket in tickets {
            let Some(waiter) = self.waiters.get_mut(ticket) else {
                continue;
            };
            if waiter.class == class && waiter.key_score == score {
                continue;
            }
            let old = (waiter.class, waiter.account.clone());
            if let Some(queue) = self.queues.get_mut(&old) {
                queue.waiters.remove(&(waiter.key_score, *ticket));
            }
            let new = (class, waiter.account.clone());
            self.queues
                .entry(new.clone())
                .or_insert_with(AccountQueue::unfiled)
                .waiters
                .insert((score, *ticket));
            waiter.class = class;
            waiter.key_score = score;
            touched.push(old);
            touched.push(new);
        }
        for id in touched {
            self.refile_queue(&id);
        }
    }

    /// Refile every queue of `account` at its current score.
    fn refile_account(&mut self, account: &str) {
        for class in CLASS_PRIORITIES {
            self.refile_queue(&(class, account.to_owned()));
        }
    }

    /// Refile one queue in the queue order at its account's current
    /// score and its first call; drop it if it has no calls left.
    fn refile_queue(&mut self, id: &QueueId) {
        let score = self.account_score(&id.1);
        let Some(queue) = self.queues.get_mut(id) else {
            return;
        };
        let Some(&(key_score, ticket)) = queue.waiters.first() else {
            self.queue_order.remove(&queue.filed);
            self.queues.remove(id);
            return;
        };
        let rank = (id.0, score, key_score, ticket, id.1.clone());
        if queue.filed != rank {
            self.queue_order.remove(&queue.filed);
            self.queue_order.insert(rank.clone());
            queue.filed = rank;
        }
    }

    /// File a new queued call that arrived at `now`, the latest
    /// arrival so far; returns its ticket and wake signal.
    fn push_waiter(&mut self, key: &str, account: &str, now: Instant) -> (u64, Arc<Condvar>) {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        let class = self.key_class(key);
        let key_score = self.key_score(key);
        let wake = Arc::new(Condvar::new());
        let id = (class, account.to_owned());
        self.queues
            .entry(id.clone())
            .or_insert_with(AccountQueue::unfiled)
            .waiters
            .insert((key_score, ticket));
        let tickets = self.account_tickets.entry(account.to_owned()).or_default();
        if tickets.is_empty() {
            self.account_heads.insert((ticket, account.to_owned()));
        }
        tickets.insert(ticket);
        self.key_tickets
            .entry(key.to_owned())
            .or_default()
            .push(ticket);
        self.waiters.insert(
            ticket,
            Waiter {
                key: key.to_owned(),
                account: account.to_owned(),
                class,
                key_score,
                wake: Arc::clone(&wake),
                enqueued_at: now,
            },
        );
        self.refile_queue(&id);
        (ticket, wake)
    }

    /// Take a granted call off the queue.
    fn remove_waiter(&mut self, ticket: u64) {
        let Some(waiter) = self.waiters.remove(&ticket) else {
            return;
        };
        let id = (waiter.class, waiter.account);
        if let Some(queue) = self.queues.get_mut(&id) {
            queue.waiters.remove(&(waiter.key_score, ticket));
        }
        self.refile_queue(&id);
        let account = id.1;
        if let Some(tickets) = self.account_tickets.get_mut(&account) {
            let head = tickets.first().copied();
            tickets.remove(&ticket);
            if head == Some(ticket) {
                self.account_heads.remove(&(ticket, account.clone()));
                match tickets.first() {
                    Some(&next) => {
                        self.account_heads.insert((next, account));
                    }
                    None => {
                        self.account_tickets.remove(&account);
                    }
                }
            }
        }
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

    /// The ticket entitled to the next permit. A waiter aged past
    /// the bound is promoted, oldest first (arrival order). Otherwise
    /// eligible short calls precede long calls; within a class, least
    /// attained service wins by account and then key, then arrival.
    /// Accounts at their concurrency bound are skipped, never granted
    /// and never blocking the others.
    fn next_grant(&self, now: Instant) -> Option<u64> {
        // Each account's oldest call, oldest first: the first one whose
        // account has room is the oldest call that could run now.
        if let Some((ticket, _)) = self
            .account_heads
            .iter()
            .find(|(_, account)| self.account_has_room(account))
        {
            let aged = self.waiters.get(ticket).is_some_and(|waiter| {
                now.saturating_duration_since(waiter.enqueued_at) >= MAX_FAIR_WAIT_AGE
            });
            if aged {
                return Some(*ticket);
            }
        }
        self.queue_order
            .iter()
            .find(|(_, _, _, _, account)| self.account_has_room(account))
            .map(|(_, _, _, ticket, _)| *ticket)
    }

    /// The waiter [`Self::next_grant`] names.
    fn next_waiter(&self, now: Instant) -> Option<&Waiter> {
        self.next_grant(now)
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
        // Eligibility can change for any queued account, so wake every
        // waiter to re-evaluate the updated per-account bound.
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
        self.acquire_charged_with_classification(key, account, fuel_allowance, false)
    }

    /// Admit one guest call, optionally using and recording its
    /// per-key short/long update classification.
    pub fn acquire_charged_with_classification(
        self: &Arc<Self>,
        key: &str,
        account: &str,
        fuel_allowance: u64,
        classify_call: bool,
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
            let (ticket, wake) = state.push_waiter(key, account, Instant::now());
            state = self.wait_for_grant(state, account, ticket, &wake);
            Self::admit(&mut state, key, account);
            self.wake_next(&state);
        }
        let call_class = if classify_call {
            state.key_mut(key).call_class
        } else {
            CallClass::Unknown
        };
        GuestBurnPermit {
            budget: Arc::clone(self),
            key: key.to_owned(),
            account: account.to_owned(),
            fuel_allowance,
            classify_call,
            call_class,
            turn_checks: 0,
            max_turn_fuel_spent: 0,
            charged: 0,
            settled: false,
        }
    }

    /// Block until the queued `ticket` is entitled to a permit, then
    /// take it off the queue. The caller admits it.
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
                && state.next_grant(Instant::now()) == Some(ticket)
            {
                state.remove_waiter(ticket);
                return state;
            }
            if woken {
                // A stale or spurious wake may no longer be entitled;
                // pass the signal to the waiter selected now.
                self.wake_next(&state);
            }
            state = wake
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            woken = true;
        }
    }

    /// Wake only the waiter entitled to the next free permit. Each
    /// waiter's condition variable avoids the O(W²) wake-and-recheck
    /// herd that made busy spinners contend for the budget mutex (#19336).
    fn wake_next(&self, state: &BudgetState) {
        if state.in_flight >= self.max_concurrent {
            return;
        }
        if let Some(waiter) = state.next_waiter(Instant::now()) {
            waiter.wake.notify_one();
        }
    }

    /// End one turn of an admitted call at a quantum boundary: charge
    /// `fuel` (spent since the turn began), give the permit up, and
    /// take it back under the grant rule. Returns whether another
    /// call ran in between. With no waiter ahead, the call keeps its
    /// permit without waiting.
    fn yield_turn(
        &self,
        key: &str,
        account: &str,
        fuel: u64,
        call_class: Option<CallClass>,
    ) -> bool {
        let mut state = self.lock_state();
        let now = Instant::now();
        state.in_flight = state.in_flight.saturating_sub(1);
        let charge = state.key_mut(key);
        charge.in_flight = charge.in_flight.saturating_sub(1);
        charge.settle(fuel, now);
        if let Some(call_class) = call_class {
            charge.call_class = call_class;
        }
        let charge = state.account_mut(account);
        charge.in_flight = charge.in_flight.saturating_sub(1);
        charge.settle(fuel, now);
        state.refile(key, account);
        let (ticket, wake) = state.push_waiter(key, account, now);
        let yielded = state.next_grant(now) != Some(ticket);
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

    fn release(
        &self,
        key: &str,
        account: &str,
        fuel_charged: u64,
        completed_call_fuel: Option<u64>,
        turn_checks: u64,
        max_turn_fuel_spent: u64,
    ) {
        let mut state = self.lock_state();
        state.in_flight = state.in_flight.saturating_sub(1);
        let charge = state.key_mut(key);
        charge.in_flight = charge.in_flight.saturating_sub(1);
        charge.settle(fuel_charged, Instant::now());
        charge.turn_checks = charge.turn_checks.saturating_add(turn_checks);
        charge.max_turn_fuel_spent = charge.max_turn_fuel_spent.max(max_turn_fuel_spent);
        if let Some(fuel) = completed_call_fuel {
            if fuel >= SHORT_GUEST_CALL_FUEL {
                state.key_mut(key).call_class = CallClass::Long;
            } else if state.key_mut(key).call_class != CallClass::Long {
                state.key_mut(key).call_class = CallClass::Short;
            }
        }
        let charge = state.account_mut(account);
        charge.in_flight = charge.in_flight.saturating_sub(1);
        charge.settle(fuel_charged, Instant::now());
        state.refile(key, account);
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
                            turn_checks: charge.turn_checks,
                            max_turn_fuel_spent: charge.max_turn_fuel_spent,
                            long_call: charge.call_class == CallClass::Long,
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
    classify_call: bool,
    call_class: CallClass,
    turn_checks: u64,
    max_turn_fuel_spent: u64,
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
            self.classify_call.then_some(fuel_spent),
            self.turn_checks,
            self.max_turn_fuel_spent,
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
        self.budget.yield_turn(
            &self.key,
            &self.account,
            fuel,
            self.classify_call.then_some(self.call_class),
        )
    }

    /// Offer an active call's permit at an epoch boundary. Epoch callbacks
    /// are the runtime's fixed time slice; they must drive yielding directly
    /// because the fuel counter read inside Wasmtime callbacks is not
    /// cumulative. Exact fuel is still charged when the call settles.
    pub fn yield_turn_at_epoch(&mut self, observed_fuel_spent: u64) -> bool {
        self.turn_checks = self.turn_checks.saturating_add(1);
        let observed_turn_fuel = observed_fuel_spent.saturating_sub(self.charged);
        self.max_turn_fuel_spent = self.max_turn_fuel_spent.max(observed_turn_fuel);
        if self.classify_call {
            self.call_class = CallClass::Long;
        }
        self.budget.yield_turn(
            &self.key,
            &self.account,
            0,
            self.classify_call.then_some(self.call_class),
        )
    }

    /// Apply the observed per-key policy at a quantum boundary. A
    /// short key gets a warm-up budget before its first long call is
    /// reclassified; unknown and long keys use the small turn slice.
    pub fn yield_turn_adaptively(
        &mut self,
        fuel_spent: u64,
        turn_fuel: u64,
        short_call_warmup_fuel: u64,
    ) -> bool {
        self.turn_checks = self.turn_checks.saturating_add(1);
        let fuel_since_turn = fuel_spent.saturating_sub(self.charged);
        self.max_turn_fuel_spent = self.max_turn_fuel_spent.max(fuel_since_turn);
        let minimum_fuel = match self.call_class {
            CallClass::Short => short_call_warmup_fuel,
            CallClass::Unknown | CallClass::Long => turn_fuel,
        };
        if fuel_since_turn < minimum_fuel {
            return false;
        }
        if self.call_class == CallClass::Short {
            self.call_class = CallClass::Long;
        }
        self.yield_turn(fuel_spent)
    }
}

impl Drop for GuestBurnPermit {
    fn drop(&mut self) {
        if !self.settled {
            self.budget.release(
                &self.key,
                &self.account,
                self.fuel_allowance.saturating_sub(self.charged),
                self.classify_call.then_some(self.fuel_allowance),
                self.turn_checks,
                self.max_turn_fuel_spent,
            );
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    use proptest::prelude::*;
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
    fn short_guest_waiters_preempt_long_calls_and_aging_preserves_fairness() {
        let now = Instant::now();
        let mut state = BudgetState::default();
        state.keys.insert(
            "long".to_owned(),
            KeyCharge {
                call_class: CallClass::Long,
                attained: 0.0,
                attained_at: Some(now),
                ..KeyCharge::default()
            },
        );
        state.keys.insert(
            "short".to_owned(),
            KeyCharge {
                call_class: CallClass::Short,
                attained: 100.0,
                attained_at: Some(now),
                ..KeyCharge::default()
            },
        );
        let (long, _) = state.push_waiter("long", "account-long", now);
        let (short, _) = state.push_waiter("short", "account-short", now);

        assert_eq!(
            state.next_grant(now),
            Some(short),
            "short call outranks attained debt"
        );
        state.waiters.get_mut(&long).unwrap().enqueued_at = now - MAX_FAIR_WAIT_AGE;
        assert_eq!(
            state.next_grant(now),
            Some(long),
            "aged long call gets a turn"
        );
    }

    /// Grants per second through a two-permit budget with `waiters`
    /// threads each looping short calls, to show whether the grant
    /// path's cost grows with the queue (#19350). A budget whose
    /// grant path costs O(waiters) under its lock loses rate as
    /// waiters are added; one that does not holds near
    /// `bound / work`. Measurement only: run with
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
    fn fresh_accounts_tied_on_attained_service_go_in_arrival_order() {
        // Kept order (#19350): accounts with no attained service tie,
        // and the tie goes to the earlier call, not to the account
        // whose name sorts first.
        let now = Instant::now();
        let mut state = BudgetState::default();
        let (first, _) = state.push_waiter("world-z", "acct-z", now);
        let (second, _) = state.push_waiter("world-a", "acct-a", now);
        assert_eq!(state.next_grant(now), Some(first));
        state.remove_waiter(first);
        assert_eq!(state.next_grant(now), Some(second));
        state.remove_waiter(second);
        assert_eq!(state.next_grant(now), None);
        assert!(state.queues.is_empty() && state.queue_order.is_empty());
        assert!(state.account_heads.is_empty() && state.account_tickets.is_empty());
        assert!(state.key_tickets.is_empty());
    }

    #[test]
    fn a_queued_call_moves_back_when_its_account_settles_while_it_waits() {
        // Refiling (#19350): the queue is kept in grant order, so a
        // settle by an account with a call already queued must move
        // that call behind a lighter account's.
        let now = Instant::now();
        let mut state = BudgetState::default();
        let (x, _) = state.push_waiter("world-x", "acct-x", now);
        let (y, _) = state.push_waiter("world-y", "acct-y", now);
        assert_eq!(state.next_grant(now), Some(x));

        // Another of acct-x's calls settles heavily while x waits.
        state.key_mut("world-x-holder").settle(20_000_000, now);
        state.account_mut("acct-x").settle(20_000_000, now);
        state.refile("world-x-holder", "acct-x");
        assert_eq!(state.next_grant(now), Some(y));
    }

    #[test]
    fn a_queued_call_changes_class_when_its_key_is_reclassified() {
        let now = Instant::now();
        let mut state = BudgetState::default();
        let (first, _) = state.push_waiter("world-1", "acct-1", now);
        let (second, _) = state.push_waiter("world-2", "acct-2", now);
        assert_eq!(state.next_grant(now), Some(first), "unknown calls tie");

        state.key_mut("world-1").call_class = CallClass::Long;
        state.refile("world-1", "acct-1");
        assert_eq!(state.next_grant(now), Some(second), "a long call goes last");

        state.key_mut("world-2").call_class = CallClass::Long;
        state.refile("world-2", "acct-2");
        assert_eq!(state.next_grant(now), Some(first), "both long: arrival");
    }

    #[test]
    fn an_aged_call_whose_account_is_full_does_not_block_the_next_oldest() {
        let now = Instant::now();
        let mut state = BudgetState {
            max_concurrent_per_account: Some(1),
            ..BudgetState::default()
        };
        let (full, _) = state.push_waiter("world-1", "acct-full", now);
        let (open, _) = state.push_waiter("world-2", "acct-open", now);
        state.key_mut("world-2").call_class = CallClass::Long;
        state.refile("world-2", "acct-open");
        assert_eq!(state.next_grant(now), Some(full));

        state.account_mut("acct-full").in_flight = 1;
        let aged = now + MAX_FAIR_WAIT_AGE;
        assert_eq!(state.next_grant(aged), Some(open));
        state.remove_waiter(open);
        assert_eq!(state.next_grant(aged), None, "the full account waits");
    }

    #[test]
    fn guest_burn_attained_service_halves_after_one_half_life() {
        let now = Instant::now();
        let charge = KeyCharge {
            attained: 8.0,
            attained_at: Some(now - ATTAINED_HALF_LIFE),
            ..KeyCharge::default()
        };
        assert!((charge.attained_at(now) - 4.0).abs() < 1e-9);
    }

    /// Oracle: for any logical CPU count above the small-host floor,
    /// the automatic guest pool is one eighth of the machine; the
    /// quarter-core cap left isolation p99 at 5.58x under 15 spinners.
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn default_burn_pool_reserves_runtime_headroom(logical_cpus in 1usize..=1024) {
            prop_assert_eq!(
                default_max_concurrent_for(logical_cpus),
                (logical_cpus / 8).max(1),
            );
        }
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
        // Oracle: targeted wakes lose no grant under repeated turns and
        // per-account bounds; every key and account settles exactly once.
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
        assert_eq!(snapshot.accounts.len(), 4);
        assert!(
            snapshot.accounts.values().all(|account| {
                account.admitted == 12 && account.settled_fuel == 12 * 60 && account.in_flight == 0
            }),
            "each account preserves its bound and exact charge: {snapshot:?}"
        );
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
    fn guest_burn_update_classification_adapts_warmup_and_turns() {
        let budget = Arc::new(GuestBurnBudget::new(1));
        let first =
            budget.acquire_charged_with_classification("spinner", "account", 10_000_000, true);
        assert_eq!(first.call_class, CallClass::Unknown);
        first.settle(2_000_000);
        assert_eq!(
            budget.lock_state().keys["spinner"].call_class,
            CallClass::Short
        );

        let mut short =
            budget.acquire_charged_with_classification("spinner", "account", 10_000_000, true);
        assert_eq!(short.call_class, CallClass::Short);
        assert!(!short.yield_turn_adaptively(2_499_999, 250_000, SHORT_GUEST_CALL_FUEL));
        assert_eq!(budget.snapshot().keys["spinner"].settled_fuel, 2_000_000);
        assert!(!short.yield_turn_adaptively(
            SHORT_GUEST_CALL_FUEL,
            250_000,
            SHORT_GUEST_CALL_FUEL
        ));
        assert_eq!(short.call_class, CallClass::Long);
        short.settle(3_000_000);
        assert_eq!(
            budget.lock_state().keys["spinner"].call_class,
            CallClass::Long
        );

        let mut long =
            budget.acquire_charged_with_classification("spinner", "account", 10_000_000, true);
        assert_eq!(long.call_class, CallClass::Long);
        assert!(!long.yield_turn_adaptively(250_000, 250_000, SHORT_GUEST_CALL_FUEL));
        assert_eq!(budget.snapshot().keys["spinner"].settled_fuel, 5_250_000);
        long.settle(500_000);
        assert_eq!(budget.snapshot().keys["spinner"].settled_fuel, 5_500_000);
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
            let gave_way = spinner.yield_turn_adaptively(5_000, 250, SHORT_GUEST_CALL_FUEL);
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
    fn an_unknown_call_offers_its_permit_at_the_measured_epoch_fuel_delta() {
        // #15577: the hardware profile observed 4,890 fuel in one
        // 125us epoch. Unknown calls must yield at that scale when a
        // lighter waiter is queued, rather than waiting for 125k fuel.
        let budget = Arc::new(GuestBurnBudget::new(1));
        let mut spinner =
            budget.acquire_charged_with_classification("spinner", "account", 10_000_000, true);
        assert_eq!(spinner.call_class, CallClass::Unknown);
        let victim_budget = Arc::clone(&budget);
        let victim = thread::spawn(move || victim_budget.acquire("victim", 10).settle(10));
        wait_until(|| budget.waiting() == 1);
        let spinner = thread::spawn(move || {
            let gave_way = spinner.yield_turn_adaptively(
                4_890,
                GUEST_YIELD_FUEL_PER_TURN,
                SHORT_GUEST_CALL_FUEL,
            );
            spinner.settle(4_890);
            gave_way
        });
        victim.join().unwrap();
        assert!(spinner.join().unwrap(), "the unknown call gave way");
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight_max, 1, "the bound held throughout");
        assert_eq!(snapshot.keys["spinner"].yields, 1);
        assert_eq!(snapshot.keys["spinner"].max_turn_fuel_spent, 4_890);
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

    #[test]
    fn guest_burn_snapshot_telemetry_helpers_aggregate_and_bound_values() {
        let budget = Arc::new(GuestBurnBudget::new(2));
        let idle = budget.snapshot();
        assert!(!idle.is_saturated());
        assert_eq!(idle.available_slots(), 2);
        assert_eq!(idle.utilization_permille(), 0);
        assert_eq!(idle.total_admitted(), 0);
        assert_eq!(idle.total_waits(), 0);
        assert_eq!(idle.total_settled_fuel(), 0);
        assert_eq!(idle.total_yields(), 0);
        assert_eq!(idle.long_call_key_count(), 0);

        let p1 = budget.acquire("world-a", 1_000);
        let half = budget.snapshot();
        assert!(!half.is_saturated());
        assert_eq!(half.available_slots(), 1);
        assert_eq!(half.utilization_permille(), 500);
        assert_eq!(half.total_admitted(), 1);

        let p2 = budget.acquire("world-b", 2_000);
        let full = budget.snapshot();
        assert!(full.is_saturated());
        assert_eq!(full.available_slots(), 0);
        assert_eq!(full.utilization_permille(), 1_000);
        assert_eq!(full.total_admitted(), 2);

        p1.settle(300);
        p2.settle(700);
        let done = budget.snapshot();
        assert!(!done.is_saturated());
        assert_eq!(done.available_slots(), 2);
        assert_eq!(done.total_admitted(), 2);
        assert_eq!(done.total_settled_fuel(), 1_000);
        assert_eq!(done.total_yields(), 0);

        let zero_cap = GuestBurnSnapshot {
            max_concurrent: 0,
            max_concurrent_per_account: None,
            in_flight: 0,
            in_flight_max: 0,
            keys: BTreeMap::from([(
                "heavy".to_owned(),
                GuestBurnKeySnapshot {
                    in_flight: 0,
                    admitted: 4,
                    waits: 2,
                    settled_fuel: 500,
                    yields: 3,
                    turn_checks: 5,
                    max_turn_fuel_spent: 100,
                    long_call: true,
                },
            )]),
            accounts: BTreeMap::new(),
        };
        assert_eq!(zero_cap.utilization_permille(), 0);
        assert_eq!(zero_cap.total_waits(), 2);
        assert_eq!(zero_cap.total_yields(), 3);
        assert_eq!(zero_cap.long_call_key_count(), 1);
    }
}
