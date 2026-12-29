//! Property-based invariants for `world_blob_authorization` and `creator_growth`.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError,
    RETENTION_MIN_BUCKET,
};
use id_worlds::creator_placement::DAY_MS;
use id_worlds::world::{MAX_JOURNAL_VERSION, WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

struct TestOpener {
    partition: Option<&'static str>,
    alias: String,
    service: WorldService,
    creates: AtomicUsize,
}

impl WorldOpener for TestOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        let matches = name == self.alias;
        let service = self.service.clone();
        Box::pin(async move { Ok(matches.then_some(service)) })
    }

    fn exists(&self, name: &str) -> bool {
        name == self.alias
    }

    fn list(&self) -> Vec<String> {
        vec![self.alias.clone()]
    }

    fn durable(&self) -> bool {
        false
    }

    fn partition(&self) -> Option<&str> {
        self.partition
    }
}

fn author_hex_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(0u8..=255u8, 32).prop_map(|bytes| {
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    })
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn make_journal(
    world_id: &str,
    day0_keys: usize,
    returning_keys: usize,
    fresh_day1_keys: usize,
    undated_joins: usize,
) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        &mut out,
        "{{\"entry\":\"created\",\"world_id\":\"{world_id}\",\"version\":{MAX_JOURNAL_VERSION}}}"
    );
    let mut next_id = 1u64;
    for k in 0..day0_keys {
        let digest = format!("{:064x}", k + 1);
        let _ = writeln!(
            &mut out,
            "{{\"entry\":\"issued\",\"participant\":{{\"id\":{next_id},\"display_name\":\"secret-user-{k}\"}},\"digest\":\"{digest}\",\"scopes\":1,\"issued_at\":{}}}",
            DAY_MS + 1_000
        );
        next_id += 1;
    }
    for k in 0..returning_keys {
        // Returning is now keyed on the participant id (the growth fold
        // intersects per-day participant-id sets), so a returning join
        // re-issues one of the day-0 participant ids under a fresh digest.
        let digest = format!("{:064x}", 5_000 + k);
        let _ = writeln!(
            &mut out,
            "{{\"entry\":\"issued\",\"participant\":{{\"id\":{},\"display_name\":\"secret-return-{k}\"}},\"digest\":\"{digest}\",\"scopes\":1,\"issued_at\":{}}}",
            k + 1,
            2 * DAY_MS + 1_000
        );
    }
    for k in 0..fresh_day1_keys {
        let digest = format!("{:064x}", 10_000 + k);
        let _ = writeln!(
            &mut out,
            "{{\"entry\":\"issued\",\"participant\":{{\"id\":{next_id},\"display_name\":\"secret-fresh-{k}\"}},\"digest\":\"{digest}\",\"scopes\":1,\"issued_at\":{}}}",
            2 * DAY_MS + 2_000
        );
        next_id += 1;
    }
    for k in 0..undated_joins {
        let digest = format!("{:064x}", 20_000 + k);
        let _ = writeln!(
            &mut out,
            "{{\"entry\":\"issued\",\"participant\":{{\"id\":{next_id},\"display_name\":\"secret-undated-{k}\"}},\"digest\":\"{digest}\",\"scopes\":1}}"
        );
        next_id += 1;
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn creator_growth_threshold_suppression_and_json_roundtrip(
        author in author_hex_strategy(),
        world_id in world_id_strategy(),
        built_at_ms in 0u64..10_000_000_000u64,
        returning_count in 0usize..12usize,
        extra_day0 in 0usize..4usize,
        fresh_day1 in 0usize..4usize,
        undated_joins in 0usize..4usize,
    ) {
        let day0_keys = returning_count + extra_day0;
        let journal = make_journal(
            &world_id,
            day0_keys,
            returning_count,
            fresh_day1,
            undated_joins,
        );
        let builder = GrowthBuilder::new(&author, built_at_ms);
        prop_assert!(builder.is_ok());
        if let Ok(mut builder) = builder {
            prop_assert!(builder.add_world(&world_id, journal.as_bytes()).is_ok());
            let growth = builder.finish();
            prop_assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
            prop_assert_eq!(&growth.author, &author);
            prop_assert_eq!(growth.built_at_ms, built_at_ms);
            prop_assert_eq!(growth.worlds.len(), 1);

            let wg = &growth.worlds[0];
            let expected_total = u64::try_from(day0_keys + returning_count + fresh_day1 + undated_joins)
                .unwrap_or(0);
            let bucket_sum: u64 = wg.buckets.iter().map(|b| b.joins).sum();
            prop_assert_eq!(wg.total_joins, expected_total);
            prop_assert_eq!(bucket_sum + wg.undated_joins, wg.total_joins);
            prop_assert_eq!(wg.undated_joins, u64::try_from(undated_joins).unwrap_or(0));

            if let Some(day1) = wg.buckets.iter().find(|b| b.day_start_ms == 2 * DAY_MS) {
                let ret_u64 = u64::try_from(returning_count).unwrap_or(0);
                if ret_u64 < RETENTION_MIN_BUCKET {
                    prop_assert_eq!(day1.returning, BucketCount::BelowThreshold);
                } else {
                    prop_assert_eq!(day1.returning, BucketCount::Reported(ret_u64));
                }
            }

            let serialized = serde_json::to_string(&growth);
            prop_assert!(serialized.is_ok());
            if let Ok(json) = serialized {
                // No-surveillance invariant: display names never appear in output.
                prop_assert!(!json.contains("secret-user-"));
                prop_assert!(!json.contains("secret-return-"));
                let decoded: Result<AuthorGrowth, _> = serde_json::from_str(&json);
                prop_assert!(decoded.is_ok());
                if let Ok(decoded) = decoded {
                    prop_assert_eq!(decoded, growth);
                }
            }
        }
    }

    #[test]
    fn creator_growth_rejects_invalid_author_duplicate_world_and_wrong_world(
        author in author_hex_strategy(),
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
    ) {
        prop_assume!(world_a != world_b);
        let bad_author = author.to_ascii_uppercase();
        prop_assert!(matches!(
            GrowthBuilder::new(&bad_author, 0),
            Err(GrowthError::Author)
        ));

        let journal_a = make_journal(&world_a, 1, 0, 0, 0);
        if let Ok(mut builder) = GrowthBuilder::new(&author, 100) {
            prop_assert!(matches!(
                builder.add_world(&world_b, journal_a.as_bytes()),
                Err(GrowthError::WrongWorld { .. })
            ), "assertion failed");
            prop_assert!(builder.add_world(&world_a, journal_a.as_bytes()).is_ok());
            prop_assert!(matches!(
                builder.add_world(&world_a, journal_a.as_bytes()),
                Err(GrowthError::DuplicateWorld(_))
            ));
            // The header (and its world check) is read before later
            // lines, so the malformed-line case must use a journal whose
            // header names the world being added.
            let journal_b = make_journal(&world_b, 1, 0, 0, 0);
            let bad_line = format!("{journal_b}{{not valid json\n");
            prop_assert!(matches!(
                builder.add_world(&world_b, bad_line.as_bytes()),
                Err(GrowthError::Malformed { .. })
            ), "assertion failed");
        }
    }

    #[test]
    fn world_blob_authorization_enforces_partition_and_live_revocation(
        world_id in world_id_strategy(),
        alias in world_id_strategy(),
        other_alias in world_id_strategy(),
        binding_id in "[0-9a-f]{16,32}",
        hub_partition_idx in 0u8..3u8,
        caller_is_eu in any::<bool>(),
    ) {
        prop_assume!(alias != other_alias);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(rt) = rt {
            let hub_partition: Option<&'static str> = match hub_partition_idx {
                0 => None,
                1 => Some("us"),
                _ => Some("eu"),
            };
            let jurisdiction = if caller_is_eu {
                WorldCallerJurisdiction::Eu
            } else {
                WorldCallerJurisdiction::Us
            };
            let caller = VerifiedWorldCaller {
                binding_id: binding_id.clone(),
                jurisdiction,
            };
            let should_admit = hub_partition == Some(jurisdiction.as_str());

            let outcome = rt.block_on(async {
                let core = WorldCore::new(&world_id, WorldLimits::default()).ok()?;
                let world = WorldHandle::spawn(core);
                let opener = Arc::new(TestOpener {
                    partition: hub_partition,
                    alias: alias.clone(),
                    service: WorldService::new(world.clone(), Some("admin".to_owned())),
                    creates: AtomicUsize::new(0),
                });
                let hub = WorldHub::new(
                    opener.clone(),
                    Some("admin".to_owned()),
                    &alias,
                    HubLimits::default(),
                );
                let issued = world.issue("member".to_owned(), WorldScopes::JOIN).await.ok()?;

                let missing_caller =
                    resolve_world_blob_authorization(&hub, None, &alias, issued.1.clone()).await;
                let unknown_alias =
                    resolve_world_blob_authorization(&hub, Some(&caller), &other_alias, issued.1.clone()).await;
                let primary =
                    resolve_world_blob_authorization(&hub, Some(&caller), &alias, issued.1.clone()).await;

                let _ = world.revoke(issued.0.id).await;
                let after_revoke =
                    resolve_world_blob_authorization(&hub, Some(&caller), &alias, issued.1).await;
                let creates = opener.creates.load(Ordering::SeqCst);
                let _ = world.shutdown().await;
                Some((
                    missing_caller,
                    unknown_alias,
                    primary,
                    after_revoke,
                    creates,
                    issued.0.id,
                ))
            });

            prop_assert!(outcome.is_some());
            if let Some((missing_caller, unknown_alias, primary, after_revoke, creates, pid)) = outcome {
                prop_assert_eq!(creates, 0);
                prop_assert_eq!(missing_caller, Err(WorldBlobAccessDenied));
                prop_assert_eq!(unknown_alias, Err(WorldBlobAccessDenied));
                prop_assert_eq!(after_revoke, Err(WorldBlobAccessDenied));
                if should_admit {
                    prop_assert!(primary.is_ok());
                    if let Ok(auth) = primary {
                        prop_assert_eq!(auth.world_id(), world_id.as_str());
                        prop_assert_eq!(auth.jurisdiction(), jurisdiction);
                        prop_assert_eq!(auth.participant_id(), pid);
                    }
                } else {
                    prop_assert_eq!(primary, Err(WorldBlobAccessDenied));
                }
            }
        }
    }
}
