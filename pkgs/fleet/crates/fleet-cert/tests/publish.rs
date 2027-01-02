//! Publish plan + verify (slice 1 of #13723).
//!
//! Oracles:
//! - §4.4 field shape (schema/host/records/artifacts/prerequisites);
//! - §7.1 manifest checksum index (verify must catch tamper/missing);
//! - §3.5 distribution set + frozen layout (#9163): plan covers the
//!   bundle's public files union the layout artifacts, one entry
//!   per published URL path.

use fleet_cert::engine;
use fleet_cert::graph::CrossSigningMode;
use fleet_cert::model::{PublishPlanRequest, PublishVerifyRequest, RootCreateRequest};
use fleet_cert::timeparse::Rfc3339;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn ts(s: &str) -> Rfc3339 {
    Rfc3339::parse(s).unwrap()
}

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fleet-cert-publish-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn root_bundle(tmp: &TempDir) -> PathBuf {
    let dir = tmp.path().join("roots");
    let req = RootCreateRequest {
        set_name: None,
        base_domain: None,
        organization: "Test Org LLC".into(),
        country: "US".into(),
        algorithms: vec![fleet_cert::algorithm::AlgorithmId::Ed25519],
        generation: 1,
        partition: "A".into(),
        cross_signing: CrossSigningMode::Both,
        not_before: ts("2026-01-01T00:00:00Z"),
        not_after: ts("2046-01-01T00:00:00Z"),
        cross_not_after: None,
        allow_legacy_root_strength: false,
        private_store: None,
    };
    engine::create_root_set(&req, &dir).unwrap();
    dir
}

fn copy_public_to_mirror(bundle: &Path, mirror: &Path) {
    // Mirror layout: <mirror>/<url-path> where url-path strips
    // `public/`, plus the frozen-layout artifacts at their paths
    // (layout wins on a shared path, as in plan_bundle).
    let b = fleet_cert::bundle::load_bundle(bundle).unwrap();
    for f in &b.manifest.files {
        if f.visibility != "public" {
            continue;
        }
        let rel = f.path.strip_prefix("public/").unwrap_or(&f.path);
        let src = bundle.join(&f.path);
        let dst = mirror.join(rel);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(&src, &dst).unwrap();
    }
    for la in
        fleet_cert::publish_layout::build_layout(bundle, fleet_cert::publish::DEFAULT_PUBLISH_HOST)
            .unwrap()
    {
        let dst = mirror.join(&la.path);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::write(&dst, &la.content).unwrap();
    }
}

/// The published URL paths for a bundle: public mirror paths union
/// frozen-layout paths, sorted — the plan/apply oracle.
fn published_paths(bundle: &Path) -> Vec<String> {
    let b = fleet_cert::bundle::load_bundle(bundle).unwrap();
    let mut paths: Vec<String> = b
        .manifest
        .files
        .iter()
        .filter(|f| f.visibility == "public")
        .map(|f| {
            f.path
                .strip_prefix("public/")
                .unwrap_or(&f.path)
                .to_string()
        })
        .collect();
    for la in
        fleet_cert::publish_layout::build_layout(bundle, fleet_cert::publish::DEFAULT_PUBLISH_HOST)
            .unwrap()
    {
        if !paths.contains(&la.path) {
            paths.push(la.path);
        }
    }
    paths.sort();
    paths
}

type StoredObjects = Arc<Mutex<std::collections::BTreeMap<String, (String, Vec<u8>)>>>;

