//! World→account ownership for guest-burn charges (#1067, F12.10
//! per-account quotas; design:
//! `doc/2026-11-23_design_id1067-account-quotas.md`).
//!
//! Every guest call is charged to an account at the
//! [`crate::guest_burn`] funnel. Which account is the ownership
//! question the issue carried through slices 1–2; Drewry decided it
//! on 2026-11-22: **the calling account pays by default**, with an
//! **admin registry** entry and the world's **creator principal**
//! as per-world overrides. Resolution order:
//!
//! 1. an explicit registry entry naming an account wins;
//! 2. a world configured for creator-principal charging charges
//!    its recorded creator — and a world so configured with *no*
//!    recorded creator is an error, never a silent fall-through to
//!    the caller (charging the wrong account quietly is the failure
//!    the rejected directory-derived option would have baked in);
//! 3. otherwise the calling account pays;
//! 4. a call carrying no caller identity at this layer (the actor's
//!    events know participant ids, not accounts — see the design
//!    doc) is charged to the world's own charge key as its account
//!    bucket, visible in the budget's per-account counters.
//!
//! The registry is runtime configuration, like
//! [`crate::world_limits::RuntimeLimits`]: an admin-maintained JSON
//! mapping, installed once by the serve path, never journaled.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// How a world with no explicit registry account is charged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChargeMode {
    /// The calling account pays (the decided default).
    #[default]
    Caller,
    /// The world's recorded creator principal pays.
    Creator,
}

/// One world's entry in the account registry: an explicit account
/// override, a charging-mode opt-in, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldChargeConfig {
    /// The account this world's burns are charged to, overriding
    /// every other resolution step. `None` = no explicit override.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The charging mode used when `account` is `None`.
    pub mode: ChargeMode,
}

/// The admin registry mapping worlds to their charge configuration
/// (option (b) of the ownership decision). World ids are the same
/// charge keys the composition layer installs on each guest.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldAccountRegistry {
    /// Per-world charge configuration, by world id.
    pub worlds: BTreeMap<String, WorldChargeConfig>,
}

impl WorldAccountRegistry {
    /// An empty registry: every world resolves by its local config.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one world's charge configuration.
    pub fn insert(&mut self, world: impl Into<String>, config: WorldChargeConfig) {
        self.worlds.insert(world.into(), config);
    }

    /// One world's registry configuration, if it has an entry.
    pub fn config_for(&self, world: &str) -> Option<&WorldChargeConfig> {
        self.worlds.get(world)
    }

    /// One world's explicit registry account, if its entry names
    /// one (the override that wins resolution outright).
    pub fn account_for(&self, world: &str) -> Option<&str> {
        self.config_for(world)
            .and_then(|config| config.account.as_deref())
    }

    /// Whether the registry names no world at all.
    pub fn is_empty(&self) -> bool {
        self.worlds.is_empty()
    }

    /// Number of worlds configured in this registry.
    #[must_use]
    pub fn len(&self) -> usize {
        self.worlds.len()
    }

    /// Parse a registry from its JSON file shape:
    /// `{ "worlds": { "<world-id>": { "account": "...", "mode": "creator" } } }`.
    ///
    /// # Errors
    ///
    /// The JSON is malformed or names an unknown field or mode.
    pub fn from_json_str(json: &str) -> Result<Self> {
        serde_json::from_str(json).context("parse world account registry")
    }

    /// Load a registry from a JSON file. A missing file is an
    /// error, not an empty registry: an admin who configured a
    /// registry path and typo'd it must not silently lose every
    /// override.
    ///
    /// # Errors
    ///
    /// The file cannot be read, or its contents do not parse.
    pub fn load_json(path: &Path) -> Result<Self> {
        let json = std::fs::read_to_string(path)
            .with_context(|| format!("read world account registry {}", path.display()))?;
        Self::from_json_str(&json)
    }

    /// The process-wide registry every restored guest draws from:
    /// the one the serve path installed, or an empty registry when
    /// it installed none.
    pub fn shared() -> Arc<Self> {
        let slot = Self::slot()
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(&slot.registry)
    }

