//! `id keyset`: show and change an identity's keyset (#2380 packet 4,
//! plus the packet-2 pairing flow).
//!
//! Every subcommand except `enrol-accept` opens the identity's keyset
//! log first, which migrates a single-key account on its first use
//! (keyset ADR Decision 5): a genesis signed by the existing key, with
//! that key as the admin key and the first device. The identity ID
//! stays the key's public key. `enrol-accept` runs on the joining
//! device, which has no keyset yet, so it only reads the scanned offer
//! and the device's own key file.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use ed25519_dalek::SigningKey;
use zeroize::Zeroizing;

use crate::cli::KeysetCommand;
use crate::{CLIENT_KEY_FILE, KEY_FILE};
use id_core::hex::hex_encode;
use id_directory::keyset::{AdminKeyState, KeysetEntry, KeysetState, Log};
use id_directory::keyset_explain::{KeyPermissions, KeysetExplanation, Role, explain};
use id_directory::keyset_file::{CLIENT_KEYSET_FILE, KEYSET_FILE, KeysetFile};
use id_directory::keyset_pairing::{DeviceQr, EnrolAccept, EnrolOffer};
use id_directory::restored_key::{
    self, CLIENT_RESTORED_KEY_FILE, RESTORED_KEY_FILE, RestoreStatus,
};
use id_events::groups::Key;
use id_groups::encryption::DeviceSets;
use id_store::store::load_or_create_keypair;