fn git(cwd: Option<&Path>, args: &[&str]) {
    let mut command = Command::new("git");
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let output = command.args(args).output().unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn scratch_pages_repo(tmp: &TempDir) -> PathBuf {
    let bare = tmp.path().join("pages.git");
    let seed = tmp.path().join("pages-seed");
    git(
        None,
        &[
            "init",
            "--bare",
            "--initial-branch=main",
            bare.to_str().unwrap(),
        ],
    );
    git(
        None,
        &["init", "--initial-branch=main", seed.to_str().unwrap()],
    );
    std::fs::write(seed.join("README.md"), "synthetic PKI artifacts\n").unwrap();
    git(Some(&seed), &["add", "README.md"]);
    git(
        Some(&seed),
        &[
            "-c",
            "user.name=publish test",
            "-c",
            "user.email=publish-test@localhost",
            "commit",
            "-m",
            "seed",
        ],
    );
    git(
        Some(&seed),
        &["remote", "add", "origin", bare.to_str().unwrap()],
    );
    git(Some(&seed), &["push", "--quiet", "origin", "main"]);
    bare
}

fn start_fake_r2(
    bucket: &str,
    expected_requests: usize,
) -> (String, StoredObjects, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let objects: StoredObjects = Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let server_objects = Arc::clone(&objects);
    let bucket = format!("/{bucket}/");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut handled = 0;
        while handled < expected_requests {
            match listener.accept() {
                Ok((stream, _)) => {
                    serve_r2_request(stream, &bucket, &server_objects);
                    handled += 1;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "timed out awaiting R2 requests");
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("accept R2 request: {error}"),
            }
        }
    });
    (endpoint, objects, server)
}

fn serve_r2_request(mut stream: TcpStream, bucket_prefix: &str, objects: &StoredObjects) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    reader.read_line(&mut request_line).unwrap();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("").to_string();
    let mut content_length = 0usize;
    let mut content_type = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" || line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => content_length = value.trim().parse().unwrap(),
                "content-type" => content_type = value.trim().to_string(),
                _ => {}
            }
        }
    }
    let mut body = vec![0; content_length];
    reader.read_exact(&mut body).unwrap();
    let status = match method {
        "GET" => 404,
        "PUT" => {
            let key = path.strip_prefix(bucket_prefix).unwrap().to_string();
            objects.lock().unwrap().insert(key, (content_type, body));
            200
        }
        other => panic!("unexpected fake R2 method {other:?}"),
    };
    write!(
        stream,
        "HTTP/1.1 {status} {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        if status == 404 { "Not Found" } else { "OK" }
    )
    .unwrap();
}

fn start_redirect_server(expected_requests: usize) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut handled = 0;
        while handled < expected_requests {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
                        line.clear();
                    }
                    write!(
                        stream,
                        "HTTP/1.1 302 Found\r\nLocation: https://redirect.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                    handled += 1;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        Instant::now() < deadline,
                        "timed out awaiting verify requests"
                    );
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("accept verify request: {error}"),
            }
        }
    });
    (host, server)
}

#[test]
fn plan_covers_public_files_with_stable_urls() {
    // Oracle: §4.4 shape + §3.5 set (exactly the public files).
    let tmp = TempDir::new("plan");
    let bundle = root_bundle(&tmp);
    let plan = fleet_cert::publish::plan_bundle(&PublishPlanRequest {
        bundle: bundle.clone(),
        host: "pki.example.test".into(),
        dns_target: None,
    })
    .unwrap();
    assert_eq!(plan.schema, fleet_cert::publish::PUBLISH_SCHEMA);
    assert_eq!(plan.base_url, "http://pki.example.test");
    // Oracle: public mirror paths union frozen-layout paths, one
    // artifact per URL (bundles/* is named by both, counted once).
    let mut plan_paths: Vec<String> = plan
        .artifacts
        .iter()
        .map(|a| {
            a.url
                .strip_prefix("http://pki.example.test/")
                .unwrap()
                .to_string()
        })
        .collect();
    plan_paths.sort();
    assert_eq!(plan_paths, published_paths(&bundle));
    for a in &plan.artifacts {
        assert!(a.url.starts_with("http://pki.example.test/"));
        assert!(!a.url.ends_with('/'));
        let path = a.url.strip_prefix("http://pki.example.test/").unwrap();
        assert_eq!(
            a.media_type,
            fleet_cert::publish_layout::media_type_for_path(path),
            "{path} media type"
        );
    }
    // Frozen-layout anchors are planned: DER root, CPS, manifest.
    for path in ["ca/root.crt", "cps", "manifest.json"] {
        assert!(plan_paths.iter().any(|p| p == path), "{path} planned");
    }
    // No DNS target -> no executable records, prerequisite recorded.
    assert!(plan.dns_records.is_empty());
    assert!(plan.prerequisites.iter().any(|p| p.contains("placeholder")));
}