    /// Install the process-wide registry (the serve path, once, at
    /// startup, before any world opens). The first install wins —
    /// one hub, one registry — and the return value says whether
    /// this call installed it; a later install attempt changes
    /// nothing.
    pub fn install_shared(registry: Self) -> bool {
        let mut slot = Self::slot()
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.installed {
            return false;
        }
        slot.registry = Arc::new(registry);
        slot.installed = true;
        true
    }

    fn slot() -> &'static std::sync::RwLock<RegistrySlot> {
        static SLOT: OnceLock<std::sync::RwLock<RegistrySlot>> = OnceLock::new();
        SLOT.get_or_init(|| {
            std::sync::RwLock::new(RegistrySlot {
                registry: Arc::new(Self::new()),
                installed: false,
            })
        })
    }
}

/// The shared-registry slot: the current registry plus whether the
/// serve path has claimed it yet (see
/// [`WorldAccountRegistry::install_shared`]).
#[derive(Debug)]
struct RegistrySlot {
    registry: Arc<WorldAccountRegistry>,
    installed: bool,
}

/// A refused world hold against an account's world-count quota
/// (#1067, F12.10).
///
/// Typed and recoverable, like [`FuelRateRefusal`]: the account is
/// unharmed, nothing was created, and the same creation can succeed
/// after the account frees a world or the quota is raised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountWorldRefusal {
    /// The account that asked for one world too many.
    pub account: String,
    /// The account's world-count limit.
    pub limit: u32,
    /// Worlds the account already holds.
    pub held: u32,
}

impl std::fmt::Display for AccountWorldRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "account {} holds {} worlds, at its {}-world quota",
            self.account, self.held, self.limit
        )
    }
}

impl std::error::Error for AccountWorldRefusal {}

/// Per-account world-count ledger (#1067, F12.10).
///
/// Deterministic accounting, no I/O: `try_acquire` records one
/// world's hold under an account, refusing a hold past the limit
/// whole — nothing is recorded and `held_by` does not move — so a
/// refused creation leaves the ledger exactly as it was. Recording
/// a world the account already holds is idempotent (a reopen, not
/// a new hold) and never refused. A `max_worlds` of `0` means no
/// bound, mirroring the per-account burn bound's `0`, so an
/// unconfigured hub runs exactly as before.
///
/// The ledger counts holds the hub attributed, in hub lifetime:
/// worlds that predate the attribution (created before a restart,
/// or through a path that carries no account) are not counted
/// against any account. Persisting ownership across restarts is a
/// later slice; storage-byte accounting is the companion ledger
/// below.
#[derive(Debug, Clone, Default)]
pub struct AccountWorldQuota {
    max_worlds: u32,
    held: BTreeMap<String, BTreeSet<String>>,
}

impl AccountWorldQuota {
    /// A fresh ledger enforcing `max_worlds` worlds per account.
    #[must_use]
    pub const fn new(max_worlds: u32) -> Self {
        Self {
            max_worlds,
            held: BTreeMap::new(),
        }
    }

    /// The per-account world limit this ledger enforces (`0` = unbounded).
    #[must_use]
    pub const fn max_worlds(&self) -> u32 {
        self.max_worlds
    }

    /// Worlds currently held by `account`.
    #[must_use]
    pub fn held_by(&self, account: &str) -> u32 {
        self.held
            .get(account)
            .map_or(0, |worlds| u32::try_from(worlds.len()).unwrap_or(u32::MAX))
    }

    /// Whether `account` already holds `world`.
    #[must_use]
    pub fn contains(&self, account: &str, world: &str) -> bool {
        self.held
            .get(account)
            .is_some_and(|worlds| worlds.contains(world))
    }

    /// Number of accounts currently holding at least one world.
    #[must_use]
    pub fn account_count(&self) -> usize {
        self.held.len()
    }

    /// Total world holds recorded across all accounts.
    #[must_use]
    pub fn total_held(&self) -> usize {
        self.held.values().map(BTreeSet::len).sum()
    }

    /// Remaining world slots available to `account`, or `None` when unbounded (`max_worlds == 0`).
    #[must_use]
    pub fn remaining_for(&self, account: &str) -> Option<u32> {
        if self.max_worlds == 0 {
            None
        } else {
            Some(self.max_worlds.saturating_sub(self.held_by(account)))
        }
    }