/// Run an `id keyset` subcommand against the local identity.
///
/// # Errors
///
/// Fails if the identity key or keyset log cannot be read or written,
/// or the keyset refuses the change.
pub async fn cmd_keyset(command: KeysetCommand) -> Result<()> {
    let command = match command {
        KeysetCommand::Recovery { command } => {
            return super::keyset_recovery::cmd_recovery(command).await;
        }
        // The joining device has no keyset yet: answering needs only
        // the scanned offer and its own key file.
        KeysetCommand::EnrolAccept {
            offer,
            device_key_file,
        } => {
            let offer = EnrolOffer::parse(&offer)?;
            let device = read_key_file(&device_key_file)?;
            let accept = offer.accept(&device)?;
            println!("{}", accept.qr_payload()?);
            println!("Scan this accept on the admin device with `id keyset enrol-complete`.");
            return Ok(());
        }
        other => other,
    };
    let client = match &command {
        // Handled above; recovery opens keys and keysets as it needs.
        KeysetCommand::Recovery { .. } => false,
        KeysetCommand::Show { client }
        | KeysetCommand::Explain { client, .. }
        | KeysetCommand::Enrol { client, .. }
        | KeysetCommand::EnrolOffer { client, .. }
        | KeysetCommand::EnrolComplete { client, .. }
        | KeysetCommand::DeviceQr { client }
        | KeysetCommand::Revoke { client, .. }
        | KeysetCommand::Rotate { client, .. }
        | KeysetCommand::Guardians { client, .. }
        | KeysetCommand::Checkpoint { client } => *client,
        // Answered above, before any keyset is opened.
        KeysetCommand::EnrolAccept { .. } => false,
    };
    let key_path = if client { CLIENT_KEY_FILE } else { KEY_FILE };
    let keyset_path = if client {
        CLIENT_KEYSET_FILE
    } else {
        KEYSET_FILE
    };
    let secret = load_or_create_keypair(key_path).await?;
    let key = SigningKey::from_bytes(&secret.to_bytes());
    let (mut file, migrated) = KeysetFile::open_or_migrate(keyset_path, &key)?;
    if migrated {
        println!(
            "Created the keyset for this identity in {keyset_path} (its key is the admin key and first device)."
        );
    }
    match command {
        KeysetCommand::Enrol {
            device_key_file,
            label,
            ..
        } => {
            let device = read_key_file(&device_key_file)?;
            let device_key = public_hex(&device);
            file.append(
                &key,
                KeysetEntry::DeviceEnrolled {
                    device_key: device_key.clone(),
                    label,
                },
                Some(&device),
            )?;
            println!("Enrolled device {device_key}.");
        }
        KeysetCommand::EnrolOffer { label, .. } => {
            let offer = file.enrol_offer(&key, &label)?;
            let payload = offer.qr_payload()?;
            println!("{payload}");
            println!(
                "Show this as a QR code for the new device to scan; answer it there with `id keyset enrol-accept`."
            );
        }
        KeysetCommand::EnrolComplete { accept, .. } => {
            let accept = EnrolAccept::parse(&accept)?;
            let record = file.complete_enrol(&key, &accept)?;
            println!(
                "Enrolled device {} as {} (record {}).",
                accept.device_key, accept.offer.label, record.hash
            );
        }
        KeysetCommand::DeviceQr { .. } => {
            println!("{}", DeviceQr::for_key(&key).qr_payload());
            println!("Show this to an admin device to scan with `id keyset revoke`.");
        }
        KeysetCommand::Revoke {
            device_key, reason, ..
        } => {
            let device = parse_revoke_device(&device_key)?;
            let revoked_key = device.device_key.clone();
            file.revoke_scanned(&key, &device, &reason)?;
            println!("Revoked device {revoked_key}.");
        }
        KeysetCommand::Rotate {
            new_admin_key_file, ..
        } => {
            let new_admin = read_key_file(&new_admin_key_file)?;
            let new_admin_key = public_hex(&new_admin);
            file.append(
                &key,
                KeysetEntry::AdminKeyRotated {
                    new_admin_key: new_admin_key.clone(),
                },
                Some(&new_admin),
            )?;
            println!("Rotated the admin key to {new_admin_key}.");
        }
        KeysetCommand::Guardians {
            mut guardians,
            threshold,
            ..
        } => {
            // The record wants them unique and sorted; the user need not.
            for guardian in &mut guardians {
                guardian.make_ascii_lowercase();
            }
            guardians.sort();
            guardians.dedup();
            file.append(
                &key,
                KeysetEntry::GuardianSetUpdated {
                    guardians,
                    threshold,
                },
                None,
            )?;
            println!("Updated the guardian set.");
        }
        KeysetCommand::Explain { key, .. } => {
            // Read-only: derive the governance view and print it,
            // without the state dump and restore-marker settling the
            // changing subcommands run below.
            let mut log = Log::default();
            for record in file.records() {
                log.insert(record.clone())?;
            }
            let view = explain(&log, file.genesis_hash())?;
            print!("{}", render_explanation(&view));
            if let Some(key) = key {
                let key = key.to_ascii_lowercase();
                print!("{}", render_permissions(&key, &view.permissions_for(&key)));
            }
            return Ok(());
        }
        // Answered before any keyset was opened; nothing more to do.
        KeysetCommand::Show { .. }
        | KeysetCommand::EnrolAccept { .. }
        | KeysetCommand::Recovery { .. } => {}
        KeysetCommand::Checkpoint { .. } => {
            let head = file.checkpoint(&key)?;
            println!("Checkpointed head {head}; it is final here.");
        }
    }
    let state = file.state()?;
    print!("{}", render_state(&state));
    println!("{}", finality_line(&file, &state.head_hash));
    let marker = if client {
        CLIENT_RESTORED_KEY_FILE
    } else {
        RESTORED_KEY_FILE
    };
    match restored_key::settle(marker, Some(&state))? {
        RestoreStatus::NotRestored => {}
        RestoreStatus::RotationPending(public) => println!("{}", restored_key::warning(&public)),
        RestoreStatus::Retired(public) => {
            println!(
                "The restored key {public} is no longer an active admin key; its restore flag is cleared."
            );
        }
    }
    Ok(())
}

fn parse_revoke_device(text: &str) -> Result<DeviceQr> {
    if text.trim().starts_with("id:keyset-device?") {
        DeviceQr::parse(text)
    } else {
        Ok(DeviceQr {
            device_key: text.to_owned(),
        })
    }
}