#[test]
fn apply_stages_exact_public_bytes_idempotently_and_verifies() {
    // Oracle: only manifest-public bytes land at URL-derived paths; repeated apply is stable.
    let tmp = TempDir::new("apply");
    let bundle = root_bundle(&tmp);
    let staging = tmp.path().join("stage");
    let report = fleet_cert::publish::apply_staging(&bundle, &staging).unwrap();
    let first_bytes: Vec<_> = report
        .written
        .iter()
        .map(|rel| (rel.clone(), std::fs::read(staging.join(rel)).unwrap()))
        .collect();
    let manifest = fleet_cert::bundle::load_bundle(&bundle).unwrap();
    // Written set = public mirror paths union frozen-layout paths.
    assert_eq!(report.written, published_paths(&bundle));
    // Layout-only bytes match the layout oracle exactly.
    for la in
        fleet_cert::publish_layout::build_layout(&bundle, fleet_cert::publish::DEFAULT_PUBLISH_HOST)
            .unwrap()
    {
        assert_eq!(
            std::fs::read(staging.join(&la.path)).unwrap(),
            la.content,
            "layout artifact {} staged byte-exact",
            la.path
        );
    }
    for file in manifest
        .manifest
        .files
        .iter()
        .filter(|f| f.visibility == "public")
    {
        let rel = file.path.strip_prefix("public/").unwrap_or(&file.path);
        assert_eq!(
            std::fs::read(staging.join(rel)).unwrap(),
            std::fs::read(bundle.join(&file.path)).unwrap()
        );
    }
    assert!(
        manifest
            .manifest
            .files
            .iter()
            .filter(|f| f.visibility != "public")
            .all(|f| !staging
                .join(f.path.strip_prefix("public/").unwrap_or(&f.path))
                .exists())
    );
    let again = fleet_cert::publish::apply_staging(&bundle, &staging).unwrap();
    let second_bytes: Vec<_> = again
        .written
        .iter()
        .map(|rel| (rel.clone(), std::fs::read(staging.join(rel)).unwrap()))
        .collect();
    assert_eq!(first_bytes, second_bytes);
    let verified = fleet_cert::publish::verify_bundle(&PublishVerifyRequest {
        bundle,
        published_dir: staging,
        host: None,
    })
    .unwrap();
    assert!(
        verified.valid,
        "staged mirror must verify: {:?}",
        verified.checks
    );
}

#[test]
fn apply_refuses_manifest_path_traversal_before_writing() {
    // Oracle: even a checksum-valid bundle path cannot escape the staging root.
    let tmp = TempDir::new("traversal");
    let bundle = root_bundle(&tmp);
    let manifest_path = bundle.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    let entry = manifest["files"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|f| f["visibility"] == "public")
        .unwrap();
    let bytes = std::fs::read(bundle.join(entry["path"].as_str().unwrap())).unwrap();
    let escaped_rel = "public/../escaped-public.pem";
    std::fs::write(bundle.join("escaped-public.pem"), &bytes).unwrap();
    entry["path"] = escaped_rel.into();
    std::fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let staging = tmp.path().join("traversal-stage");
    std::fs::create_dir_all(&staging).unwrap();
    let marker = staging.join("keep.txt");
    std::fs::write(&marker, b"unchanged").unwrap();
    assert!(fleet_cert::publish::apply_staging(&bundle, &staging).is_err());
    assert_eq!(std::fs::read(&marker).unwrap(), b"unchanged");
    assert!(!tmp.path().join("escaped-public.pem").exists());
}

