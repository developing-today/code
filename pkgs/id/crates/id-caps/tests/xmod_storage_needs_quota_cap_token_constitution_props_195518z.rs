//! Cross-module property-based tests for `storage_needs.rs`,
//! `quota_cap/token.rs`, and `constitution.rs` (Run 133 / `195518z`).
//!
//! Covers:
//! - `storage_needs.rs`: `LOCATION_FIELDS` fail-closed precedence, `blob_quota`
//!   size invariants, `ephemeral_session_scratch` restart guard, `durable_journal`
//!   retention parsing, and need-name validation.
//! - `quota_cap/token.rs`: `is_valid_subscope` delimiter guard, canonical CBOR
//!   round-trip and tamper rejection, monotonic attenuation (`ScopeWidening`,
//!   `LimitWidening`, `TtlWidening`), and `verify_chain` effective leaf deadline.
//! - `constitution.rs`: `Charter::validate`, `Threshold::met_by`, `Power::authority`,
//!   and `ratify` authority/notice/amendment-delay enforcement.

use ed25519_dalek::SigningKey;
use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::quota_cap::{
    QuotaCapError, QuotaCapToken, ResourceDimension, ResourceVector, is_valid_subscope,
    verify_chain,
};
use id_caps::storage_needs::{
    LOCATION_FIELDS, MAX_NEED_NAME_BYTES, NeedSpec, Retention, StorageNeedsError,
    storage_needs_from_app_toml,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
};
use proptest::prelude::*;

fn mint_cap_lease(
    issuer: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
) -> Result<LeaseToken, TestCaseError> {
    let issuer_pk = issuer.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(
        &issuer_pk,
        LeaseDomain::Capability,
        "res://quota-195518z",
        epoch,
    );
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: String::from("res://quota-195518z"),
        scope_id: String::from("scope://quota-195518z"),
        scope_digest: [0x33_u8; 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: false,
        max_renew_ttl_ms: 0,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, issuer)
        .map_err(|err| TestCaseError::fail(format!("LeaseToken::sign failed: {err}")))
}

