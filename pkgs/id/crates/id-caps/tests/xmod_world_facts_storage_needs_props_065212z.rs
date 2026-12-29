//! Cross-module property-based test suite for `id_caps::world_facts` and
//! `id_caps::storage_needs` (Run 166 / `065212z`).
//!
//! Covers:
//! - `WorldFacts` canonical encoding and `SignedWorldFacts` wire round-trips,
//!   digest hex consistency, and truncation/trailing-byte rejection
//! - Signature tamper detection, forward-only epoch enforcement, expiry vs
//!   issue checks, and format/hash algorithm refusals
//! - Exercised capability subset-of-offered enforcement, duplicate/unknown
//!   capability rejection, and platform digest binding
//! - `PersistencePolicy` wire-name round-trips
//! - `LOCATION_FIELDS` fail-first refusal in `storage_needs_from_app_toml`
//! - `durable_journal` parsing, retention bounds (`forever`, `days(N)`,
//!   `compact_after(N)`), and invalid value/field rejections
//! - `blob_quota` (`max_object_bytes <= max_total_bytes`) and `kv_scoped`
//!   parsing invariants
//! - `ephemeral_session_scratch` (`survives_restart` refusal) and need name
//!   hygiene (`MAX_NEED_NAME_BYTES`, `[a-z][a-z0-9_]*`)
//! - Cross-module composition pairing `WorldFacts::persistence_policy` with
//!   `StorageNeeds` durability requirements

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{PlatformDeclaration, roc_world_platform_declaration};
use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, LOCATION_FIELDS, MAX_NEED_NAME_BYTES,
    NeedKind, NeedSpec, Retention, SharedScope, StorageNeeds, StorageNeedsError,
    storage_needs_from_app_toml,
};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use proptest::prelude::*;

fn make_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_platform(seed: [u8; 32]) -> PlatformDeclaration {
    let key = make_key(seed);
    roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        1_700_000_000,
    )
}

fn arb_nonempty_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}".prop_map(String::from)
}

