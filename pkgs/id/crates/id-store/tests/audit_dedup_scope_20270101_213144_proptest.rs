//! Property-based audit suite for `id_store::dedup_scope` (run `20270101-213144`).
//!
//! Audited module: `pkgs/id/crates/id-store/src/dedup_scope.rs`
//! Telemetry: model `Gemini` (runtime exposes only the generic name `Gemini`),
//! UTC `2027-01-01T21:31:44Z`, `America/Chicago` `2027-01-01T15:31:44-06:00`,
//! seed `Gemini|2027-01-01T21:31:44Z|2027-01-01T15:31:44-06:00`.
//!
//! Complementary coverage beyond existing `dedup_scope` tests:
//! - Interleaved multi-scope `admit` / `release` model-based state machine
//!   asserting step-by-step equivalence with `BTreeMap<DedupKey, u64>`.
//! - Single-byte `ScopeSecret` and content sensitivity + `dedup_key`
//!   determinism across arbitrary `(tenant, jurisdiction)` pairs.
//! - Pinning current `jurisdiction.0.is_empty()` check where non-empty
//!   whitespace-only jurisdictions are accepted (logged in `PROPOSED_ISSUES.md`).
//! - `ScopeSecret` `Debug` redaction (`"ScopeSecret(..)"`) and exhaustive
//!   `DedupError` / `DeletionBlock` / `DeletionEligibility` surface checks.
//!
//! Refs #21506, #4405, #20785.

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    DedupError, DedupIndex, DedupKey, DedupScope, DeletionBlock, DeletionEligibility, ScopeSecret,
    SecretTable, StoreKind, dedup_key,
};
use proptest::prelude::*;

fn make_tenant(c: char) -> Result<TenantId, TestCaseError> {
    let hex_str = std::iter::repeat_n(c, 32).collect::<String>();
    TenantId::parse(&hex_str)
        .map_err(|err| TestCaseError::fail(format!("TenantId::parse failed: {err}")))
}

fn arb_hex_digit() -> impl Strategy<Value = char> {
    prop_oneof![
        Just('a'),
        Just('b'),
        Just('c'),
        Just('d'),
        Just('e'),
        Just('f'),
    ]
}

fn arb_ws_jurisdiction() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(" ".to_owned()),
        Just("  ".to_owned()),
        Just("\t".to_owned())
    ]
}

#[derive(Debug, Clone)]
enum ScopeTag {
    Public,
    TenantA,
    TenantB,
    TenantAUs,
}

#[derive(Debug, Clone)]
enum Op {
    Admit { scope: ScopeTag, content_idx: usize },
    Release { scope: ScopeTag, content_idx: usize },
}

