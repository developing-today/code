#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    APPEAL_DOMAIN, APPEALS_FILE, AppealError, AppealLog, AppealStanding, QueueDecided, SignedAppeal,
};
use id_worlds::safety_transparency::{
    TRANSPARENCY_SCHEMA_VERSION, TransparencyAction, TransparencyEntry, TransparencyView,
    ViewSection, WorldActor, action_hash,
};

struct AllowAllStanding;
impl AppealStanding for AllowAllStanding {
    fn may_appeal(&self, _appellant: &str, _entry: &TransparencyEntry) -> bool {
        true
    }
}

struct NoneDecided;
impl QueueDecided for NoneDecided {
    fn decided(&self, _id: &str) -> bool {
        false
    }
}

#[test]
fn signs_files_and_prevents_duplicate_open_appeal() {
    assert!(!APPEAL_DOMAIN.is_empty());
    assert_eq!(APPEALS_FILE, "appeals.jsonl");

    let action = TransparencyAction::ParticipantRevoked {
        journal_line: 3,
        participant_id: 9,
        by: WorldActor::Admin,
        at_ms: Some(1_000),
    };
    let hash = action_hash(&action);
    let view = TransparencyView {
        schema_version: TRANSPARENCY_SCHEMA_VERSION,
        world_id: "w-appeal".to_owned(),
        world_actions: ViewSection {
            total: 1,
            entries: vec![TransparencyEntry {
                action,
                action_hash: hash.clone(),
            }],
            truncated: false,
        },
        report_closures: ViewSection {
            total: 0,
            entries: Vec::new(),
            truncated: false,
        },
        appeal_decisions: ViewSection {
            total: 0,
            entries: Vec::new(),
            truncated: false,
        },
        journal_torn_tail: false,
    };

    let appellant = SigningKey::from_bytes(&[41_u8; 32]);
    let signed =
        SignedAppeal::sign(&hash, "Please review this revocation", 2_000, &appellant).unwrap();
    let verified = signed.verify().unwrap();
    assert_eq!(verified.action_hash, hash);

    let mut log = AppealLog::new();
    let fact = log
        .file(
            signed.clone(),
            &view,
            &AllowAllStanding,
            &NoneDecided,
            2_500,
            None,
        )
        .unwrap();
    assert_eq!(log.len(), 1);
    assert!(log.get(&fact.id).is_some());

    // Re-filing the same signed appeal returns the fact already logged.
    let dup = log
        .file(signed, &view, &AllowAllStanding, &NoneDecided, 2_600, None)
        .unwrap();
    assert_eq!(dup.id, fact.id);
    assert_eq!(log.len(), 1);

    // A distinct second appeal by the same appellant on the same action
    // is refused while the first is still open.
    let second = SignedAppeal::sign(
        &hash,
        "Please review this revocation again",
        2_100,
        &appellant,
    )
    .unwrap();
    let dup2 = log.file(second, &view, &AllowAllStanding, &NoneDecided, 2_600, None);
    assert!(matches!(dup2, Err(AppealError::AlreadyOpen(_))));
}