fn arb_need_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,20}".prop_map(String::from)
}

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn persistence_satisfies_needs(policy: PersistencePolicy, needs: &StorageNeeds) -> bool {
    for need in needs.needs.values().filter(|n| n.required) {
        match &need.spec {
            NeedSpec::EphemeralSessionScratch { .. } => {}
            NeedSpec::DurableJournal {
                durability: Some(Durability::ReplicatedQuorum),
                ..
            } => {
                if policy != PersistencePolicy::ReplicatedDurable {
                    return false;
                }
            }
            NeedSpec::DurableJournal { .. }
            | NeedSpec::BlobQuota { .. }
            | NeedSpec::KvScoped { .. } => {
                if policy == PersistencePolicy::Ephemeral {
                    return false;
                }
            }
        }
    }
    true
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// 1. `WorldFacts` canonical bytes and `SignedWorldFacts` wire bytes
    ///    round-trip losslessly, verify cleanly, and reject truncation or
    ///    trailing bytes.
    #[test]
    fn prop_world_facts_canonical_and_signed_wire_roundtrip(
        op_seed in prop::array::uniform32(any::<u8>()),
        plat_seed in prop::array::uniform32(any::<u8>()),
        world in arb_nonempty_label(),
        ruleset in arb_nonempty_label(),
        epoch in 1u64..=10_000,
        policy in arb_policy(),
        issued_at in 1u64..=2_000_000_000,
        ttl in prop::option::of(1u64..=86_400),
    ) {
        let op_key = make_key(op_seed);
        let platform = make_platform(plat_seed);
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec![
                "chat.say".to_owned(),
                "records.read".to_owned(),
                "world.info".to_owned(),
            ],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: ttl.map(|d| issued_at.saturating_add(d)),
        };

        let canon = facts.canonical_bytes();
        prop_assert_eq!(WorldFacts::from_canonical_bytes(&canon), Ok(facts.clone()));
        prop_assert_eq!(facts.digest().len(), 64);

        let signed = SignedWorldFacts::sign(facts, &op_key);
        let wire = signed.to_bytes();
        prop_assert_eq!(SignedWorldFacts::from_bytes(&wire), Ok(signed.clone()));
        prop_assert_eq!(signed.verify_and_validate(&platform, Some(epoch - 1)), Ok(()));

        // Truncating canonical bytes or appending a trailing byte fails closed.
        let mut extra = canon.clone();
        extra.push(0);
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&extra),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        prop_assert_eq!(
            WorldFacts::from_canonical_bytes(&canon[..canon.len() - 1]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        prop_assert_eq!(
            SignedWorldFacts::from_bytes(&wire[..63]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
    }

    /// 2. Tampering with signature/payload, non-forward epochs, invalid expiry,
    ///    and unsupported format/hash values fail closed.
    #[test]
    fn prop_world_facts_signature_tamper_and_epoch_expiry_refusals(
        op_seed in prop::array::uniform32(any::<u8>()),
        plat_seed in prop::array::uniform32(any::<u8>()),
        epoch in 1u64..=1_000,
        prev_delta in 0u64..=50,
        sig_byte_idx in 0usize..64,
        bad_version in 2u32..=99,
    ) {
        let op_key = make_key(op_seed);
        let platform = make_platform(plat_seed);
        let base = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "arena".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "standard".to_owned(),
            exercised_capabilities: vec!["world.info".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: platform.digest(),
            issued_at: 1_700_000_100,
            expires_at: None,
        };

        // Flipping any signature byte fails with BadSignature.
        let mut tampered_sig = SignedWorldFacts::sign(base.clone(), &op_key);
        tampered_sig.signature[sig_byte_idx] ^= 0x01;
        prop_assert_eq!(tampered_sig.verify_signature(), Err(WorldFactsRefusal::BadSignature));

        // Non-forward epoch (previous >= offered) fails with EpochNotForward.
        let prev = epoch.saturating_add(prev_delta);
        prop_assert_eq!(
            validate_world_facts(&base, &platform, Some(prev)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: prev,
                offered: epoch,
            })
        );

        // expires_at <= issued_at fails with ExpiryNotAfterIssue.
        let mut bad_expiry = base.clone();
        bad_expiry.expires_at = Some(bad_expiry.issued_at);
        prop_assert_eq!(
            validate_world_facts(&bad_expiry, &platform, None),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );

        // Unsupported format version fails with UnsupportedFormat.
        let mut bad_fmt = base.clone();
        bad_fmt.format_version = bad_version;
        prop_assert_eq!(
            validate_world_facts(&bad_fmt, &platform, None),
            Err(WorldFactsRefusal::UnsupportedFormat(bad_version))
        );

        // Unsupported hash algorithm fails with UnsupportedHashAlgorithm.
        let mut bad_hash = base;
        bad_hash.hash_algorithm = "blake3".to_owned();
        prop_assert_eq!(
            validate_world_facts(&bad_hash, &platform, None),
            Err(WorldFactsRefusal::UnsupportedHashAlgorithm("blake3".to_owned()))
        );
    }

    /// 3. Exercised capabilities must be unique, catalogued, and a subset of
    ///    the cited platform declaration's offered capabilities.
    #[test]
    fn prop_world_facts_exercised_subset_of_offered_and_digest_binding(
        op_seed in prop::array::uniform32(any::<u8>()),
        plat_seed in prop::array::uniform32(any::<u8>()),
        unknown_suffix in "[a-z]{3,10}",
    ) {
        let op_key = make_key(op_seed);
        let mut platform = make_platform(plat_seed);
        // Restrict platform to two capabilities so we can test CapabilityNotOffered.
        platform.offered_capabilities = vec!["world.info".to_owned(), "chat.say".to_owned()];

        let base = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "arena".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch: 1,
            ruleset: "standard".to_owned(),
            exercised_capabilities: vec!["world.info".to_owned(), "chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: platform.digest(),
            issued_at: 1_700_000_100,
            expires_at: None,
        };
        prop_assert_eq!(validate_world_facts(&base, &platform, None), Ok(()));

        // Duplicate entry rejected.
        let mut dup = base.clone();
        dup.exercised_capabilities = vec!["world.info".to_owned(), "world.info".to_owned()];
        prop_assert_eq!(
            validate_world_facts(&dup, &platform, None),
            Err(WorldFactsRefusal::DuplicateEntry("world.info".to_owned()))
        );

        // Unknown capability rejected.
        let unknown_cap = format!("unknown.{unknown_suffix}");
        let mut unk = base.clone();
        unk.exercised_capabilities = vec![unknown_cap.clone()];
        prop_assert_eq!(
            validate_world_facts(&unk, &platform, None),
            Err(WorldFactsRefusal::UnknownCapability(unknown_cap))
        );

        // Catalog capability not offered by platform is rejected.
        let mut not_offered = base.clone();
        not_offered.exercised_capabilities = vec!["records.read".to_owned()];
        prop_assert_eq!(
            validate_world_facts(&not_offered, &platform, None),
            Err(WorldFactsRefusal::CapabilityNotOffered("records.read".to_owned()))
        );

        // Uppercase digest -> MalformedPlatformDigest; different hex -> PlatformDigestMismatch.
        let mut bad_hex = base.clone();
        bad_hex.platform_digest = "A".repeat(64);
        prop_assert_eq!(
            validate_world_facts(&bad_hex, &platform, None),
            Err(WorldFactsRefusal::MalformedPlatformDigest)
        );
        let mut wrong_hex = base;
        wrong_hex.platform_digest = if platform.digest().starts_with('0') {
            "f".repeat(64)
        } else {
            "0".repeat(64)
        };
        prop_assert_eq!(
            validate_world_facts(&wrong_hex, &platform, None),
            Err(WorldFactsRefusal::PlatformDigestMismatch)
        );
    }

    /// 4. `PersistencePolicy` wire names round-trip and reject unknown values.
    #[test]
    fn prop_persistence_policy_wire_name_roundtrip(
        policy in arb_policy(),
        bad_name in "[a-z]{1,12}_invalid",
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        prop_assert_eq!(PersistencePolicy::from_name(&bad_name), None);
    }

    /// 5. Every field in `LOCATION_FIELDS` is rejected first with `LocationField`.
    #[test]
    fn prop_storage_needs_location_fields_always_refused_first(
        need_name in arb_need_name(),
        loc_idx in 0usize..LOCATION_FIELDS.len(),
    ) {
        let field = LOCATION_FIELDS[loc_idx];
        let toml_src = format!(
            "[storage.needs.{need_name}]\n{field} = \"/var/data/forbidden\"\n"
        );
        let err = storage_needs_from_app_toml(&toml_src);
        prop_assert_eq!(
            err,
            Err(StorageNeedsError::LocationField {
                need: need_name,
                field: field.to_owned(),
            })
        );
    }

    /// 6. `durable_journal` parsing, retention syntax, and invalid value rejection.
    #[test]
    fn prop_storage_needs_durable_journal_and_retention_parsing(
        need_name in arb_need_name(),
        scope_idx in 0u8..4,
        ord_idx in 0u8..2,
        max_entry in 1u64..=10_000_000,
        ret_mode in 0u8..3,
        ret_n in 1u64..=100_000,
        dur_idx in 0u8..3,
        required in any::<bool>(),
    ) {
        let (scope_str, expected_scope) = match scope_idx {
            0 => ("world_run", JournalScope::WorldRun),
            1 => ("user", JournalScope::User),
            2 => ("session", JournalScope::Session),
            _ => ("composite", JournalScope::Composite),
        };
        let (ord_str, expected_ord) = match ord_idx {
            0 => ("strict_chain", JournalOrdering::StrictChain),
            _ => ("causal_dag", JournalOrdering::CausalDag),
        };
        let (ret_str, expected_ret) = match ret_mode {
            0 => ("forever".to_owned(), Retention::Forever),
            1 => (format!("days({ret_n})"), Retention::Days(ret_n)),
            _ => (format!("compact_after({ret_n})"), Retention::CompactAfter(ret_n)),
        };
        let (dur_line, expected_dur) = match dur_idx {
            0 => (String::new(), None),
            1 => ("durability = \"sync_local\"\n".to_owned(), Some(Durability::SyncLocal)),
            _ => (
                "durability = \"replicated_quorum\"\n".to_owned(),
                Some(Durability::ReplicatedQuorum),
            ),
        };

        let doc = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"durable_journal\"\n\
             scope = \"{scope_str}\"\n\
             ordering = \"{ord_str}\"\n\
             max_entry_bytes = {max_entry}\n\
             retention = \"{ret_str}\"\n\
             {dur_line}\
             required = {required}\n"
        );
        let Ok(parsed) = storage_needs_from_app_toml(&doc) else {
            return Err(TestCaseError::fail("valid durable_journal must parse"));
        };
        let Some(need) = parsed.needs.get(&need_name) else {
            return Err(TestCaseError::fail("parsed map must contain need_name"));
        };
        prop_assert_eq!(need.required, required);
        prop_assert_eq!(need.spec.kind(), NeedKind::DurableJournal);
        prop_assert!(!parsed.is_ephemeral_only());
        prop_assert_eq!(
            &need.spec,
            &NeedSpec::DurableJournal {
                scope: expected_scope,
                ordering: expected_ord,
                max_entry_bytes: max_entry,
                retention: expected_ret,
                durability: expected_dur,
            }
        );

        // Zero retention (`days(0)`) is rejected with InvalidValue.
        let bad_ret = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"durable_journal\"\n\
             scope = \"{scope_str}\"\n\
             ordering = \"{ord_str}\"\n\
             max_entry_bytes = {max_entry}\n\
             retention = \"days(0)\"\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&bad_ret),
            Err(StorageNeedsError::InvalidValue { field: "retention", .. })
        ));
    }

    /// 7. `blob_quota` enforces `max_object_bytes <= max_total_bytes` and
    ///    `kv_scoped` parses scope, size, and atomic_batch cleanly.
    #[test]
    fn prop_storage_needs_blob_quota_and_kv_scoped_invariants(
        blob_name in arb_need_name(),
        kv_name in arb_need_name(),
        max_total in 1u64..=10_000_000,
        max_obj in 1u64..=10_000_000,
        kv_bytes in 1u64..=1_000_000,
        range_read in any::<bool>(),
        atomic_batch in any::<bool>(),
    ) {
        let blob_doc = format!(
            "[storage.needs.{blob_name}]\n\
             kind = \"blob_quota\"\n\
             scope = \"world\"\n\
             max_total_bytes = {max_total}\n\
             max_object_bytes = {max_obj}\n\
             access = \"shared_authorized\"\n\
             range_read = {range_read}\n"
        );
        let blob_res = storage_needs_from_app_toml(&blob_doc);
        if max_obj > max_total {
            prop_assert_eq!(
                blob_res,
                Err(StorageNeedsError::ObjectExceedsTotal { need: blob_name })
            );
        } else {
            let Ok(parsed) = blob_res else {
                return Err(TestCaseError::fail("valid blob_quota must parse"));
            };
            let Some(need) = parsed.needs.get(&blob_name) else {
                return Err(TestCaseError::fail("blob need must exist"));
            };
            prop_assert_eq!(
                &need.spec,
                &NeedSpec::BlobQuota {
                    scope: SharedScope::World,
                    max_total_bytes: max_total,
                    max_object_bytes: max_obj,
                    access: BlobAccess::SharedAuthorized,
                    range_read,
                }
            );
        }

        let kv_doc = format!(
            "[storage.needs.{kv_name}]\n\
             kind = \"kv_scoped\"\n\
             scope = \"world_user\"\n\
             max_bytes = {kv_bytes}\n\
             atomic_batch = {atomic_batch}\n"
        );
        let Ok(kv_parsed) = storage_needs_from_app_toml(&kv_doc) else {
            return Err(TestCaseError::fail("valid kv_scoped must parse"));
        };
        let Some(kv_need) = kv_parsed.needs.get(&kv_name) else {
            return Err(TestCaseError::fail("kv need must exist"));
        };
        prop_assert_eq!(
            &kv_need.spec,
            &NeedSpec::KvScoped {
                scope: SharedScope::WorldUser,
                max_bytes: kv_bytes,
                atomic_batch,
            }
        );
    }

    /// 8. `ephemeral_session_scratch` refuses `survives_restart = true`, and
    ///    invalid need names are rejected.
    #[test]
    fn prop_storage_needs_ephemeral_scratch_and_name_validation(
        need_name in arb_need_name(),
        max_bytes in 1u64..=100_000_000,
        over_len in 1usize..16,
    ) {
        let ok_doc = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {max_bytes}\n\
             survives_restart = false\n"
        );
        let Ok(parsed) = storage_needs_from_app_toml(&ok_doc) else {
            return Err(TestCaseError::fail("valid scratch need must parse"));
        };
        prop_assert!(parsed.is_ephemeral_only());

        let bad_survive = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {max_bytes}\n\
             survives_restart = true\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&bad_survive),
            Err(StorageNeedsError::ScratchSurvivesRestart { need: need_name })
        );

        let too_long = "a".repeat(MAX_NEED_NAME_BYTES + over_len);
        let bad_name_doc = format!(
            "[storage.needs.{too_long}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {max_bytes}\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&bad_name_doc),
            Err(StorageNeedsError::InvalidName(too_long))
        );
    }

    /// 9. Cross-module composition: `WorldFacts::persistence_policy` monotonicity
    ///    against parsed `StorageNeeds` durability requirements.
    #[test]
    fn prop_xmod_world_facts_persistence_satisfies_storage_needs(
        op_seed in prop::array::uniform32(any::<u8>()),
        plat_seed in prop::array::uniform32(any::<u8>()),
        require_journal in any::<bool>(),
        want_replicated in any::<bool>(),
        policy in arb_policy(),
    ) {
        let op_key = make_key(op_seed);
        let platform = make_platform(plat_seed);
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "checkers".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch: 1,
            ruleset: "standard".to_owned(),
            exercised_capabilities: vec!["world.info".to_owned()],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at: 1_700_000_100,
            expires_at: None,
        };
        let signed = SignedWorldFacts::sign(facts, &op_key);
        prop_assert_eq!(signed.verify_and_validate(&platform, None), Ok(()));

        let dur_line = if want_replicated {
            "durability = \"replicated_quorum\"\n"
        } else {
            "durability = \"sync_local\"\n"
        };
        let app_toml = format!(
            "[storage.needs.scratch]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = 4096\n\
             required = true\n\n\
             [storage.needs.match_log]\n\
             kind = \"durable_journal\"\n\
             scope = \"world_run\"\n\
             ordering = \"strict_chain\"\n\
             max_entry_bytes = 4096\n\
             retention = \"forever\"\n\
             {dur_line}\
             required = {require_journal}\n"
        );
        let Ok(needs) = storage_needs_from_app_toml(&app_toml) else {
            return Err(TestCaseError::fail("composed app.toml must parse"));
        };

        let ok_ephemeral = persistence_satisfies_needs(PersistencePolicy::Ephemeral, &needs);
        let ok_local = persistence_satisfies_needs(PersistencePolicy::LocalDurable, &needs);
        let ok_replicated =
            persistence_satisfies_needs(PersistencePolicy::ReplicatedDurable, &needs);

        // Monotonicity: Ephemeral <= LocalDurable <= ReplicatedDurable.
        if ok_ephemeral {
            prop_assert!(ok_local);
        }
        if ok_local {
            prop_assert!(ok_replicated);
        }
        prop_assert!(ok_replicated);
        prop_assert_eq!(ok_ephemeral, !require_journal);
        if require_journal && want_replicated {
            prop_assert!(!ok_local);
        }
    }
}
