//! Direct reader checks against the sender's trusted signed p2panda event store.
//! A roster alone would also admit ciphertext-only Pull members.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};

use id_core::hex::hex_encode;
use id_core::waiting::WaitingLimits;
use id_events::event_store::{BlockKind, EventStore, FILE_NAME};
use id_events::groups::Role;
use id_groups::groups::log::{hash_from_hex, key_from_hex};

/// Check the authenticated endpoint against the currently applied operations.
/// The caller supplies a local, existing, exclusively accessible event store.
/// The role-bearing fold omits unprojectable groups and indirect members.
pub(super) fn require_member(events: &Path, group: &str, peer: &str) -> Result<()> {
    let id = hash_from_hex(group)?;
    let author = key_from_hex(peer)?;
    ensure!(
        id.to_string() == group && hex_encode(&author) == peer,
        "expected canonical lowercase group and peer IDs"
    );
    let file = events.join(FILE_NAME);
    ensure!(
        file.symlink_metadata().is_ok_and(|m| m.is_file()),
        "expected an existing signed event store"
    );
    let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let store = EventStore::open(events, WaitingLimits::default(), now)
        .context("could not open local group events")?;
    ensure!(
        !store.is_blocked(BlockKind::PeerKey, &author, now)?,
        "peer blocked"
    );
    // Only consume the current direct-role map. No historical frontier
    // claim or reusable membership proof is derived from this snapshot.
    let snapshot = store.group_members_snapshot(&id, Vec::new(), &id)?;
    ensure!(
        snapshot
            .members
            .get(&author)
            .is_some_and(|role| *role >= Role::Read),
        "peer is not a direct reader of the selected group"
    );
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use id_core::membership::AuthId;
    use id_events::event_store::Block;
    use id_store::chain::{ChainExt, sign};
    use p2panda_auth::Access;
    use p2panda_auth::group::{GroupAction, GroupMember};
    use p2panda_core::{Hash, SigningKey};

    fn member(key: &SigningKey) -> GroupMember<AuthId> {
        GroupMember::Individual(AuthId::Key(*key.verifying_key().as_bytes()))
    }

    fn append(
        store: &mut EventStore,
        signer: &SigningKey,
        group: Option<Hash>,
        action: GroupAction<AuthId, ()>,
    ) -> Hash {
        let body = id_core::membership::body::encode_body(&action).unwrap();
        let ext = ChainExt {
            kind: "group.op".to_owned(),
            group,
            after: group.into_iter().collect(),
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        };
        let seq = if group.is_some() { 1 } else { 0 };
        let event = sign(signer, seq, group, Some(&body), ext).unwrap();
        store
            .ingest_with_body(&event.bytes, Some(&body), 0)
            .unwrap();
        assert!(store.event_applied(&event.id).unwrap());
        event.id
    }

    #[test]
    fn test_plaintext_requires_current_direct_read_access() {
        // Oracle: creator and reader can receive. A Pull role, an outsider,
        // a local block and a subsequent signed removal must each deny.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let [admin, reader, mirror, stranger] =
            [1, 2, 3, 4].map(|seed| SigningKey::from_bytes(&[seed; 32]));
        let key = |k: &SigningKey| hex_encode(k.verifying_key().as_bytes());
        let unknown = Hash::digest(b"unknown").to_string();
        assert!(require_member(path, &unknown, &key(&reader)).is_err());
        assert!(!path.join(FILE_NAME).exists());
        let open = || EventStore::open(path, WaitingLimits::default(), 0).unwrap();
        let id = append(
            &mut open(),
            &admin,
            None,
            GroupAction::Create {
                initial_members: vec![
                    (member(&admin), Access::manage()),
                    (member(&reader), Access::read()),
                    (member(&mirror), Access::pull()),
                ],
            },
        );
        let group = id.to_string();
        let allowed = |k: &SigningKey| require_member(path, &group, &key(k)).is_ok();
        assert!(allowed(&admin));
        assert!(allowed(&reader));
        assert!(!allowed(&mirror));
        assert!(!allowed(&stranger));
        assert!(require_member(path, &unknown, &key(&reader)).is_err());
        assert!(require_member(path, &group, "bad").is_err());
        open()
            .add_block(&Block {
                kind: BlockKind::PeerKey,
                value: reader.verifying_key().as_bytes().to_vec(),
                added_at_ms: 0,
                reason: "test".into(),
                expires_at_ms: None,
            })
            .unwrap();
        assert!(!allowed(&reader));
        open()
            .remove_block(BlockKind::PeerKey, reader.verifying_key().as_bytes())
            .unwrap();
        assert!(allowed(&reader));
        append(
            &mut open(),
            &admin,
            Some(id),
            GroupAction::Remove {
                member: member(&reader),
            },
        );
        assert!(!allowed(&reader));
        assert!(allowed(&admin));
    }
}
