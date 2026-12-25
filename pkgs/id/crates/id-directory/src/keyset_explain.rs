//! The keyset chain, readable (#18852, IDEA-0508): a derived,
//! read-only governance surface over a [`Log`] and its folded
//! [`KeysetState`].
//!
//! The chain substrate already records every authorization change
//! as a typed, signed [`KeysetRecord`]; what was missing is the
//! view a person (or a UI) can read. This module answers the
//! sketch's three questions from the folded state plus the record
//! log, and every derived line cites the record it comes from
//! (hash + lamport), so an answer can always be traced back to the
//! chain event that produced it:
//!
//! 1. **Who can act** — [`KeysetExplanation::actors`]: the current
//!    admin keys, active devices (joined back to the labels their
//!    enrolment records carry), guardian set, and bound IdP
//!    bindings.
//! 2. **How it changed** — [`KeysetExplanation::timeline`]: one
//!    line per record on the canonical chain, in fold order.
//! 3. **What a given key may do** —
//!    [`KeysetExplanation::permissions_for`]: role-level only. The
//!    keyset layer knows roles (admin / device / guardian); the
//!    fine-grained scopes live in `id-caps` / `id-grants` and are
//!    not keyed back to keyset keys, so this surface says exactly
//!    that instead of inventing a scope mapping.
//!
//! The view derives everything from [`fold`] output and the log
//! it was given; it changes no chain, fold, or signing behaviour.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::keyset::{
    AdminKeyState, BindingState, KeysetEntry, KeysetRecord, KeysetState, Log, fold,
};

/// The role a key (or, for an IdP binding, a binding id) currently
/// holds in the keyset, as the explain surface reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// An active admin key: may administer the identity.
    Admin,
    /// An active (unrevoked) device key.
    Device,
    /// A member of the effective guardian set: may approve a
    /// guardian recovery, jointly with the set's threshold.
    Guardian,
    /// A bound identity-provider binding.
    IdpBinding,
}

/// One current holder of a role, with the chain citation for the
/// record that put it there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    /// The key hex (or binding id, for [`Role::IdpBinding`]).
    pub key: String,
    /// The role this line reports.
    pub role: Role,
    /// The human label the enrolment record carries, when it
    /// carries one (devices do; other roles do not).
    pub label: Option<String>,
    /// Hash of the record that established this role.
    pub record_hash: String,
    /// Lamport position of that record.
    pub lamport: u64,
}

/// One line of the "how it changed" timeline: a record on the
/// canonical chain, summarised, with its citation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineEntry {
    /// Lamport position of the record.
    pub lamport: u64,
    /// The record's hash.
    pub record_hash: String,
    /// The record's author key hex.
    pub author: String,
    /// A one-line human summary of the entry.
    pub summary: String,
}

/// The three governance answers for one identity, derived from a
/// log anchored at a caller-trusted genesis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeysetExplanation {
    /// The identity id (the genesis admin key).
    pub identity_id: String,
    /// SHA-256 of the folded state the answers derive from.
    pub state_hash: String,
    /// The folded head the answers are current as of.
    pub head_hash: String,
    /// Q1: who can act now, one line per (key, role).
    pub actors: Vec<Actor>,
    /// Q2: how it changed, in fold order.
    pub timeline: Vec<TimelineEntry>,
}

/// Q3: what one key may do, at role level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyPermissions {
    /// The roles the key currently holds (empty for an unknown or
    /// fully revoked key).
    pub roles: Vec<Role>,
    /// The key is an active admin key.
    pub may_administer: bool,
    /// The key is an active device key.
    pub may_act_as_device: bool,
    /// The key is in the effective guardian set (approvals are
    /// joint: the set's threshold must also be met).
    pub may_approve_recovery: bool,
    /// The standing caveat: this surface answers at role level
    /// only; fine-grained scopes are not keyed to keyset keys.
    pub scope_note: &'static str,
}

/// The role-level caveat carried by every [`KeyPermissions`].
pub const ROLE_LEVEL_NOTE: &str = "role-level only: fine-grained scopes live in id-caps/id-grants \
     and are not keyed back to keyset keys, so this surface does not report them";