fn public_hex(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

/// Reads a raw 32-byte key file, the format `id` writes for its own keys.
fn read_key_file(path: &Path) -> Result<SigningKey> {
    let bytes = Zeroizing::new(
        std::fs::read(path)
            .with_context(|| format!("could not read key file {}", path.display()))?,
    );
    let Ok(bytes) = <[u8; 32]>::try_from(bytes.as_slice()) else {
        bail!("{} is not a 32-byte key file", path.display());
    };
    Ok(SigningKey::from_bytes(&bytes))
}

/// The keyset as `id keyset` prints it.
#[must_use]
pub fn render_state(state: &KeysetState) -> String {
    let mut out = format!("identity: {}\nadmin keys:\n", state.identity_id);
    for (key, admin) in &state.admin_keys {
        let status = match admin {
            AdminKeyState::Active => "active",
            AdminKeyState::Rotated => "rotated away",
            AdminKeyState::Revoked => "revoked",
        };
        let _ = writeln!(out, "  {key}  {status}");
    }
    out.push_str("devices:\n");
    for (key, device) in &state.devices {
        let status = if device.revoked { "revoked" } else { "active" };
        let _ = writeln!(out, "  {key}  {status}  {}", device.label);
    }
    match &state.guardian_set {
        Some(set) => {
            let _ = writeln!(
                out,
                "guardians: {} of {} must approve a recovery",
                set.threshold,
                set.guardians.len()
            );
            for guardian in &set.guardians {
                let _ = writeln!(out, "  {guardian}");
            }
        }
        None => out.push_str("guardians: none\n"),
    }
    if let Some(pending) = &state.pending_guardian_set {
        let _ = writeln!(
            out,
            "pending guardian change: {} of {}, in force once the recovery delay has passed",
            pending.set.threshold,
            pending.set.guardians.len()
        );
        for guardian in &pending.set.guardians {
            let _ = writeln!(out, "  {guardian}");
        }
    }
    let _ = writeln!(out, "records: {}", state.records_folded);
    out
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Admin => "admin",
        Role::Device => "device",
        Role::Guardian => "guardian",
        Role::IdpBinding => "idp-binding",
    }
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

/// The governance explanation as `id keyset explain` prints it
/// (#18852): Q1 who can act and Q2 how it changed, every line
/// citing the chain record it derives from.
#[must_use]
pub fn render_explanation(view: &KeysetExplanation) -> String {
    let mut out = format!("identity: {}\n", view.identity_id);
    let _ = writeln!(out, "state hash: {}", view.state_hash);
    let _ = writeln!(out, "head: {}", view.head_hash);
    out.push_str("who can act:\n");
    if view.actors.is_empty() {
        out.push_str("  (nobody)\n");
    }
    for actor in &view.actors {
        let label = actor
            .label
            .as_deref()
            .map(|label| format!(" \"{label}\""))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "  {}  {}{}  (record {} @{})",
            actor.key,
            role_name(actor.role),
            label,
            actor.record_hash,
            actor.lamport
        );
    }
    out.push_str("how it changed:\n");
    for line in &view.timeline {
        let _ = writeln!(
            out,
            "  @{} {} {} (by {})",
            line.lamport, line.record_hash, line.summary, line.author
        );
    }
    out
}

/// Q3 as `id keyset explain --key` prints it (#18852): what one
/// key may do, at role level, with the surface's standing caveat.
#[must_use]
pub fn render_permissions(key: &str, permissions: &KeyPermissions) -> String {
    let mut out = format!("what {key} may do:\n");
    if permissions.roles.is_empty() {
        out.push_str("  roles: none\n");
    } else {
        let roles: Vec<&str> = permissions
            .roles
            .iter()
            .map(|role| role_name(*role))
            .collect();
        let _ = writeln!(out, "  roles: {}", roles.join(", "));
    }
    let _ = writeln!(out, "  administer: {}", yes_no(permissions.may_administer));
    let _ = writeln!(
        out,
        "  act as device: {}",
        yes_no(permissions.may_act_as_device)
    );
    let _ = writeln!(
        out,
        "  approve recovery: {}",
        yes_no(permissions.may_approve_recovery)
    );
    let _ = writeln!(out, "  note: {}", permissions.scope_note);
    out
}

/// The device sets the group-encryption adapter consumes (#2380 packet 3):
/// each member identity's folded keyset, cut to its active device keys.
///
/// `keysets` is keyed by member identity key (the genesis admin key, keyset
/// ADR Decision 1). A member with no entry keeps the adapter's single-key
/// behaviour — it is its own only device — so an unmigrated member needs no
/// entry here.
#[must_use]
pub fn device_sets(keysets: &BTreeMap<Key, KeysetState>) -> DeviceSets {
    let mut sets = DeviceSets::new();
    for (member, state) in keysets {
        sets.insert(*member, state.active_device_keys());
    }
    sets
}