    /// Record `world` under `account`.
    ///
    /// Returns whether the world is newly held: `true` for a new
    /// hold, `false` when the account already held it (a reopen).
    ///
    /// # Errors
    ///
    /// Returns [`AccountWorldRefusal`] — recording nothing — when
    /// the account is already at its limit and does not hold this
    /// world.
    pub fn try_acquire(&mut self, account: &str, world: &str) -> Result<bool, AccountWorldRefusal> {
        if self.contains(account, world) {
            return Ok(false);
        }
        let held = self.held_by(account);
        if self.max_worlds > 0 && held >= self.max_worlds {
            return Err(AccountWorldRefusal {
                account: account.to_owned(),
                limit: self.max_worlds,
                held,
            });
        }
        self.held
            .entry(account.to_owned())
            .or_default()
            .insert(world.to_owned());
        Ok(true)
    }

    /// Forget `world` under `account`, dropping empty accounts.
    /// Saturates: releasing a world the account does not hold
    /// changes nothing.
    pub fn release(&mut self, account: &str, world: &str) {
        if let Some(worlds) = self.held.get_mut(account) {
            worlds.remove(world);
            if worlds.is_empty() {
                self.held.remove(account);
            }
        }
    }
}

/// A refused storage charge against an account's storage quota
/// (#1067, F12.10).
///
/// Typed and recoverable, like [`AccountWorldRefusal`]: the account
/// is unharmed, nothing was charged, and the same charge can
/// succeed after the account frees storage or the quota is raised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountStorageRefusal {
    /// The account that asked for more storage than it has.
    pub account: String,
    /// The account's storage limit in bytes.
    pub limit_bytes: u64,
    /// Storage bytes already charged when the charge was refused.
    pub charged_bytes: u64,
    /// Storage bytes the refused charge asked for.
    pub requested_bytes: u64,
}

impl std::fmt::Display for AccountStorageRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "account {} charged {} bytes, at its {}-byte storage quota ({} requested)",
            self.account, self.charged_bytes, self.limit_bytes, self.requested_bytes
        )
    }
}

impl std::error::Error for AccountStorageRefusal {}

/// Per-account storage ledger (#1067, F12.10).
///
/// Deterministic accounting, no I/O: `try_charge` adds storage
/// bytes under an account, refusing a charge past the limit whole
/// — nothing is charged and `charged_by` does not move — so a
/// refused write leaves the ledger exactly as it was. A
/// `max_bytes` of `0` means no bound, mirroring
/// [`AccountWorldQuota`]'s `0`, so an unconfigured hub runs exactly
/// as before.
///
/// This is the contract half only: hub wiring that measures a
/// world's bytes and charges them here is a later slice, which
/// reads this ledger.
#[derive(Debug, Clone, Default)]
pub struct AccountStorageQuota {
    max_bytes: u64,
    charged: BTreeMap<String, u64>,
}

impl AccountStorageQuota {
    /// A fresh ledger enforcing `max_bytes` storage bytes per
    /// account (`0` = unbounded).
    #[must_use]
    pub const fn new(max_bytes: u64) -> Self {
        Self {
            max_bytes,
            charged: BTreeMap::new(),
        }
    }

    /// The per-account storage limit this ledger enforces in bytes
    /// (`0` = unbounded).
    #[must_use]
    pub const fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    /// Storage bytes currently charged to `account`.
    #[must_use]
    pub fn charged_by(&self, account: &str) -> u64 {
        self.charged.get(account).copied().unwrap_or(0)
    }

    /// Number of accounts currently carrying a non-zero storage charge.
    #[must_use]
    pub fn account_count(&self) -> usize {
        self.charged.len()
    }

    /// Total storage bytes charged across all accounts, saturating on overflow.
    #[must_use]
    pub fn total_charged_bytes(&self) -> u64 {
        self.charged
            .values()
            .copied()
            .fold(0u64, u64::saturating_add)
    }

