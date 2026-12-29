//! Multi-device accounts: signed `device.add` / `device.revoke`
//! delegations from the account key (IDEA-0137, #22201).
//!
//! An account is used from more than one device, and the design
//! decision (doc/2026-10-11T11-08-42Z design remaining work,
//! task 10 §2) is:
//!
//! - **Each device has its own key and its own chain.** A device
//!   is never the account key itself, and no device shares
//!   another device's key.
//! - **The account key authorises devices by delegation.** A
//!   device is authorised exactly while a signed `device.add`
//!   delegation from the account key stands over it and no later
//!   signed `device.revoke` delegation from the same account key
//!   has removed it. A delegation signed by any other key is not
//!   a delegation from the account and changes nothing.
//! - **Removing an account removes its devices.** The account's
//!   whole device set goes with it; no device outlives the
//!   account that authorised it.
//! - **Warning tiers count devices.** The size warnings count an
//!   account's currently authorised devices — the device set,
//!   not the delegation events that built it — so duplicate or
//!   revoked delegations never inflate the count.
//! - **No p2panda-spaces dependency.** p2panda-spaces is not
//!   production-ready (task 05), so this authorisation layer is
//!   plain signed delegations and does not depend on it.
//!
//! This module is the store-layer vocabulary for that decision:
//! the persisted delegation record, the per-account device set
//! the delegations fold into, and the single authorisation and
//! count decisions every surface reads.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Which way a [`DeviceDelegation`] moves a device.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeviceDelegationKind {
    /// `device.add`: authorise the device under the account.
    Add,
    /// `device.revoke`: remove the device's authorisation.
    Revoke,
}

/// One signed device delegation event, as persisted.
///
/// The delegation is a statement by its signer about one device
/// of one account. It is authoritative only when the signer is
/// the account key itself; [`DeviceSet::apply`] enforces that, so
/// a stored foreign-signed record is inert evidence, never an
/// authorisation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DeviceDelegation {
    /// Stable identifier of the delegation event.
    pub event_id: String,
    /// The account the device belongs to (the delegating
    /// account key's stable identifier).
    pub account: String,
    /// The device's own key (a stable identifier distinct from
    /// the account key).
    pub device: String,
    /// Whether this delegation adds or revokes the device.
    pub kind: DeviceDelegationKind,
    /// The key that signed the delegation. Authoritative only
    /// when it equals `account`.
    pub signer: String,
}

impl DeviceDelegation {
    /// A signed `device.add` delegation: `signer` authorises
    /// `device` under `account`.
    pub fn add(
        event_id: impl Into<String>,
        account: impl Into<String>,
        device: impl Into<String>,
        signer: impl Into<String>,
    ) -> Self {
        Self {
            event_id: event_id.into(),
            account: account.into(),
            device: device.into(),
            kind: DeviceDelegationKind::Add,
            signer: signer.into(),
        }
    }

    /// A signed `device.revoke` delegation: `signer` removes
    /// `device`'s authorisation under `account`.
    pub fn revoke(
        event_id: impl Into<String>,
        account: impl Into<String>,
        device: impl Into<String>,
        signer: impl Into<String>,
    ) -> Self {
        Self {
            event_id: event_id.into(),
            account: account.into(),
            device: device.into(),
            kind: DeviceDelegationKind::Revoke,
            signer: signer.into(),
        }
    }

    /// Whether the account key itself signed this delegation —
    /// the only signer whose device delegations are
    /// authoritative for the account.
    pub fn is_account_signed(&self) -> bool {
        self.signer == self.account
    }
}

/// The outcome of folding one delegation into a [`DeviceSet`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelegationOutcome {
    /// The device was not authorised and now is.
    Added,
    /// The device was authorised and now is not.
    Revoked,
    /// An add for a device that was already authorised: the set
    /// is unchanged (adds are idempotent).
    AlreadyAuthorised,
    /// A revoke for a device that was not authorised: the set is
    /// unchanged.
    NotAuthorised,
    /// The delegation was not signed by the account key, so it
    /// is not a delegation from the account: the set is
    /// unchanged, for adds and revokes alike.
    RejectedForeignSigner,
    /// The delegation named the account key itself as the
    /// device: each device has its own key, so the set is
    /// unchanged.
    RejectedSelfAsDevice,
}

/// One account's currently authorised devices: the fold of the
/// account's signed `device.add` / `device.revoke` delegations.
///
/// This set — not the delegation log — is what authorisation
/// checks and warning-tier counts read, so every surface counts
/// the same devices.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DeviceSet {
    /// The account these devices belong to.
    pub account: String,
    /// The device keys currently authorised under the account.
    pub devices: BTreeSet<String>,
}

impl DeviceSet {
    /// A fresh device set for `account`, with no devices
    /// authorised yet.
    pub fn new(account: impl Into<String>) -> Self {
        Self {
            account: account.into(),
            devices: BTreeSet::new(),
        }
    }

