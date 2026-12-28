//! Property-based tests for [`id_worlds::creator_index`].
//!
//! Covers author key validation, journal projection & torn-tail handling,
//! author isolation, duplicate world refusal, JSON schema round-trip,
//! staleness partitioning, `fresh_or_rebuild` dispatch, and query filtering
//! and ordering invariants.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexOrder,
    IndexQuery, IndexStatus, RebuildReason, fresh_or_rebuild,
};
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_publish_state::{ProgramPublishFact, ProgramPublishState, record_fact};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn make_bundle(
    by: &SigningKey,
    name: &str,
    version: u64,
    payload: &[u8],
    description: Option<&str>,
    categories: &[&str],
) -> Result<ProgramBundle, TestCaseError> {
    export(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description,
            categories,
            http_fetch_sources: &[],
            level: None,
        },
        by,
    )
    .map_err(|e| TestCaseError::fail(format!("export failed: {e}")))
}

fn journal_header(world_id: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": MAX_JOURNAL_VERSION
        })
    )
}

fn journal_install(sequence: u64, module_hash: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "committed",
            "event": {
                "sequence": sequence,
                "participant_id": 0,
                "kind": {
                    "kind": "program_installed",
                    "data": {"module_hash": module_hash}
                }
            }
        })
    )
}

fn journal_issued(id: u64, issued_at: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "issued",
            "participant": {"id": id, "display_name": format!("p{id}")},
            "digest": "00".repeat(32),
            "scopes": 1,
            "issued_at": issued_at
        })
    )
}

