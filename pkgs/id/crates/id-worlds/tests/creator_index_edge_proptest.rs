//! Deep edge-case property-based tests for [`id_worlds::creator_index`].
//!
//! Exercises transactional rollback on all `IndexError` journal failure modes
//! (`MissingHeader`, `WrongWorld`, `UnsupportedJournalVersion`, `Malformed` with
//! blank-line numbering, `OversizedLine`), `Some(0)` vs `None` activity ordering
//! in `IndexOrder::RecentActivity`, multi-install active-vs-installed tracking,
//! strict `AuthorIndex::from_json` `deny_unknown_fields`, and `fresh_or_rebuild`
//! error propagation.

use std::collections::BTreeMap;
use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_index::{
    AuthorIndex, AuthorIndexBuilder, IndexError, IndexOrder, IndexQuery, MAX_JOURNAL_LINE_BYTES,
    fresh_or_rebuild,
};
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_publish_state::{ProgramPublishFact, record_fact};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn header_line(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": version
        })
    )
}

fn install_line(sequence: u64, module_hash: &str) -> String {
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

fn issued_line(id: u64, at: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "issued",
            "participant": {"id": id, "display_name": format!("p{id}")},
            "digest": "00".repeat(32),
            "scopes": 1,
            "issued_at": at
        })
    )
}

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn journal_errors_leave_builder_unchanged_and_report_exact_line_and_version(
        key_seed in any::<[u8; 32]>(),
        bad_ver_delta in 1_u32..=20_u32,
        blank_lines in 0_usize..=4_usize,
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let author = encode_hex(&signer.verifying_key().to_bytes());
        let records = Records::default();

        let mut builder = AuthorIndexBuilder::new(&author, 100)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        let good = header_line("keep-world", MAX_JOURNAL_VERSION);
        builder
            .add_world("keep-world", Cursor::new(good.as_bytes()), &records)
            .map_err(|e| TestCaseError::fail(format!("add keep-world: {e}")))?;

        // Empty and torn-only journals fail with MissingHeader.
        // matches! hoisted out of prop_assert!: struct-variant patterns contain
        // braces that prop_assert!'s format-string capture misparses.
        let empty_missing = matches!(
            builder.add_world("w-empty", Cursor::new(b""), &records),
            Err(IndexError::MissingHeader { .. })
        );
        prop_assert!(empty_missing);
        let torn_missing = matches!(
            builder.add_world("w-torn", Cursor::new(b"{\"entry\":\"created\""), &records),
            Err(IndexError::MissingHeader { .. })
        );
        prop_assert!(torn_missing);

        // WrongWorld fails closed.
        let wrong = header_line("other-world", 1);
        let wrong_world = matches!(
            builder.add_world("w-wrong", Cursor::new(wrong.as_bytes()), &records),
            Err(IndexError::WrongWorld { ref found, .. }) if found == "other-world"
        );
        prop_assert!(wrong_world);

        // Unsupported versions (0 and > MAX_JOURNAL_VERSION) fail closed.
        let ver0 = header_line("w-v0", 0);
        let version_zero = matches!(
            builder.add_world("w-v0", Cursor::new(ver0.as_bytes()), &records),
            Err(IndexError::UnsupportedJournalVersion { version: 0, .. })
        );
        prop_assert!(version_zero);
        let high_ver = MAX_JOURNAL_VERSION.saturating_add(bad_ver_delta);
        let ver_hi = header_line("w-vhi", high_ver);
        let version_high = matches!(
            builder.add_world("w-vhi", Cursor::new(ver_hi.as_bytes()), &records),
            Err(IndexError::UnsupportedJournalVersion { version, .. }) if version == high_ver
        );
        prop_assert!(version_high);

        // Malformed line reports exact 1-based line number including blank lines.
        let mut malformed = header_line("w-bad", 1);
        for _ in 0..blank_lines {
            malformed.push('\n');
        }
        malformed.push_str("{not-json}\n");
        let expected_line = u64::try_from(blank_lines.saturating_add(2))
            .map_err(|e| TestCaseError::fail(format!("line conv: {e}")))?;
        let malformed_line = matches!(
            builder.add_world("w-bad", Cursor::new(malformed.as_bytes()), &records),
            Err(IndexError::Malformed { line, .. }) if line == expected_line
        );
        prop_assert!(malformed_line);

        // Builder still holds only `keep-world`.
        let index = builder.finish();
        prop_assert_eq!(index.worlds.len(), 1);
        prop_assert!(index.world("keep-world").is_some());
        prop_assert!(index.world("w-bad").is_none());
    }

    #[test]
    fn recent_activity_ranks_some_zero_ahead_of_none_and_tracks_active_vs_installed(
        key_seed in any::<[u8; 32]>(),
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let author = encode_hex(&signer.verifying_key().to_bytes());

        let p1 = make_bundle(&signer, "prog-a", 1, b"payload-1", Some("First"), &["tag-one"])?;
        let p2 = make_bundle(&signer, "prog-b", 1, b"payload-2", Some("Second"), &["tag-two"])?;
        let p3 = make_bundle(&signer, "prog-c", 1, b"payload-3", None, &[])?;

        let mut rec_active = Records::default();
        record_fact(&mut rec_active, &ProgramPublishFact::draft(p1.identity()))
            .map_err(|e| TestCaseError::fail(format!("rec p1: {e}")))?;
        record_fact(&mut rec_active, &ProgramPublishFact::draft(p2.identity()))
            .map_err(|e| TestCaseError::fail(format!("rec p2: {e}")))?;

        // Install p1 then p2: both are `installed`, only p2 is `active`, installs == 2.
        let mut j_zero = header_line("w-zero", MAX_JOURNAL_VERSION);
        j_zero.push_str(&issued_line(1, 0));
        j_zero.push_str(&install_line(1, &p1.identity().content_hash));
        j_zero.push_str(&install_line(2, &p2.identity().content_hash));

        // w-none has no issued/revoked activity timestamps (last_activity_ms == None).
        let mut rec_none = Records::default();
        record_fact(&mut rec_none, &ProgramPublishFact::draft(p3.identity()))
            .map_err(|e| TestCaseError::fail(format!("rec p3: {e}")))?;
        let j_none = header_line("w-none", MAX_JOURNAL_VERSION);

        let mut builder = AuthorIndexBuilder::new(&author, 500)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        builder
            .add_world("w-none", Cursor::new(j_none.as_bytes()), &rec_none)
            .map_err(|e| TestCaseError::fail(format!("add w-none: {e}")))?;
        builder
            .add_world("w-zero", Cursor::new(j_zero.as_bytes()), &rec_active)
            .map_err(|e| TestCaseError::fail(format!("add w-zero: {e}")))?;
        let index = builder.finish();

        let w_zero = index
            .world("w-zero")
            .ok_or_else(|| TestCaseError::fail("missing w-zero"))?;
        prop_assert_eq!(w_zero.last_activity_ms, Some(0));
        prop_assert_eq!(w_zero.installs, 2);
        // identity() returns an owned ProgramIdentity (program_bundle.rs:760);
        // bind its hash first so the &str compare is not a dropped temporary.
        let p2_hash = p2.identity().content_hash;
        prop_assert_eq!(w_zero.active_module.as_deref(), Some(p2_hash.as_str()));

        let hits = index.search(&IndexQuery {
            order: IndexOrder::RecentActivity,
            ..IndexQuery::default()
        });
        prop_assert_eq!(hits.len(), 3);
        // Some(0) maps to key 1, strictly ahead of None (key 0).
        prop_assert_eq!(hits[0].world_id.as_str(), "w-zero");
        prop_assert_eq!(hits[1].world_id.as_str(), "w-zero");
        prop_assert_eq!(hits[2].world_id.as_str(), "w-none");

        let e1 = hits
            .iter()
            .find(|p| p.program.name == "prog-a")
            .ok_or_else(|| TestCaseError::fail("missing prog-a"))?;
        let e2 = hits
            .iter()
            .find(|p| p.program.name == "prog-b")
            .ok_or_else(|| TestCaseError::fail("missing prog-b"))?;
        prop_assert!(e1.installed);
        prop_assert!(!e1.active);
        prop_assert!(e2.installed);
        prop_assert!(e2.active);
    }

    #[test]
    fn from_json_rejects_unknown_fields_and_fresh_or_rebuild_propagates_errors(
        key_seed in any::<[u8; 32]>(),
    ) {
        let signer = SigningKey::from_bytes(&key_seed);
        let author = encode_hex(&signer.verifying_key().to_bytes());
        let records = Records::default();
        let j = header_line("w-strict", MAX_JOURNAL_VERSION);

        let mut builder = AuthorIndexBuilder::new(&author, 10)
            .map_err(|e| TestCaseError::fail(format!("builder new: {e}")))?;
        builder
            .add_world("w-strict", Cursor::new(j.as_bytes()), &records)
            .map_err(|e| TestCaseError::fail(format!("add world: {e}")))?;
        let index = builder.finish();
        let encoded = index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json: {e}")))?;

        let mut top_extra: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse json: {e}")))?;
        top_extra["unexpected"] = serde_json::json!(true);
        prop_assert_eq!(AuthorIndex::from_json(&top_extra.to_string()), None);

        let mut world_extra: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("parse json: {e}")))?;
        world_extra["worlds"][0]["unexpected"] = serde_json::json!(1);
        prop_assert_eq!(AuthorIndex::from_json(&world_extra.to_string()), None);

        // Rebuild error propagates for Missing / Unreadable / Stale.
        let current = BTreeMap::new();
        let err_missing = fresh_or_rebuild::<&str>(None, &author, &current, || Err("boom"));
        prop_assert_eq!(err_missing, Err("boom"));
        let err_unreadable =
            fresh_or_rebuild::<&str>(Some("not-json"), &author, &current, || Err("boom2"));
        prop_assert_eq!(err_unreadable, Err("boom2"));
        let err_stale =
            fresh_or_rebuild::<&str>(Some(&encoded), &author, &current, || Err("boom3"));
        prop_assert_eq!(err_stale, Err("boom3"));
    }
}