#[cfg(unix)]
#[test]
fn apply_refuses_symlink_escape_before_writing_any_artifacts() {
    // Oracle: refusal leaves staging unchanged and writes no artifact outside it.
    let tmp = TempDir::new("symlink");
    let bundle = root_bundle(&tmp);
    let staging = tmp.path().join("stage");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let manifest = fleet_cert::bundle::load_bundle(&bundle).unwrap();
    let first = manifest
        .manifest
        .files
        .iter()
        .find(|f| f.visibility == "public")
        .unwrap();
    let rel = Path::new(first.path.strip_prefix("public/").unwrap_or(&first.path));
    if let Some(parent) = rel.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(staging.join(parent)).unwrap();
    }
    let parent = staging.join(rel.parent().unwrap_or(Path::new(".")));
    let file = rel.file_name().unwrap();
    let target = parent.join(file);
    std::os::unix::fs::symlink(outside.join("escaped"), &target).unwrap();
    let before: Vec<_> = std::fs::read_dir(&staging)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(fleet_cert::publish::apply_staging(&bundle, &staging).is_err());
    assert_eq!(
        std::fs::read_dir(&staging)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>(),
        before
    );
    assert!(!outside.join("escaped").exists());
}

#[test]
fn cli_refuses_live_endpoint_target_before_filesystem_effects() {
    // Oracle: live target options are rejected as usage before touching the requested path.
    let tmp = TempDir::new("live-refused");
    let bundle = root_bundle(&tmp);
    let target = tmp.path().join("must-not-be-created");
    let args = vec![
        "publish".to_string(),
        "apply".to_string(),
        "--bundle".to_string(),
        bundle.display().to_string(),
        "--staging-dir".to_string(),
        target.display().to_string(),
        "https://production.example.test".to_string(),
    ];
    assert_eq!(fleet_cert::run(&args), 2);
    assert!(!target.exists());
}

fn publish_args(verb: &str, bundle: &Path, staging: &Path) -> Vec<String> {
    vec![
        "publish".into(),
        verb.into(),
        "--bundle".into(),
        bundle.display().to_string(),
        "--staging-dir".into(),
        staging.display().to_string(),
    ]
}

/// Snapshot names, bytes and modification times, not access times (reads may update those).
fn snapshot_tree(root: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    fn visit(root: &Path, path: &Path, out: &mut Vec<(PathBuf, Vec<u8>, std::time::SystemTime)>) {
        let meta = std::fs::symlink_metadata(path).unwrap();
        let bytes = if meta.is_file() {
            std::fs::read(path).unwrap()
        } else {
            Vec::new()
        };
        out.push((
            path.strip_prefix(root).unwrap().into(),
            bytes,
            meta.modified().unwrap(),
        ));
        if meta.is_dir() {
            let mut children: Vec<_> = std::fs::read_dir(path)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            children.sort();
            for child in children {
                visit(root, &child, out);
            }
        }
    }
    let mut snapshot = Vec::new();
    visit(root, root, &mut snapshot);
    snapshot
}

#[test]
fn status_sha256_manifest_oracle_clean_tampered_and_missing_is_read_only() {
    // Oracle: §7.1 SHA-256 manifest index; clean=0, tampered/missing=1.
    // The complete filesystem snapshot is the no-write oracle for every status call.
    let tmp = TempDir::new("status");
    let bundle = root_bundle(&tmp);
    let staging = tmp.path().join("stage");
    assert_eq!(
        fleet_cert::run(&publish_args("apply", &bundle, &staging)),
        0
    );
    let args = publish_args("status", &bundle, &staging);
    let before = snapshot_tree(tmp.path());
    assert_eq!(fleet_cert::run(&args), 0);
    assert_eq!(snapshot_tree(tmp.path()), before);

    let manifest = fleet_cert::bundle::load_bundle(&bundle).unwrap();
    let file = manifest
        .manifest
        .files
        .iter()
        .find(|f| f.visibility == "public")
        .unwrap();
    let target = staging.join(file.path.strip_prefix("public/").unwrap_or(&file.path));
    let mut bytes = std::fs::read(&target).unwrap();
    bytes[0] ^= 0xff; // Same size: status must check the digest, not just length.
    std::fs::write(&target, bytes).unwrap();
    let before = snapshot_tree(tmp.path());
    let mut json_args = args.clone();
    json_args.push("--json".into());
    assert_eq!(fleet_cert::run(&json_args), 1);
    assert_eq!(snapshot_tree(tmp.path()), before);

    std::fs::remove_file(&target).unwrap();
    let before = snapshot_tree(tmp.path());
    assert_eq!(fleet_cert::run(&args), 1);
    assert_eq!(snapshot_tree(tmp.path()), before);
}

