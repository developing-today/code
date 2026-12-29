//! Contract test for `fleet search backup` (#14129): the verb,
//! run end-to-end against stub `sqlite3` / `rclone`
//! executables, must reproduce the shell original's
//! (`nixos/home/atlas-backup.sh`) observable contract —
//!
//!   * the same bytes land at all three destinations, sha256-equal
//!     to the manifest's `sha256`;
//!   * the manifest carries the shell original's fields;
//!   * the verdict + backup-log lines match its formats;
//!   * a second run over an unchanged DB dedupes to UNCHANGED;
//!   * rotation keeps the newest 7 laptop dates.
//!
//! The oracle is the shell script's documented behaviour (its
//! header comment + verdict/log formats), not this crate's own
//! internals: stubs implement the tool CLIs the script itself
//! drives, over a plain directory tree standing in for the remotes.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use fleet_search::backup::{BackupConfig, run_backup_w};

struct Fixture {
    base: PathBuf,
    cfg: BackupConfig,
    remote: PathBuf,
}

fn write_tool(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn fixture(tag: &str) -> Fixture {
    let base = std::env::temp_dir().join(format!(
        "iw288-backup-contract-{tag}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    let home = base.join("home");
    let data = home.join("atlas/turso-atlas/data");
    fs::create_dir_all(&data).unwrap();
    let db = data.join("atlas.db");
    fs::write(&db, b"canonical atlas db bytes v1").unwrap();
    // The snapshot the stub sqlite3 hands back for `.backup`.
    let snap_source = base.join("snap-source.db");
    fs::write(&snap_source, b"snapshot bytes: sessions and chunks").unwrap();
    let bin = base.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let remote = base.join("remote");
    fs::create_dir_all(&remote).unwrap();

    write_tool(
        &bin.join("sqlite3"),
        &format!(
            "#!/bin/sh\n\
             case \"$2\" in\n\
             .backup*) out=$(printf '%s' \"$2\" | sed \"s/.*'\\(.*\\)'.*/\\1/\"); cp \"{snap}\" \"$out\" ;;\n\
             *integrity_check*) echo ok ;;\n\
             *\"count(*) FROM sessions\"*) echo 3 ;;\n\
             *\"count(*) FROM messages\"*) echo 5 ;;\n\
             *\"count(*) FROM chunks\"*) echo 7 ;;\n\
             *) echo \"stub sqlite3: unhandled: $2\" >&2; exit 1 ;;\n\
             esac\n",
            snap = snap_source.display()
        ),
    );
    write_tool(
        &bin.join("rclone"),
        &format!(
            "#!/bin/sh\n\
             root=\"{remote}\"\n\
             map() {{ printf '%s/%s' \"$root\" \"${{1#*:}}\"; }}\n\
             case \"$*\" in *r2bak:*) exit 94 ;; esac\n\
             cmd=\"$1\"; shift\n\
             case \"$cmd\" in\n\
             copyto) case \"$2\" in backupdrive:*) [ ! -e \"$root/fail-secondary\" ] || exit 95 ;; esac; dest=$(map \"$2\"); mkdir -p \"$(dirname \"$dest\")\"; cp \"$1\" \"$dest\" ;;\n\
             cat) cat \"$(map \"$1\")\" ;;\n\
             lsf) if [ \"$1\" = \"--dirs-only\" ]; then p=$(map \"$2\"); [ -d \"$p\" ] && ls \"$p\" | while read -r d; do [ -d \"$p/$d\" ] && echo \"$d/\"; done; else p=$(map \"$1\"); [ -d \"$p\" ] && ls \"$p\"; fi ;;\n\
             purge) rm -rf \"$(map \"$1\")\" ;;\n\
             deletefile) rm -f \"$(map \"$1\")\" ;;\n\
             *) echo \"stub rclone: unhandled: $cmd\" >&2; exit 1 ;;\n\
             esac\n",
            remote = remote.display()
        ),
    );

    let cfg = BackupConfig {
        home: home.clone(),
        db_path: db,
        extracts_path: home.join("atlas/extracts"),
        root: home.join("backups/atlas"),
        drive_dir: "Cloud/cold-store/db-backups/local-atlas".to_string(),
        keep_laptop_secondary: 7,
        keep_drive: 4,
        min_free_bytes: 0,
        sqlite3: Some(bin.join("sqlite3")),
        rclone: Some(bin.join("rclone")),
    };
    Fixture { base, cfg, remote }
}

fn run(fx: &Fixture, date: &str, skip_dedupe: bool) -> (i32, String) {
    let mut out: Vec<u8> = Vec::new();
    let code = run_backup_w(&fx.cfg, date, skip_dedupe, &mut out);
    (code, String::from_utf8_lossy(&out).to_string())
}

fn sha256_of(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let bytes = fs::read(path).unwrap();
    let mut h = Sha256::new();
    h.update(&bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn backupdrive_failure_does_not_block_primary_or_falsely_dedupe() {
    let fx = fixture("secondary-failure");
    fs::write(fx.remote.join("fail-secondary"), []).unwrap();
    let date = "2026-11-25";
    let (code, verdict) = run(&fx, date, false);
    assert_eq!(code, 1, "verdict: {verdict}");
    assert!(verdict.contains("legs=backupdrive"), "{verdict}");
    assert!(verdict.contains("drive=ok"), "{verdict}");
    let main = fx
        .remote
        .join(&fx.cfg.drive_dir)
        .join(format!("atlas-{date}.db.gz"));
    assert!(main.exists());
    let digest = sha256_of(&main);
    fs::write(
        fx.cfg.root.join("backup-log.md"),
        format!("{date} | sha256={digest} | OK laptop/r2/drive | size=1\n"),
    )
    .unwrap();
    fs::remove_file(fx.remote.join("fail-secondary")).unwrap();
    let date = "2026-11-26";
    let (code, verdict) = run(&fx, date, false);
    assert_eq!(code, 0, "verdict: {verdict}");
    assert!(verdict.contains("backupdrive=ok"), "{verdict}");
    assert!(
        fx.remote
            .join(format!(
                "R2 Migration (2026-12-21)/supabase-backups/atlas/{date}/atlas-{date}.manifest.json"
            ))
            .is_file()
    );
    let (_, verdict) = run(&fx, "2026-11-27", false);
    assert!(verdict.contains("UNCHANGED"), "{verdict}");
    let _ = fs::remove_dir_all(&fx.base);
}

#[test]
fn backup_contract_end_to_end() {
    let fx = fixture("e2e");
    let date = "2026-11-25";

    // --- first run: OK, identical bytes at all three destinations.
    let (code, verdict) = run(&fx, date, false);
    assert_eq!(code, 0, "verdict: {verdict}");
    assert!(
        verdict.starts_with(&format!("ATLAS-BACKUP {date} OK sha256=")),
        "verdict: {verdict}"
    );
    assert!(
        verdict.contains("laptop=ok backupdrive=ok drive=ok"),
        "verdict: {verdict}"
    );
    assert!(
        verdict.contains("counts=sessions:3,messages:5,chunks:7"),
        "verdict: {verdict}"
    );

    let local_gz = fx.cfg.root.join(date).join(format!("atlas-{date}.db.gz"));
    let secondary_gz = fx.remote.join(format!(
        "R2 Migration (2026-12-21)/supabase-backups/atlas/{date}/atlas-{date}.db.gz"
    ));
    let drive_gz = fx.remote.join(format!(
        "Cloud/cold-store/db-backups/local-atlas/atlas-{date}.db.gz"
    ));
    let digest = sha256_of(&local_gz);
    assert_eq!(sha256_of(&secondary_gz), digest);
    assert_eq!(sha256_of(&drive_gz), digest);
    assert!(
        verdict.contains(&format!("sha256={digest}")),
        "verdict: {verdict}"
    );

    // --- manifest shape (the shell original's fields).
    let manifest_text = fs::read_to_string(
        fx.cfg
            .root
            .join(date)
            .join(format!("atlas-{date}.manifest.json")),
    )
    .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest_text).unwrap();
    assert_eq!(manifest["dataset"], "local-atlas-db");
    assert_eq!(manifest["date"], date);
    assert_eq!(manifest["file"], format!("atlas-{date}.db.gz"));
    assert_eq!(manifest["sha256"], digest);
    assert_eq!(manifest["counts"]["sessions"], 3);
    assert_eq!(manifest["counts"]["messages"], 5);
    assert_eq!(manifest["counts"]["chunks"], 7);
    assert_eq!(manifest["issue"], "developing-today/code#1515");

    // --- backup-log line (the dedupe record's OK shape).
    let log = fs::read_to_string(fx.cfg.root.join("backup-log.md")).unwrap();
    assert!(
        log.contains(&format!(
            "{date} | sha256={digest} | OK laptop/backupdrive/drive | size="
        )),
        "log: {log}"
    );

    // --- second run, unchanged DB: UNCHANGED, no new log OK line.
    let (code, verdict) = run(&fx, "2026-11-26", false);
    assert_eq!(code, 0, "verdict: {verdict}");
    assert!(
        verdict.contains(&format!("UNCHANGED sha256={digest}")),
        "verdict: {verdict}"
    );
    assert!(
        !fx.cfg.root.join("2026-11-26").exists(),
        "deduped run must not file a new date dir"
    );

    // --- rotation: seed 8 older filed dates; a fresh (changed)
    // snapshot run keeps only the newest 7 laptop date dirs.
    let log_path = fx.cfg.root.join("backup-log.md");
    let mut log_text = fs::read_to_string(&log_path).unwrap();
    for d in 10..18 {
        let day = format!("2026-10-{d}");
        fs::create_dir_all(fx.cfg.root.join(&day)).unwrap();
        log_text.push_str(&format!(
            "{day} | sha256=old{d} | OK laptop/backupdrive/drive | size=1 | counts sessions:0,messages:0,chunks:0\n"
        ));
    }
    // The seeded OK lines end with a different sha, so the next run
    // is not deduped.
    fs::write(&log_path, log_text).unwrap();
    let (code, verdict) = run(&fx, "2026-11-27", false);
    assert_eq!(code, 0, "verdict: {verdict}");
    let mut remaining: Vec<String> = fs::read_dir(&fx.cfg.root)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.len() == 10 && n.starts_with("20"))
        .collect();
    remaining.sort();
    assert_eq!(remaining.len(), 7, "kept dirs: {remaining:?}");
    assert!(!remaining.contains(&"2026-10-10".to_string()));
    assert!(remaining.contains(&"2026-11-27".to_string()));

    let _ = fs::remove_dir_all(&fx.base);
}

#[test]
fn backup_contract_rejects_bad_dates() {
    let fx = fixture("dates");
    for bad in ["2026-02-29", "2026-13-01", "25-11-2026", ""] {
        let (code, _verdict) = run(&fx, bad, false);
        assert_eq!(code, 1, "date {bad:?} must fail");
    }
    let _ = fs::remove_dir_all(&fx.base);
}

#[test]
fn extracts_backup_restores_and_verifies_cas_bytes() {
    use std::process::Command;

    // Oracle: the manifest hash/size and the exact fixture bytes; the
    // filed laptop archive must restore a CAS object matching both.
    let fx = fixture("extracts-restore");
    let extracts = fx.cfg.home.join("atlas/extracts");
    let bytes = b"recoverable CAS source bytes";
    let mut hasher = sha2::Sha256::new();
    use sha2::Digest;
    hasher.update(bytes);
    let hash = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let destination = format!("cas/{}/{}/{}", &hash[..2], &hash[2..4], hash);
    let cas_object = extracts.join(&destination);
    fs::create_dir_all(cas_object.parent().unwrap()).unwrap();
    fs::write(&cas_object, bytes).unwrap();
    let manifests = extracts.join("manifests");
    fs::create_dir_all(&manifests).unwrap();
    fs::write(
        manifests.join("source-2026-11-25.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "source": "source",
            "created_at": "2026-11-25T00:00:00Z",
            "entries": [{
                "source_path": "/source/file.txt",
                "extracted_at": "2026-11-25T00:00:00Z",
                "sha256": hash,
                "bytes": bytes.len(),
                "destination": destination,
            }]
        }))
        .unwrap(),
    )
    .unwrap();

    let date = "2026-11-25";
    let (code, verdict) = run(&fx, date, false);
    assert_eq!(code, 0, "verdict: {verdict}");
    assert!(verdict.contains("extracts=ok"), "verdict: {verdict}");

    let archive = fx
        .cfg
        .root
        .join(date)
        .join(format!("extracts-{date}.tar.gz"));
    let secondary_archive = fx.remote.join(format!(
        "R2 Migration (2026-12-21)/supabase-backups/atlas/{date}/extracts-{date}.tar.gz"
    ));
    assert!(archive.is_file(), "missing local archive {archive:?}");
    assert!(
        secondary_archive.is_file(),
        "missing backup Drive archive {secondary_archive:?}"
    );
    assert_eq!(sha256_of(&archive), sha256_of(&secondary_archive));

    let restored = fx.base.join("restored");
    fs::create_dir_all(&restored).unwrap();
    let extract = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&restored)
        .output()
        .unwrap();
    assert!(extract.status.success(), "tar restore failed: {extract:?}");
    let restored_object = restored.join(destination);
    assert_eq!(fs::read(&restored_object).unwrap(), bytes);
    assert_eq!(sha256_of(&restored_object), hash);
    assert!(restored.join("manifests/source-2026-11-25.json").is_file());

    let archive_manifest = serde_json::from_slice::<serde_json::Value>(
        &fs::read(
            fx.cfg
                .root
                .join(date)
                .join(format!("extracts-{date}.manifest.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(archive_manifest["dataset"], "local-atlas-extracts");
    assert_eq!(archive_manifest["entries"], 1);
    assert_eq!(archive_manifest["objects"], 1);

    let (code, verdict) = run(&fx, "2026-11-26", true);
    assert_eq!(code, 0, "verdict: {verdict}");
    let repeat_archive = fx.cfg.root.join("2026-11-26/extracts-2026-11-26.tar.gz");
    assert_eq!(
        sha256_of(&archive),
        sha256_of(&repeat_archive),
        "identical CAS stores must produce identical archives"
    );

    // A changed extracts store must be filed even when the DB snapshot
    // is unchanged. The oracle is an unchanged DB digest plus a second,
    // newly verified extracts archive.
    let changed_bytes = b"new recoverable CAS source bytes";
    let mut changed_hasher = sha2::Sha256::new();
    changed_hasher.update(changed_bytes);
    let changed_hash = changed_hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let changed_destination = format!(
        "cas/{}/{}/{}",
        &changed_hash[..2],
        &changed_hash[2..4],
        changed_hash
    );
    let changed_object = extracts.join(&changed_destination);
    fs::create_dir_all(changed_object.parent().unwrap()).unwrap();
    fs::write(&changed_object, changed_bytes).unwrap();
    let manifest_path = manifests.join("source-2026-11-25.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["entries"][0]["sha256"] = serde_json::json!(changed_hash);
    manifest["entries"][0]["bytes"] = serde_json::json!(changed_bytes.len());
    manifest["entries"][0]["destination"] = serde_json::json!(changed_destination);
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let (code, verdict) = run(&fx, "2026-11-27", false);
    assert_eq!(code, 0, "verdict: {verdict}");
    assert!(
        verdict.contains("UNCHANGED"),
        "DB changed unexpectedly: {verdict}"
    );
    assert!(
        verdict.contains("extracts=ok"),
        "extracts were skipped: {verdict}"
    );
    let changed_archive = fx.cfg.root.join("2026-11-27/extracts-2026-11-27.tar.gz");
    assert!(changed_archive.is_file());
    assert_ne!(sha256_of(&archive), sha256_of(&changed_archive));

    // Database rotation must retain the seven most recent extracts
    // snapshots even when their date is older than the DB retention set.
    for (index, day) in [
        "2026-11-28",
        "2026-11-29",
        "2026-11-30",
        "2026-12-01",
        "2026-12-02",
        "2026-12-03",
        "2026-12-04",
        "2026-12-05",
    ]
    .iter()
    .enumerate()
    {
        fs::write(
            fx.base.join("snap-source.db"),
            format!("changed DB snapshot {index}"),
        )
        .unwrap();
        let (code, verdict) = run(&fx, day, false);
        assert_eq!(code, 0, "verdict: {verdict}");
    }
    assert!(
        fx.cfg
            .root
            .join("2026-11-26/extracts-2026-11-26.tar.gz")
            .is_file()
    );
    assert!(
        !fx.cfg
            .root
            .join("2026-11-26/atlas-2026-11-26.db.gz")
            .exists()
    );
    assert!(
        fx.remote
            .join("R2 Migration (2026-12-21)/supabase-backups/atlas/2026-11-26/extracts-2026-11-26.tar.gz")
            .is_file()
    );

    let _ = fs::remove_dir_all(&fx.base);
}