/// One line on how far the head is protected by checkpoint finality.
fn finality_line(file: &KeysetFile, head: &str) -> String {
    if file.final_heads().contains(head) {
        "head: final (checkpointed)".to_owned()
    } else if file.final_heads().is_empty() {
        "head: provisional (no checkpoint yet; `id keyset checkpoint` makes it final)".to_owned()
    } else {
        "head: provisional (an earlier head is final)".to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn device_sets_cut_each_member_to_its_active_devices() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(KEYSET_FILE);
        let owner = SigningKey::from_bytes(&[1; 32]);
        let laptop = SigningKey::from_bytes(&[2; 32]);
        let lost = SigningKey::from_bytes(&[3; 32]);
        let (mut file, _) = KeysetFile::open_or_migrate(&path, &owner).unwrap();
        file.append(
            &owner,
            KeysetEntry::DeviceEnrolled {
                device_key: public_hex(&laptop),
                label: "laptop".to_owned(),
            },
            Some(&laptop),
        )
        .unwrap();
        file.append(
            &owner,
            KeysetEntry::DeviceEnrolled {
                device_key: public_hex(&lost),
                label: "lost phone".to_owned(),
            },
            Some(&lost),
        )
        .unwrap();
        file.append(
            &owner,
            KeysetEntry::DeviceRevoked {
                device_key: public_hex(&lost),
                reason: "lost".to_owned(),
            },
            None,
        )
        .unwrap();
        let state = file.state().unwrap();
        let member = owner.verifying_key().to_bytes();
        let sets = device_sets(&BTreeMap::from([(member, state)]));
        assert_eq!(
            sets.devices_of(&member),
            BTreeSet::from([
                owner.verifying_key().to_bytes(),
                laptop.verifying_key().to_bytes(),
            ]),
            "the genesis device and the enrolled device, not the revoked one"
        );
        let unmigrated = SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes();
        assert_eq!(
            sets.devices_of(&unmigrated),
            BTreeSet::from([unmigrated]),
            "a member with no keyset entry is its own only device"
        );
    }

    #[test]
    fn render_lists_admins_and_devices_with_status() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(KEYSET_FILE);
        let owner = SigningKey::from_bytes(&[1; 32]);
        let laptop = SigningKey::from_bytes(&[2; 32]);
        let (mut file, _) = KeysetFile::open_or_migrate(&path, &owner).unwrap();
        file.append(
            &owner,
            KeysetEntry::DeviceEnrolled {
                device_key: public_hex(&laptop),
                label: "laptop".to_owned(),
            },
            Some(&laptop),
        )
        .unwrap();
        file.append(
            &owner,
            KeysetEntry::DeviceRevoked {
                device_key: public_hex(&laptop),
                reason: "lost".to_owned(),
            },
            None,
        )
        .unwrap();
        let text = render_state(&file.state().unwrap());
        assert!(text.starts_with(&format!("identity: {}\n", public_hex(&owner))));
        assert!(text.contains(&format!("  {}  active\n", public_hex(&owner))));
        assert!(text.contains(&format!("  {}  revoked  laptop\n", public_hex(&laptop))));
        assert!(text.contains("original device"));
        assert!(text.contains("guardians: none\n"));
        assert!(text.ends_with("records: 3\n"));
    }

    #[test]
    fn render_shows_guardians_and_a_pending_removal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(KEYSET_FILE);
        let owner = SigningKey::from_bytes(&[1; 32]);
        let mut guardians: Vec<String> = [11u8, 12, 13]
            .iter()
            .map(|seed| public_hex(&SigningKey::from_bytes(&[*seed; 32])))
            .collect();
        guardians.sort();
        let (mut file, _) = KeysetFile::open_or_migrate(&path, &owner).unwrap();
        file.append(
            &owner,
            KeysetEntry::GuardianSetUpdated {
                guardians: guardians.clone(),
                threshold: 2,
            },
            None,
        )
        .unwrap();
        let text = render_state(&file.state().unwrap());
        assert!(text.contains("guardians: 2 of 3 must approve a recovery\n"));
        assert!(text.contains(&format!("  {}\n", guardians[0])));
        assert!(!text.contains("pending guardian change"));
        // Dropping a guardian waits out the delay: the old set stays.
        file.append(
            &owner,
            KeysetEntry::GuardianSetUpdated {
                guardians: guardians[1..].to_vec(),
                threshold: 2,
            },
            None,
        )
        .unwrap();
        let text = render_state(&file.state().unwrap());
        assert!(text.contains("guardians: 2 of 3 must approve a recovery\n"));
        assert!(text.contains("pending guardian change: 2 of 2"));
    }

    #[test]
    fn the_head_reads_final_once_checkpointed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(KEYSET_FILE);
        let owner = SigningKey::from_bytes(&[1; 32]);
        let (mut file, _) = KeysetFile::open_or_migrate(&path, &owner).unwrap();
        let head = file.state().unwrap().head_hash;
        assert!(finality_line(&file, &head).contains("no checkpoint yet"));
        file.checkpoint(&owner).unwrap();
        assert_eq!(finality_line(&file, &head), "head: final (checkpointed)");
    }

    #[test]
    fn key_files_must_be_32_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let short = dir.path().join("short");
        std::fs::write(&short, [7u8; 31]).unwrap();
        assert!(read_key_file(&short).is_err());
        let good = dir.path().join("good");
        std::fs::write(&good, [7u8; 32]).unwrap();
        assert_eq!(
            read_key_file(&good).unwrap().to_bytes(),
            SigningKey::from_bytes(&[7; 32]).to_bytes()
        );
    }

    #[test]
    fn revoke_accepts_a_device_qr_or_the_existing_hex_argument() {
        let device = SigningKey::from_bytes(&[7; 32]);
        let qr = DeviceQr::for_key(&device).qr_payload();
        assert_eq!(
            parse_revoke_device(&qr).unwrap(),
            DeviceQr::for_key(&device)
        );
        assert_eq!(
            parse_revoke_device(&public_hex(&device)).unwrap(),
            DeviceQr::for_key(&device)
        );
        assert!(parse_revoke_device("id:keyset-device?device=invalid").is_err());
    }

    /// Oracle: the fixture chain built through `KeysetFile` appends
    /// (owner genesis, one enrolled-then-revoked device, one live
    /// device, a guardian set) — the rendered explanation must list
    /// exactly the live holders with their enrolment labels and
    /// record citations, and the timeline must cover every record.
    #[test]
    fn explain_rendering_answers_who_acts_and_how_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(KEYSET_FILE);
        let owner = SigningKey::from_bytes(&[1; 32]);
        let laptop = SigningKey::from_bytes(&[2; 32]);
        let lost = SigningKey::from_bytes(&[3; 32]);
        let (mut file, _) = KeysetFile::open_or_migrate(&path, &owner).unwrap();
        file.append(
            &owner,
            KeysetEntry::DeviceEnrolled {
                device_key: public_hex(&laptop),
                label: "laptop".to_owned(),
            },
            Some(&laptop),
        )
        .unwrap();
        file.append(
            &owner,
            KeysetEntry::DeviceEnrolled {
                device_key: public_hex(&lost),
                label: "lost phone".to_owned(),
            },
            Some(&lost),
        )
        .unwrap();
        let revoked = file
            .append(
                &owner,
                KeysetEntry::DeviceRevoked {
                    device_key: public_hex(&lost),
                    reason: "lost".to_owned(),
                },
                None,
            )
            .unwrap();
        let mut guardians: Vec<String> = [11u8, 12]
            .iter()
            .map(|seed| public_hex(&SigningKey::from_bytes(&[*seed; 32])))
            .collect();
        guardians.sort();
        file.append(
            &owner,
            KeysetEntry::GuardianSetUpdated {
                guardians: guardians.clone(),
                threshold: 2,
            },
            None,
        )
        .unwrap();

        let mut log = Log::default();
        for record in file.records() {
            log.insert(record.clone()).unwrap();
        }
        let view = explain(&log, file.genesis_hash()).unwrap();
        let text = render_explanation(&view);
        assert!(text.starts_with(&format!("identity: {}\n", public_hex(&owner))));
        // Q1: the live device appears with its label and citation;
        // the revoked device does not appear as an actor.
        assert!(text.contains(&format!("{}  device \"laptop\"", public_hex(&laptop))));
        let actors_section = text.split("how it changed:").next().unwrap();
        assert!(!actors_section.contains(&public_hex(&lost)));
        assert!(actors_section.contains(&format!("{}  guardian", guardians[0])));
        // Q2: the timeline covers the revocation, citing its record.
        assert!(text.contains(&format!("{} device revoked: lost", revoked.hash)));
        // Q3: a guardian may approve recovery but not administer,
        // and the rendering carries the role-level caveat.
        let guardian_view = render_permissions(&guardians[0], &view.permissions_for(&guardians[0]));
        assert!(guardian_view.contains("roles: guardian\n"));
        assert!(guardian_view.contains("approve recovery: yes\n"));
        assert!(guardian_view.contains("administer: no\n"));
        assert!(guardian_view.contains("role-level only"));
        // An unknown key holds no roles.
        let stranger = public_hex(&SigningKey::from_bytes(&[42; 32]));
        let stranger_view = render_permissions(&stranger, &view.permissions_for(&stranger));
        assert!(stranger_view.contains("roles: none\n"));
    }
}