#[test]
fn status_sha256_manifest_oracle_absent_staging_stays_absent() {
    // Oracle: absent public files violate the SHA-256 manifest; inspection never creates paths.
    let tmp = TempDir::new("status-absent");
    let bundle = root_bundle(&tmp);
    let staging = tmp.path().join("absent").join("stage");
    let before = snapshot_tree(tmp.path());
    assert_eq!(
        fleet_cert::run(&publish_args("status", &bundle, &staging)),
        1
    );
    assert!(!staging.parent().unwrap().exists());
    assert_eq!(snapshot_tree(tmp.path()), before);
}

#[test]
fn status_usage_contract_rejects_invalid_args_before_filesystem_effects() {
    // Oracle: declared flags only, exactly one nonempty value per required flag,
    // no positionals; usage=2 even when the bundle does not exist. Snapshot pins no writes.
    let tmp = TempDir::new("status-usage");
    let bundle = tmp.path().join("missing-bundle");
    let staging = tmp.path().join("missing-stage");
    let valid = publish_args("status", &bundle, &staging);
    let mut cases = vec![
        vec!["publish".into(), "status".into()],
        valid[..4].to_vec(),
        vec![
            "publish".into(),
            "status".into(),
            "--staging-dir".into(),
            staging.display().to_string(),
        ],
    ];
    for suffix in [
        vec!["https://production.example.test"],
        vec!["--endpoint", "https://production.example.test"],
        vec!["--published-dir", "other"],
        vec!["--out", "output.json"],
        vec!["--unknown"],
        vec!["--json=true"],
        vec!["--bundle", "duplicate"],
        vec!["--staging-dir", "duplicate"],
    ] {
        let mut args = valid.clone();
        args.extend(suffix.into_iter().map(String::from));
        cases.push(args);
    }
    for flag in ["--bundle", "--staging-dir"] {
        cases.push(vec!["publish".into(), "status".into(), flag.into()]);
        let mut args = valid.clone();
        let i = args.iter().position(|s| s == flag).unwrap() + 1;
        args[i] = String::new();
        cases.push(args);
    }
    // A following flag is not a missing flag's value.
    cases.push(vec![
        "publish".into(),
        "status".into(),
        "--staging-dir".into(),
        staging.display().to_string(),
        "--bundle".into(),
        "--json".into(),
    ]);
    let before = snapshot_tree(tmp.path());
    for args in cases {
        assert_eq!(fleet_cert::run(&args), 2, "{args:?}");
        assert_eq!(snapshot_tree(tmp.path()), before, "{args:?}");
    }
}

#[test]
fn status_does_not_enable_live_publication_verbs() {
    // Oracle: #9155 gate map keeps live publication verbs policy failures (1).
    for verb in ["stage", "check", "commit", "rollback", "render"] {
        assert_eq!(fleet_cert::run(&["publish".into(), verb.into()]), 1);
    }
}

