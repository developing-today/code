//! Property-based invariants for `program_gallery_operator` and
//! `creator_org_views` (audited run `20261225-014211`, `Refs #20785`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexStatus, ProgramEntry, WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, ViewRequest, ViewUnavailable,
    check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_operator::{
    MAX_OPERATOR_TAGS, OperatorData, OperatorError, OperatorOverlay, SignedCollection,
    check_author_key,
};
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;

fn lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn arb_grouping() -> impl Strategy<Value = Grouping> {
    prop_oneof![
        Just(Grouping::World),
        Just(Grouping::State),
        Just(Grouping::Tag),
    ]
}

fn arb_state() -> impl Strategy<Value = ProgramPublishState> {
    prop_oneof![
        Just(ProgramPublishState::Draft),
        Just(ProgramPublishState::Published),
    ]
}

proptest! {
    /// `SignedCollection::sign`/`verify` round-trips cleanly, detects
    /// signature tampering, and `OperatorData::insert_collection` enforces
    /// strictly monotonic revisions per `(operator, name)`.
    #[test]
    fn signed_collection_verify_and_monotonic_revision_invariants(
        op_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,16}",
        title in "[a-zA-Z0-9 _-]{1,32}",
        rev1 in 1_u64..1_000_u64,
        delta in 1_u64..1_000_u64,
    ) {
        let sk = SigningKey::from_bytes(&op_seed);
        let c1 = SignedCollection::sign(&name, &title, rev1, Vec::new(), &sk)
            .map_err(|e| TestCaseError::fail(format!("sign rev1 failed: {e}")))?;
        let verified = c1
            .verify()
            .map_err(|e| TestCaseError::fail(format!("verify rev1 failed: {e}")))?;
        prop_assert_eq!(&verified.name, &name);
        prop_assert_eq!(&verified.title, &title);
        prop_assert_eq!(verified.revision, rev1);

        let mut tampered = c1.clone();
        let flip = if tampered.signature.starts_with('0') { '1' } else { '0' };
        tampered.signature.replace_range(0..1, &flip.to_string());
        prop_assert_eq!(tampered.verify(), Err(OperatorError::Signature));

        let mut data = OperatorData::default();
        let inserted1 = data
            .insert_collection(c1.clone())
            .map_err(|e| TestCaseError::fail(format!("insert rev1 failed: {e}")))?;
        prop_assert!(inserted1);

        // Re-inserting same revision is a no-op returning Ok(false).
        let inserted_dup = data
            .insert_collection(c1)
            .map_err(|e| TestCaseError::fail(format!("insert dup failed: {e}")))?;
        prop_assert!(!inserted_dup);

        // Strictly higher revision replaces and returns Ok(true).
        let rev2 = rev1.saturating_add(delta);
        let c2 = SignedCollection::sign(&verified.name, &verified.title, rev2, Vec::new(), &sk)
            .map_err(|e| TestCaseError::fail(format!("sign rev2 failed: {e}")))?;
        let inserted2 = data
            .insert_collection(c2)
            .map_err(|e| TestCaseError::fail(format!("insert rev2 failed: {e}")))?;
        prop_assert!(inserted2);
    }

    /// `OperatorOverlay::check` and `check_author_key` accept valid 64-char
    /// lowercase hex keys with portable lowercase tags up to
    /// `MAX_OPERATOR_TAGS`, and reject oversize tag lists or invalid keys.
    #[test]
    fn operator_overlay_and_author_key_validation(
        key_bytes in any::<[u8; 32]>(),
        tags in prop::collection::vec("[a-z][a-z0-9-]{0,12}", 0..=MAX_OPERATOR_TAGS),
    ) {
        let key = lower_hex(&key_bytes);
        prop_assert!(check_author_key(&key).is_ok());

        let mut programs = BTreeMap::new();
        programs.insert(key.clone(), tags.clone());
        let overlay = OperatorOverlay {
            programs,
            authors: BTreeMap::new(),
        };
        prop_assert!(overlay.check().is_ok());

        // Exceeding MAX_OPERATOR_TAGS fails validation.
        let mut too_many = BTreeMap::new();
        too_many.insert(key, vec!["tag".to_owned(); MAX_OPERATOR_TAGS + 1]);
        let bad_overlay = OperatorOverlay {
            programs: too_many,
            authors: BTreeMap::new(),
        };
        prop_assert!(bad_overlay.check().is_err());

        // Short key fails check_author_key.
        prop_assert_eq!(check_author_key("abcd"), Err(OperatorError::AuthorKey));
    }

    /// `OrganizationView::build` preserves exact program/draft/published
    /// totals, passes `check_schema_version` on serialized JSON, reports
    /// `ViewUnavailable::ScheduleNotLoaded` when no schedule is passed, and
    /// renders non-empty text for every grouping mode.
    #[test]
    fn organization_view_totals_schema_and_grouping_invariants(
        author_bytes in any::<[u8; 32]>(),
        grouping in arb_grouping(),
        now_ms in any::<u64>(),
        specs in prop::collection::vec((0_u8..2_u8, arb_state(), any::<bool>(), proptest::option::of("[a-z]{3,8}")), 0..16),
    ) {
        let author = lower_hex(&author_bytes);
        let worlds = vec![
            WorldEntry {
                world_id: "w0".to_owned(),
                journal_bytes: 100,
                journal_entries: 2,
                journal_version: 1,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: Some(10),
            },
            WorldEntry {
                world_id: "w1".to_owned(),
                journal_bytes: 200,
                journal_entries: 3,
                journal_version: 1,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: Some(20),
            },
        ];

        let mut expected_drafts = 0_u64;
        let mut expected_published = 0_u64;
        let programs: Vec<ProgramEntry> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (w_idx, state, installed, tag))| {
                match state {
                    ProgramPublishState::Draft => expected_drafts = expected_drafts.saturating_add(1),
                    ProgramPublishState::Published => expected_published = expected_published.saturating_add(1),
                }
                let mut hash_bytes = [0_u8; 32];
                hash_bytes[0] = u8::try_from(idx % 256).unwrap_or(0);
                ProgramEntry {
                    world_id: if w_idx == 0 { "w0".to_owned() } else { "w1".to_owned() },
                    program: ProgramIdentity {
                        author: author.clone(),
                        name: format!("p{idx}"),
                        version: 1,
                        content_hash: lower_hex(&hash_bytes),
                    },
                    state,
                    description: None,
                    tags: tag.into_iter().collect(),
                    installed,
                    active: false,
                }
            })
            .collect();

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author,
            built_at_ms: 50,
            worlds,
            programs: programs.clone(),
        };
        let mut req = ViewRequest::new(now_ms);
        req.grouping = grouping;

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);
        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.totals.worlds, 2);
        prop_assert_eq!(
            view.totals.programs,
            u64::try_from(programs.len()).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(view.totals.drafts, expected_drafts);
        prop_assert_eq!(view.totals.published, expected_published);
        prop_assert_eq!(
            view.totals.drafts.saturating_add(view.totals.published),
            view.totals.programs
        );
        prop_assert_eq!(
            &view.announcements,
            &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
        );

        let json_str = view
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("view to_json failed: {e}")))?;
        let val: serde_json::Value = serde_json::from_str(&json_str)
            .map_err(|e| TestCaseError::fail(format!("json parse failed: {e}")))?;
        prop_assert_eq!(check_schema_version(&val), Ok(ORG_VIEW_SCHEMA_VERSION));
        prop_assert!(!view.to_text().is_empty());
    }
}
