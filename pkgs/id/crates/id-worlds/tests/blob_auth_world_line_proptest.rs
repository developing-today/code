//! Property-based tests for `world_blob_authorization` and `world_line`.
//!
//! Covers fail-closed partition admission, authoritative identity separation,
//! live capability revocation, and uniform verb/argument parsing invariants.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_line::{WorldLine, parse_line};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

struct CountingOpener {
    partition: Option<&'static str>,
    alias: String,
    service: WorldService,
    lookups: AtomicUsize,
    opens: AtomicUsize,
    creates: AtomicUsize,
}

impl WorldOpener for CountingOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        let matched = name == self.alias;
        let service = self.service.clone();
        Box::pin(async move { Ok(matched.then_some(service)) })
    }

    fn exists(&self, name: &str) -> bool {
        self.lookups.fetch_add(1, Ordering::SeqCst);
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

fn spawn_fixture(
    world_id: &str,
    alias: &str,
    partition: Option<&'static str>,
) -> Result<(WorldHub, Arc<CountingOpener>, WorldHandle), TestCaseError> {
    let core = WorldCore::new(world_id, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("world core init failed: {err}")))?;
    let world = WorldHandle::spawn(core);
    let opener = Arc::new(CountingOpener {
        partition,
        alias: alias.to_owned(),
        service: WorldService::new(world.clone(), Some("admin".to_owned())),
        lookups: AtomicUsize::new(0),
        opens: AtomicUsize::new(0),
        creates: AtomicUsize::new(0),
    });
    let hub = WorldHub::new(
        Arc::clone(&opener) as Arc<dyn WorldOpener>,
        Some("admin".to_owned()),
        alias,
        HubLimits::default(),
    );
    Ok((hub, opener, world))
}

fn jurisdiction_for(idx: u8) -> (WorldCallerJurisdiction, &'static str) {
    match idx % 3 {
        0 => (WorldCallerJurisdiction::Us, "us"),
        1 => (WorldCallerJurisdiction::Eu, "eu"),
        _ => (WorldCallerJurisdiction::Fedramp, "fedramp"),
    }
}

const BARE_VERBS: [&str; 6] = ["/help", "/quit", "/stats", "/caps", "/queue", "/flush"];
const RELATIONS: [&str; 4] = ["about", "anchored-to-part", "derived-from", "talk-for"];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_valid_jurisdiction_admits_authoritative_identity_and_revocation_denies(
        world_id in "w-[a-z0-9]{2,12}",
        alias in "a-[a-z0-9]{2,12}",
        binding_id in "[0-9a-f]{32}",
        jurisdiction_idx in 0u8..3,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build failed: {err}")))?;
        rt.block_on(async {
            let (jurisdiction, partition) = jurisdiction_for(jurisdiction_idx);
            let (hub, opener, world) = spawn_fixture(&world_id, &alias, Some(partition))?;
            let (participant, cap) = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let caller = VerifiedWorldCaller {
                binding_id: binding_id.clone(),
                jurisdiction,
            };

            let auth = resolve_world_blob_authorization(&hub, Some(&caller), &alias, cap.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("expected admission, got {err}")))?;
            prop_assert_eq!(auth.world_id(), world_id.as_str());
            prop_assert_ne!(auth.world_id(), binding_id.as_str());
            prop_assert_eq!(auth.jurisdiction(), jurisdiction);
            prop_assert_eq!(auth.participant_id(), participant.id);
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            world
                .revoke(participant.id)
                .await
                .map_err(|err| TestCaseError::fail(format!("revoke failed: {err}")))?;
            let after_revoke =
                resolve_world_blob_authorization(&hub, Some(&caller), &alias, cap).await;
            prop_assert_eq!(after_revoke, Err(WorldBlobAccessDenied));

            let _ = world.shutdown().await;
            Ok(())
        })?;
    }

    #[test]
    fn prop_mismatched_missing_or_unassigned_partition_denies_before_opener_io(
        name in "[a-z0-9_-]{1,24}",
        binding_id in "[0-9a-f]{32}",
        scenario in 0u8..5,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build failed: {err}")))?;
        rt.block_on(async {
            let (partition, caller) = match scenario {
                0 => (Some("us"), None),
                1 => (
                    Some("us"),
                    Some(VerifiedWorldCaller {
                        binding_id,
                        jurisdiction: WorldCallerJurisdiction::Eu,
                    }),
                ),
                2 => (
                    Some("eu"),
                    Some(VerifiedWorldCaller {
                        binding_id,
                        jurisdiction: WorldCallerJurisdiction::Fedramp,
                    }),
                ),
                3 => (
                    None,
                    Some(VerifiedWorldCaller {
                        binding_id,
                        jurisdiction: WorldCallerJurisdiction::Us,
                    }),
                ),
                _ => (
                    Some("unknown-region"),
                    Some(VerifiedWorldCaller {
                        binding_id,
                        jurisdiction: WorldCallerJurisdiction::Us,
                    }),
                ),
            };
            let (hub, opener, world) = spawn_fixture("world-fixed", "alias-fixed", partition)?;
            let (_, cap) = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;

            let res = resolve_world_blob_authorization(&hub, caller.as_ref(), &name, cap).await;
            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.lookups.load(Ordering::SeqCst), 0);
            prop_assert_eq!(opener.opens.load(Ordering::SeqCst), 0);
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            prop_assert_eq!(hub.open_count(), 0);

            let _ = world.shutdown().await;
            Ok(())
        })?;
    }

    #[test]
    fn prop_unknown_world_and_foreign_capability_share_uniform_refusal(
        unknown_name in "missing-[a-z0-9]{1,16}",
        binding_id in "[0-9a-f]{32}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build failed: {err}")))?;
        rt.block_on(async {
            let (hub, opener, world) = spawn_fixture("world-primary", "alias-primary", Some("us"))?;
            let other_core = WorldCore::new("world-other", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("other core failed: {err}")))?;
            let other = WorldHandle::spawn(other_core);
            let (_, foreign_cap) = other
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("foreign issue failed: {err}")))?;
            let caller = VerifiedWorldCaller {
                binding_id,
                jurisdiction: WorldCallerJurisdiction::Us,
            };

            let unknown_res = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                &unknown_name,
                foreign_cap.clone(),
            )
            .await;
            let foreign_res = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                "alias-primary",
                foreign_cap,
            )
            .await;
            prop_assert_eq!(unknown_res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(foreign_res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            let _ = world.shutdown().await;
            let _ = other.shutdown().await;
            Ok(())
        })?;
    }
}