#[test]
fn verify_accepts_mirror_and_reports_mismatch() {
    // Oracle: §7.1 checksum index — tamper/missing must fail.
    let tmp = TempDir::new("verify");
    let bundle = root_bundle(&tmp);
    let mirror = tmp.path().join("mirror");
    copy_public_to_mirror(&bundle, &mirror);
    let ok = fleet_cert::publish::verify_bundle(&PublishVerifyRequest {
        bundle: bundle.clone(),
        published_dir: mirror.clone(),
        host: None,
    })
    .unwrap();
    assert!(ok.valid, "clean mirror must verify: {:?}", ok.checks);

    // Tamper with one mirrored file.
    let first = fleet_cert::bundle::load_bundle(&bundle)
        .unwrap()
        .manifest
        .files
        .iter()
        .find(|f| f.visibility == "public")
        .unwrap()
        .path
        .clone();
    let rel = first.strip_prefix("public/").unwrap_or(&first);
    let p = mirror.join(rel);
    let mut bytes = std::fs::read(&p).unwrap();
    bytes[10] ^= 0xff;
    std::fs::write(&p, bytes).unwrap();
    let bad = fleet_cert::publish::verify_bundle(&PublishVerifyRequest {
        bundle: bundle.clone(),
        published_dir: mirror.clone(),
        host: None,
    })
    .unwrap();
    assert!(!bad.valid);
    // Check names carry the plan source (layout:<path> wins the
    // shared bundles/* path), so match on the published rel path.
    assert!(bad.checks.iter().any(|c| !c.ok && c.name.contains(rel)));

    // Missing file.
    std::fs::remove_file(&p).unwrap();
    let missing = fleet_cert::publish::verify_bundle(&PublishVerifyRequest {
        bundle,
        published_dir: mirror,
        host: None,
    })
    .unwrap();
    assert!(!missing.valid);
}

fn live_config(
    repo_url: String,
    r2_endpoint: Option<String>,
) -> fleet_cert::publish_live::LiveConfig {
    fleet_cert::publish_live::LiveConfig {
        r2_endpoint,
        r2_access_key_id: Some("synthetic-access-key".into()),
        r2_secret_access_key: Some("synthetic-secret-key".into()),
        r2_bucket: "pki-artifacts".into(),
        repo_url,
        repo_branch: "main".into(),
    }
}

#[test]
fn both_live_targets_preserve_pages_source_and_r2_artifact_parity() {
    // Oracle: each public manifest artifact is byte-identical in the synthetic
    // Pages repo and fake R2 bucket, with the manifest's media type on every PUT.
    let tmp = TempDir::new("live-parity");
    let bundle = root_bundle(&tmp);
    let manifest = fleet_cert::bundle::load_bundle(&bundle).unwrap();
    let _ = &manifest;
    // Published set = public mirror union frozen layout; R2 sees
    // one GET + one PUT per published path.
    let published = published_paths(&bundle);
    let pages_repo = scratch_pages_repo(&tmp);
    let (endpoint, objects, server) = start_fake_r2("pki-artifacts", published.len() * 2);
    let cfg = live_config(pages_repo.to_string_lossy().into_owned(), Some(endpoint));

    let reports = fleet_cert::publish_live::publish_both(&bundle, &cfg).unwrap();
    server.join().unwrap();

    assert_eq!(
        reports
            .iter()
            .map(|report| report.target.as_str())
            .collect::<Vec<_>>(),
        ["git", "r2"],
        "publish both must update its Pages source before its R2 mirror"
    );
    let checkout = tmp.path().join("pages-checkout");
    git(
        None,
        &[
            "clone",
            "--quiet",
            pages_repo.to_str().unwrap(),
            checkout.to_str().unwrap(),
        ],
    );
    let objects = objects.lock().unwrap();
    assert_eq!(objects.len(), published.len());
    // Every published path is byte-identical in Pages and R2, with
    // the layout media type on the PUT. Expected bytes come from
    // the plan oracle (mirror file or layout content per source).
    let plan = fleet_cert::publish::plan_bundle(&PublishPlanRequest {
        bundle: bundle.clone(),
        host: fleet_cert::publish::DEFAULT_PUBLISH_HOST.into(),
        dns_target: None,
    })
    .unwrap();
    assert_eq!(plan.artifacts.len(), published.len());
    for art in &plan.artifacts {
        let rel = fleet_cert::publish::url_path_for(&art.source);
        let expected = match art.source.strip_prefix("layout:") {
            Some(path) => {
                fleet_cert::publish_layout::build_layout(
                    &bundle,
                    fleet_cert::publish::DEFAULT_PUBLISH_HOST,
                )
                .unwrap()
                .into_iter()
                .find(|la| la.path == path)
                .unwrap()
                .content
            }
            None => std::fs::read(bundle.join(&art.source)).unwrap(),
        };
        assert_eq!(
            std::fs::read(checkout.join(rel)).unwrap(),
            expected,
            "{rel}"
        );
        let (content_type, r2_bytes) = objects.get(rel).unwrap();
        assert_eq!(content_type, &art.media_type, "{rel} content type");
        assert_eq!(r2_bytes, &expected, "{rel} R2 bytes");
    }
}