/// Derive the governance explanation for the chain in `log`,
/// anchored at `trusted_genesis_hash` (the same trust anchor
/// [`fold`] takes).
///
/// # Errors
///
/// Fails when the log does not fold from the trusted genesis, or
/// the folded state does not hash.
pub fn explain(log: &Log, trusted_genesis_hash: &str) -> Result<KeysetExplanation> {
    let state = fold(log, trusted_genesis_hash)?;
    let records: Vec<&KeysetRecord> = log.records().collect();
    Ok(KeysetExplanation {
        identity_id: state.identity_id.clone(),
        state_hash: state.state_hash()?,
        head_hash: state.head_hash.clone(),
        actors: actors(&state, &records),
        timeline: records
            .iter()
            .map(|record| TimelineEntry {
                lamport: record.lamport,
                record_hash: record.hash.clone(),
                author: record.author.clone(),
                summary: summarise(&record.entry),
            })
            .collect(),
    })
}

impl KeysetExplanation {
    /// Q3 for one key, answered from this explanation's folded
    /// state snapshot (the actors list is that state, cited).
    #[must_use]
    pub fn permissions_for(&self, key: &str) -> KeyPermissions {
        let roles: Vec<Role> = self
            .actors
            .iter()
            .filter(|actor| actor.key == key)
            .map(|actor| actor.role)
            .collect();
        KeyPermissions {
            may_administer: roles.contains(&Role::Admin),
            may_act_as_device: roles.contains(&Role::Device),
            may_approve_recovery: roles.contains(&Role::Guardian),
            roles,
            scope_note: ROLE_LEVEL_NOTE,
        }
    }
}

/// Q1, from the folded state, citing the establishing record for
/// each line. A holder whose establishing record is somehow absent
/// from the log is still reported, cited to the folded head — the
/// fold only produces holders from records, so this is a
/// belt-and-braces fallback, not an expected path.
fn actors(state: &KeysetState, records: &[&KeysetRecord]) -> Vec<Actor> {
    let mut out = Vec::new();
    let fallback = |key: &str| -> (String, u64) {
        let _ = key;
        (state.head_hash.clone(), state.records_folded)
    };
    let cite = |found: Option<&KeysetRecord>, key: &str| -> (String, u64) {
        found.map_or_else(|| fallback(key), |r| (r.hash.clone(), r.lamport))
    };

    for (key, admin_state) in &state.admin_keys {
        if *admin_state != AdminKeyState::Active {
            continue;
        }
        let found = records.iter().rev().find(|record| match &record.entry {
            KeysetEntry::Genesis { admin_key, .. } => admin_key == key,
            KeysetEntry::AdminKeyRotated { new_admin_key } => new_admin_key == key,
            KeysetEntry::RecoveryRotation {
                successor_admin_key,
                ..
            } => successor_admin_key == key,
            _ => false,
        });
        let (record_hash, lamport) = cite(found.copied(), key);
        out.push(Actor {
            key: key.clone(),
            role: Role::Admin,
            label: None,
            record_hash,
            lamport,
        });
    }

    for (key, device) in &state.devices {
        if device.revoked {
            continue;
        }
        let found = records.iter().rev().find(|record| match &record.entry {
            KeysetEntry::Genesis { device_key, .. } => device_key == key,
            KeysetEntry::DeviceEnrolled { device_key, .. } => device_key == key,
            KeysetEntry::RecoveryRotation {
                successor_device_key,
                ..
            } => successor_device_key == key,
            _ => false,
        });
        let (record_hash, lamport) = cite(found.copied(), key);
        out.push(Actor {
            key: key.clone(),
            role: Role::Device,
            label: Some(device.label.clone()),
            record_hash,
            lamport,
        });
    }

    if let Some(guardian_set) = &state.guardian_set {
        let found = records.iter().rev().find(|record| {
            matches!(&record.entry, KeysetEntry::GuardianSetUpdated { guardians, threshold }
                if guardians == &guardian_set.guardians && *threshold == guardian_set.threshold)
        });
        for guardian in &guardian_set.guardians {
            let (record_hash, lamport) = cite(found.copied(), guardian);
            out.push(Actor {
                key: guardian.clone(),
                role: Role::Guardian,
                label: None,
                record_hash,
                lamport,
            });
        }
    }

    for (binding_id, binding_state) in &state.idp_bindings {
        if *binding_state != BindingState::Bound {
            continue;
        }
        let found = records.iter().rev().find(|record| {
            matches!(&record.entry, KeysetEntry::IdpBindingBound { binding_id: id } if id == binding_id)
        });
        let (record_hash, lamport) = cite(found.copied(), binding_id);
        out.push(Actor {
            key: binding_id.clone(),
            role: Role::IdpBinding,
            label: None,
            record_hash,
            lamport,
        });
    }

    out
}