    /// Fold one delegation into the set.
    ///
    /// Oracle for the policy: the set changes exactly when the
    /// delegation is signed by this set's account key, names a
    /// device key distinct from the account key, and its kind
    /// moves the device — an add of a device not in the set, or
    /// a revoke of a device in it. Foreign-signed delegations,
    /// delegations for a different account, and self-as-device
    /// delegations never change the set.
    pub fn apply(&mut self, delegation: &DeviceDelegation) -> DelegationOutcome {
        if delegation.account != self.account || !delegation.is_account_signed() {
            return DelegationOutcome::RejectedForeignSigner;
        }
        if delegation.device == self.account {
            return DelegationOutcome::RejectedSelfAsDevice;
        }
        match delegation.kind {
            DeviceDelegationKind::Add => {
                if self.devices.insert(delegation.device.clone()) {
                    DelegationOutcome::Added
                } else {
                    DelegationOutcome::AlreadyAuthorised
                }
            }
            DeviceDelegationKind::Revoke => {
                if self.devices.remove(&delegation.device) {
                    DelegationOutcome::Revoked
                } else {
                    DelegationOutcome::NotAuthorised
                }
            }
        }
    }

    /// Whether `device` is currently authorised under the
    /// account: the single authorisation decision every surface
    /// reads.
    pub fn is_authorised(&self, device: &str) -> bool {
        self.devices.contains(device)
    }

    /// How many devices the account currently has authorised:
    /// the count the warning tiers use. Devices, not delegation
    /// events — a device added twice counts once, and a revoked
    /// device counts zero.
    pub fn device_count(&self) -> usize {
        self.devices.len()
    }