#[test]
fn oversized_terminated_and_unterminated_journal_lines_fail_closed() {
    let signer = SigningKey::from_bytes(&[0x44_u8; 32]);
    let author = encode_hex(&signer.verifying_key().to_bytes());
    let records = Records::default();
    let mut builder = match AuthorIndexBuilder::new(&author, 1) {
        Ok(b) => b,
        Err(err) => {
            assert!(err.to_string().is_empty(), "valid author failed: {err}");
            return;
        }
    };

    let mut terminated = header_line("big-term", 1).into_bytes();
    terminated.resize(
        terminated.len().saturating_add(MAX_JOURNAL_LINE_BYTES),
        b'a',
    );
    terminated.push(b'\n');
    assert!(matches!(
        builder.add_world("big-term", Cursor::new(terminated.as_slice()), &records),
        Err(IndexError::OversizedLine { line: 2, .. })
    ));

    let mut unterminated = header_line("big-unterm", 1).into_bytes();
    unterminated.resize(
        unterminated
            .len()
            .saturating_add(MAX_JOURNAL_LINE_BYTES)
            .saturating_add(1),
        b'b',
    );
    assert!(matches!(
        builder.add_world("big-unterm", Cursor::new(unterminated.as_slice()), &records),
        Err(IndexError::OversizedLine { line: 2, .. })
    ));

    let index = builder.finish();
    assert!(index.worlds.is_empty());
}
