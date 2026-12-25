//! Cross-module property-based boundary tests for `admission`,
//! `grant_authority`, `grant_store`, and `device_delegations` in `id-store`
//! (Refs #4405).

use id_grants::GrantSet;
use id_store::admission::{
    AdmissionClaims, Annotation, HookId, MAX_ANNOTATION_BYTES_PER_HOOK, MAX_ANNOTATIONS_PER_HOOK,
    MAX_ANNOTATIONS_TOTAL, OperationId, POLICY_EPOCH_UNREADABLE,
};
use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore};
use id_store::note_checkpoints::NoteCheckpoints;
use id_store::note_checkpoints::GroupRoles;
use id_store::read_authority::ReadDefaults;
use p2panda_core::Hash;
use proptest::prelude::*;

proptest! {
    /// Property 1: `admission` identifier, annotation, and bridge-claim boundary
    /// contracts (valid acceptance, empty/control-byte rejection, and constants).
    #[test]
    fn prop_admission_ids_annotations_and_bridge_claims(
        op_id in "[a-zA-Z0-9._:/-]{1,48}",
        hook_id in "[a-zA-Z0-9._:/-]{1,48}",
        ann_key in "[a-zA-Z0-9._-]{1,32}",
        ann_val in proptest::collection::vec(any::<u8>(), 0..=128),
        peer_id in "[a-zA-Z0-9._-]{1,32}",
        binding_id in "[a-zA-Z0-9._-]{1,32}",
        topic in "[a-zA-Z0-9._/-]{1,32}",
        author_key in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(MAX_ANNOTATIONS_PER_HOOK, 8);
        prop_assert_eq!(MAX_ANNOTATION_BYTES_PER_HOOK, 1024);
        prop_assert_eq!(MAX_ANNOTATIONS_TOTAL, 64);
        prop_assert_eq!(POLICY_EPOCH_UNREADABLE, u64::MAX);

        let parsed_op = match OperationId::new(op_id.clone()) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("OperationId::new failed: {err}"))),
        };
        prop_assert_eq!(parsed_op.as_str(), op_id.as_str());
        prop_assert!(OperationId::new("").is_err());
        prop_assert!(OperationId::new("bad\nid").is_err());

        let parsed_hook = match HookId::new(hook_id.clone()) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("HookId::new failed: {err}"))),
        };
        prop_assert_eq!(parsed_hook.as_str(), hook_id.as_str());
        prop_assert!(HookId::new("").is_err());
        prop_assert!(HookId::new("bad\0hook").is_err());

        let ann = match Annotation::new(hook_id.clone(), ann_key.clone(), ann_val.clone()) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("Annotation::new failed: {err}"))),
        };
        prop_assert_eq!(ann.namespace(), hook_id.as_str());
        prop_assert_eq!(ann.key(), ann_key.as_str());
        prop_assert_eq!(ann.value(), ann_val.as_slice());
        prop_assert!(Annotation::new("", ann_key.clone(), Vec::new()).is_err());
        prop_assert!(Annotation::new(hook_id, "", Vec::new()).is_err());

        let claims = match AdmissionClaims::bridge(
            peer_id.clone(),
            binding_id.clone(),
            topic.clone(),
            Some(author_key),
            vec![author_key],
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("AdmissionClaims::bridge failed: {err}"))),
        };
        prop_assert_eq!(claims.peer_id(), peer_id.as_str());
        prop_assert_eq!(claims.binding_id(), binding_id.as_str());
        prop_assert_eq!(claims.topic(), topic.as_str());
        prop_assert_eq!(claims.peer_key(), Some(&author_key));
        prop_assert_eq!(claims.author_keys(), &[author_key]);

        // Empty peer_id or topic is rejected.
        prop_assert!(AdmissionClaims::bridge("", binding_id.clone(), topic.clone(), None, Vec::new()).is_err());
        prop_assert!(AdmissionClaims::bridge(peer_id, binding_id, "", None, Vec::new()).is_err());
    }

    /// Property 2: `device_delegations` `DeviceDelegation` and `DeviceSet` fold
    /// invariants: account-signed add/revoke, idempotence, foreign-signer refusal,
    /// self-as-device refusal, JSON round-trip, and `remove_account` clearing.
    #[test]
    fn prop_device_delegation_set_fold_and_security_invariants(
        account in "[a-f0-9]{16,32}",
        device_suffix in "[a-f0-9]{8,16}",
        foreign_suffix in "[a-f0-9]{8,16}",
        ev_add in "[a-z0-9-]{4,16}",
        ev_rev in "[a-z0-9-]{4,16}",
    ) {
        let device = format!("dev-{device_suffix}");
        let foreign = format!("for-{foreign_suffix}");
        prop_assume!(device != account);
        prop_assume!(foreign != account);

        let mut set = DeviceSet::new(account.clone());
        prop_assert_eq!(set.device_count(), 0);
        prop_assert!(!set.is_authorised(&device));

        // Foreign-signed add and revoke are rejected without mutating the set.
        let foreign_add = DeviceDelegation::add(ev_add.clone(), account.clone(), device.clone(), foreign.clone());
        prop_assert!(!foreign_add.is_account_signed());
        prop_assert_eq!(set.apply(&foreign_add), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(set.device_count(), 0);

        let foreign_rev = DeviceDelegation::revoke(ev_rev.clone(), account.clone(), device.clone(), foreign);
        prop_assert_eq!(set.apply(&foreign_rev), DelegationOutcome::RejectedForeignSigner);

        // Self-as-device delegation is rejected even when account-signed.
        let self_add = DeviceDelegation::add(ev_add.clone(), account.clone(), account.clone(), account.clone());
        prop_assert!(self_add.is_account_signed());
        prop_assert_eq!(set.apply(&self_add), DelegationOutcome::RejectedSelfAsDevice);
        prop_assert_eq!(set.device_count(), 0);

        // Account-signed add succeeds once, then is idempotent.
        let good_add = DeviceDelegation::add(ev_add, account.clone(), device.clone(), account.clone());
        prop_assert_eq!(good_add.kind, DeviceDelegationKind::Add);
        prop_assert!(good_add.is_account_signed());
        prop_assert_eq!(set.apply(&good_add), DelegationOutcome::Added);
        prop_assert!(set.is_authorised(&device));
        prop_assert_eq!(set.device_count(), 1);
        prop_assert_eq!(set.apply(&good_add), DelegationOutcome::AlreadyAuthorised);
        prop_assert_eq!(set.device_count(), 1);

        // JSON round-trip preserves DeviceSet state.
        let json = match serde_json::to_string(&set) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("DeviceSet json encode failed: {err}"))),
        };
        let decoded: DeviceSet = match serde_json::from_str(&json) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("DeviceSet json decode failed: {err}"))),
        };
        prop_assert_eq!(decoded, set.clone());

        // Account-signed revoke removes the device once, then returns NotAuthorised.
        let good_rev = DeviceDelegation::revoke(ev_rev, account.clone(), device.clone(), account);
        prop_assert_eq!(good_rev.kind, DeviceDelegationKind::Revoke);
        prop_assert_eq!(set.apply(&good_rev), DelegationOutcome::Revoked);
        prop_assert!(!set.is_authorised(&device));
        prop_assert_eq!(set.device_count(), 0);
        prop_assert_eq!(set.apply(&good_rev), DelegationOutcome::NotAuthorised);

        // Re-add then remove_account clears all devices.
        prop_assert_eq!(set.apply(&good_add), DelegationOutcome::Added);
        prop_assert_eq!(set.device_count(), 1);
        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        prop_assert!(!set.is_authorised(&device));
    }

    /// Property 3: `GrantStore::in_memory()` load/save/update/owners round-trips
    /// across arbitrary owner keys.
    #[test]
    fn prop_grant_store_in_memory_roundtrip_and_owners(
        owner_a in any::<[u8; 32]>(),
        owner_b in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(GRANT_STORE_FILE_NAME, ".grants.redb");

        let store = match GrantStore::in_memory() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("GrantStore::in_memory failed: {err}"))),
        };

        // Unpopulated owner loads an empty GrantSet.
        let initial = match store.load(owner_a) {
            Ok(g) => g,
            Err(err) => return Err(TestCaseError::fail(format!("GrantStore::load failed: {err}"))),
        };
        prop_assert_eq!(initial.grants().count(), 0);

        // Saving empty/default GrantSet records the owner and survives load + owners().
        let set_a = GrantSet::default();
        if let Err(err) = store.save(owner_a, &set_a) {
            return Err(TestCaseError::fail(format!("GrantStore::save owner_a failed: {err}")));
        }
        if let Err(err) = store.update(owner_b, |set| Ok(set.grants().count())) {
            return Err(TestCaseError::fail(format!("GrantStore::update owner_b failed: {err}")));
        }

        let owners = match store.owners() {
            Ok(o) => o,
            Err(err) => return Err(TestCaseError::fail(format!("GrantStore::owners failed: {err}"))),
        };
        let key_a = identity_key(owner_a);
        let key_b = identity_key(owner_b);
        prop_assert!(owners.contains(&key_a));
        prop_assert!(owners.contains(&key_b));
        let expected_len = if owner_a == owner_b { 1 } else { 2 };
        prop_assert_eq!(owners.len(), expected_len);
    }

    /// Property 4: `grant_authority` `identity_key` canonical 64-char lowercase hex,
    /// `requester_for`, and `may_read_with_grants` fail-closed denial on unknown notes.
    #[test]
    fn prop_grant_authority_identity_requester_and_unknown_note_denial(
        reader in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let id = identity_key(reader);
        prop_assert_eq!(id.len(), 64);
        prop_assert!(id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let groups = GroupRoles::default();
        let grants = GrantSet::default();
        let requester = requester_for(reader, &groups, &grants);
        prop_assert_eq!(requester.identity, id);
        prop_assert!(requester.groups.is_empty());

        // Unknown note is always denied by may_read_with_grants regardless of `now`.
        let notes = NoteCheckpoints::default();
        let defaults = ReadDefaults::default();
        let note = Hash::from_bytes(note_bytes);
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            reader,
            &groups,
            &defaults,
            &grants,
            now
        ));
    }

    /// Property 5: End-to-end cross-module bridge connecting `identity_key`,
    /// `DeviceSet` delegation under that account identity, `GrantStore` persistence,
    /// and `AdmissionClaims::bridge` carrying the same author key.
    #[test]
    fn prop_cross_module_identity_delegation_grant_store_and_admission_bridge(
        account_key in any::<[u8; 32]>(),
        device_key in any::<[u8; 32]>(),
        op_suffix in "[a-z0-9]{4,12}",
    ) {
        prop_assume!(account_key != device_key);

        let account_hex = identity_key(account_key);
        let device_hex = identity_key(device_key);

        // 1. Authorise device_hex under account_hex.
        let mut devices = DeviceSet::new(account_hex.clone());
        let add = DeviceDelegation::add(
            format!("ev-{op_suffix}"),
            account_hex.clone(),
            device_hex.clone(),
            account_hex.clone(),
        );
        prop_assert_eq!(devices.apply(&add), DelegationOutcome::Added);
        prop_assert!(devices.is_authorised(&device_hex));

        // 2. Persist owner GrantSet in GrantStore and confirm owner key matches identity_key.
        let store = match GrantStore::in_memory() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("GrantStore failed: {err}"))),
        };
        if let Err(err) = store.save(account_key, &GrantSet::default()) {
            return Err(TestCaseError::fail(format!("GrantStore::save failed: {err}")));
        }
        let owners = match store.owners() {
            Ok(o) => o,
            Err(err) => return Err(TestCaseError::fail(format!("GrantStore::owners failed: {err}"))),
        };
        prop_assert_eq!(owners, vec![account_hex]);

        // 3. Construct AdmissionClaims::bridge for the authorised device & account.
        let claims = match AdmissionClaims::bridge(
            device_hex,
            format!("bind-{op_suffix}"),
            "id/grants/sync",
            Some(device_key),
            vec![account_key, device_key],
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("AdmissionClaims::bridge failed: {err}"))),
        };
        prop_assert_eq!(claims.author_keys().len(), 2);
        prop_assert_eq!(claims.peer_key(), Some(&device_key));
    }
}