    /// Remove the account: every device it authorised goes with
    /// it, and no device remains authorised under the account.
    pub fn remove_account(&mut self) {
        self.devices.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCOUNT: &str = "account-key-1";
    const LAPTOP: &str = "device-key-laptop";
    const PHONE: &str = "device-key-phone";

    fn add(event: &str, device: &str, signer: &str) -> DeviceDelegation {
        DeviceDelegation::add(event, ACCOUNT, device, signer)
    }

    fn revoke(event: &str, device: &str, signer: &str) -> DeviceDelegation {
        DeviceDelegation::revoke(event, ACCOUNT, device, signer)
    }

    /// Oracle: the IDEA-0137 authorisation rule — a device is
    /// authorised exactly while an account-signed `device.add`
    /// stands over it.
    #[test]
    fn account_signed_add_authorises_the_device() {
        let mut set = DeviceSet::new(ACCOUNT);
        assert!(!set.is_authorised(LAPTOP));
        assert_eq!(
            set.apply(&add("e1", LAPTOP, ACCOUNT)),
            DelegationOutcome::Added
        );
        assert!(set.is_authorised(LAPTOP));
        assert_eq!(set.device_count(), 1);
    }

    /// Oracle: only the account key delegates — a `device.add`
    /// signed by any other key authorises nothing, and neither
    /// does a foreign-signed revoke against an authorised
    /// device.
    #[test]
    fn foreign_signed_delegations_change_nothing() {
        let mut set = DeviceSet::new(ACCOUNT);
        assert_eq!(
            set.apply(&add("e1", LAPTOP, "someone-else")),
            DelegationOutcome::RejectedForeignSigner
        );
        assert!(!set.is_authorised(LAPTOP));

        assert_eq!(
            set.apply(&add("e2", LAPTOP, ACCOUNT)),
            DelegationOutcome::Added
        );
        assert_eq!(
            set.apply(&revoke("e3", LAPTOP, "someone-else")),
            DelegationOutcome::RejectedForeignSigner
        );
        assert!(set.is_authorised(LAPTOP));
        assert_eq!(set.device_count(), 1);
    }

    /// Oracle: an account-signed `device.revoke` ends the
    /// authorisation the add created, and a later account-signed
    /// add re-authorises the device under a new delegation.
    #[test]
    fn revoke_ends_authorisation_and_readd_restores_it() {
        let mut set = DeviceSet::new(ACCOUNT);
        assert_eq!(
            set.apply(&add("e1", LAPTOP, ACCOUNT)),
            DelegationOutcome::Added
        );
        assert_eq!(
            set.apply(&revoke("e2", LAPTOP, ACCOUNT)),
            DelegationOutcome::Revoked
        );
        assert!(!set.is_authorised(LAPTOP));
        assert_eq!(set.device_count(), 0);

        assert_eq!(
            set.apply(&add("e3", LAPTOP, ACCOUNT)),
            DelegationOutcome::Added
        );
        assert!(set.is_authorised(LAPTOP));
    }

    /// Oracle: revoking a device that was never authorised is a
    /// no-op, not an error state — the set stays empty and the
    /// outcome names the no-op.
    #[test]
    fn revoke_of_unauthorised_device_is_a_noop() {
        let mut set = DeviceSet::new(ACCOUNT);
        assert_eq!(
            set.apply(&revoke("e1", PHONE, ACCOUNT)),
            DelegationOutcome::NotAuthorised
        );
        assert_eq!(set.device_count(), 0);
    }

    /// Oracle: warning tiers count devices, not events — a
    /// duplicate add of the same device leaves the count at one,
    /// and two distinct devices count two.
    #[test]
    fn device_count_counts_devices_not_delegation_events() {
        let mut set = DeviceSet::new(ACCOUNT);
        assert_eq!(
            set.apply(&add("e1", LAPTOP, ACCOUNT)),
            DelegationOutcome::Added
        );
        assert_eq!(
            set.apply(&add("e2", LAPTOP, ACCOUNT)),
            DelegationOutcome::AlreadyAuthorised
        );
        assert_eq!(set.device_count(), 1);

        assert_eq!(
            set.apply(&add("e3", PHONE, ACCOUNT)),
            DelegationOutcome::Added
        );
        assert_eq!(set.device_count(), 2);
    }

    /// Oracle: each device has its own key — a delegation naming
    /// the account key itself as the device is rejected and
    /// authorises nothing.
    #[test]
    fn account_key_is_not_its_own_device() {
        let mut set = DeviceSet::new(ACCOUNT);
        assert_eq!(
            set.apply(&add("e1", ACCOUNT, ACCOUNT)),
            DelegationOutcome::RejectedSelfAsDevice
        );
        assert!(!set.is_authorised(ACCOUNT));
        assert_eq!(set.device_count(), 0);
    }

    /// Oracle: removing an account removes its devices — after
    /// removal no device stays authorised under the account and
    /// the device count is zero.
    #[test]
    fn removing_the_account_removes_its_devices() {
        let mut set = DeviceSet::new(ACCOUNT);
        assert_eq!(
            set.apply(&add("e1", LAPTOP, ACCOUNT)),
            DelegationOutcome::Added
        );
        assert_eq!(
            set.apply(&add("e2", PHONE, ACCOUNT)),
            DelegationOutcome::Added
        );
        set.remove_account();
        assert!(!set.is_authorised(LAPTOP));
        assert!(!set.is_authorised(PHONE));
        assert_eq!(set.device_count(), 0);
    }

    /// Oracle: one account's delegations never reach another
    /// account's set — a delegation about a different account is
    /// not this set's account speaking, so it changes nothing.
    #[test]
    fn delegations_for_another_account_change_nothing() {
        let mut set = DeviceSet::new(ACCOUNT);
        let foreign = DeviceDelegation::add("e1", "account-key-2", LAPTOP, "account-key-2");
        assert_eq!(
            set.apply(&foreign),
            DelegationOutcome::RejectedForeignSigner
        );
        assert_eq!(set.device_count(), 0);
    }

    /// Oracle: the persisted forms round-trip — a delegation and
    /// a folded device set serialised and read back decide
    /// authorisation and count identically, so hosts can store
    /// both durably without changing the outcome.
    #[test]
    #[expect(clippy::expect_used)]
    fn delegation_and_set_round_trip_through_serde() {
        let delegation = add("e1", LAPTOP, ACCOUNT);
        let json = serde_json::to_string(&delegation).expect("serialise");
        assert!(
            json.contains("\"kind\":\"add\""),
            "kind serialises as add: {json}"
        );
        let back: DeviceDelegation = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back, delegation);

        let mut set = DeviceSet::new(ACCOUNT);
        assert_eq!(set.apply(&back), DelegationOutcome::Added);
        assert_eq!(
            set.apply(&add("e2", PHONE, ACCOUNT)),
            DelegationOutcome::Added
        );
        let json = serde_json::to_string(&set).expect("serialise");
        let back: DeviceSet = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back, set);
        assert!(back.is_authorised(LAPTOP));
        assert_eq!(back.device_count(), 2);
    }

    #[test]
    #[expect(clippy::expect_used)]
    fn serde_rejects_unknown_fields_on_delegation_and_set() {
        let delegation = add("e1", LAPTOP, ACCOUNT);
        let mut del_val = serde_json::to_value(&delegation).expect("serialise delegation");
        del_val
            .as_object_mut()
            .expect("delegation object")
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<DeviceDelegation>(del_val).is_err());

        let mut set = DeviceSet::new(ACCOUNT);
        assert_eq!(set.apply(&delegation), DelegationOutcome::Added);
        let mut set_val = serde_json::to_value(&set).expect("serialise set");
        set_val
            .as_object_mut()
            .expect("set object")
            .insert("extra_device".to_owned(), serde_json::json!("rogue"));
        assert!(serde_json::from_value::<DeviceSet>(set_val).is_err());
    }
}
