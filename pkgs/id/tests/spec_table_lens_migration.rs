#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::lens_migration`.
//!
//! Covers `MAX_RECORD_BYTES`, `LensMigration::new` same-schema refusal,
//! `forward`/`backward` JSON projection round-trips, `NotJson` and
//! `TooLarge` guards, and `route_source_write` / `route_target_write`
//! routing under a fresh `MigrationRunner`.

use id_core::graph::lens_migration::{LensMigration, LensRecordError, MAX_RECORD_BYTES};
use id_core::graph::schema_migration::MigrationError;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::schema_lens::{RenameLens, SchemaPlan, SchemaStep};

fn schema_id(seed: &[u8]) -> ContentId {
    ContentId::of_bytes(HashProfile::RawBlake3_256, seed).unwrap()
}

fn rename_plan() -> SchemaPlan {
    SchemaPlan::new(vec![SchemaStep::Rename(
        RenameLens::new("name", "title").unwrap(),
    )])
    .unwrap()
}

#[test]
fn spec_table_lens_migration_plan_and_forward_backward_roundtrip() {
    assert_eq!(MAX_RECORD_BYTES, 4 * 1024 * 1024);

    let v1 = schema_id(b"schema-v1");
    let v2 = schema_id(b"schema-v2");

    assert!(matches!(
        LensMigration::new(v1, v1, rename_plan()),
        Err(MigrationError::InvalidPlan(_))
    ));

    let migration = LensMigration::new(v1, v2, rename_plan()).unwrap();
    assert!(migration.plan().name().starts_with("lens:"));

    let src = br#"{"name":"hello"}"#;
    let projected = migration.forward(b"k1", src).unwrap();
    assert_eq!(projected, br#"{"title":"hello"}"#);

    let reversed = migration.backward(&projected).unwrap();
    assert_eq!(reversed, src);
}

#[test]
fn spec_table_lens_migration_errors_and_write_routing() {
    let migration = LensMigration::new(
        schema_id(b"schema-v1"),
        schema_id(b"schema-v2"),
        rename_plan(),
    )
    .unwrap();

    assert_eq!(
        migration.forward(b"k1", b"not-json"),
        Err(LensRecordError::NotJson)
    );
    assert_eq!(
        migration.backward(b"{broken"),
        Err(LensRecordError::NotJson)
    );

    let oversized = vec![b' '; MAX_RECORD_BYTES + 1];
    assert_eq!(
        migration.forward(b"k1", &oversized),
        Err(LensRecordError::TooLarge)
    );

    let runner = migration.runner();
    let routed_src = migration
        .route_source_write(&runner, b"k1", br#"{"name":"alpha"}"#)
        .unwrap();
    assert_eq!(routed_src.source, Some(br#"{"name":"alpha"}"#.to_vec()));
    assert_eq!(routed_src.derived, None);

    let routed_tgt = migration
        .route_target_write(&runner, b"k1", br#"{"title":"alpha"}"#)
        .unwrap();
    assert_eq!(routed_tgt.source, Some(br#"{"name":"alpha"}"#.to_vec()));
    assert_eq!(routed_tgt.derived, None);
}