    /// Remaining storage bytes available to `account`, or `None` when unbounded (`max_bytes == 0`).
    #[must_use]
    pub fn remaining_bytes_for(&self, account: &str) -> Option<u64> {
        if self.max_bytes == 0 {
            None
        } else {
            Some(self.max_bytes.saturating_sub(self.charged_by(account)))
        }
    }

    /// Charge `bytes` to `account`, or refuse the whole charge.
    ///
    /// # Errors
    ///
    /// Returns [`AccountStorageRefusal`] — charging nothing — when
    /// the charge would take the account's total past the limit (or
    /// overflow). A charge larger than the limit itself is refused
    /// even from zero.
    pub fn try_charge(&mut self, account: &str, bytes: u64) -> Result<(), AccountStorageRefusal> {
        let charged = self.charged_by(account);
        match charged.checked_add(bytes) {
            Some(total) if self.max_bytes == 0 || total <= self.max_bytes => {
                if total == 0 {
                    self.charged.remove(account);
                } else {
                    self.charged.insert(account.to_owned(), total);
                }
                Ok(())
            }
            _ => Err(AccountStorageRefusal {
                account: account.to_owned(),
                limit_bytes: self.max_bytes,
                charged_bytes: charged,
                requested_bytes: bytes,
            }),
        }
    }

    /// Release `bytes` from `account`, saturating at zero and
    /// dropping empty accounts. Saturates: releasing more than
    /// charged, or from an account with no charges, changes nothing
    /// beyond zeroing.
    pub fn release(&mut self, account: &str, bytes: u64) {
        let remaining = self.charged_by(account).saturating_sub(bytes);
        if remaining == 0 {
            self.charged.remove(account);
        } else {
            self.charged.insert(account.to_owned(), remaining);
        }
    }
}

/// Why a charge could not be resolved to an account.
#[derive(Debug, thiserror::Error)]
pub enum ChargeResolutionError {
    /// The world is configured for creator-principal charging but
    /// carries no recorded creator. Failing visibly — the call does
    /// not run — is the decided behaviour: falling back to the
    /// caller would charge an account nobody chose for this world.
    #[error(
        "world {world} is configured for creator-principal charging but has no recorded creator"
    )]
    CreatorNotRecorded {
        /// The world's charge key (its world id).
        world: String,
    },
}

