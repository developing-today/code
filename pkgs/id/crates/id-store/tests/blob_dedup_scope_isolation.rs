//! ABI.md drift audit (2026-12-26): pure safe Rust integration test suite for
//! `id_store::dedup_scope` tenant/jurisdiction/public/local isolation; defines
//! no `extern "C"`, `#[no_mangle]`, or `unsafe` FFI symbols and does not drift
//! from `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! or `pkgs/id/examples/roc-stdio/platform.roc`.
//!
//! Blob deduplication scopes (#21506): content deduplicates only inside
//! the scope it is stored in, so a shared bucket's answer never reveals
//! another tenant's, jurisdiction's or scope's content.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;
use id_store::dedup_scope::{
    Admitted, DedupError, DedupIndex, DedupScope, ScopeSecret, SecretTable, StoreKind, dedup_key,
};

fn tenant(c: char) -> TenantId {
    TenantId::parse(&c.to_string().repeat(32)).unwrap()
}

fn eu() -> Jurisdiction {
    Jurisdiction("eu".into())
}

fn us() -> Jurisdiction {
    Jurisdiction("us".into())
}

fn scoped(t: char, j: Jurisdiction) -> DedupScope {
    DedupScope::Tenant {
        tenant: tenant(t),
        jurisdiction: j,
    }
}

fn secrets() -> SecretTable {
    let mut table = SecretTable::default();
    for (n, (t, j)) in [('a', eu()), ('a', us()), ('b', eu())]
        .into_iter()
        .enumerate()
    {
        table.insert(
            tenant(t),
            j,
            ScopeSecret::new([u8::try_from(n).unwrap() + 1; 32]),
        );
    }
    table
}

fn content(text: &str) -> [u8; 32] {
    *blake3::hash(text.as_bytes()).as_bytes()
}

#[test]
fn tenants_and_jurisdictions_never_deduplicate_against_each_other() {
    let keys = secrets();
    let file = content("quarterly report");
    let mut shared = DedupIndex::new(StoreKind::SharedBucket);

    let first = shared.admit(&scoped('a', eu()), &file, &keys).unwrap();
    assert!(matches!(first, Admitted::Stored(_)));
    // The same tenant and jurisdiction deduplicates.
    assert_eq!(
        shared.admit(&scoped('a', eu()), &file, &keys).unwrap(),
        Admitted::Deduplicated(first.key())
    );
    assert_eq!(shared.references(&first.key()), 2);

    // Another tenant, another jurisdiction of the same tenant, and the
    // public scope each store their own copy: none learns the file exists.
    for scope in [scoped('b', eu()), scoped('a', us()), DedupScope::Public] {
        let got = shared.admit(&scope, &file, &keys).unwrap();
        assert!(matches!(got, Admitted::Stored(_)), "{scope:?}");
        assert_ne!(got.key(), first.key());
    }
    assert_eq!(shared.objects(), 4);
}

#[test]
fn the_answer_for_one_scope_is_the_same_whatever_other_scopes_hold() {
    let keys = secrets();
    let file = content("medical scan");
    let mut quiet = DedupIndex::new(StoreKind::SharedBucket);
    let mut busy = DedupIndex::new(StoreKind::SharedBucket);
    for scope in [scoped('a', eu()), scoped('a', us()), DedupScope::Public] {
        busy.admit(&scope, &file, &keys).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(
            quiet.admit(&scoped('b', eu()), &file, &keys),
            busy.admit(&scoped('b', eu()), &file, &keys)
        );
    }
}

#[test]
fn public_and_local_scopes_deduplicate_by_content_in_separate_namespaces() {
    let keys = SecretTable::default();
    let file = content("open dataset");
    let mut shared = DedupIndex::new(StoreKind::SharedBucket);
    let first = shared.admit(&DedupScope::Public, &file, &keys).unwrap();
    assert!(matches!(first, Admitted::Stored(_)));
    assert_eq!(
        shared.admit(&DedupScope::Public, &file, &keys).unwrap(),
        Admitted::Deduplicated(first.key())
    );

    let mut local = DedupIndex::new(StoreKind::LocalSingleUser);
    let mine = local.admit(&DedupScope::Local, &file, &keys).unwrap();
    assert!(matches!(mine, Admitted::Stored(_)));
    assert!(matches!(
        local.admit(&DedupScope::Local, &file, &keys).unwrap(),
        Admitted::Deduplicated(_)
    ));
    assert_ne!(mine.key(), first.key());
    // Different content never shares a key.
    assert_ne!(
        dedup_key(&DedupScope::Public, &content("other"), &keys).unwrap(),
        first.key()
    );
}

#[test]
fn shared_buckets_fail_closed_without_a_tenant_key() {
    let keys = secrets();
    let file = content("x");
    let mut shared = DedupIndex::new(StoreKind::SharedBucket);
    assert_eq!(
        shared.admit(&DedupScope::Local, &file, &keys),
        Err(DedupError::LocalScopeInSharedBucket)
    );
    assert_eq!(
        shared.admit(&scoped('b', us()), &file, &keys),
        Err(DedupError::MissingScopeSecret)
    );
    assert_eq!(
        shared.admit(&scoped('a', Jurisdiction(String::new())), &file, &keys),
        Err(DedupError::EmptyJurisdiction)
    );
    assert_eq!(shared.objects(), 0);

    // A tenant key depends on the secret, so it cannot be guessed from
    // the content alone.
    let mut rotated = SecretTable::default();
    rotated.insert(tenant('a'), eu(), ScopeSecret::new([0x77; 32]));
    assert_ne!(
        dedup_key(&scoped('a', eu()), &file, &keys).unwrap(),
        dedup_key(&scoped('a', eu()), &file, &rotated).unwrap()
    );
    assert_eq!(
        format!("{:?}", ScopeSecret::new([9; 32])),
        "ScopeSecret(..)"
    );
    for (err, class) in [
        (
            DedupError::LocalScopeInSharedBucket,
            "local_scope_in_shared_bucket",
        ),
        (DedupError::EmptyJurisdiction, "empty_jurisdiction"),
        (DedupError::MissingScopeSecret, "missing_scope_secret"),
    ] {
        assert_eq!(err.class(), class);
        assert_ne!(err.to_string(), "");
    }
}