fn arb_scope_tag() -> impl Strategy<Value = ScopeTag> {
    prop_oneof![
        Just(ScopeTag::Public),
        Just(ScopeTag::TenantA),
        Just(ScopeTag::TenantB),
        Just(ScopeTag::TenantAUs),
    ]
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (arb_scope_tag(), 0usize..4usize)
            .prop_map(|(scope, content_idx)| Op::Admit { scope, content_idx }),
        (arb_scope_tag(), 0usize..4usize)
            .prop_map(|(scope, content_idx)| Op::Release { scope, content_idx }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ScopeSecret`'s `Debug` output is always redacted to `"ScopeSecret(..)"`
    /// regardless of its underlying 32 secret bytes.
    #[test]
    fn scope_secret_debug_is_always_redacted(bytes in any::<[u8; 32]>()) {
        let secret = ScopeSecret::new(bytes);
        prop_assert_eq!(format!("{secret:?}"), "ScopeSecret(..)");
    }

    /// Flipping any single byte in the tenant `ScopeSecret` or in the content
    /// digest produces a distinct `DedupKey`, and repeated calls are pure.
    #[test]
    fn dedup_key_single_byte_sensitivity_and_determinism(
        digit in arb_hex_digit(),
        secret_bytes in any::<[u8; 32]>(),
        content in any::<[u8; 32]>(),
        flip_idx in 0usize..32usize,
    ) {
        let tenant = make_tenant(digit)?;
        let jur = Jurisdiction("eu".to_owned());
        let scope = DedupScope::Tenant {
            tenant: tenant.clone(),
            jurisdiction: jur.clone(),
        };

        let mut table_a = SecretTable::default();
        table_a.insert(tenant.clone(), jur.clone(), ScopeSecret::new(secret_bytes));

        let mut flipped_secret = secret_bytes;
        if let Some(b) = flipped_secret.get_mut(flip_idx) { *b ^= 0x01; }
        let mut table_b = SecretTable::default();
        table_b.insert(tenant, jur, ScopeSecret::new(flipped_secret));

        let key_a1 = dedup_key(&scope, &content, &table_a)
            .map_err(|err| TestCaseError::fail(format!("dedup_key a1 failed: {err}")))?;
        let key_a2 = dedup_key(&scope, &content, &table_a)
            .map_err(|err| TestCaseError::fail(format!("dedup_key a2 failed: {err}")))?;
        let key_b = dedup_key(&scope, &content, &table_b)
            .map_err(|err| TestCaseError::fail(format!("dedup_key b failed: {err}")))?;

        let mut flipped_content = content;
        if let Some(b) = flipped_content.get_mut(flip_idx) { *b ^= 0x01; }
        let key_c = dedup_key(&scope, &flipped_content, &table_a)
            .map_err(|err| TestCaseError::fail(format!("dedup_key c failed: {err}")))?;

        prop_assert_eq!(key_a1, key_a2);
        prop_assert_ne!(key_a1, key_b);
        prop_assert_ne!(key_a1, key_c);
    }

    /// Current implementation rejects only empty jurisdictions (`is_empty()`),
    /// so non-empty whitespace-only jurisdiction strings are accepted when a
    /// matching secret exists (logged in `PROPOSED_ISSUES.md`).
    #[test]
    fn whitespace_only_jurisdiction_currently_accepted(
        digit in arb_hex_digit(),
        ws in arb_ws_jurisdiction(),
        secret_bytes in any::<[u8; 32]>(),
        content in any::<[u8; 32]>(),
    ) {
        let tenant = make_tenant(digit)?;
        let jur = Jurisdiction(ws);
        let scope = DedupScope::Tenant {
            tenant: tenant.clone(),
            jurisdiction: jur.clone(),
        };
        let mut table = SecretTable::default();
        table.insert(tenant, jur, ScopeSecret::new(secret_bytes));

        prop_assert!(dedup_key(&scope, &content, &table).is_ok());
    }

    /// Interleaved `admit` / `release` sequences across distinct scopes in a
    /// `SharedBucket` index match an exact `BTreeMap<DedupKey, u64>` model at
    /// every step.
    #[test]
    fn shared_bucket_interleaved_state_machine_matches_model(
        ops in prop::collection::vec(arb_op(), 1..32),
        contents in prop::collection::vec(any::<[u8; 32]>(), 4..=4),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        secret_a_us in any::<[u8; 32]>(),
    ) {
        let tenant_a = make_tenant('a')?;
        let tenant_b = make_tenant('b')?;
        let eu = Jurisdiction("eu".to_owned());
        let us = Jurisdiction("us".to_owned());

        let mut table = SecretTable::default();
        table.insert(tenant_a.clone(), eu.clone(), ScopeSecret::new(secret_a));
        table.insert(tenant_b.clone(), eu.clone(), ScopeSecret::new(secret_b));
        table.insert(tenant_a.clone(), us.clone(), ScopeSecret::new(secret_a_us));

        let resolve_scope = |tag: &ScopeTag| match tag {
            ScopeTag::Public => DedupScope::Public,
            ScopeTag::TenantA => DedupScope::Tenant {
                tenant: tenant_a.clone(),
                jurisdiction: eu.clone(),
            },
            ScopeTag::TenantB => DedupScope::Tenant {
                tenant: tenant_b.clone(),
                jurisdiction: eu.clone(),
            },
            ScopeTag::TenantAUs => DedupScope::Tenant {
                tenant: tenant_a.clone(),
                jurisdiction: us.clone(),
            },
        };

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let mut model: BTreeMap<DedupKey, u64> = BTreeMap::new();

        for op in ops {
            match op {
                Op::Admit { scope, content_idx } => {
                    let s = resolve_scope(&scope);
                    let Some(c) = contents.get(content_idx) else {
                        return Err(TestCaseError::fail("content_idx out of bounds"));
                    };
                    let expected_key = dedup_key(&s, c, &table)
                        .map_err(|err| TestCaseError::fail(format!("dedup_key failed: {err}")))?;
                    let admitted = index
                        .admit(&s, c, &table)
                        .map_err(|err| TestCaseError::fail(format!("admit failed: {err}")))?;
                    let count = model.entry(expected_key).or_insert(0);
                    *count = count.saturating_add(1);
                    prop_assert_eq!(admitted.key(), expected_key);
                    prop_assert_eq!(admitted.is_stored(), *count == 1);
                    prop_assert_eq!(admitted.is_deduplicated(), *count > 1);
                }
                Op::Release { scope, content_idx } => {
                    let s = resolve_scope(&scope);
                    let Some(c) = contents.get(content_idx) else {
                        return Err(TestCaseError::fail("content_idx out of bounds"));
                    };
                    let expected_key = dedup_key(&s, c, &table)
                        .map_err(|err| TestCaseError::fail(format!("dedup_key failed: {err}")))?;
                    match model.get(&expected_key).copied() {
                        None => {
                            prop_assert_eq!(
                                index.release(&s, c, &table),
                                Err(DedupError::UnknownObject)
                            );
                        }
                        Some(prev) => {
                            let released = index
                                .release(&s, c, &table)
                                .map_err(|err| TestCaseError::fail(format!("release failed: {err}")))?;
                            if prev <= 1 {
                                model.remove(&expected_key);
                                prop_assert!(released.is_last_reference());
                                prop_assert_eq!(released.remaining(), 0);
                            } else {
                                let next = prev.saturating_sub(1);
                                model.insert(expected_key, next);
                                prop_assert!(!released.is_last_reference());
                                prop_assert_eq!(released.remaining(), next);
                            }
                        }
                    }
                }
            }

            let expected_total = model.values().copied().fold(0u64, u64::saturating_add);
            prop_assert_eq!(index.objects(), model.len());
            prop_assert_eq!(index.is_empty(), model.is_empty());
            prop_assert_eq!(index.total_references(), expected_total);
            for (key, expected_refs) in &model {
                prop_assert!(index.contains(key));
                prop_assert_eq!(index.references(key), *expected_refs);
            }
        }
    }
}

#[test]
fn error_and_eligibility_class_names_are_unique_and_non_empty() {
    let errors = [
        DedupError::LocalScopeInSharedBucket,
        DedupError::EmptyJurisdiction,
        DedupError::MissingScopeSecret,
        DedupError::UnknownObject,
    ];
    let mut err_classes = BTreeSet::new();
    for err in &errors {
        assert!(!err.class().is_empty());
        assert!(!format!("{err}").is_empty());
        assert!(err_classes.insert(err.class()));
    }

    let blocks = [
        DeletionBlock::StillReferenced,
        DeletionBlock::DeletionDisabled,
        DeletionBlock::NotLive,
    ];
    let mut block_classes = BTreeSet::new();
    for block in &blocks {
        assert!(!block.class().is_empty());
        assert!(block_classes.insert(block.class()));
        let elig = DeletionEligibility::Blocked(*block);
        assert!(elig.is_blocked());
        assert!(!elig.is_eligible());
        assert_eq!(elig.block(), Some(*block));
    }

    let eligible = DeletionEligibility::Eligible;
    assert!(eligible.is_eligible());
    assert!(!eligible.is_blocked());
    assert_eq!(eligible.block(), None);
}
