//! Property-based tests for `host_opener` admission delegation,
//! `host::live` egress/ceiling/run-limit contracts, and `host::migrate`
//! record serialization and target-ID validation.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use id_worlds::host::{
    HostCeilings, HostLifecycle, MigrationCandidateRecord, MigrationOut, WorldEgress,
    WorldRunLimits,
};
use id_worlds::host_opener::HostedOpener;
use id_worlds::world::{RuntimeLimits, WorldLimits};
use id_worlds::world_hub::{OpenFuture, WorldOpener};
use proptest::prelude::*;

struct EmptyOpener {
    partition: Option<String>,
    durable: bool,
}

impl WorldOpener for EmptyOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    fn exists(&self, _name: &str) -> bool {
        false
    }

    fn list(&self) -> Vec<String> {
        Vec::new()
    }

    fn partition(&self) -> Option<&str> {
        self.partition.as_deref()
    }

    fn durable(&self) -> bool {
        self.durable
    }

    fn stored_bytes(&self, _name: &str) -> Option<u64> {
        None
    }
}

fn to_hex_32(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 0x0f)]));
    }
    out
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_world_egress_and_host_ceilings_mirror_limits(
        participants in 1_usize..4096_usize,
        chat_bytes in 64_usize..65_536_usize,
        input_bytes in 64_usize..65_536_usize,
        presentation_bytes in 64_usize..65_536_usize,
        snapshot_bytes in 64_usize..65_536_usize,
        retained_events in 1_usize..4096_usize,
        checkpoint_every in 0_u64..10_000_u64,
        total_memory_bytes in 1024_u64..1_073_741_824_u64,
        hosts in prop::collection::btree_set("[a-z0-9.-]{3,20}", 0..6),
    ) {
        let mut wl = WorldLimits::default();
        wl.participants = participants;
        wl.chat_bytes = chat_bytes;
        wl.input_bytes = input_bytes;
        wl.presentation_bytes = presentation_bytes;
        wl.snapshot_bytes = snapshot_bytes;
        wl.retained_events = retained_events;
        wl.checkpoint_every = checkpoint_every;
        wl.http_fetch_hosts = hosts.clone();

        let mut rl = RuntimeLimits::default();
        rl.total_memory_bytes = total_memory_bytes;

        let egress = WorldEgress::of(&wl);
        let actual_hosts: BTreeSet<String> = egress.http_fetch_hosts.iter().cloned().collect();
        prop_assert_eq!(actual_hosts, hosts);
        prop_assert!(egress.fetches_per_window > 0);
        prop_assert!(egress.window_ms > 0);
        prop_assert!(egress.request_url_bytes > 0);
        prop_assert!(egress.response_bytes > 0);

        let ceilings = HostCeilings::of(&wl, &rl);
        prop_assert_eq!(ceilings.participants, u64::try_from(participants).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.chat_bytes, u64::try_from(chat_bytes).unwrap_or(u64::MAX));
        prop_assert_eq!(ceilings.input_bytes, u64::try_from(input_bytes).unwrap_or(u64::MAX));
        prop_assert_eq!(
            ceilings.presentation_bytes,
            u64::try_from(presentation_bytes).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(
            ceilings.snapshot_bytes,
            u64::try_from(snapshot_bytes).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(
            ceilings.retained_events,
            u64::try_from(retained_events).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(ceilings.checkpoint_every, checkpoint_every);
        prop_assert_eq!(ceilings.total_memory_bytes, total_memory_bytes);

        prop_assert_eq!(
            HostCeilings::host(),
            HostCeilings::of(&WorldLimits::default(), &RuntimeLimits::default())
        );

        let run_limits = WorldRunLimits::resolve(None, rl)
            .map_err(|e| TestCaseError::fail(format!("resolve(None) failed: {e:#}")))?;
        prop_assert_eq!(run_limits.total_memory_bytes, total_memory_bytes);
        prop_assert_eq!(run_limits.native_cpu_seconds, rl.native.cpu_seconds);
        prop_assert_eq!(run_limits.native_memory_bytes, rl.native.memory_bytes);
    }

    #[test]
    fn prop_migration_records_serde_and_deny_unknown_fields(
        at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        digest_bytes in any::<[u8; 32]>(),
        source_bytes in any::<[u8; 32]>(),
        export_bytes in any::<[u8; 32]>(),
        target_bytes in any::<[u8; 32]>(),
        src_world in arb_slug(),
        dst_world in arb_slug(),
        reissue in any::<bool>(),
    ) {
        let out = MigrationOut {
            at_secs,
            journal_entries,
            journal_digest: to_hex_32(&digest_bytes),
            source: to_hex_32(&source_bytes),
            file: PathBuf::from(format!("/tmp/{src_world}.exp")),
        };
        let out_json = serde_json::to_string(&out)
            .map_err(|e| TestCaseError::fail(format!("MigrationOut serialize failed: {e}")))?;
        let out_back: MigrationOut = serde_json::from_str(&out_json)
            .map_err(|e| TestCaseError::fail(format!("MigrationOut deserialize failed: {e}")))?;
        prop_assert_eq!(out_back, out);

        let rec = MigrationCandidateRecord {
            format: "id.migration-candidate.v1".to_owned(),
            source_world_id: src_world,
            target_world_id: dst_world,
            source_public_key: to_hex_32(&source_bytes),
            source_export_digest: to_hex_32(&export_bytes),
            source_journal_digest: to_hex_32(&digest_bytes),
            source_entries: journal_entries,
            target_journal_digest: to_hex_32(&target_bytes),
            membership_reissue_required: reissue,
        };
        let mut val = serde_json::to_value(&rec)
            .map_err(|e| TestCaseError::fail(format!("record to_value failed: {e}")))?;
        let rec_back: MigrationCandidateRecord = serde_json::from_value(val.clone())
            .map_err(|e| TestCaseError::fail(format!("record from_value failed: {e}")))?;
        prop_assert_eq!(rec_back, rec);

        // #[serde(deny_unknown_fields)] must reject injected fields.
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        let bad: Result<MigrationCandidateRecord, _> = serde_json::from_value(val);
        prop_assert!(bad.is_err());
    }

    #[test]
    fn prop_prepare_migration_candidate_rejects_unsafe_target_ids(
        prefix in arb_slug(),
        suffix in arb_slug(),
        pinned_source in any::<[u8; 32]>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(format!("tokio runtime failed: {e}")))?;

        let bad_ids = [
            String::new(),
            ".".to_owned(),
            "..".to_owned(),
            format!("{prefix}/{suffix}"),
            format!("{prefix}\\{suffix}"),
            format!("{prefix}\0{suffix}"),
            format!(" {prefix}"),
            format!("{prefix} "),
        ];

        let res: Result<(), TestCaseError> = rt.block_on(async move {
            let dir = tempfile::tempdir()
                .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
            let host = HostLifecycle::open(dir.path())
                .map_err(|e| TestCaseError::fail(format!("HostLifecycle::open failed: {e:#}")))?;
            let dummy_export = dir.path().join("nonexistent.exp");
            for bad_id in bad_ids {
                let outcome = host
                    .prepare_migration_candidate(&dummy_export, pinned_source, &bad_id)
                    .await;
                prop_assert!(outcome.is_err(), "expected invalid target_world_id {bad_id:?} to fail");
            }
            Ok(())
        });
        res?;
    }

    #[test]
    fn prop_hosted_opener_empty_storage_delegation_and_unknown_world(
        world in arb_slug(),
        partition in proptest::option::of(arb_slug()),
        durable in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TestCaseError::fail(format!("tokio runtime failed: {e}")))?;

        let res: Result<(), TestCaseError> = rt.block_on(async move {
            let dir = tempfile::tempdir()
                .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
            let host = Arc::new(
                HostLifecycle::open(dir.path())
                    .map_err(|e| TestCaseError::fail(format!("HostLifecycle::open failed: {e:#}")))?,
            );
            let opener = HostedOpener::new(
                EmptyOpener {
                    partition: partition.clone(),
                    durable,
                },
                Arc::clone(&host),
            );

            prop_assert_eq!(opener.partition(), partition.as_deref());
            prop_assert_eq!(opener.durable(), durable);
            prop_assert!(!opener.exists(&world));
            prop_assert!(!opener.pinned(&world));
            prop_assert_eq!(opener.stored_bytes(&world), None);
            prop_assert!(opener.list().is_empty());

            let opened = opener
                .open(&world, false)
                .await
                .map_err(|e| TestCaseError::fail(format!("open(false) failed: {e:#}")))?;
            prop_assert!(opened.is_none());
            Ok(())
        });
        res?;
    }
}