proptest! {
    #[test]
    fn author_key_validation_accepts_32_byte_lower_hex_and_rejects_malformed(
        key_bytes in any::<[u8; 32]>(),
        built_at_ms in any::<u64>(),
        bad_len in 0usize..63usize,
    ) {
        let valid_hex = encode_hex(&key_bytes);
        let builder = AuthorIndexBuilder::new(&valid_hex, built_at_ms)
            .map_err(|e| TestCaseError::fail(format!("valid key rejected: {e}")))?;
        let index = builder.finish();
        prop_assert_eq!(index.schema_version, AUTHOR_INDEX_SCHEMA_VERSION);
        prop_assert_eq!(index.author, valid_hex.clone());
        prop_assert_eq!(index.built_at_ms, built_at_ms);

        // Upper-case hex must be rejected if it differs from lower-case.
        let upper = valid_hex.to_uppercase();
        if upper != valid_hex {
            let err = AuthorIndexBuilder::new(&upper, built_at_ms);
            prop_assert!(matches!(err, Err(IndexError::Author)));
        }

        // Truncated hex must be rejected.
        let short = &valid_hex[..bad_len];
        let err_short = AuthorIndexBuilder::new(short, built_at_ms);
        prop_assert!(matches!(err_short, Err(IndexError::Author)));
    }

    #[test]
    fn journal_header_activity_installs_and_torn_tail_invariants(
        key_seed in any::<[u8; 32]>(),
        world_suffix in "[a-z0-9]{1,8}",
        activity_times in prop::collection::vec(1_u64..10_000_000_u64, 0..6),
        install_count in 0usize..5usize,
        has_torn_tail in any::<bool>(),
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let author = encode_hex(&signer.verifying_key().to_bytes());
        let world_id = format!("world-{world_suffix}");

        let mut journal = journal_header(&world_id);
        let mut expected_entries: u64 = 1;
        for (idx, &at) in activity_times.iter().enumerate() {
            let pid = u64::try_from(idx).unwrap_or(0).saturating_add(1);
            journal.push_str(&journal_issued(pid, at));
            expected_entries = expected_entries.saturating_add(1);
        }
        let mut last_hash: Option<String> = None;
        for idx in 0..install_count {
            let seq = u64::try_from(idx).unwrap_or(0).saturating_add(1);
            let hash = format!("{seq:064x}");
            journal.push_str(&journal_install(seq, &hash));
            expected_entries = expected_entries.saturating_add(1);
            last_hash = Some(hash);
        }
        let expected_bytes = u64::try_from(journal.len())
            .map_err(|e| TestCaseError::fail(format!("len conversion: {e}")))?;
        if has_torn_tail {
            journal.push_str("{\"entry\":\"partial-unterminated");
        }

        let records = Records::default();
        let mut builder = AuthorIndexBuilder::new(&author, 42)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        builder
            .add_world(&world_id, journal.as_bytes(), &records)
            .map_err(|e| TestCaseError::fail(format!("add_world: {e}")))?;
        let index = builder.finish();
        let entry = index
            .world(&world_id)
            .ok_or_else(|| TestCaseError::fail("world entry missing"))?;

        prop_assert_eq!(entry.journal_bytes, expected_bytes);
        prop_assert_eq!(entry.journal_entries, expected_entries);
        prop_assert_eq!(entry.journal_version, MAX_JOURNAL_VERSION);
        prop_assert_eq!(entry.torn_tail, has_torn_tail);
        prop_assert_eq!(
            entry.installs,
            u64::try_from(install_count).unwrap_or(0)
        );
        prop_assert_eq!(&entry.active_module, &last_hash);
        let expected_max_activity = activity_times.iter().copied().max();
        prop_assert_eq!(entry.last_activity_ms, expected_max_activity);
    }

    #[test]
    fn author_isolation_and_duplicate_world_refusal(
        author_seed in any::<[u8; 32]>(),
        other_byte in 1_u8..=255_u8,
        world_suffix in "[a-z0-9]{1,8}",
        version_a in 1_u64..100_u64,
        version_b in 101_u64..200_u64,
    ) {
        let mut other_seed = author_seed;
        other_seed[0] = other_seed[0].wrapping_add(other_byte);
        let author_key = SigningKey::from_bytes(&author_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let author_hex = encode_hex(&author_key.verifying_key().to_bytes());
        let world_id = format!("iso-{world_suffix}");

        let mine_pub = make_bundle(
            &author_key,
            "alpha",
            version_a,
            b"mine-pub-payload",
            Some("Published program"),
            &["tools", "demo"],
        )?;
        let mine_draft = make_bundle(
            &author_key,
            "alpha",
            version_b,
            b"mine-draft-payload",
            None,
            &[],
        )?;
        let theirs = make_bundle(
            &other_key,
            "foreign",
            1,
            b"foreign-payload",
            Some("Other author"),
            &["tools"],
        )?;

        let mut records = Records::default();
        let pub_fact = ProgramPublishFact::published(mine_pub.identity(), mine_pub.record())
            .map_err(|e| TestCaseError::fail(format!("published fact: {e}")))?;
        record_fact(&mut records, &pub_fact)
            .map_err(|e| TestCaseError::fail(format!("record pub fact: {e}")))?;
        record_fact(&mut records, &ProgramPublishFact::draft(mine_draft.identity()))
            .map_err(|e| TestCaseError::fail(format!("record draft fact: {e}")))?;
        let foreign_fact = ProgramPublishFact::published(theirs.identity(), theirs.record())
            .map_err(|e| TestCaseError::fail(format!("foreign fact: {e}")))?;
        record_fact(&mut records, &foreign_fact)
            .map_err(|e| TestCaseError::fail(format!("record foreign fact: {e}")))?;

        let mut journal = journal_header(&world_id);
        journal.push_str(&journal_install(1, &mine_pub.identity().content_hash));

        let mut builder = AuthorIndexBuilder::new(&author_hex, 1000)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        builder
            .add_world(&world_id, journal.as_bytes(), &records)
            .map_err(|e| TestCaseError::fail(format!("add_world: {e}")))?;

        // Duplicate world must be refused without mutating builder.
        let dup = builder.add_world(&world_id, journal.as_bytes(), &records);
        prop_assert!(matches!(dup, Err(IndexError::DuplicateWorld(ref w)) if w == &world_id));

        let index = builder.finish();
        prop_assert_eq!(index.worlds.len(), 1);
        prop_assert_eq!(index.programs.len(), 2);
        for p in &index.programs {
            prop_assert_eq!(&p.program.author, &author_hex);
        }
        let pub_entry = index
            .programs
            .iter()
            .find(|p| p.program.version == version_a)
            .ok_or_else(|| TestCaseError::fail("published entry missing"))?;
        prop_assert_eq!(pub_entry.state, ProgramPublishState::Published);
        prop_assert!(pub_entry.installed);
        prop_assert!(pub_entry.active);
        prop_assert_eq!(pub_entry.description.as_deref(), Some("Published program"));
        prop_assert_eq!(&pub_entry.tags, &vec!["tools".to_owned(), "demo".to_owned()]);

        let draft_entry = index
            .programs
            .iter()
            .find(|p| p.program.version == version_b)
            .ok_or_else(|| TestCaseError::fail("draft entry missing"))?;
        prop_assert_eq!(draft_entry.state, ProgramPublishState::Draft);
        prop_assert!(!draft_entry.installed);
        prop_assert!(!draft_entry.active);
        prop_assert_eq!(draft_entry.description.as_ref(), None);
        prop_assert!(draft_entry.tags.is_empty());
    }

    #[test]
    fn json_roundtrip_and_schema_version_rejection(
        key_seed in any::<[u8; 32]>(),
        built_at_ms in any::<u64>(),
        bad_schema in (0_u32..100_u32).prop_filter("non-current schema", |&v| v != AUTHOR_INDEX_SCHEMA_VERSION),
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let author = encode_hex(&signer.verifying_key().to_bytes());
        let records = Records::default();
        let journal = journal_header("w-json");

        let mut builder = AuthorIndexBuilder::new(&author, built_at_ms)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        builder
            .add_world("w-json", journal.as_bytes(), &records)
            .map_err(|e| TestCaseError::fail(format!("add_world: {e}")))?;
        let index = builder.finish();

        let encoded = index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json: {e}")))?;
        let decoded = AuthorIndex::from_json(&encoded)
            .ok_or_else(|| TestCaseError::fail("from_json returned None on valid json"))?;
        prop_assert_eq!(decoded, index);

        // Mutating schema_version must cause from_json to return None.
        let mut val: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse value: {e}")))?;
        val["schema_version"] = serde_json::json!(bad_schema);
        let bad_json = serde_json::to_string(&val)
            .map_err(|e| TestCaseError::fail(format!("encode bad value: {e}")))?;
        prop_assert_eq!(AuthorIndex::from_json(&bad_json), None);
    }

    #[test]
    fn staleness_partitions_changed_added_and_removed_worlds(
        key_seed in any::<[u8; 32]>(),
        delta in 1_u64..1024_u64,
        include_added in any::<bool>(),
        remove_w2 in any::<bool>(),
        mutate_w1 in any::<bool>(),
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let author = encode_hex(&signer.verifying_key().to_bytes());
        let records = Records::default();
        let j1 = journal_header("w1");
        let j2 = journal_header("w2");

        let mut builder = AuthorIndexBuilder::new(&author, 10)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        builder
            .add_world("w1", j1.as_bytes(), &records)
            .map_err(|e| TestCaseError::fail(format!("add w1: {e}")))?;
        builder
            .add_world("w2", j2.as_bytes(), &records)
            .map_err(|e| TestCaseError::fail(format!("add w2: {e}")))?;
        let index = builder.finish();

        let b1 = u64::try_from(j1.len()).unwrap_or(0);
        let b2 = u64::try_from(j2.len()).unwrap_or(0);
        let mut current = BTreeMap::new();
        current.insert(
            "w1".to_owned(),
            if mutate_w1 { b1.saturating_add(delta) } else { b1 },
        );
        if !remove_w2 {
            current.insert("w2".to_owned(), b2);
        }
        if include_added {
            current.insert("w3".to_owned(), 64);
        }

        let staleness = index.staleness(&current);
        prop_assert_eq!(
            staleness.changed.clone(),
            if mutate_w1 { vec!["w1".to_owned()] } else { Vec::new() }
        );
        prop_assert_eq!(
            staleness.removed.clone(),
            if remove_w2 { vec!["w2".to_owned()] } else { Vec::new() }
        );
        prop_assert_eq!(
            staleness.added.clone(),
            if include_added { vec!["w3".to_owned()] } else { Vec::new() }
        );
        prop_assert_eq!(staleness.is_fresh(), !mutate_w1 && !remove_w2 && !include_added);
    }

    #[test]
    fn fresh_or_rebuild_distinguishes_all_reasons(
        key_seed in any::<[u8; 32]>(),
        other_delta in 1_u8..=255_u8,
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let author = encode_hex(&signer.verifying_key().to_bytes());
        let mut other_seed = key_seed;
        other_seed[0] = other_seed[0].wrapping_add(other_delta);
        let other_author = encode_hex(&SigningKey::from_bytes(&other_seed).verifying_key().to_bytes());

        let records = Records::default();
        let j1 = journal_header("w-fresh");
        let mut builder = AuthorIndexBuilder::new(&author, 50)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        builder
            .add_world("w-fresh", j1.as_bytes(), &records)
            .map_err(|e| TestCaseError::fail(format!("add world: {e}")))?;
        let index = builder.finish();
        let stored = index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json: {e}")))?;

        let mut current = BTreeMap::new();
        current.insert("w-fresh".to_owned(), u64::try_from(j1.len()).unwrap_or(0));

        // 1. Fresh: rebuild closure must NOT run.
        let mut called = false;
        let (got, status) = fresh_or_rebuild::<&str>(Some(&stored), &author, &current, || {
            called = true;
            Ok(index.clone())
        })
        .map_err(|e| TestCaseError::fail(format!("fresh call: {e}")))?;
        prop_assert!(!called);
        prop_assert_eq!(status, IndexStatus::Fresh);
        prop_assert_eq!(got, index.clone());

        // 2. Missing.
        let (_, status_missing) = fresh_or_rebuild::<&str>(None, &author, &current, || Ok(index.clone()))
            .map_err(|e| TestCaseError::fail(format!("missing call: {e}")))?;
        prop_assert_eq!(status_missing, IndexStatus::Rebuilt(RebuildReason::Missing));

        // 3. Unreadable.
        let (_, status_unreadable) = fresh_or_rebuild::<&str>(Some("{not valid json"), &author, &current, || Ok(index.clone()))
            .map_err(|e| TestCaseError::fail(format!("unreadable call: {e}")))?;
        prop_assert_eq!(status_unreadable, IndexStatus::Rebuilt(RebuildReason::Unreadable));

        // 4. OtherAuthor.
        let (_, status_other) = fresh_or_rebuild::<&str>(Some(&stored), &other_author, &current, || Ok(index.clone()))
            .map_err(|e| TestCaseError::fail(format!("other author call: {e}")))?;
        prop_assert_eq!(status_other, IndexStatus::Rebuilt(RebuildReason::OtherAuthor));

        // 5. Stale.
        let mut stale_current = current;
        stale_current.insert("w-extra".to_owned(), 10);
        let (_, status_stale) = fresh_or_rebuild::<&str>(Some(&stored), &author, &stale_current, || Ok(index.clone()))
            .map_err(|e| TestCaseError::fail(format!("stale call: {e}")))?;
        prop_assert!(matches!(status_stale, IndexStatus::Rebuilt(RebuildReason::Stale(_))));
    }

    #[test]
    fn search_filtering_and_ordering_invariants(
        key_seed in any::<[u8; 32]>(),
        t_alpha in 100_u64..10_000_u64,
        t_beta in 100_u64..10_000_u64,
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let author = encode_hex(&signer.verifying_key().to_bytes());

        let p_zeta = make_bundle(&signer, "zeta", 1, b"z1", Some("Star map"), &["Space"])?;
        let p_alpha_2 = make_bundle(&signer, "alpha", 2, b"a2", Some("Orbit tool"), &["space", "sim"])?;
        let p_alpha_1 = make_bundle(&signer, "alpha", 1, b"a1", None, &[])?;

        let mut rec_a = Records::default();
        let f_zeta = ProgramPublishFact::published(p_zeta.identity(), p_zeta.record())
            .map_err(|e| TestCaseError::fail(format!("f_zeta: {e}")))?;
        record_fact(&mut rec_a, &f_zeta)
            .map_err(|e| TestCaseError::fail(format!("rec f_zeta: {e}")))?;
        record_fact(&mut rec_a, &ProgramPublishFact::draft(p_alpha_1.identity()))
            .map_err(|e| TestCaseError::fail(format!("rec a1: {e}")))?;

        let mut rec_b = Records::default();
        let f_a2 = ProgramPublishFact::published(p_alpha_2.identity(), p_alpha_2.record())
            .map_err(|e| TestCaseError::fail(format!("f_a2: {e}")))?;
        record_fact(&mut rec_b, &f_a2)
            .map_err(|e| TestCaseError::fail(format!("rec f_a2: {e}")))?;

        let mut j_a = journal_header("world-a");
        j_a.push_str(&journal_issued(1, t_alpha));
        let mut j_b = journal_header("world-b");
        j_b.push_str(&journal_issued(2, t_beta));

        let mut builder = AuthorIndexBuilder::new(&author, 999)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        builder
            .add_world("world-b", j_b.as_bytes(), &rec_b)
            .map_err(|e| TestCaseError::fail(format!("add b: {e}")))?;
        builder
            .add_world("world-a", j_a.as_bytes(), &rec_a)
            .map_err(|e| TestCaseError::fail(format!("add a: {e}")))?;
        let index = builder.finish();

        // by_world covers all indexed worlds.
        let grouped = index.by_world();
        prop_assert_eq!(grouped.len(), 2);
        prop_assert_eq!(grouped.get("world-a").map(Vec::len), Some(2));
        prop_assert_eq!(grouped.get("world-b").map(Vec::len), Some(1));

        // Case-insensitive tag filter.
        let by_tag = index.search(&IndexQuery {
            tag: Some("SPACE".to_owned()),
            order: IndexOrder::Name,
            ..IndexQuery::default()
        });
        prop_assert_eq!(by_tag.len(), 2);
        prop_assert_eq!(&by_tag[0].program.name, "alpha");
        prop_assert_eq!(&by_tag[1].program.name, "zeta");

        // Name order is monotonic by (name, version, world_id).
        let by_name = index.search(&IndexQuery {
            order: IndexOrder::Name,
            ..IndexQuery::default()
        });
        for pair in by_name.windows(2) {
            let lhs = (&pair[0].program.name, pair[0].program.version, &pair[0].world_id);
            let rhs = (&pair[1].program.name, pair[1].program.version, &pair[1].world_id);
            prop_assert!(lhs <= rhs);
        }

        // World order is monotonic by (world_id, name, version).
        let by_world = index.search(&IndexQuery {
            order: IndexOrder::World,
            ..IndexQuery::default()
        });
        for pair in by_world.windows(2) {
            let lhs = (&pair[0].world_id, &pair[0].program.name, pair[0].program.version);
            let rhs = (&pair[1].world_id, &pair[1].program.name, pair[1].program.version);
            prop_assert!(lhs <= rhs);
        }

        // RecentActivity order places higher last_activity_ms first.
        let by_recent = index.search(&IndexQuery {
            order: IndexOrder::RecentActivity,
            ..IndexQuery::default()
        });
        for pair in by_recent.windows(2) {
            let act_a = index.world(&pair[0].world_id).and_then(|w| w.last_activity_ms).unwrap_or(0);
            let act_b = index.world(&pair[1].world_id).and_then(|w| w.last_activity_ms).unwrap_or(0);
            prop_assert!(act_a >= act_b);
        }
    }
}
