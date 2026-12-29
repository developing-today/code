//! A prepared migration must resume only against its bound target root.

use super::{
    HostFile, LifecycleState, MigrationError, MigrationOptions, MigrationPhase, TempDir,
    open_supervisor, prepare_offline, prepare_source, read_inbound_marker, read_migration_record,
    resume_between_roots, resume_between_supervisors, seed_world_with_grants, signing_key,
    source_record_path,
};

// Regression (R4-1): when a `Prepared` migration record is already bound to
// `target_root = Some(dst_a)`, offline `resume_between_roots(src, dst_b, ...)`
// MUST fail with `InvalidInput` BEFORE mutating `dst_b`, leaving `src` in
// `Prepared` so resuming against `dst_a` succeeds cleanly.
#[tokio::test]
async fn prepared_resume_between_roots_rejects_conflicting_bound_target_root_before_touching_target()
 {
    let src = TempDir::new().unwrap();
    let dst_a = TempDir::new().unwrap();
    let dst_b = TempDir::new().unwrap();
    let src_key = signing_key(112);

    seed_world_with_grants(src.path(), "prep_off", &[("alice", &["offline bound"])]).await;
    prepare_offline(src.path(), "prep_off", &src_key, None, "ops")
        .await
        .unwrap();

    // Simulate a crash after `migrate_between_roots` binds `target_root = Some(dst_a)`
    // while `phase == MigrationPhase::Prepared`.
    let mut rec = read_migration_record(src.path(), "prep_off")
        .unwrap()
        .unwrap();
    assert_eq!(rec.phase, MigrationPhase::Prepared);
    rec.target_root = Some(dst_a.path().to_path_buf());
    std::fs::write(
        source_record_path(src.path(), "prep_off"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();

    let err = resume_between_roots(
        src.path(),
        dst_b.path(),
        "prep_off",
        &MigrationOptions::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, MigrationError::InvalidInput(_)),
        "expected InvalidInput on conflicting bound target_root, got: {err}"
    );
    assert!(
        !dst_b.path().join("prep_off").exists(),
        "dst_b world directory must not be created"
    );
    assert!(
        !dst_b.path().join("host.json").exists(),
        "dst_b host.json must not be created"
    );
    assert!(
        !dst_b.path().join(".migrations").exists(),
        "dst_b .migrations directory must not be created"
    );
    assert!(
        read_inbound_marker(dst_b.path(), "prep_off")
            .unwrap()
            .is_none(),
        "dst_b must have no inbound marker"
    );

    let rec_after = read_migration_record(src.path(), "prep_off")
        .unwrap()
        .unwrap();
    assert_eq!(rec_after.phase, MigrationPhase::Prepared);
    assert_eq!(rec_after.target_root, Some(dst_a.path().to_path_buf()));
    assert_eq!(
        HostFile::read_or_rebuild(src.path()).unwrap().worlds["prep_off"].state,
        LifecycleState::Asleep
    );

    // Resuming against the bound `dst_a` succeeds cleanly.
    let outcome = resume_between_roots(
        src.path(),
        dst_a.path(),
        "prep_off",
        &MigrationOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(outcome.phase, MigrationPhase::Committed);
    assert!(outcome.resumed);
    assert_eq!(
        HostFile::read_or_rebuild(src.path()).unwrap().worlds["prep_off"].state,
        LifecycleState::Archived
    );
    assert_eq!(
        HostFile::read_or_rebuild(dst_a.path()).unwrap().worlds["prep_off"].state,
        LifecycleState::Asleep
    );
    assert!(!dst_b.path().join("prep_off").exists());
}

// Regression (R4-1): when a `Prepared` migration record is already bound to
// `target_root = Some(dst_a)`, live Supervisor `resume_between_supervisors(src, dst_b, ...)`
// with `start_on_target: true` MUST fail with `InvalidInput` BEFORE restoring,
// adopting, writing `inbound.json`, or starting the world on `dst_b`, leaving
// `src` in `Prepared` so resuming against `dst_a` succeeds cleanly.
#[tokio::test]
async fn prepared_resume_between_supervisors_rejects_conflicting_bound_target_root_before_touching_target()
 {
    let src = TempDir::new().unwrap();
    let bound_dst = TempDir::new().unwrap();
    let wrong_dst = TempDir::new().unwrap();

    seed_world_with_grants(src.path(), "prep_sup", &[("alice", &["live bound"])]).await;

    let mut src_sup = open_supervisor(src.path(), Some(signing_key(113))).await;
    let mut bound_sup = open_supervisor(bound_dst.path(), Some(signing_key(114))).await;
    let mut wrong_sup = open_supervisor(wrong_dst.path(), Some(signing_key(115))).await;
    src_sup.start("prep_sup", "ops").await.unwrap();

    prepare_source(&mut src_sup, "prep_sup", None, "ops")
        .await
        .unwrap();

    // Simulate a crash after `migrate_between_supervisors` binds `target_root = Some(bound_dst)`
    // while `phase == MigrationPhase::Prepared`.
    let mut rec = read_migration_record(src.path(), "prep_sup")
        .unwrap()
        .unwrap();
    assert_eq!(rec.phase, MigrationPhase::Prepared);
    rec.target_root = Some(bound_dst.path().to_path_buf());
    std::fs::write(
        source_record_path(src.path(), "prep_sup"),
        serde_json::to_vec_pretty(&rec).unwrap(),
    )
    .unwrap();

    let live_opts = MigrationOptions {
        start_on_target: true,
        export_path: None,
        actor: "ops".to_owned(),
    };
    let err = resume_between_supervisors(&mut src_sup, &mut wrong_sup, "prep_sup", &live_opts)
        .await
        .unwrap_err();
    assert!(
        matches!(err, MigrationError::InvalidInput(_)),
        "expected InvalidInput on conflicting bound target_root, got: {err}"
    );
    assert!(
        !wrong_dst.path().join("prep_sup").exists(),
        "wrong_dst world directory must not be created"
    );
    assert!(
        !wrong_sup.file().worlds.contains_key("prep_sup"),
        "wrong_sup supervisor must not adopt world into host.json"
    );
    assert!(
        !HostFile::load(wrong_dst.path())
            .unwrap()
            .worlds
            .contains_key("prep_sup"),
        "wrong_dst host.json on disk must not record world"
    );
    assert!(
        wrong_sup.live_service("prep_sup").is_none(),
        "wrong_sup supervisor must not start world"
    );
    assert!(
        !wrong_dst.path().join(".migrations").exists(),
        "wrong_dst .migrations directory must not be created"
    );
    assert!(
        read_inbound_marker(wrong_dst.path(), "prep_sup")
            .unwrap()
            .is_none(),
        "wrong_dst must have no inbound marker"
    );

    let rec_after = read_migration_record(src.path(), "prep_sup")
        .unwrap()
        .unwrap();
    assert_eq!(rec_after.phase, MigrationPhase::Prepared);
    assert_eq!(rec_after.target_root, Some(bound_dst.path().to_path_buf()));
    assert_eq!(
        src_sup.file().worlds["prep_sup"].state,
        LifecycleState::Asleep
    );

    // Resuming against the bound `bound_dst` succeeds cleanly and starts the world Live.
    let outcome = resume_between_supervisors(&mut src_sup, &mut bound_sup, "prep_sup", &live_opts)
        .await
        .unwrap();
    assert_eq!(outcome.phase, MigrationPhase::Committed);
    assert!(outcome.resumed);
    assert_eq!(outcome.target_state, LifecycleState::Live);
    assert_eq!(
        src_sup.file().worlds["prep_sup"].state,
        LifecycleState::Archived
    );
    assert_eq!(
        bound_sup.file().worlds["prep_sup"].state,
        LifecycleState::Live
    );
    assert!(bound_sup.live_service("prep_sup").is_some());
    assert!(!wrong_dst.path().join("prep_sup").exists());
    assert!(wrong_sup.live_service("prep_sup").is_none());

    src_sup.shutdown().await.unwrap();
    bound_sup.shutdown().await.unwrap();
    wrong_sup.shutdown().await.unwrap();
}