fn non_zero_vector(storage_bytes: u64, fuel: u64) -> ResourceVector {
    ResourceVector {
        compute_fuel: fuel.max(1),
        memory_bytes: 64 * 1024 * 1024,
        storage_bytes: storage_bytes.max(1),
        ingress_bandwidth_bps: 1024 * 1024,
        egress_bandwidth_bps: 1024 * 1024,
        concurrent_slots: 4,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Suite 1 (`storage_needs.rs`): Any field in `LOCATION_FIELDS` is refused
    /// with `StorageNeedsError::LocationField` before kind or schema validation.
    #[test]
    fn prop_storage_needs_location_fields_always_refused_first(
        loc_idx_raw in any::<usize>(),
        need_name in "[a-z][a-z0-9_]{1,16}",
    ) {
        let field = LOCATION_FIELDS[loc_idx_raw % LOCATION_FIELDS.len()];
        // Deliberately omit `kind` to verify LocationField takes precedence.
        let toml_doc = format!(
            "[storage.needs.{need_name}]\n{field} = \"/tmp/forbidden\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&toml_doc),
            Err(StorageNeedsError::LocationField {
                need: need_name,
                field: field.to_owned(),
            })
        );
    }

    /// Suite 2 (`storage_needs.rs`): `blob_quota` enforces `max_object_bytes <= max_total_bytes`,
    /// `ephemeral_session_scratch` refuses `survives_restart = true`, and
    /// `is_ephemeral_only` reflects durable vs scratch composition.
    #[test]
    fn prop_storage_needs_blob_quota_and_scratch_invariants(
        total in 1_u64..1_000_000_u64,
        obj_delta in 1_u64..10_000_u64,
        scratch_bytes in 1_u64..1_000_000_u64,
    ) {
        let valid_obj = (total / 2).max(1);
        let valid_blob = format!(
            "[storage.needs.assets]\n\
             kind = \"blob_quota\"\n\
             scope = \"world\"\n\
             max_total_bytes = {total}\n\
             max_object_bytes = {valid_obj}\n\
             access = \"private_world\"\n"
        );
        let parsed = storage_needs_from_app_toml(&valid_blob)
            .map_err(|err| TestCaseError::fail(format!("valid blob_quota failed: {err}")))?;
        prop_assert!(!parsed.is_empty());
        prop_assert!(!parsed.is_ephemeral_only());

        let too_big_obj = total.saturating_add(obj_delta);
        let bad_blob = format!(
            "[storage.needs.assets]\n\
             kind = \"blob_quota\"\n\
             scope = \"world\"\n\
             max_total_bytes = {total}\n\
             max_object_bytes = {too_big_obj}\n\
             access = \"private_world\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&bad_blob),
            Err(StorageNeedsError::ObjectExceedsTotal {
                need: String::from("assets"),
            })
        );

        let scratch_ok = format!(
            "[storage.needs.tmp_buf]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {scratch_bytes}\n\
             required = false\n"
        );
        let scratch_parsed = storage_needs_from_app_toml(&scratch_ok)
            .map_err(|err| TestCaseError::fail(format!("valid scratch failed: {err}")))?;
        prop_assert!(scratch_parsed.is_ephemeral_only());
        prop_assert_eq!(scratch_parsed.required().count(), 0);

        let scratch_bad = format!(
            "[storage.needs.tmp_buf]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {scratch_bytes}\n\
             survives_restart = true\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&scratch_bad),
            Err(StorageNeedsError::ScratchSurvivesRestart {
                need: String::from("tmp_buf"),
            })
        );
    }

    /// Suite 3 (`storage_needs.rs`): `durable_journal` retention parsing accepts
    /// positive `days(N)` / `compact_after(N)` / `forever`, rejects `N = 0`, and
    /// rejects invalid need names.
    #[test]
    fn prop_storage_needs_journal_retention_and_name_validation(
        days in 1_u64..10_000_u64,
        compact in 1_u64..100_000_u64,
        entry_bytes in 64_u64..65_536_u64,
    ) {
        let doc = format!(
            "[storage.needs.log_a]\n\
             kind = \"durable_journal\"\n\
             scope = \"world_run\"\n\
             ordering = \"strict_chain\"\n\
             max_entry_bytes = {entry_bytes}\n\
             retention = \"days({days})\"\n\
             [storage.needs.log_b]\n\
             kind = \"durable_journal\"\n\
             scope = \"session\"\n\
             ordering = \"causal_dag\"\n\
             max_entry_bytes = {entry_bytes}\n\
             retention = \"compact_after({compact})\"\n"
        );
        let parsed = storage_needs_from_app_toml(&doc)
            .map_err(|err| TestCaseError::fail(format!("journal parse failed: {err}")))?;
        let Some(need_a) = parsed.needs.get("log_a") else {
            return Err(TestCaseError::fail("missing log_a"));
        };
        prop_assert!(matches!(
            need_a.spec,
            NeedSpec::DurableJournal {
                retention: Retention::Days(d),
                ..
            } if d == days
        ), "expected DurableJournal Days retention");
        let Some(need_b) = parsed.needs.get("log_b") else {
            return Err(TestCaseError::fail("missing log_b"));
        };
        prop_assert!(matches!(
            need_b.spec,
            NeedSpec::DurableJournal {
                retention: Retention::CompactAfter(c),
                ..
            } if c == compact
        ), "expected DurableJournal CompactAfter retention");

        let zero_days = format!(
            "[storage.needs.log_zero]\n\
             kind = \"durable_journal\"\n\
             scope = \"world_run\"\n\
             ordering = \"strict_chain\"\n\
             max_entry_bytes = {entry_bytes}\n\
             retention = \"days(0)\"\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&zero_days),
            Err(StorageNeedsError::InvalidValue {
                field: "retention",
                ..
            })
        ), "expected InvalidValue for retention");

        let over_name = "a".repeat(MAX_NEED_NAME_BYTES + 1);
        let bad_name_doc = format!(
            "[storage.needs.{over_name}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = 1024\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&bad_name_doc),
            Err(StorageNeedsError::InvalidName(over_name))
        );
    }

    /// Suite 4 (`quota_cap/token.rs`): `is_valid_subscope` enforces delimiter-guarded
    /// hierarchical narrowing and blocks empty scopes and prefix-collision escapes.
    #[test]
    fn prop_quota_cap_subscope_guards_prefix_collisions(
        parent in "[a-z][a-z0-9_-]{1,12}",
        sub in "[a-z0-9_-]{1,12}",
    ) {
        prop_assert!(is_valid_subscope(&parent, &parent));
        let slash_child = format!("{}/{}", parent, sub);
        prop_assert!(is_valid_subscope(&parent, &slash_child));
        let colon_child = format!("{}:{}", parent, sub);
        prop_assert!(is_valid_subscope(&parent, &colon_child));

        // Empty parent/child or empty suffix after delimiter must fail.
        prop_assert!(!is_valid_subscope("", &parent));
        prop_assert!(!is_valid_subscope(&parent, ""));
        let trailing_slash = format!("{}/", parent);
        prop_assert!(!is_valid_subscope(&parent, &trailing_slash));
        let trailing_colon = format!("{}:", parent);
        prop_assert!(!is_valid_subscope(&parent, &trailing_colon));

        // Prefix-collision escape without '/' or ':' delimiter must fail.
        let dash_escape = format!("{}-admin", parent);
        prop_assert!(!is_valid_subscope(&parent, &dash_escape));
        let bare_concat = format!("{}{}", parent, sub);
        prop_assert!(!is_valid_subscope(&parent, &bare_concat));
    }

    /// Suite 5 (`quota_cap/token.rs`): Canonical CBOR encode/decode round-trips
    /// signed `QuotaCapToken` exactly, rejects trailing bytes, and detects tampering.
    #[test]
    fn prop_quota_cap_token_cbor_roundtrip_and_tamper_detection(
        issuer_seed in 1_u8..=80_u8,
        holder_seed in 81_u8..=160_u8,
        storage_bytes in 1_024_u64..1_000_000_u64,
        ttl_ms in 1_000_u64..60_000_u64,
    ) {
        let issuer = SigningKey::from_bytes(&[issuer_seed; 32]);
        let holder = SigningKey::from_bytes(&[holder_seed; 32]);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();

        let lease = mint_cap_lease(&issuer, holder_pk, ttl_ms.saturating_add(5_000), 1)?;
        let token = QuotaCapToken::issue_root(
            "tok-root-195518z",
            "tenant/alpha",
            non_zero_vector(storage_bytes, 10_000),
            &lease,
            &issuer_pk,
            ttl_ms,
            &issuer,
            holder_pk,
        )
        .map_err(|err| TestCaseError::fail(format!("issue_root failed: {err}")))?;

        prop_assert!(token.verify_self().is_ok());

        let cbor = token
            .encode_canonical_cbor()
            .map_err(|err| TestCaseError::fail(format!("encode_canonical_cbor: {err}")))?;
        let decoded = QuotaCapToken::decode_canonical_cbor(&cbor)
            .map_err(|err| TestCaseError::fail(format!("decode_canonical_cbor: {err}")))?;
        prop_assert_eq!(decoded, token.clone());

        // Trailing bytes must be rejected by strict canonical CBOR decoder.
        let mut with_trailing = cbor;
        with_trailing.push(0x00);
        prop_assert!(QuotaCapToken::decode_canonical_cbor(&with_trailing).is_err());

        // Tampering with granted_ttl_ms or signature fails verify_self.
        let mut bad_ttl = token.clone();
        bad_ttl.granted_ttl_ms = ttl_ms.saturating_add(1);
        prop_assert_eq!(
            bad_ttl.verify_self(),
            Err(QuotaCapError::InvalidSignature { depth: 0 })
        );

        let mut bad_sig = token;
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(
            bad_sig.verify_self(),
            Err(QuotaCapError::InvalidSignature { depth: 0 })
        );
    }

    /// Suite 6 (`quota_cap/token.rs`): Attenuation rejects scope/limit/TTL widening,
    /// and `verify_chain` enforces effective leaf deadline (`anchor + leaf.ttl`)
    /// and revocation checks.
    #[test]
    fn prop_quota_cap_attenuation_monotonicity_and_chain_effective_deadline(
        root_seed in 1_u8..=70_u8,
        mid_seed in 71_u8..=140_u8,
        leaf_seed in 141_u8..=210_u8,
        child_ttl_ms in 500_u64..10_000_u64,
        extra_ttl_ms in 500_u64..10_000_u64,
    ) {
        let root_key = SigningKey::from_bytes(&[root_seed; 32]);
        let mid_key = SigningKey::from_bytes(&[mid_seed; 32]);
        let leaf_key = SigningKey::from_bytes(&[leaf_seed; 32]);
        let root_pk = root_key.verifying_key().to_bytes();
        let mid_pk = mid_key.verifying_key().to_bytes();
        let leaf_pk = leaf_key.verifying_key().to_bytes();

        let root_ttl_ms = child_ttl_ms.saturating_add(extra_ttl_ms);
        let lease_ttl_ms = root_ttl_ms.saturating_add(10_000);
        let lease = mint_cap_lease(&root_key, mid_pk, lease_ttl_ms, 1)?;
        let root_limits = non_zero_vector(100_000, 50_000);

        let root_tok = QuotaCapToken::issue_root(
            "tok-root",
            "tenant/alpha",
            root_limits,
            &lease,
            &root_pk,
            root_ttl_ms,
            &root_key,
            mid_pk,
        )
        .map_err(|err| TestCaseError::fail(format!("issue_root: {err}")))?;

        // Widening scope, limits, or TTL must fail at attenuate().
        prop_assert!(matches!(
            root_tok.attenuate(
                "tok-bad-scope",
                "tenant/alpha-escape",
                root_limits,
                child_ttl_ms,
                &mid_key,
                leaf_pk,
            ),
            Err(QuotaCapError::ScopeWidening { .. })
        ), "expected ScopeWidening");
        let widened_limits = ResourceVector {
            storage_bytes: root_limits.storage_bytes.saturating_add(1),
            ..root_limits
        };
        prop_assert_eq!(
            root_tok.attenuate(
                "tok-bad-limit",
                "tenant/alpha/sub",
                widened_limits,
                child_ttl_ms,
                &mid_key,
                leaf_pk,
            ),
            Err(QuotaCapError::LimitWidening {
                dimension: ResourceDimension::StorageBytes,
                parent: root_limits.storage_bytes,
                child: widened_limits.storage_bytes,
            })
        );
        prop_assert_eq!(
            root_tok.attenuate(
                "tok-bad-ttl",
                "tenant/alpha/sub",
                root_limits,
                root_ttl_ms.saturating_add(1),
                &mid_key,
                leaf_pk,
            ),
            Err(QuotaCapError::TtlWidening {
                parent_ttl_ms: root_ttl_ms,
                child_ttl_ms: root_ttl_ms.saturating_add(1),
            })
        );

        // Valid attenuated child token.
        let child_limits = non_zero_vector(50_000, 25_000);
        let child_tok = root_tok
            .attenuate(
                "tok-child",
                "tenant/alpha/sub",
                child_limits,
                child_ttl_ms,
                &mid_key,
                leaf_pk,
            )
            .map_err(|err| TestCaseError::fail(format!("attenuate child: {err}")))?;

        let anchor_ms = 2_000_u64;
        let window = lease
            .anchor_local(anchor_ms)
            .map_err(|err| TestCaseError::fail(format!("anchor_local: {err}")))?;
        let fence = LeaseFence::new(1);
        let chain = [root_tok, child_tok];

        // Active before effective leaf deadline succeeds.
        let now_active = anchor_ms.saturating_add(child_ttl_ms.saturating_sub(1));
        let verified_leaf = verify_chain(
            &chain,
            &root_pk,
            &lease,
            &root_pk,
            &window,
            &fence,
            |_| false,
            now_active,
        )
        .map_err(|err| TestCaseError::fail(format!("verify_chain active: {err}")))?;
        prop_assert_eq!(verified_leaf.chain_depth, 1);

        // At effective leaf deadline (anchor + child_ttl_ms), fails closed even though lease is still live.
        let leaf_deadline = anchor_ms.saturating_add(child_ttl_ms);
        prop_assert_eq!(
            verify_chain(
                &chain,
                &root_pk,
                &lease,
                &root_pk,
                &window,
                &fence,
                |_| false,
                leaf_deadline,
            ),
            Err(QuotaCapError::LeaseExpired {
                now_mono_ms: leaf_deadline,
                deadline_mono_ms: leaf_deadline,
            })
        );

        // Revoked lease fails closed with LeaseRevoked.
        prop_assert_eq!(
            verify_chain(
                &chain,
                &root_pk,
                &lease,
                &root_pk,
                &window,
                &fence,
                |_| true,
                now_active,
            ),
            Err(QuotaCapError::LeaseRevoked {
                lease_id: lease.lease_id(),
            })
        );
    }

    /// Suite 7 (`constitution.rs`): `Charter::validate` enforces threshold, period,
    /// appeal-level, and reviewer bounds, and `Threshold::met_by` rejects invalid tallies.
    #[test]
    fn prop_constitution_charter_validation_and_threshold_arithmetic(
        extra_period in 1_u64..10_000_u64,
        eligible in 1_u64..100_000_u64,
    ) {
        let valid = Charter::default();
        prop_assert!(valid.validate().is_ok());

        let mut weak_amend = valid.clone();
        weak_amend.amendment = Threshold {
            quorum_percent: valid.ordinary.quorum_percent.saturating_sub(1).max(1),
            approve_percent: valid.ordinary.approve_percent,
        };
        if weak_amend.amendment.quorum_percent < weak_amend.ordinary.quorum_percent {
            prop_assert_eq!(weak_amend.validate(), Err(ConstitutionError::WeakAmendment));
        }

        let mut long_notice = valid.clone();
        long_notice.notice_ms = MAX_PERIOD_MS.saturating_add(extra_period);
        prop_assert_eq!(
            long_notice.validate(),
            Err(ConstitutionError::PeriodTooLong { field: "notice_ms" })
        );

        let mut bad_appeals = valid.clone();
        bad_appeals.appeal_levels = MAX_APPEAL_LEVELS.saturating_add(1);
        prop_assert_eq!(bad_appeals.validate(), Err(ConstitutionError::BadAppealLevels));

        let mut bad_reviewers = valid.clone();
        bad_reviewers.pre_approval_reviewers = MAX_PRE_APPROVAL_REVIEWERS.saturating_add(1);
        prop_assert_eq!(
            bad_reviewers.validate(),
            Err(ConstitutionError::BadReviewerCount)
        );

        // Threshold::met_by: zero eligible or cast > eligible never pass.
        prop_assert!(!valid.ordinary.met_by(Tally {
            eligible: 0,
            approve: 0,
            reject: 0,
        }), "zero-eligible tally must not meet the threshold");
        prop_assert!(!valid.ordinary.met_by(Tally {
            eligible,
            approve: eligible,
            reject: 1,
        }), "tally with cast votes above eligible must not meet the threshold");
        prop_assert!(valid.ordinary.met_by(Tally {
            eligible,
            approve: eligible,
            reject: 0,
        }), "unanimous eligible tally must meet the threshold");
    }

    /// Suite 8 (`constitution.rs`): `ratify` enforces authority separation,
    /// notice period, admin gate, amendment mismatch, and current-charter delay.
    #[test]
    fn prop_constitution_ratify_authority_gates_notice_and_amendment_delay(
        opened_at_ms in 1_000_u64..100_000_u64,
        voters in 10_u64..1_000_u64,
    ) {
        let charter = Charter::default();
        let unanimous = Tally {
            eligible: voters,
            approve: voters,
            reject: 0,
        };
        let after_notice = opened_at_ms.saturating_add(charter.notice_ms);

        // Invariant powers are always Forbidden; HostOperator powers are always HostOnly.
        for power in Power::ALL {
            let amended = if power == Power::AmendCharter {
                Some(charter.clone())
            } else {
                None
            };
            let prop = Proposal {
                power,
                opened_at_ms,
                amended,
            };
            let res = ratify(&charter, &prop, unanimous, after_notice)
                .map_err(|err| TestCaseError::fail(format!("ratify({power:?}): {err}")))?;
            match power.authority() {
                Authority::Invariant => prop_assert_eq!(res, Outcome::Forbidden),
                Authority::HostOperator => prop_assert_eq!(res, Outcome::HostOnly),
                Authority::WorldAdmin => prop_assert_eq!(res, Outcome::AwaitsAdmin),
                Authority::Community if power == Power::AmendCharter => {
                    prop_assert_eq!(
                        res,
                        Outcome::Effective {
                            effective_at_ms: after_notice.saturating_add(charter.amendment_delay_ms),
                        }
                    );
                }
                Authority::Community => {
                    prop_assert_eq!(
                        res,
                        Outcome::Effective {
                            effective_at_ms: after_notice,
                        }
                    );
                }
            }
        }

        // Before notice period completes, a community proposal yields NoticePending.
        let before_notice = after_notice.saturating_sub(1);
        let community_prop = Proposal {
            power: Power::ContentRules,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &community_prop, unanimous, before_notice),
            Ok(Outcome::NoticePending {
                until_ms: after_notice,
            })
        );

        // AmendmentMismatch when AmendCharter lacks a new charter.
        let missing_charter = Proposal {
            power: Power::AmendCharter,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &missing_charter, unanimous, after_notice),
            Err(ConstitutionError::AmendmentMismatch)
        );
    }

    /// Suite 9 (Cross-module bridge): Couples `storage_needs.rs` `blob_quota`
    /// ceiling, `quota_cap/token.rs` signed `QuotaCapToken`, and `constitution.rs`
    /// `ratify` authority boundaries (`QuotaPolicy` vs `ResourceEnvelope` vs `WidenDisclosed`).
    #[test]
    fn prop_xmod_storage_needs_quota_cap_and_constitution_governance_envelope(
        issuer_seed in 1_u8..=100_u8,
        holder_seed in 101_u8..=200_u8,
        max_total_bytes in 4_096_u64..1_000_000_u64,
    ) {
        let blob_toml = format!(
            "[storage.needs.world_blobs]\n\
             kind = \"blob_quota\"\n\
             scope = \"world\"\n\
             max_total_bytes = {max_total_bytes}\n\
             max_object_bytes = 2048\n\
             access = \"shared_authorized\"\n"
        );
        let needs = storage_needs_from_app_toml(&blob_toml)
            .map_err(|err| TestCaseError::fail(format!("storage_needs: {err}")))?;
        let Some(blob_need) = needs.needs.get("world_blobs") else {
            return Err(TestCaseError::fail("missing world_blobs"));
        };
        let declared_total = match blob_need.spec {
            NeedSpec::BlobQuota { max_total_bytes, .. } => max_total_bytes,
            _ => return Err(TestCaseError::fail("expected BlobQuota")),
        };

        let issuer = SigningKey::from_bytes(&[issuer_seed; 32]);
        let holder = SigningKey::from_bytes(&[holder_seed; 32]);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let lease = mint_cap_lease(&issuer, holder_pk, 30_000, 1)?;
        let token = QuotaCapToken::issue_root(
            "tok-xmod-storage",
            "world/blobs",
            non_zero_vector(declared_total, 20_000),
            &lease,
            &issuer_pk,
            15_000,
            &issuer,
            holder_pk,
        )
        .map_err(|err| TestCaseError::fail(format!("issue_root: {err}")))?;
        prop_assert_eq!(token.limits.storage_bytes, declared_total);
        prop_assert!(token.verify_self().is_ok());

        let charter = Charter::default();
        let tally = Tally {
            eligible: 100,
            approve: 90,
            reject: 10,
        };
        let now_ms = charter.notice_ms.saturating_add(1_000);

        // Community may set QuotaPolicy within the envelope.
        let quota_prop = Proposal {
            power: Power::QuotaPolicy,
            opened_at_ms: 0,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &quota_prop, tally, now_ms),
            Ok(Outcome::Effective {
                effective_at_ms: now_ms,
            })
        );

        // Changing the ResourceEnvelope itself awaits WorldAdmin acceptance.
        let env_prop = Proposal {
            power: Power::ResourceEnvelope,
            opened_at_ms: 0,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &env_prop, tally, now_ms),
            Ok(Outcome::AwaitsAdmin)
        );

        // Widening a disclosed ceiling is permanently Forbidden.
        let widen_prop = Proposal {
            power: Power::WidenDisclosed,
            opened_at_ms: 0,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &widen_prop, tally, now_ms),
            Ok(Outcome::Forbidden)
        );
    }
}
