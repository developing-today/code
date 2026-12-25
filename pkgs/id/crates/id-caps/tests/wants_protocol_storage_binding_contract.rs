//! Contract tests pinning `id_caps::storage_binding` (#21498, #23162) against
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`, where `storage_binding`
//! currently has zero specification mentions.

use id_caps::storage_binding::{
    BindingOutcome, MAX_STORE_NAME_BYTES, STORAGE_BINDING_SCHEMA, Shortfall, StorageBindingError,
    StoragePlane, StoreBackend, StoreDurability, bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::{JournalOrdering, storage_needs_from_app_toml};

const SAMPLE_APP: &str = r#"
[storage.needs.match_log]
kind = "durable_journal"
scope = "world_run"
ordering = "strict_chain"
max_entry_bytes = 16384
retention = "forever"
durability = "replicated_quorum"

[storage.needs.sprites]
kind = "blob_quota"
scope = "world"
max_total_bytes = 52428800
max_object_bytes = 4194304
access = "shared_authorized"
range_read = true

[storage.needs.prefs]
kind = "kv_scoped"
scope = "world_user"
max_bytes = 65536
atomic_batch = true
required = false

[storage.needs.render_buf]
kind = "ephemeral_session_scratch"
max_bytes = 16777216
required = false
"#;

const SAMPLE_PLANE: &str = r#"
[storage.stores.hub_pg]
backend = "postgres"
kinds = ["durable_journal", "kv_scoped"]
orderings = ["strict_chain"]
durability = "replicated_quorum"
atomic_batch = true

[storage.stores.hub_r2]
backend = "r2_parquet"
kinds = ["blob_quota"]
max_bytes = 1073741824
durability = "replicated_quorum"
range_read = true

[storage.stores.session_mem]
backend = "indexed_db"
kinds = ["ephemeral_session_scratch"]
durability = "ephemeral"
session_wipe = true

[storage.bindings]
match_log = "hub_pg"
sprites = "hub_r2"
prefs = "hub_pg"
render_buf = "session_mem"
"#;

#[test]
fn schema_constants_backends_and_durability_order_hold() {
    assert_eq!(STORAGE_BINDING_SCHEMA, "id.storage-binding/v1");
    assert_eq!(MAX_STORE_NAME_BYTES, 64);

    assert_eq!(StoreBackend::ALL.len(), 8);
    for backend in StoreBackend::ALL {
        assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        assert_eq!(format!("{backend}"), backend.as_str());
    }
    assert_eq!(StoreBackend::parse("sqlite"), None);

    assert_eq!(
        StoreDurability::ALL,
        [
            StoreDurability::Ephemeral,
            StoreDurability::SyncLocal,
            StoreDurability::ReplicatedQuorum,
        ]
    );
    assert!(StoreDurability::Ephemeral < StoreDurability::SyncLocal);
    assert!(StoreDurability::SyncLocal < StoreDurability::ReplicatedQuorum);
    for level in StoreDurability::ALL {
        assert_eq!(StoreDurability::parse(level.as_str()), Some(level));
        assert_eq!(format!("{level}"), level.as_str());
    }
    assert_eq!(StoreDurability::parse("durable"), None);
}

#[test]
fn complete_plane_binds_all_needs_and_reports_orphans() -> Result<(), Box<dyn std::error::Error>> {
    let needs = storage_needs_from_app_toml(SAMPLE_APP)?;
    let plane = storage_plane_from_toml(SAMPLE_PLANE)?;
    let report = bind_storage_needs(&needs, &plane);

    assert_eq!(report.shortfall_count(), 0);
    assert!(report.orphan_bindings.is_empty());
    assert!(report.is_launch_ready(&needs));
    assert_eq!(report.bound_store("match_log"), Some("hub_pg"));
    assert_eq!(report.bound_store("sprites"), Some("hub_r2"));
    assert_eq!(report.bound_store("prefs"), Some("hub_pg"));
    assert_eq!(report.bound_store("render_buf"), Some("session_mem"));
    assert_eq!(report.bound_store("missing"), None);

    let with_orphan = SAMPLE_PLANE.replace(
        "render_buf = \"session_mem\"",
        "render_buf = \"session_mem\"\nextra_need = \"hub_pg\"",
    );
    let orphan_report = bind_storage_needs(&needs, &storage_plane_from_toml(&with_orphan)?);
    assert_eq!(orphan_report.shortfall_count(), 0);
    assert_eq!(
        orphan_report.orphan_bindings,
        vec![String::from("extra_need")]
    );
    Ok(())
}

#[test]
fn required_vs_optional_shortfalls_and_fail_closed_checks() -> Result<(), Box<dyn std::error::Error>>
{
    let needs = storage_needs_from_app_toml(SAMPLE_APP)?;

    // Empty plane reports NoBinding for all 4 needs and blocks launch.
    let empty_report = bind_storage_needs(&needs, &StoragePlane::default());
    assert_eq!(empty_report.shortfall_count(), 4);
    assert!(!empty_report.is_launch_ready(&needs));
    assert_eq!(
        empty_report.outcomes.get("match_log"),
        Some(&BindingOutcome::Shortfall(vec![Shortfall::NoBinding]))
    );

    // Optional need unbound does not block launch.
    let no_optional = SAMPLE_PLANE.replace("prefs = \"hub_pg\"\n", "");
    let opt_report = bind_storage_needs(&needs, &storage_plane_from_toml(&no_optional)?);
    assert_eq!(opt_report.shortfall_count(), 1);
    assert!(opt_report.is_launch_ready(&needs));

    // Omitting orderings fails closed with OrderingNotOffered.
    let no_orderings = SAMPLE_PLANE.replace("orderings = [\"strict_chain\"]\n", "");
    let ord_report = bind_storage_needs(&needs, &storage_plane_from_toml(&no_orderings)?);
    assert_eq!(
        ord_report.outcomes.get("match_log"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::OrderingNotOffered {
                store: String::from("hub_pg"),
                wanted: JournalOrdering::StrictChain,
            }
        ]))
    );
    assert!(!ord_report.is_launch_ready(&needs));

    // Missing range_read, atomic_batch, and session_wipe fail closed.
    let stripped = SAMPLE_PLANE
        .replace("range_read = true\n", "")
        .replace("atomic_batch = true\n", "")
        .replace("session_wipe = true\n", "");
    let stripped_report = bind_storage_needs(&needs, &storage_plane_from_toml(&stripped)?);
    assert_eq!(
        stripped_report.outcomes.get("sprites"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::FeatureMissing {
                store: String::from("hub_r2"),
                feature: "range_read",
            }
        ]))
    );
    assert_eq!(
        stripped_report.outcomes.get("prefs"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::FeatureMissing {
                store: String::from("hub_pg"),
                feature: "atomic_batch",
            }
        ]))
    );
    assert_eq!(
        stripped_report.outcomes.get("render_buf"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::ScratchNotWipable {
                store: String::from("session_mem"),
            }
        ]))
    );

    // Lowering durability triggers DurabilityBelowNeed.
    let low_dur = SAMPLE_PLANE.replace(
        "durability = \"replicated_quorum\"\natomic_batch = true",
        "durability = \"sync_local\"\natomic_batch = true",
    );
    let dur_report = bind_storage_needs(&needs, &storage_plane_from_toml(&low_dur)?);
    assert_eq!(
        dur_report.outcomes.get("match_log"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::DurabilityBelowNeed {
                store: String::from("hub_pg"),
                offered: StoreDurability::SyncLocal,
                floor: StoreDurability::ReplicatedQuorum,
            }
        ]))
    );
    Ok(())
}

#[test]
fn capacity_consumption_is_deterministic_and_skips_shortfalling_needs()
-> Result<(), Box<dyn std::error::Error>> {
    let app = r#"
[storage.needs.alpha]
kind = "kv_scoped"
scope = "world"
max_bytes = 700

[storage.needs.beta]
kind = "kv_scoped"
scope = "world"
max_bytes = 700
"#;
    let plane = r#"
[storage.stores.small]
backend = "redb"
kinds = ["kv_scoped"]
max_bytes = 1000
durability = "sync_local"

[storage.bindings]
alpha = "small"
beta = "small"
"#;
    let needs = storage_needs_from_app_toml(app)?;
    let parsed_plane = storage_plane_from_toml(plane)?;
    let report = bind_storage_needs(&needs, &parsed_plane);

    assert_eq!(report.bound_store("alpha"), Some("small"));
    assert_eq!(
        report.outcomes.get("beta"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::CapacityExceeded {
                store: String::from("small"),
                need_bytes: 700,
                remaining_bytes: 300,
            }
        ]))
    );

    // If alpha shortfalls on a feature, beta gets the full 1000 bytes.
    let app_feature_fail = app.replace(
        "max_bytes = 700\n\n[storage.needs.beta]",
        "max_bytes = 700\natomic_batch = true\n\n[storage.needs.beta]",
    );
    let report2 = bind_storage_needs(
        &storage_needs_from_app_toml(&app_feature_fail)?,
        &parsed_plane,
    );
    assert_eq!(report2.bound_store("alpha"), None);
    assert_eq!(report2.bound_store("beta"), Some("small"));
    Ok(())
}

#[test]
fn parser_rejects_malformed_plane_documents_with_specific_errors() {
    assert_eq!(storage_plane_from_toml(""), Ok(StoragePlane::default()));
    assert!(matches!(
        storage_plane_from_toml("not = [valid"),
        Err(StorageBindingError::Toml(_))
    ));
    assert!(matches!(
        storage_plane_from_toml("storage = 1"),
        Err(StorageBindingError::NotATable("storage"))
    ));
    assert!(matches!(
        storage_plane_from_toml("[storage.stores.\"Bad-Name\"]\n"),
        Err(StorageBindingError::InvalidName(_))
    ));
    assert!(matches!(
        storage_plane_from_toml("[storage.stores]\ns = 1\n"),
        Err(StorageBindingError::StoreNotATable(_))
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s]\nbackend = \"unknown\"\nkinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\n"
        ),
        Err(StorageBindingError::UnknownBackend { .. })
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s]\nbackend = \"redb\"\nkinds = []\ndurability = \"sync_local\"\n"
        ),
        Err(StorageBindingError::EmptyKinds { .. })
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s]\nbackend = \"redb\"\nkinds = [\"kv_scoped\", \"kv_scoped\"]\ndurability = \"sync_local\"\n"
        ),
        Err(StorageBindingError::DuplicateKind { .. })
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s]\nbackend = \"redb\"\nkinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\n[storage.bindings]\na = \"missing\"\n"
        ),
        Err(StorageBindingError::UnknownStore { .. })
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s]\nbackend = \"redb\"\nkinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\n[storage.bindings]\na = 123\n"
        ),
        Err(StorageBindingError::BindingNotAString(_))
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s]\nbackend = \"redb\"\nkinds = [\"durable_journal\"]\ndurability = \"sync_local\"\norderings = [\"strict_chain\", \"strict_chain\"]\n"
        ),
        Err(StorageBindingError::InvalidValue {
            field: "orderings",
            ..
        })
    ));
}
