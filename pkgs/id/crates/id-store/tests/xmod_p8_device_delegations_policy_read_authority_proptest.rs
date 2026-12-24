//! Cross-module property-based tests for `device_delegations`, `policy`,
//! and `read_authority` (Phase 8 completion, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::waiting::AuthorKey;
use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use id_store::policy::History;
use id_store::read_authority::{ReadDefaults, ReadLevel, resolve_read, role_for};
use proptest::prelude::*;

fn history_strategy() -> impl Strategy<Value = History> {
    prop_oneof![
        Just(History::Full),
        (1u32..=10_000).prop_map(History::Recent),
        Just(History::FromJoin),
        Just(History::Causal),
    ]
}

fn note_role_strategy() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

proptest! {
    #[test]
    fn prop_device_set_fold_invariants_and_json_roundtrip(
        account in "[a-z][a-z0-9_-]{2,12}",
        devices in prop::collection::vec("[a-z][a-z0-9_-]{2,12}", 1..=8),
        foreign_signer in "[a-z][a-z0-9_-]{2,12}",
    ) {
        prop_assume!(foreign_signer != account);

        let mut set = DeviceSet::new(account.clone());
        let mut expected_count = 0usize;

        // Self-as-device is always rejected for both add and revoke.
        let self_add = DeviceDelegation::add("ev-self-add", &account, &account, &account);
        prop_assert!(self_add.is_account_signed());
        prop_assert_eq!(self_add.kind, DeviceDelegationKind::Add);
        prop_assert_eq!(set.apply(&self_add), DelegationOutcome::RejectedSelfAsDevice);
        prop_assert_eq!(set.device_count(), 0);

        let self_rev = DeviceDelegation::revoke("ev-self-rev", &account, &account, &account);
        prop_assert_eq!(self_rev.kind, DeviceDelegationKind::Revoke);
        prop_assert_eq!(set.apply(&self_rev), DelegationOutcome::RejectedSelfAsDevice);

        for (idx, dev) in devices.iter().enumerate() {
            if dev == &account {
                continue;
            }
            // Foreign-signed add must never mutate the set.
            let foreign_add = DeviceDelegation::add(
                format!("ev-for-{idx}"),
                &account,
                dev,
                &foreign_signer,
            );
            prop_assert!(!foreign_add.is_account_signed());
            prop_assert_eq!(
                set.apply(&foreign_add),
                DelegationOutcome::RejectedForeignSigner
            );

            // Account-signed add is idempotent.
            let was_present = set.is_authorised(dev);
            let add_ev = DeviceDelegation::add(format!("ev-add-{idx}"), &account, dev, &account);
            let json = serde_json::to_string(&add_ev).unwrap();
            let decoded: DeviceDelegation = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(&decoded, &add_ev);

            let outcome = set.apply(&decoded);
            if was_present {
                prop_assert_eq!(outcome, DelegationOutcome::AlreadyAuthorised);
            } else {
                prop_assert_eq!(outcome, DelegationOutcome::Added);
                expected_count += 1;
            }
            prop_assert!(set.is_authorised(dev));
            prop_assert_eq!(set.device_count(), expected_count);

            // Foreign-signed revoke must never remove an authorised device.
            let foreign_rev = DeviceDelegation::revoke(
                format!("ev-frev-{idx}"),
                &account,
                dev,
                &foreign_signer,
            );
            prop_assert_eq!(
                set.apply(&foreign_rev),
                DelegationOutcome::RejectedForeignSigner
            );
            prop_assert!(set.is_authorised(dev));
        }

        // DeviceSet JSON round-trip preserves exact membership and count.
        let set_json = serde_json::to_string(&set).unwrap();
        let set_rt: DeviceSet = serde_json::from_str(&set_json).unwrap();
        prop_assert_eq!(&set_rt, &set);

        // Removing the account clears every authorised device.
        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for dev in &devices {
            prop_assert!(!set.is_authorised(dev));
        }
    }

    #[test]
    fn prop_policy_history_json_roundtrip_and_default(h in history_strategy()) {
        prop_assert_eq!(History::default(), History::Full);
        let encoded = serde_json::to_string(&h).unwrap();
        let decoded: History = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, h);
    }

    #[test]
    fn prop_read_authority_precedence_and_role_resolution(
        owner_byte in any::<u8>(),
        reader_byte in any::<u8>(),
        grant_role in note_role_strategy(),
        has_obj in any::<bool>(),
        has_user in any::<bool>(),
        has_server in any::<bool>(),
    ) {
        let owner: AuthorKey = [owner_byte; 32];
        let reader: AuthorKey = [reader_byte; 32];
        let groups = GroupRoles::default();

        let obj_access = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::User(reader),
            role: grant_role,
        }]);
        let user_access = NoteAccess::Scoped(vec![]);
        let server_access = NoteAccess::Public;

        let defaults = match (has_user, has_server) {
            (false, false) => ReadDefaults::none(),
            (true, false) => ReadDefaults::user(user_access.clone()),
            (false, true) => ReadDefaults::server(server_access.clone()),
            (true, true) => ReadDefaults::both(user_access.clone(), server_access.clone()),
        };

        let resolved = resolve_read(has_obj.then_some(&obj_access), &defaults);

        let expected_level = if has_obj {
            ReadLevel::Object
        } else if has_user {
            ReadLevel::UserDefault
        } else if has_server {
            ReadLevel::ServerConfig
        } else {
            ReadLevel::Public
        };
        prop_assert_eq!(resolved.level, expected_level);

        // Owner always resolves to Admin regardless of access level.
        prop_assert_eq!(
            role_for(owner, &resolved.access, owner, &groups),
            Some(NoteRole::Admin)
        );

        // Reader role matches winning access policy.
        let effective = role_for(owner, &resolved.access, reader, &groups);
        if reader == owner {
            prop_assert_eq!(effective, Some(NoteRole::Admin));
        } else {
            match expected_level {
                ReadLevel::Object => prop_assert_eq!(effective, Some(grant_role)),
                ReadLevel::UserDefault => prop_assert_eq!(effective, None),
                ReadLevel::ServerConfig | ReadLevel::Public => {
                    prop_assert_eq!(effective, Some(NoteRole::Write));
                }
            }
        }
    }
}