/// A one-line human summary of one entry, for the timeline.
fn summarise(entry: &KeysetEntry) -> String {
    match entry {
        KeysetEntry::Genesis { label, .. } => {
            format!("genesis: identity created with first device \"{label}\"")
        }
        KeysetEntry::DeviceEnrolled { label, .. } => {
            format!("device enrolled: \"{label}\"")
        }
        KeysetEntry::DeviceRevoked { reason, .. } => {
            format!("device revoked: {reason}")
        }
        KeysetEntry::AdminKeyRotated { .. } => "admin key rotated".to_owned(),
        KeysetEntry::IdpBindingBound { binding_id } => {
            format!("IdP binding bound: {binding_id}")
        }
        KeysetEntry::IdpBindingRevoked { binding_id } => {
            format!("IdP binding revoked: {binding_id}")
        }
        KeysetEntry::GuardianSetUpdated {
            guardians,
            threshold,
        } => format!(
            "guardian set updated: {} guardians, threshold {threshold}",
            guardians.len()
        ),
        KeysetEntry::RecoveryRotation { request_id, .. } => {
            format!("recovery rotation for request {request_id}")
        }
        KeysetEntry::Checkpoint { record_count, .. } => {
            format!("checkpoint at {record_count} records")
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use id_core::hex::hex_encode;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn public(seed: u8) -> String {
        hex_encode(&key(seed).verifying_key().to_bytes())
    }

    fn sign(
        author: &SigningKey,
        lamport: u64,
        prev_hash: &str,
        entry: KeysetEntry,
        countersigner: Option<&SigningKey>,
    ) -> KeysetRecord {
        KeysetRecord::sign(author, lamport, prev_hash.to_owned(), entry, countersigner).unwrap()
    }

    /// A rotated + delegated fixture account: genesis (admin =
    /// device 1), a second device enrolled then revoked, a third
    /// device enrolled, a guardian set, and an IdP binding.
    fn fixture() -> (Log, KeysetRecord, Vec<KeysetRecord>) {
        let admin = key(1);
        let genesis = sign(
            &admin,
            1,
            "",
            KeysetEntry::Genesis {
                admin_key: public(1),
                device_key: public(1),
                label: "first device".to_owned(),
            },
            None,
        );
        let enrolled = sign(
            &admin,
            2,
            &genesis.hash,
            KeysetEntry::DeviceEnrolled {
                device_key: public(2),
                label: "second device".to_owned(),
            },
            Some(&key(2)),
        );
        let revoked = sign(
            &admin,
            3,
            &enrolled.hash,
            KeysetEntry::DeviceRevoked {
                device_key: public(2),
                reason: "lost".to_owned(),
            },
            None,
        );
        let enrolled_third = sign(
            &admin,
            4,
            &revoked.hash,
            KeysetEntry::DeviceEnrolled {
                device_key: public(3),
                label: "third device".to_owned(),
            },
            Some(&key(3)),
        );
        // Guardian identities must be unique and sorted
        // (validate_entry), so sort the fixture's pair by key hex.
        let mut guardian_keys = vec![public(7), public(8)];
        guardian_keys.sort();
        let guardians = sign(
            &admin,
            5,
            &enrolled_third.hash,
            KeysetEntry::GuardianSetUpdated {
                guardians: guardian_keys,
                threshold: 2,
            },
            None,
        );
        let binding = sign(
            &admin,
            6,
            &guardians.hash,
            KeysetEntry::IdpBindingBound {
                binding_id: "idp-1".to_owned(),
            },
            None,
        );
        let mut log = Log::default();
        let chain = vec![
            genesis.clone(),
            enrolled,
            revoked,
            enrolled_third,
            guardians,
            binding,
        ];
        for record in &chain {
            log.insert(record.clone()).unwrap();
        }
        (log, genesis, chain)
    }

    #[test]
    fn who_can_act_lists_current_holders_with_labels_and_citations() {
        let (log, genesis, chain) = fixture();
        let view = explain(&log, &genesis.hash).unwrap();

        let admins: Vec<&Actor> = view
            .actors
            .iter()
            .filter(|actor| actor.role == Role::Admin)
            .collect();
        assert_eq!(admins.len(), 1);
        assert_eq!(admins[0].key, public(1));
        assert_eq!(admins[0].record_hash, genesis.hash);

        // The revoked second device is absent; devices 1 and 3 are
        // present with the labels their enrolment records carry.
        let devices: Vec<&Actor> = view
            .actors
            .iter()
            .filter(|actor| actor.role == Role::Device)
            .collect();
        assert_eq!(devices.len(), 2);
        assert!(devices.iter().all(|actor| actor.key != public(2)));
        let third = devices.iter().find(|actor| actor.key == public(3)).unwrap();
        assert_eq!(third.label.as_deref(), Some("third device"));
        assert_eq!(third.record_hash, chain[3].hash);
        assert_eq!(third.lamport, 4);

        let guardians: Vec<&Actor> = view
            .actors
            .iter()
            .filter(|actor| actor.role == Role::Guardian)
            .collect();
        assert_eq!(guardians.len(), 2);
        assert!(
            guardians
                .iter()
                .all(|actor| actor.record_hash == chain[4].hash)
        );

        let bindings: Vec<&Actor> = view
            .actors
            .iter()
            .filter(|actor| actor.role == Role::IdpBinding)
            .collect();
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].key, "idp-1");
    }

    #[test]
    fn timeline_covers_every_record_in_order() {
        let (log, genesis, chain) = fixture();
        let view = explain(&log, &genesis.hash).unwrap();
        assert_eq!(view.timeline.len(), chain.len());
        for (line, record) in view.timeline.iter().zip(&chain) {
            assert_eq!(line.record_hash, record.hash);
            assert_eq!(line.lamport, record.lamport);
        }
        assert!(view.timeline[2].summary.contains("revoked"));
        assert_eq!(view.head_hash, chain[5].hash);
    }

    #[test]
    fn permissions_are_role_level_and_honest_about_scopes() {
        let (log, genesis, _) = fixture();
        let view = explain(&log, &genesis.hash).unwrap();

        let admin = view.permissions_for(&public(1));
        assert!(admin.may_administer);
        assert!(admin.may_act_as_device);
        assert!(!admin.may_approve_recovery);

        let guardian = view.permissions_for(&public(7));
        assert_eq!(guardian.roles, vec![Role::Guardian]);
        assert!(guardian.may_approve_recovery);
        assert!(!guardian.may_administer);
        assert!(guardian.scope_note.contains("role-level only"));

        // The revoked device may do nothing.
        let revoked = view.permissions_for(&public(2));
        assert!(revoked.roles.is_empty());
        assert!(!revoked.may_act_as_device);
    }

    #[test]
    fn explain_rejects_an_untrusted_genesis() {
        let (log, _, _) = fixture();
        assert!(explain(&log, &"0".repeat(64)).is_err());
    }

    #[test]
    fn explain_types_reject_unknown_fields() {
        let (log, genesis, _) = fixture();
        let view = explain(&log, &genesis.hash).unwrap();

        let mut actor_val = serde_json::to_value(&view.actors[0]).unwrap();
        let actor_rt: Actor = serde_json::from_value(actor_val.clone()).unwrap();
        assert_eq!(actor_rt, view.actors[0]);
        actor_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let actor_err = serde_json::from_value::<Actor>(actor_val).unwrap_err();
        assert!(
            actor_err.to_string().contains("unknown field"),
            "{actor_err}"
        );

        let mut entry_val = serde_json::to_value(&view.timeline[0]).unwrap();
        let entry_rt: TimelineEntry = serde_json::from_value(entry_val.clone()).unwrap();
        assert_eq!(entry_rt, view.timeline[0]);
        entry_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let entry_err = serde_json::from_value::<TimelineEntry>(entry_val).unwrap_err();
        assert!(
            entry_err.to_string().contains("unknown field"),
            "{entry_err}"
        );

        let mut view_val = serde_json::to_value(&view).unwrap();
        let view_rt: KeysetExplanation = serde_json::from_value(view_val.clone()).unwrap();
        assert_eq!(view_rt, view);
        view_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let view_err = serde_json::from_value::<KeysetExplanation>(view_val).unwrap_err();
        assert!(view_err.to_string().contains("unknown field"), "{view_err}");

        let valid_perms = r#"{"roles":["guardian"],"may_administer":false,"may_act_as_device":false,"may_approve_recovery":true,"scope_note":"role-level only"}"#;
        let parsed_perms: KeyPermissions = serde_json::from_str(valid_perms).unwrap();
        assert!(parsed_perms.may_approve_recovery);

        let injected_perms = r#"{"roles":["guardian"],"may_administer":false,"may_act_as_device":false,"may_approve_recovery":true,"scope_note":"role-level only","injected":true}"#;
        let perms_err = serde_json::from_str::<KeyPermissions>(injected_perms).unwrap_err();
        assert!(
            perms_err.to_string().contains("unknown field"),
            "{perms_err}"
        );
    }
}