#[test]
fn pages_push_failure_prevents_any_r2_publish_attempt() {
    // Oracle: a failed single-source Pages update must stop before R2 is touched.
    let tmp = TempDir::new("live-pages-fail");
    let bundle = root_bundle(&tmp);
    let missing_repo = tmp.path().join("missing-pages.git");
    let cfg = fleet_cert::publish_live::LiveConfig {
        r2_endpoint: None,
        r2_access_key_id: None,
        r2_secret_access_key: None,
        r2_bucket: "pki-artifacts".into(),
        repo_url: missing_repo.to_string_lossy().into_owned(),
        repo_branch: "main".into(),
    };

    let error = fleet_cert::publish_live::publish_both(&bundle, &cfg)
        .unwrap_err()
        .to_string();

    assert!(
        error.contains("git"),
        "Pages failure should be first: {error}"
    );
    assert!(
        !error.contains("R2 publish needs"),
        "R2 must not be touched after a failed Pages source push: {error}"
    );
}

#[test]
fn r2_failure_reports_pages_source_as_current_and_retryable() {
    // Oracle: if the source push succeeds but the mirror fails, the caller must
    // be told the source is current and the R2 step can be retried safely.
    let tmp = TempDir::new("live-r2-fail");
    let bundle = root_bundle(&tmp);
    let pages_repo = scratch_pages_repo(&tmp);
    let cfg = fleet_cert::publish_live::LiveConfig {
        r2_endpoint: None,
        r2_access_key_id: None,
        r2_secret_access_key: None,
        r2_bucket: "pki-artifacts".into(),
        repo_url: pages_repo.to_string_lossy().into_owned(),
        repo_branch: "main".into(),
    };

    let error = fleet_cert::publish_live::publish_both(&bundle, &cfg)
        .unwrap_err()
        .to_string();

    assert!(
        error.contains("Pages source is current"),
        "missing partial-state detail: {error}"
    );
    assert!(
        error.contains("R2 mirror may be partial"),
        "missing retry detail: {error}"
    );
    let checkout = tmp.path().join("pages-after-r2-failure");
    git(
        None,
        &[
            "clone",
            "--quiet",
            pages_repo.to_str().unwrap(),
            checkout.to_str().unwrap(),
        ],
    );
    let manifest = fleet_cert::bundle::load_bundle(&bundle).unwrap();
    for file in manifest
        .manifest
        .files
        .iter()
        .filter(|file| file.visibility == "public")
    {
        let rel = file.path.strip_prefix("public/").unwrap_or(&file.path);
        assert_eq!(
            std::fs::read(checkout.join(rel)).unwrap(),
            std::fs::read(bundle.join(&file.path)).unwrap()
        );
    }
}

#[test]
fn verify_live_rejects_redirect_responses_without_following_them() {
    // Oracle: public retrieval paths must answer 200 directly; a 302 target
    // cannot satisfy the manifest checks even if it points elsewhere.
    let tmp = TempDir::new("live-redirect");
    let bundle = root_bundle(&tmp);
    let published_count = published_paths(&bundle).len();
    let (host, server) = start_redirect_server(published_count);

    let report = fleet_cert::publish_live::verify_live(&bundle, &[host]).unwrap();
    server.join().unwrap();

    assert!(!report.valid);
    assert_eq!(report.checks.len(), published_count);
    assert!(report.checks.iter().all(|check| {
        !check.ok && check.detail.contains("HTTP 302") && check.detail.contains("never redirect")
    }));
}