proptest! {
    #[test]
    fn prop_bare_verbs_ignore_space_args_but_reject_glued_or_tab(
        verb_idx in 0usize..BARE_VERBS.len(),
        suffix in "[a-zA-Z0-9._-]{1,16}",
    ) {
        let verb = BARE_VERBS[verb_idx];
        let expected = match verb {
            "/help" => WorldLine::Help,
            "/quit" => WorldLine::Quit,
            "/stats" => WorldLine::Stats,
            "/caps" => WorldLine::Caps,
            "/queue" => WorldLine::Queue,
            _ => WorldLine::Flush,
        };
        prop_assert_eq!(parse_line(verb), Some(expected.clone()));
        let verb_suffix = format!("{verb} {suffix}");
        prop_assert_eq!(parse_line(&verb_suffix), Some(expected));
        let verb_joined = format!("{verb}{suffix}");
        prop_assert_eq!(
            parse_line(&verb_joined),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
        prop_assert_eq!(
            parse_line(&format!("{verb}	{suffix}")),
            Some(WorldLine::Message("unknown command; type /help".to_owned()))
        );
    }

    #[test]
    fn prop_records_and_documents_trim_optional_prefix(
        prefix in "[a-zA-Z0-9/_.-]{1,20}",
        pad in 1usize..=5,
    ) {
        let spaces = " ".repeat(pad);
        prop_assert_eq!(parse_line("/records"), Some(WorldLine::Records { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/records{spaces}")),
            Some(WorldLine::Records { prefix: None })
        );
        prop_assert_eq!(
            parse_line(&format!("/records{spaces}{prefix}{spaces}")),
            Some(WorldLine::Records { prefix: Some(prefix.clone()) })
        );
        prop_assert_eq!(parse_line("/documents"), Some(WorldLine::Documents { prefix: None }));
        prop_assert_eq!(
            parse_line(&format!("/documents{spaces}")),
            Some(WorldLine::Documents { prefix: None })
        );
        prop_assert_eq!(
            parse_line(&format!("/documents{spaces}{prefix}{spaces}")),
            Some(WorldLine::Documents { prefix: Some(prefix) })
        );
    }

    #[test]
    fn prop_anchor_relation_case_sensitivity_and_confirm_boundaries(
        target in "[a-z][a-z0-9-]{1,12}"
            .prop_filter("avoid reserved subcommands", |s| s != "list" && s != "confirm"),
        rel_idx in 0usize..RELATIONS.len(),
        proposal in any::<u64>(),
    ) {
        let rel = RELATIONS[rel_idx];
        prop_assert_eq!(
            parse_line(&format!("/anchor {target} {rel}")),
            Some(WorldLine::Anchor {
                target: target.clone(),
                relation: Some(rel.to_owned()),
            })
        );
        let upper_rel = rel.to_ascii_uppercase();
        prop_assert_eq!(
            parse_line(&format!("/anchor {target} {upper_rel}")),
            Some(WorldLine::Anchor {
                target: format!("{target} {upper_rel}"),
                relation: None,
            })
        );
        prop_assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
        prop_assert_eq!(
            parse_line(&format!("/anchor confirm {proposal}")),
            Some(WorldLine::AnchorConfirm { proposal })
        );
    }

    #[test]
    fn prop_resolve_into_splitting_and_input_hex_validation(
        thread in "[a-z0-9_-]{1,14}",
        target in "[a-z0-9_/:.-]{1,18}",
        hex in "[0-9a-fA-F]{1,24}",
    ) {
        prop_assert_eq!(
            parse_line(&format!("/resolve {thread} into {target}")),
            Some(WorldLine::Resolve {
                thread: thread.clone(),
                into: Some(target),
            })
        );
        prop_assert_eq!(
            parse_line(&format!("/resolve {thread}")),
            Some(WorldLine::Resolve {
                thread,
                into: None,
            })
        );
        let parsed_hex = parse_line(&format!("/input {hex}"));
        if hex.len() % 2 == 0 {
            prop_assert_eq!(parsed_hex, Some(WorldLine::Input(hex.to_ascii_lowercase())));
        } else {
            prop_assert_eq!(
                parsed_hex,
                Some(WorldLine::Message("usage: /input <hex>".to_owned()))
            );
        }
    }
}