/// Resolve the account one guest call is charged to, in the
/// decision's precedence order. `config` is the world's effective
/// charge configuration (its registry entry where it has one, else
/// its locally installed config); `creator` is the world's recorded
/// creator where it carries one; `caller` is the calling account
/// where the composition layer knows it.
///
/// # Errors
///
/// [`ChargeResolutionError::CreatorNotRecorded`] when the world is
/// configured for creator charging and carries no creator.
pub fn resolve_charge_account(
    world: &str,
    config: &WorldChargeConfig,
    creator: Option<&str>,
    caller: Option<&str>,
) -> Result<String, ChargeResolutionError> {
    if let Some(account) = &config.account {
        return Ok(account.clone());
    }
    if config.mode == ChargeMode::Creator {
        return creator.map(str::to_owned).ok_or_else(|| {
            ChargeResolutionError::CreatorNotRecorded {
                world: world.to_owned(),
            }
        });
    }
    Ok(caller.map_or_else(|| world.to_owned(), str::to_owned))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn config(account: Option<&str>, mode: ChargeMode) -> WorldChargeConfig {
        WorldChargeConfig {
            account: account.map(str::to_owned),
            mode,
        }
    }

    #[test]
    fn a_registry_account_wins_over_creator_and_caller() {
        // Oracle (#1067 decision): precedence is registry, then
        // creator-principal configuration, then the caller — an
        // explicit entry beats both other candidates present.
        let resolved = resolve_charge_account(
            "world-1",
            &config(Some("acct-registry"), ChargeMode::Creator),
            Some("acct-creator"),
            Some("acct-caller"),
        )
        .unwrap();
        assert_eq!(resolved, "acct-registry");
    }

    #[test]
    fn creator_mode_charges_the_recorded_creator_not_the_caller() {
        let resolved = resolve_charge_account(
            "world-1",
            &config(None, ChargeMode::Creator),
            Some("acct-creator"),
            Some("acct-caller"),
        )
        .unwrap();
        assert_eq!(resolved, "acct-creator");
    }

    #[test]
    fn creator_mode_without_a_recorded_creator_fails_visibly() {
        // The caller is present and chargeable — the resolution
        // must still refuse rather than quietly charge them.
        let error = resolve_charge_account(
            "world-1",
            &config(None, ChargeMode::Creator),
            None,
            Some("acct-caller"),
        )
        .unwrap_err();
        assert!(
            matches!(error, ChargeResolutionError::CreatorNotRecorded { .. }),
            "expected CreatorNotRecorded, got {error:?}"
        );
        assert!(
            error.to_string().contains("world-1"),
            "the error names the world: {error}"
        );
    }

    #[test]
    fn the_default_charges_the_calling_account() {
        let resolved = resolve_charge_account(
            "world-1",
            &config(None, ChargeMode::Caller),
            Some("acct-creator"),
            Some("acct-caller"),
        )
        .unwrap();
        assert_eq!(resolved, "acct-caller");
    }

    #[test]
    fn a_callerless_call_charges_the_worlds_own_bucket() {
        // No caller identity reaches this layer for actor-internal
        // calls; the charge lands on the world's own key, where the
        // budget's per-account counters show it under the world's
        // name — never on some other account.
        let resolved =
            resolve_charge_account("world-1", &config(None, ChargeMode::Caller), None, None)
                .unwrap();
        assert_eq!(resolved, "world-1");
    }

    #[test]
    fn the_registry_parses_its_json_shape_and_round_trips() {
        let registry = WorldAccountRegistry::from_json_str(
            r#"{
                "worlds": {
                    "world-a": { "account": "acct-admin" },
                    "world-b": { "mode": "creator" },
                    "world-c": { "account": "acct-both", "mode": "creator" }
                }
            }"#,
        )
        .unwrap();
        assert_eq!(registry.account_for("world-a"), Some("acct-admin"));
        assert_eq!(registry.account_for("world-b"), None);
        assert_eq!(
            registry.config_for("world-b").unwrap().mode,
            ChargeMode::Creator
        );
        assert_eq!(registry.account_for("world-c"), Some("acct-both"));
        assert_eq!(registry.config_for("world-missing"), None);

        let reparsed =
            WorldAccountRegistry::from_json_str(&serde_json::to_string(&registry).unwrap())
                .unwrap();
        assert_eq!(reparsed, registry);
    }

    #[test]
    fn a_malformed_registry_is_an_error_not_an_empty_one() {
        assert!(WorldAccountRegistry::from_json_str("{ not json").is_err());
        assert!(
            WorldAccountRegistry::from_json_str(r#"{ "worlds": { "w": { "mode": "bogus" } } }"#)
                .is_err()
        );
    }

    #[test]
    fn an_account_at_its_world_limit_refuses_a_new_world_but_not_a_reopen() {
        // Oracle (#1067 F12.10 world-count slice): an account holding
        // `max_worlds` worlds is refused a further new world, while
        // reopening a world it already holds is idempotent and never
        // refused, and another account is unaffected.
        let mut quota = AccountWorldQuota::new(1);
        assert!(quota.try_acquire("acct-a", "w1").is_ok());
        let refusal = quota.try_acquire("acct-a", "w2").unwrap_err();
        assert_eq!(refusal.account, "acct-a");
        assert_eq!(refusal.limit, 1);
        assert!(quota.try_acquire("acct-a", "w1").is_ok());
        assert!(quota.try_acquire("acct-b", "w2").is_ok());
        assert_eq!(quota.held_by("acct-a"), 1);
    }

    #[test]
    fn an_account_at_its_storage_limit_refuses_a_further_charge_whole() {
        // Oracle (#1067 F12.10 storage slice): a charge past the
        // byte limit is refused whole — nothing is charged and
        // `charged_by` does not move — while another account is
        // unaffected.
        let mut quota = AccountStorageQuota::new(100);
        quota.try_charge("acct-a", 90).unwrap();
        let refusal = quota.try_charge("acct-a", 11).unwrap_err();
        assert_eq!(refusal.account, "acct-a");
        assert_eq!(refusal.limit_bytes, 100);
        assert_eq!(refusal.charged_bytes, 90);
        assert_eq!(refusal.requested_bytes, 11);
        assert_eq!(quota.charged_by("acct-a"), 90, "refusal must be atomic");
        quota.try_charge("acct-b", 11).unwrap();
        assert_eq!(quota.charged_by("acct-b"), 11);
    }

    #[test]
    fn a_release_frees_storage_for_a_retry() {
        let mut quota = AccountStorageQuota::new(100);
        quota.try_charge("acct-a", 100).unwrap();
        assert!(quota.try_charge("acct-a", 1).is_err());
        quota.release("acct-a", 40);
        assert_eq!(quota.charged_by("acct-a"), 60);
        quota.try_charge("acct-a", 40).unwrap();
        assert_eq!(quota.charged_by("acct-a"), 100);
    }

    #[test]
    fn an_unbounded_storage_ledger_never_refuses() {
        // `0` mirrors the world-count ledger's `0`: no bound, so an
        // unconfigured hub runs exactly as before.
        let mut quota = AccountStorageQuota::new(0);
        assert_eq!(quota.max_bytes(), 0);
        quota.try_charge("acct-a", u64::MAX).unwrap();
        assert_eq!(quota.charged_by("acct-a"), u64::MAX);
    }

    #[test]
    fn an_overflowing_storage_charge_is_refused_not_wrapped() {
        let mut quota = AccountStorageQuota::new(u64::MAX);
        quota.try_charge("acct-a", u64::MAX).unwrap();
        assert!(quota.try_charge("acct-a", 1).is_err());
        assert_eq!(quota.charged_by("acct-a"), u64::MAX);
    }

    mod property_tests {
        use proptest::prelude::*;

        use super::*;

        fn mode_strategy() -> impl Strategy<Value = ChargeMode> {
            prop_oneof![Just(ChargeMode::Caller), Just(ChargeMode::Creator)]
        }

        proptest! {
            #[test]
            fn world_account_registry_json_roundtrips(
                entries in proptest::collection::btree_map(
                    "[a-z0-9-]{1,16}",
                    (proptest::option::of("[a-z0-9-]{1,16}"), mode_strategy()),
                    0..=12,
                ),
            ) {
                let mut registry = WorldAccountRegistry::new();
                for (world, (account, mode)) in &entries {
                    registry.insert(
                        world.clone(),
                        WorldChargeConfig {
                            account: account.clone(),
                            mode: *mode,
                        },
                    );
                }
                let json = serde_json::to_string(&registry).unwrap();
                let decoded = WorldAccountRegistry::from_json_str(&json).unwrap();
                prop_assert_eq!(decoded, registry);
            }

            #[test]
            fn resolve_charge_account_enforces_exact_precedence(
                world in "[a-z0-9-]{1,12}",
                override_acct in proptest::option::of("[a-z0-9-]{1,12}"),
                mode in mode_strategy(),
                creator in proptest::option::of("[a-z0-9-]{1,12}"),
                caller in proptest::option::of("[a-z0-9-]{1,12}"),
            ) {
                let cfg = WorldChargeConfig {
                    account: override_acct.clone(),
                    mode,
                };
                let res = resolve_charge_account(&world, &cfg, creator.as_deref(), caller.as_deref());
                match (override_acct, mode, creator, caller) {
                    (Some(acct), _, _, _) => prop_assert_eq!(res.unwrap(), acct),
                    (None, ChargeMode::Creator, Some(c), _) => prop_assert_eq!(res.unwrap(), c),
                    (None, ChargeMode::Creator, None, _) => {
                        let is_creator_not_recorded = matches!(
                            res,
                            Err(ChargeResolutionError::CreatorNotRecorded { world: w }) if w == world
                        );
                        prop_assert!(is_creator_not_recorded);
                    }
                    (None, ChargeMode::Caller, _, Some(c)) => prop_assert_eq!(res.unwrap(), c),
                    (None, ChargeMode::Caller, _, None) => prop_assert_eq!(res.unwrap(), world),
                }
            }

            #[test]
            fn account_world_quota_enforces_limit_idempotency_and_release(
                max_worlds in 0_u32..=6_u32,
                ops in proptest::collection::vec(
                    (any::<bool>(), "[a-b]", "w[0-7]"),
                    1..=40,
                ),
            ) {
                let mut quota = AccountWorldQuota::new(max_worlds);
                for (is_acquire, acct, world) in ops {
                    let before_held = quota.held_by(&acct);
                    let already_held = quota.contains(&acct, &world);
                    if is_acquire {
                        let res = quota.try_acquire(&acct, &world);
                        if already_held {
                            prop_assert_eq!(res, Ok(false));
                            prop_assert_eq!(quota.held_by(&acct), before_held);
                        } else if max_worlds == 0 || before_held < max_worlds {
                            prop_assert_eq!(res, Ok(true));
                            prop_assert_eq!(quota.held_by(&acct), before_held + 1);
                            prop_assert!(quota.contains(&acct, &world));
                        } else {
                            prop_assert_eq!(
                                res,
                                Err(AccountWorldRefusal {
                                    account: acct.clone(),
                                    limit: max_worlds,
                                    held: before_held,
                                })
                            );
                            prop_assert_eq!(quota.held_by(&acct), before_held);
                            prop_assert!(!quota.contains(&acct, &world));
                        }
                    } else {
                        quota.release(&acct, &world);
                        prop_assert!(!quota.contains(&acct, &world));
                        let expected = if already_held {
                            before_held.saturating_sub(1)
                        } else {
                            before_held
                        };
                        prop_assert_eq!(quota.held_by(&acct), expected);
                    }
                    if max_worlds > 0 {
                        prop_assert!(quota.held_by(&acct) <= max_worlds);
                    }
                }
            }

            #[test]
            fn account_storage_quota_is_atomic_bounded_and_overflow_safe(
                max_bytes in prop_oneof![Just(0_u64), 1_u64..=10_000_u64, Just(u64::MAX)],
                ops in proptest::collection::vec(
                    (any::<bool>(), "[a-b]", prop_oneof![0_u64..=5_000_u64, Just(u64::MAX)]),
                    1..=30,
                ),
            ) {
                let mut quota = AccountStorageQuota::new(max_bytes);
                for (is_charge, acct, bytes) in ops {
                    let before = quota.charged_by(&acct);
                    if is_charge {
                        let res = quota.try_charge(&acct, bytes);
                        match before.checked_add(bytes) {
                            Some(total) if max_bytes == 0 || total <= max_bytes => {
                                prop_assert_eq!(res, Ok(()));
                                prop_assert_eq!(quota.charged_by(&acct), total);
                            }
                            _ => {
                                prop_assert_eq!(
                                    res,
                                    Err(AccountStorageRefusal {
                                        account: acct.clone(),
                                        limit_bytes: max_bytes,
                                        charged_bytes: before,
                                        requested_bytes: bytes,
                                    })
                                );
                                prop_assert_eq!(quota.charged_by(&acct), before);
                            }
                        }
                    } else {
                        quota.release(&acct, bytes);
                        prop_assert_eq!(quota.charged_by(&acct), before.saturating_sub(bytes));
                    }
                    if max_bytes > 0 {
                        prop_assert!(quota.charged_by(&acct) <= max_bytes);
                    }
                }
            }
        }
    }

    #[test]
    fn account_charge_configs_reject_unknown_fields() {
        let cfg = WorldChargeConfig::default();
        let mut cfg_val = serde_json::to_value(&cfg).expect("serialize WorldChargeConfig");
        assert_eq!(
            serde_json::from_value::<WorldChargeConfig>(cfg_val.clone())
                .expect("roundtrip WorldChargeConfig"),
            cfg
        );
        cfg_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<WorldChargeConfig>(cfg_val)
            .expect_err("WorldChargeConfig must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );

        let reg = WorldAccountRegistry::default();
        let mut reg_val = serde_json::to_value(&reg).expect("serialize WorldAccountRegistry");
        assert_eq!(
            serde_json::from_value::<WorldAccountRegistry>(reg_val.clone())
                .expect("roundtrip WorldAccountRegistry"),
            reg
        );
        reg_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<WorldAccountRegistry>(reg_val)
            .expect_err("WorldAccountRegistry must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }
}
