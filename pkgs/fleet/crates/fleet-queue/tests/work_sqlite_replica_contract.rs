#![cfg(any(feature = "client", feature = "queue-broker"))]

use std::time::{SystemTime, UNIX_EPOCH};

use fleet_queue::work::sqlite_replica::SqliteReplica;

fn temp_db(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "fleet_queue_replica_{tag}_{}_{nanos}.sqlite",
        std::process::id()
    ))
}

#[test]
fn sqlite_replica_opens_and_mirrors_cloud_claims() {
    let local_path = temp_db("local");
    let cloud_path = temp_db("cloud");

    let mut replica = SqliteReplica::open(&local_path, 1_700_000_000).expect("open local replica");
    replica.set_now(1_700_000_060);
    assert!(replica.local_claims().expect("local claims").is_empty());

    replica.attach_cloud(&cloud_path).expect("attach cloud db");
    assert_eq!(replica.cloud_claim(42).expect("read cloud claim"), None);

    replica
        .inject_cloud_claim(42, "worker-a", "lane-default")
        .expect("inject cloud claim");
    assert_eq!(
        replica.cloud_claim(42).expect("read injected claim"),
        Some(("worker-a".to_string(), "lane-default".to_string()))
    );

    let _ = std::fs::remove_file(&local_path);
    let _ = std::fs::remove_file(&cloud_path);
}
