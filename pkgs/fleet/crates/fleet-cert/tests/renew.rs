//! `fleet cert issuer renew` (#13732, spec §5.2): same-key reissue
//! of an issuer set.
//!
//! Oracles:
//! - each certificate's own SubjectPublicKeyInfo, read back from the
//!   issued DER, for "the key did not change";
//! - the crate's chain validator (aws-lc-rs signature checks) for
//!   "the renewed issuer still chains to its root and can issue";
//! - the manifest the renewal wrote, for the revision and
//!   predecessor trace and the unchanged generation.

use fleet_cert::algorithm::AlgorithmId;
use fleet_cert::bundle::{Bundle, load_bundle, pem_decode_all, read_artifact};
use fleet_cert::chain::TrustSelection;
use fleet_cert::engine;
use fleet_cert::graph::CrossSigningMode;
use fleet_cert::model::{
    IssuerCreateRequest, IssuerPurpose, IssuerRenewRequest, IssuerRotateRequest, LeafIssueRequest,
    LeafRenewRequest, LeafRotateRequest, RootCreateRequest, RootRenewRequest, RootRotateRequest,
    SignerSource,
};
use fleet_cert::timeparse::Rfc3339;
use std::path::{Path, PathBuf};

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
            "fleet-cert-renew-{tag}-{}-{nanos}",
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

const ALGOS: [AlgorithmId; 3] = [
    AlgorithmId::Ed25519,
    AlgorithmId::P256,
    AlgorithmId::MlDsa44,
];

fn make_roots(dir: &Path) {
    engine::create_root_set(
        &RootCreateRequest {
            set_name: None,
            base_domain: None,
            organization: "Test Org LLC".into(),
            country: "US".into(),
            algorithms: ALGOS.to_vec(),
            generation: 1,
            partition: "A".into(),
            cross_signing: CrossSigningMode::Both,
            not_before: ts("2026-01-01T00:00:00Z"),
            not_after: ts("2046-01-01T00:00:00Z"),
            allow_legacy_root_strength: false,
            private_store: None,
        },
        dir,
    )
    .unwrap();
}

/// A web-server issuer set (so the certificates carry an OU and a
/// permitted DNS name constraint) with A and B slots per algorithm.
fn make_issuers(root: &Path, dir: &Path) {
    engine::create_issuer_set(
        &IssuerCreateRequest {
            root_bundle: root.to_path_buf(),
            root_signer: SignerSource {
                key_dir: root.join("private/keys"),
            },
            name: "Web".into(),
            purpose: IssuerPurpose::WebServer,
            ou: None,
            slots: ALGOS
                .iter()
                .flat_map(|a| [(*a, "a".to_string()), (*a, "b".to_string())])
                .collect(),
            cross_signing: CrossSigningMode::Both,
            not_before: ts("2026-01-01T00:00:00Z"),
            not_after: ts("2031-01-01T00:00:00Z"),
            allow_legacy_root_strength: false,
            permitted_dns: vec!["example.test".into()],
            private_store: None,
        },
        dir,
    )
    .unwrap();
}

fn renew_request(issuer: &Path, root: &Path, allow_key_reuse: bool) -> IssuerRenewRequest {
    IssuerRenewRequest {
        issuer_bundle: issuer.to_path_buf(),
        root_bundle: root.to_path_buf(),
        root_signer: SignerSource {
            key_dir: root.join("private/keys"),
        },
        not_before: ts("2027-01-01T00:00:00Z"),
        not_after: ts("2032-01-01T00:00:00Z"),
        allow_key_reuse,
    }
}

fn cert_der(bundle: &Bundle, rel: &str) -> Vec<u8> {
    let pem = read_artifact(bundle, rel).unwrap();
    pem_decode_all(std::str::from_utf8(&pem).unwrap())
        .unwrap()
        .into_iter()
        .find(|(label, _)| label == "CERTIFICATE")
        .unwrap()
        .1
}

fn permitted_dns(der: &[u8]) -> Vec<String> {
    use x509_parser::extensions::{GeneralName, ParsedExtension};
    let (_, cert) = x509_parser::prelude::parse_x509_certificate(der).unwrap();
    let mut out = Vec::new();
    for ext in cert.tbs_certificate.extensions() {
        if let ParsedExtension::NameConstraints(nc) = ext.parsed_extension() {
            for subtree in nc.permitted_subtrees.iter().flatten() {
                if let GeneralName::DNSName(name) = &subtree.base {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

#[test]
fn renewal_reissues_every_issuer_certificate_on_the_same_key() {
    let tmp = TempDir::new("same-key");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("web");
    let renewed_dir = tmp.path().join("web-r2");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);

    let manifest =
        engine::renew_issuer_set(&renew_request(&issuer_dir, &root_dir, true), &renewed_dir)
            .unwrap();
    let old = load_bundle(&issuer_dir).unwrap();
    let new = load_bundle(&renewed_dir).unwrap();

    // The trace: revision r2 of the same generation, naming the
    // bundle it renews.
    assert_eq!(manifest.revision, 2);
    assert_eq!(
        manifest.predecessor.as_deref(),
        Some(old.manifest.bundle_id.as_str())
    );
    assert_eq!(manifest.generation, old.manifest.generation);
    assert_ne!(manifest.bundle_id, old.manifest.bundle_id);
    assert_eq!(manifest.purpose, old.manifest.purpose);
    assert_eq!(manifest.key_location, "bundle-private");
    // A bundle that renews nothing keeps the original JSON shape.
    let old_json = std::fs::read_to_string(issuer_dir.join("manifest.json")).unwrap();
    assert!(!old_json.contains("\"revision\""));
    assert!(!old_json.contains("\"predecessor\""));

    assert_eq!(
        new.manifest.certificates.len(),
        old.manifest.certificates.len()
    );
    for before in &old.manifest.certificates {
        let after = new
            .manifest
            .certificates
            .iter()
            .find(|r| r.cert_path == before.cert_path)
            .unwrap_or_else(|| panic!("{} missing from the renewal", before.cert_path));
        let old_der = cert_der(&old, &before.cert_path);
        let new_der = cert_der(&new, &after.cert_path);
        assert_eq!(
            fleet_cert::dns::spki_der(&new_der).unwrap(),
            fleet_cert::dns::spki_der(&old_der).unwrap(),
            "{}: renewal must keep the key",
            before.cert_path
        );
        assert_eq!(after.subject_dn, before.subject_dn);
        assert_eq!(after.issuer_dn, before.issuer_dn);
        assert_eq!(after.ski_hex, before.ski_hex);
        assert_eq!(after.signer_algorithm, before.signer_algorithm);
        assert_eq!(after.primary, before.primary);
        assert_ne!(
            after.serial_hex, before.serial_hex,
            "a renewal gets a new serial"
        );
        assert_ne!(after.fingerprint_sha256, before.fingerprint_sha256);
        assert_eq!(after.not_before, ts("2027-01-01T00:00:00Z"));
        assert_eq!(after.not_after, ts("2032-01-01T00:00:00Z"));
        assert!(after.subject_dn.contains("OU=Web Services"));
        assert_eq!(permitted_dns(&new_der), vec!["example.test".to_string()]);
        // The key file moved over unchanged.
        let key = before.key_path.as_deref().unwrap();
        assert_eq!(after.key_path.as_deref(), Some(key));
        assert_eq!(
            read_artifact(&new, key).unwrap(),
            read_artifact(&old, key).unwrap()
        );
    }

    // Every renewed issuer still chains to its root: issue one leaf
    // per algorithm from the renewed set with the copied keys and
    // validate it inside the new window.
    let root = load_bundle(&root_dir).unwrap();
    for algo in ALGOS {
        let leaf_dir = tmp.path().join(format!("leaf-{}", algo.name()));
        engine::issue_leaf(
            &LeafIssueRequest {
                issuer_bundle: renewed_dir.clone(),
                issuer_signer: SignerSource {
                    key_dir: renewed_dir.join("private/keys"),
                },
                profile: "server".into(),
                name: format!("www-{}", algo.name()),
                common_name: None,
                dns_names: vec!["www.example.test".into()],
                ip_addresses: vec![],
                csr: None,
                key_algorithm: Some(algo),
                issuer_algorithm: Some(algo),
                issuer_partition: None,
                not_before: ts("2027-02-01T00:00:00Z"),
                not_after: ts("2027-05-01T00:00:00Z"),
                private_store: None,
                key_usage_override: Vec::new(),
                extended_key_usage_override: Vec::new(),
            },
            &leaf_dir,
        )
        .unwrap();
        let leaf = load_bundle(&leaf_dir).unwrap();
        let report = engine::validate_leaf(
            &leaf,
            &[&new, &root],
            TrustSelection::All,
            ts("2027-03-01T00:00:00Z"),
        )
        .unwrap();
        assert!(
            report.valid,
            "{} leaf from the renewed set must validate: {:?}",
            algo.name(),
            report.checks.iter().filter(|c| !c.ok).collect::<Vec<_>>()
        );
    }

    // Renewing the renewal moves the revision on and points at r2.
    let third_dir = tmp.path().join("web-r3");
    let third = engine::renew_issuer_set(&renew_request(&renewed_dir, &root_dir, true), &third_dir)
        .unwrap();
    assert_eq!(third.revision, 3);
    assert_eq!(
        third.predecessor.as_deref(),
        Some(manifest.bundle_id.as_str())
    );
    assert_eq!(third.generation, old.manifest.generation);
}

#[test]
fn renewal_needs_the_key_reuse_opt_in() {
    let tmp = TempDir::new("opt-in");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("web");
    let out = tmp.path().join("web-r2");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);
    let err = engine::renew_issuer_set(&renew_request(&issuer_dir, &root_dir, false), &out)
        .unwrap_err()
        .to_string();
    assert!(err.contains("--allow-key-reuse"), "{err}");
    assert!(!out.join("manifest.json").exists());
}

#[test]
fn renewal_refuses_a_root_set_the_issuers_do_not_chain_to() {
    let tmp = TempDir::new("foreign-root");
    let root_dir = tmp.path().join("roots");
    let other_root = tmp.path().join("other-roots");
    let issuer_dir = tmp.path().join("web");
    let out = tmp.path().join("web-r2");
    make_roots(&root_dir);
    make_roots(&other_root);
    make_issuers(&root_dir, &issuer_dir);
    let err = engine::renew_issuer_set(&renew_request(&issuer_dir, &other_root, true), &out)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not the root set"), "{err}");
    assert!(!out.join("manifest.json").exists());
}

#[test]
fn the_cli_renews_and_inspect_shows_the_revision() {
    let tmp = TempDir::new("cli");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("web");
    let out = tmp.path().join("web-r2");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);
    let args = |extra: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = [
            "issuer",
            "renew",
            "--issuer",
            issuer_dir.to_str().unwrap(),
            "--root",
            root_dir.to_str().unwrap(),
            "--root-key-dir",
            root_dir.join("private/keys").to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--not-before",
            "2027-01-01T00:00:00Z",
            "--valid-for",
            "2y",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        v.extend(extra.iter().map(|s| s.to_string()));
        v
    };
    // Without the opt-in the CLI refuses and writes nothing.
    assert_ne!(fleet_cert::cli::run(&args(&[])), 0);
    assert!(!out.join("manifest.json").exists());
    assert_eq!(fleet_cert::cli::run(&args(&["--allow-key-reuse"])), 0);
    let renewed = load_bundle(&out).unwrap();
    assert_eq!(renewed.manifest.revision, 2);
    let json = std::fs::read_to_string(out.join("manifest.json")).unwrap();
    assert!(json.contains("\"revision\": 2"), "{json}");
    assert!(json.contains("\"predecessor\""), "{json}");
}

fn server_leaf(
    issuer: &Path,
    out: &Path,
    algo: AlgorithmId,
    csr: Option<PathBuf>,
    profile: &str,
    dns: &str,
    ip: Option<&str>,
) {
    engine::issue_leaf(
        &LeafIssueRequest {
            issuer_bundle: issuer.to_path_buf(),
            issuer_signer: SignerSource {
                key_dir: issuer.join("private/keys"),
            },
            profile: profile.into(),
            name: "svc".into(),
            common_name: None,
            dns_names: vec![dns.into()],
            ip_addresses: ip.iter().map(|s| s.parse().unwrap()).collect(),
            csr,
            key_algorithm: Some(algo),
            issuer_algorithm: Some(algo),
            issuer_partition: Some("b".into()),
            not_before: ts("2026-02-01T00:00:00Z"),
            not_after: ts("2026-05-01T00:00:00Z"),
            private_store: None,
            key_usage_override: Vec::new(),
            extended_key_usage_override: Vec::new(),
        },
        out,
    )
    .unwrap();
}

fn leaf_renew_request(leaf: &Path, issuer: &Path, allow_key_reuse: bool) -> LeafRenewRequest {
    LeafRenewRequest {
        leaf_bundle: leaf.to_path_buf(),
        issuer_bundle: issuer.to_path_buf(),
        issuer_signer: SignerSource {
            key_dir: issuer.join("private/keys"),
        },
        not_before: ts("2026-04-15T00:00:00Z"),
        not_after: ts("2026-07-14T00:00:00Z"),
        allow_key_reuse,
    }
}

fn sans(der: &[u8]) -> Vec<String> {
    use x509_parser::extensions::{GeneralName, ParsedExtension};
    let (_, cert) = x509_parser::prelude::parse_x509_certificate(der).unwrap();
    let mut out = Vec::new();
    for ext in cert.tbs_certificate.extensions() {
        if let ParsedExtension::SubjectAlternativeName(san) = ext.parsed_extension() {
            for name in &san.general_names {
                match name {
                    GeneralName::DNSName(d) => out.push(format!("dns:{d}")),
                    GeneralName::IPAddress(b) => out.push(format!("ip:{b:?}")),
                    other => out.push(format!("{other:?}")),
                }
            }
        }
    }
    out
}

#[test]
fn leaf_renewal_keeps_the_key_names_and_slot_and_chains() {
    let tmp = TempDir::new("leaf");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("web");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);
    let root = load_bundle(&root_dir).unwrap();
    for algo in ALGOS {
        let leaf_dir = tmp.path().join(format!("leaf-{}", algo.name()));
        let renewed_dir = tmp.path().join(format!("leaf-{}-r2", algo.name()));
        server_leaf(
            &issuer_dir,
            &leaf_dir,
            algo,
            None,
            "server",
            "www.example.test",
            None,
        );
        let manifest = engine::renew_leaf(
            &leaf_renew_request(&leaf_dir, &issuer_dir, true),
            &renewed_dir,
        )
        .unwrap();
        let old = load_bundle(&leaf_dir).unwrap();
        let new = load_bundle(&renewed_dir).unwrap();
        assert_eq!(manifest.revision, 2);
        assert_eq!(
            manifest.predecessor.as_deref(),
            Some(old.manifest.bundle_id.as_str())
        );
        assert_eq!(manifest.purpose.as_deref(), Some("server"));
        let (before, after) = (&old.manifest.certificates[0], &new.manifest.certificates[0]);
        let old_der = cert_der(&old, &before.cert_path);
        let new_der = cert_der(&new, &after.cert_path);
        assert_eq!(
            fleet_cert::dns::spki_der(&new_der).unwrap(),
            fleet_cert::dns::spki_der(&old_der).unwrap(),
            "{}: renewal must keep the leaf key",
            algo.name()
        );
        assert_eq!(after.subject_dn, before.subject_dn);
        assert_eq!(
            after.aki_hex, before.aki_hex,
            "signed by the same issuer key"
        );
        assert_eq!(after.partition, "b");
        assert_ne!(after.serial_hex, before.serial_hex);
        assert_eq!(after.not_before, ts("2026-04-15T00:00:00Z"));
        assert_eq!(sans(&new_der), sans(&old_der));
        let key = before.key_path.as_deref().unwrap();
        assert_eq!(
            read_artifact(&new, key).unwrap(),
            read_artifact(&old, key).unwrap()
        );
        let report = engine::validate_leaf(
            &new,
            &[&load_bundle(&issuer_dir).unwrap(), &root],
            TrustSelection::All,
            ts("2026-06-01T00:00:00Z"),
        )
        .unwrap();
        assert!(
            report.valid,
            "{} renewed leaf must validate: {:?}",
            algo.name(),
            report.checks.iter().filter(|c| !c.ok).collect::<Vec<_>>()
        );
    }

    // The same leaf renews from a renewal of its issuer set too: the
    // issuer key is the same, only the issuer certificate is new.
    let renewed_issuers = tmp.path().join("web-r2");
    engine::renew_issuer_set(
        &renew_request(&issuer_dir, &root_dir, true),
        &renewed_issuers,
    )
    .unwrap();
    let leaf_dir = tmp.path().join("leaf-p256");
    let out = tmp.path().join("leaf-p256-from-r2");
    let mut req = leaf_renew_request(&leaf_dir, &renewed_issuers, true);
    req.not_before = ts("2027-02-01T00:00:00Z");
    req.not_after = ts("2027-05-01T00:00:00Z");
    engine::renew_leaf(&req, &out).unwrap();
    let report = engine::validate_leaf(
        &load_bundle(&out).unwrap(),
        &[&load_bundle(&renewed_issuers).unwrap(), &root],
        TrustSelection::All,
        ts("2027-03-01T00:00:00Z"),
    )
    .unwrap();
    assert!(report.valid, "{:?}", report.checks);
}

#[test]
fn leaf_renewal_refuses_without_opt_in_or_from_another_issuer_key() {
    let tmp = TempDir::new("leaf-refuse");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("web");
    let other_issuers = tmp.path().join("web-other");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);
    make_issuers(&root_dir, &other_issuers);
    let leaf_dir = tmp.path().join("leaf");
    server_leaf(
        &issuer_dir,
        &leaf_dir,
        AlgorithmId::P256,
        None,
        "server",
        "www.example.test",
        None,
    );

    let out = tmp.path().join("out-a");
    let err = engine::renew_leaf(&leaf_renew_request(&leaf_dir, &issuer_dir, false), &out)
        .unwrap_err()
        .to_string();
    assert!(err.contains("--allow-key-reuse"), "{err}");
    assert!(!out.join("manifest.json").exists());

    // A fresh issuer set has its own keys: the leaf's issuer key is
    // not there, so renewal refuses rather than re-parenting the leaf.
    let out = tmp.path().join("out-b");
    let err = engine::renew_leaf(&leaf_renew_request(&leaf_dir, &other_issuers, true), &out)
        .unwrap_err()
        .to_string();
    assert!(err.contains("different"), "{err}");
    assert!(!out.join("manifest.json").exists());
}

#[test]
fn a_csr_issued_broker_leaf_renews_without_its_private_key() {
    let tmp = TempDir::new("leaf-csr");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("general");
    make_roots(&root_dir);
    engine::create_issuer_set(
        &IssuerCreateRequest {
            root_bundle: root_dir.clone(),
            root_signer: SignerSource {
                key_dir: root_dir.join("private/keys"),
            },
            name: "Base".into(),
            purpose: IssuerPurpose::General,
            ou: None,
            slots: vec![
                (AlgorithmId::P256, "a".into()),
                (AlgorithmId::P256, "b".into()),
            ],
            cross_signing: CrossSigningMode::Both,
            not_before: ts("2026-01-01T00:00:00Z"),
            not_after: ts("2031-01-01T00:00:00Z"),
            allow_legacy_root_strength: false,
            permitted_dns: vec![],
            private_store: None,
        },
        &issuer_dir,
    )
    .unwrap();
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let csr = rcgen::CertificateParams::new(vec!["ignored.example".to_string()])
        .unwrap()
        .serialize_request(&key)
        .unwrap();
    let csr_path = tmp.path().join("broker.csr.pem");
    std::fs::write(&csr_path, csr.pem().unwrap()).unwrap();
    let leaf_dir = tmp.path().join("broker");
    server_leaf(
        &issuer_dir,
        &leaf_dir,
        AlgorithmId::P256,
        Some(csr_path),
        "broker-server",
        "queue-broker.fleet.internal",
        Some("100.99.113.103"),
    );
    let out = tmp.path().join("broker-r2");
    let manifest =
        engine::renew_leaf(&leaf_renew_request(&leaf_dir, &issuer_dir, true), &out).unwrap();
    assert_eq!(manifest.key_location, "host-local");
    assert!(manifest.files.iter().all(|f| f.visibility != "private"));
    let new = load_bundle(&out).unwrap();
    let der = cert_der(&new, &new.manifest.certificates[0].cert_path);
    // Oracle: the host's own key pair, which never left this test.
    let spki = fleet_cert::dns::spki_der(&der).unwrap();
    assert!(spki.ends_with(key.public_key_raw()));
    assert!(sans(&der).contains(&"dns:queue-broker.fleet.internal".to_string()));
    assert!(sans(&der).iter().any(|s| s.starts_with("ip:")));
}

fn rotate_request(issuer: &Path, root: &Path) -> IssuerRotateRequest {
    IssuerRotateRequest {
        issuer_bundle: issuer.to_path_buf(),
        root_bundle: root.to_path_buf(),
        root_signer: SignerSource {
            key_dir: root.join("private/keys"),
        },
        not_before: ts("2027-01-01T00:00:00Z"),
        not_after: ts("2032-01-01T00:00:00Z"),
        allow_legacy_root_strength: false,
        private_store: None,
        overlap_root_bundle: None,
        overlap_root_signer: None,
    }
}

#[test]
fn rotation_replaces_every_issuer_key_in_the_next_generation() {
    let tmp = TempDir::new("rotate");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("web");
    let rotated_dir = tmp.path().join("web-g2");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);
    let manifest =
        engine::rotate_issuer_set(&rotate_request(&issuer_dir, &root_dir), &rotated_dir).unwrap();
    let old = load_bundle(&issuer_dir).unwrap();
    let new = load_bundle(&rotated_dir).unwrap();

    // The trace: the next key generation, revision 1, naming the set
    // it replaces; the shape of the set is kept.
    assert_eq!(manifest.generation, old.manifest.generation + 1);
    assert_eq!(manifest.revision, 1);
    assert_eq!(
        manifest.predecessor.as_deref(),
        Some(old.manifest.bundle_id.as_str())
    );
    assert_eq!(manifest.name, old.manifest.name);
    assert_eq!(manifest.purpose, old.manifest.purpose);
    assert_eq!(manifest.cross_signing, old.manifest.cross_signing);
    assert_eq!(
        new.manifest.certificates.len(),
        old.manifest.certificates.len()
    );
    for before in &old.manifest.certificates {
        let after = new
            .manifest
            .certificates
            .iter()
            .find(|r| r.cert_path == before.cert_path)
            .unwrap_or_else(|| panic!("{} missing from the rotation", before.cert_path));
        let old_der = cert_der(&old, &before.cert_path);
        let new_der = cert_der(&new, &after.cert_path);
        assert_ne!(
            fleet_cert::dns::spki_der(&new_der).unwrap(),
            fleet_cert::dns::spki_der(&old_der).unwrap(),
            "{}: rotation must replace the key",
            before.cert_path
        );
        assert_eq!(after.subject_dn, before.subject_dn.replace(" G1", " G2"));
        assert_ne!(after.subject_dn, before.subject_dn);
        assert_eq!(after.partition, before.partition);
        assert_eq!(after.signer_algorithm, before.signer_algorithm);
        assert_eq!(after.primary, before.primary);
        assert_eq!(permitted_dns(&new_der), vec!["example.test".to_string()]);
        let (old_key, new_key) = (
            before.key_path.as_deref().unwrap(),
            after.key_path.as_deref().unwrap(),
        );
        assert_ne!(
            read_artifact(&new, new_key).unwrap(),
            read_artifact(&old, old_key).unwrap()
        );
    }

    // The rotated set issues leaves that chain to the same root; a
    // leaf from the old generation cannot be renewed from it, since
    // its issuer key is gone from the new set.
    let root = load_bundle(&root_dir).unwrap();
    let leaf_dir = tmp.path().join("leaf-g2");
    let mut req = LeafIssueRequest {
        issuer_bundle: rotated_dir.clone(),
        issuer_signer: SignerSource {
            key_dir: rotated_dir.join("private/keys"),
        },
        profile: "server".into(),
        name: "svc".into(),
        common_name: None,
        dns_names: vec!["www.example.test".into()],
        ip_addresses: vec![],
        csr: None,
        key_algorithm: None,
        issuer_algorithm: None,
        issuer_partition: None,
        not_before: ts("2027-02-01T00:00:00Z"),
        not_after: ts("2027-05-01T00:00:00Z"),
        private_store: None,
        key_usage_override: Vec::new(),
        extended_key_usage_override: Vec::new(),
    };
    engine::issue_leaf(&req, &leaf_dir).unwrap();
    let report = engine::validate_leaf(
        &load_bundle(&leaf_dir).unwrap(),
        &[&new, &root],
        TrustSelection::All,
        ts("2027-03-01T00:00:00Z"),
    )
    .unwrap();
    assert!(report.valid, "{:?}", report.checks);
    let old_leaf = tmp.path().join("leaf-g1");
    req.issuer_bundle = issuer_dir.clone();
    req.issuer_signer = SignerSource {
        key_dir: issuer_dir.join("private/keys"),
    };
    req.not_before = ts("2026-02-01T00:00:00Z");
    req.not_after = ts("2026-05-01T00:00:00Z");
    engine::issue_leaf(&req, &old_leaf).unwrap();
    let err = engine::renew_leaf(
        &leaf_renew_request(&old_leaf, &rotated_dir, true),
        &tmp.path().join("leaf-g1-r2"),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("different"), "{err}");

    // Rotating again moves on to g3 and traces to g2.
    let third = engine::rotate_issuer_set(
        &rotate_request(&rotated_dir, &root_dir),
        &tmp.path().join("web-g3"),
    )
    .unwrap();
    assert_eq!(third.generation, old.manifest.generation + 2);
    assert_eq!(
        third.predecessor.as_deref(),
        Some(manifest.bundle_id.as_str())
    );
}

#[test]
fn rotation_refuses_a_root_set_the_issuers_do_not_chain_to() {
    let tmp = TempDir::new("rotate-foreign");
    let root_dir = tmp.path().join("roots");
    let other_root = tmp.path().join("other-roots");
    let issuer_dir = tmp.path().join("web");
    let out = tmp.path().join("web-g2");
    make_roots(&root_dir);
    make_roots(&other_root);
    make_issuers(&root_dir, &issuer_dir);
    let err = engine::rotate_issuer_set(&rotate_request(&issuer_dir, &other_root), &out)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not the root set"), "{err}");
    assert!(!out.join("manifest.json").exists());
}

fn leaf_rotate_request(leaf: &Path, issuer: &Path, csr: Option<PathBuf>) -> LeafRotateRequest {
    LeafRotateRequest {
        leaf_bundle: leaf.to_path_buf(),
        issuer_bundle: issuer.to_path_buf(),
        issuer_signer: SignerSource {
            key_dir: issuer.join("private/keys"),
        },
        not_before: ts("2027-04-15T00:00:00Z"),
        not_after: ts("2027-07-14T00:00:00Z"),
        csr,
        private_store: None,
    }
}

#[test]
fn leaf_rotation_gives_a_new_key_in_the_next_generation() {
    let tmp = TempDir::new("leaf-rotate");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("web");
    let rotated_dir = tmp.path().join("web-g2");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);
    engine::rotate_issuer_set(&rotate_request(&issuer_dir, &root_dir), &rotated_dir).unwrap();
    let root = load_bundle(&root_dir).unwrap();
    for algo in ALGOS {
        let leaf_dir = tmp.path().join(format!("leaf-{}", algo.name()));
        server_leaf(
            &issuer_dir,
            &leaf_dir,
            algo,
            None,
            "server",
            "www.example.test",
            None,
        );
        let old = load_bundle(&leaf_dir).unwrap();
        let before = &old.manifest.certificates[0];
        let old_der = cert_der(&old, &before.cert_path);
        // The same issuer set, and then the rotated one.
        for (issuer, tag) in [(&issuer_dir, "same"), (&rotated_dir, "rotated")] {
            let out = tmp.path().join(format!("leaf-{}-{tag}", algo.name()));
            let manifest =
                engine::rotate_leaf(&leaf_rotate_request(&leaf_dir, issuer, None), &out).unwrap();
            let new = load_bundle(&out).unwrap();
            let issuer_bundle = load_bundle(issuer).unwrap();
            assert_eq!(manifest.generation, 2, "{tag}");
            assert_eq!(manifest.revision, 1, "{tag}");
            assert_eq!(
                manifest.predecessor.as_deref(),
                Some(old.manifest.bundle_id.as_str())
            );
            assert_eq!(manifest.purpose.as_deref(), Some("server"));
            let after = &new.manifest.certificates[0];
            let new_der = cert_der(&new, &after.cert_path);
            assert_ne!(
                fleet_cert::dns::spki_der(&new_der).unwrap(),
                fleet_cert::dns::spki_der(&old_der).unwrap(),
                "{} {tag}: rotation must replace the leaf key",
                algo.name()
            );
            assert_eq!(after.algorithm, before.algorithm);
            assert_eq!(after.subject_dn, before.subject_dn);
            assert_eq!(after.partition, "b");
            assert_eq!(sans(&new_der), sans(&old_der));
            let key = after.key_path.as_deref().unwrap();
            assert_ne!(
                read_artifact(&new, key).unwrap(),
                read_artifact(&old, before.key_path.as_deref().unwrap()).unwrap()
            );
            let report = engine::validate_leaf(
                &new,
                &[&issuer_bundle, &root],
                TrustSelection::All,
                ts("2027-06-01T00:00:00Z"),
            )
            .unwrap();
            assert!(
                report.valid,
                "{} {tag} rotated leaf must validate: {:?}",
                algo.name(),
                report.checks.iter().filter(|c| !c.ok).collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn a_csr_issued_leaf_rotates_only_from_a_csr_with_a_new_key() {
    let tmp = TempDir::new("leaf-rotate-csr");
    let root_dir = tmp.path().join("roots");
    let issuer_dir = tmp.path().join("general");
    make_roots(&root_dir);
    engine::create_issuer_set(
        &IssuerCreateRequest {
            root_bundle: root_dir.clone(),
            root_signer: SignerSource {
                key_dir: root_dir.join("private/keys"),
            },
            name: "Base".into(),
            purpose: IssuerPurpose::General,
            ou: None,
            slots: vec![
                (AlgorithmId::P256, "a".into()),
                (AlgorithmId::P256, "b".into()),
            ],
            cross_signing: CrossSigningMode::Both,
            not_before: ts("2026-01-01T00:00:00Z"),
            not_after: ts("2031-01-01T00:00:00Z"),
            allow_legacy_root_strength: false,
            permitted_dns: vec![],
            private_store: None,
        },
        &issuer_dir,
    )
    .unwrap();
    let csr_for = |key: &rcgen::KeyPair, file: &str| {
        let csr = rcgen::CertificateParams::new(vec!["ignored.example".to_string()])
            .unwrap()
            .serialize_request(key)
            .unwrap();
        let path = tmp.path().join(file);
        std::fs::write(&path, csr.pem().unwrap()).unwrap();
        path
    };
    let old_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let old_csr = csr_for(&old_key, "old.csr.pem");
    let leaf_dir = tmp.path().join("broker");
    server_leaf(
        &issuer_dir,
        &leaf_dir,
        AlgorithmId::P256,
        Some(old_csr.clone()),
        "broker-server",
        "queue-broker.fleet.internal",
        Some("100.99.113.103"),
    );
    let err = engine::rotate_leaf(
        &leaf_rotate_request(&leaf_dir, &issuer_dir, None),
        &tmp.path().join("no-csr"),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("CSR"), "{err}");
    let err = engine::rotate_leaf(
        &leaf_rotate_request(&leaf_dir, &issuer_dir, Some(old_csr)),
        &tmp.path().join("same-key"),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("new key"), "{err}");
    assert!(!tmp.path().join("same-key").exists());

    let new_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let out = tmp.path().join("broker-g2");
    let manifest = engine::rotate_leaf(
        &leaf_rotate_request(
            &leaf_dir,
            &issuer_dir,
            Some(csr_for(&new_key, "new.csr.pem")),
        ),
        &out,
    )
    .unwrap();
    assert_eq!(manifest.generation, 2);
    assert_eq!(manifest.key_location, "host-local");
    assert!(manifest.files.iter().all(|f| f.visibility != "private"));
    let new = load_bundle(&out).unwrap();
    let der = cert_der(&new, &new.manifest.certificates[0].cert_path);
    // Oracle: the host's new key pair, which never left this test.
    assert!(
        fleet_cert::dns::spki_der(&der)
            .unwrap()
            .ends_with(new_key.public_key_raw())
    );
    assert!(sans(&der).contains(&"dns:queue-broker.fleet.internal".to_string()));
    assert!(sans(&der).iter().any(|s| s.starts_with("ip:")));
}

fn root_renew_request(root: &Path, allow_key_reuse: bool) -> RootRenewRequest {
    RootRenewRequest {
        root_bundle: root.to_path_buf(),
        root_signer: SignerSource {
            key_dir: root.join("private/keys"),
        },
        not_before: ts("2026-01-15T00:00:00Z"),
        not_after: ts("2048-01-01T00:00:00Z"),
        allow_key_reuse,
    }
}

fn root_rotate_request(root: &Path) -> RootRotateRequest {
    RootRotateRequest {
        root_bundle: root.to_path_buf(),
        not_before: ts("2027-01-01T00:00:00Z"),
        not_after: ts("2047-01-01T00:00:00Z"),
        allow_legacy_root_strength: false,
        private_store: None,
    }
}

fn roles(bundle: &Bundle, role: &str) -> usize {
    bundle
        .manifest
        .certificates
        .iter()
        .filter(|r| r.role == role)
        .count()
}

#[test]
fn root_renewal_keeps_the_keys_and_still_anchors_the_issuers() {
    let tmp = TempDir::new("root-renew");
    let root_dir = tmp.path().join("roots");
    let renewed_dir = tmp.path().join("roots-r2");
    let issuer_dir = tmp.path().join("web");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);

    let err = engine::renew_root_set(&root_renew_request(&root_dir, false), &renewed_dir)
        .unwrap_err()
        .to_string();
    assert!(err.contains("--allow-key-reuse"), "{err}");
    assert!(!renewed_dir.exists());

    let manifest =
        engine::renew_root_set(&root_renew_request(&root_dir, true), &renewed_dir).unwrap();
    let old = load_bundle(&root_dir).unwrap();
    let new = load_bundle(&renewed_dir).unwrap();
    assert_eq!(manifest.revision, 2);
    assert_eq!(manifest.generation, old.manifest.generation);
    assert_eq!(
        manifest.predecessor.as_deref(),
        Some(old.manifest.bundle_id.as_str())
    );
    assert_ne!(manifest.bundle_id, old.manifest.bundle_id);
    assert_eq!(roles(&new, "root"), ALGOS.len());
    assert_eq!(roles(&new, "root-cross"), roles(&old, "root-cross"));
    assert!(roles(&new, "root-cross") > 0);
    for before in old.manifest.certificates.iter() {
        let after = new
            .manifest
            .certificates
            .iter()
            .find(|r| r.cert_path == before.cert_path)
            .expect("every certificate is reissued at its path");
        let (old_der, new_der) = (
            cert_der(&old, &before.cert_path),
            cert_der(&new, &after.cert_path),
        );
        assert_eq!(
            fleet_cert::dns::spki_der(&new_der).unwrap(),
            fleet_cert::dns::spki_der(&old_der).unwrap(),
            "{}: renewal must keep the key",
            before.cert_path
        );
        assert_eq!(after.subject_dn, before.subject_dn);
        assert_eq!(after.signer_algorithm, before.signer_algorithm);
        assert_ne!(after.serial_hex, before.serial_hex);
        assert_eq!(after.not_before, ts("2026-01-15T00:00:00Z"));
        assert_eq!(after.not_after, ts("2048-01-01T00:00:00Z"));
        if let Some(key) = before.key_path.as_deref() {
            assert_eq!(
                read_artifact(&new, key).unwrap(),
                read_artifact(&old, key).unwrap()
            );
        }
    }
    let checks = engine::validate_root_bundle(&renewed_dir).unwrap();
    assert!(
        checks.iter().all(|c| c.ok),
        "{:?}",
        checks.iter().filter(|c| !c.ok).collect::<Vec<_>>()
    );

    // The issuer set made under the predecessor validates against the
    // renewed roots, and can itself be renewed from them.
    let leaf_dir = tmp.path().join("leaf");
    server_leaf(
        &issuer_dir,
        &leaf_dir,
        AlgorithmId::P256,
        None,
        "server",
        "www.example.test",
        None,
    );
    for trust in [TrustSelection::All, TrustSelection::Classical] {
        let report = engine::validate_leaf(
            &load_bundle(&leaf_dir).unwrap(),
            &[&load_bundle(&issuer_dir).unwrap(), &new],
            trust,
            ts("2026-03-01T00:00:00Z"),
        )
        .unwrap();
        assert!(report.valid, "{:?}", report.checks);
    }
    let renewed_issuers = engine::renew_issuer_set(
        &renew_request(&issuer_dir, &renewed_dir, true),
        &tmp.path().join("web-r2"),
    )
    .unwrap();
    assert_eq!(
        renewed_issuers.parent.as_ref().unwrap().bundle_id,
        manifest.bundle_id
    );

    // And a second renewal moves on to r3.
    let third = engine::renew_root_set(
        &root_renew_request(&renewed_dir, true),
        &tmp.path().join("roots-r3"),
    )
    .unwrap();
    assert_eq!(third.revision, 3);
    assert_eq!(
        third.predecessor.as_deref(),
        Some(manifest.bundle_id.as_str())
    );
}

#[test]
fn root_rotation_makes_new_keys_in_the_next_generation() {
    let tmp = TempDir::new("root-rotate");
    let root_dir = tmp.path().join("roots");
    let rotated_dir = tmp.path().join("roots-g2");
    let issuer_dir = tmp.path().join("web");
    make_roots(&root_dir);
    make_issuers(&root_dir, &issuer_dir);
    let manifest = engine::rotate_root_set(&root_rotate_request(&root_dir), &rotated_dir).unwrap();
    let old = load_bundle(&root_dir).unwrap();
    let new = load_bundle(&rotated_dir).unwrap();
    assert_eq!(manifest.generation, old.manifest.generation + 1);
    assert_eq!(manifest.revision, 1);
    assert_eq!(
        manifest.predecessor.as_deref(),
        Some(old.manifest.bundle_id.as_str())
    );
    assert_eq!(manifest.cross_signing, old.manifest.cross_signing);
    assert_eq!(roles(&new, "root"), ALGOS.len());
    assert_eq!(roles(&new, "root-cross"), roles(&old, "root-cross"));
    for algo in ALGOS {
        let find = |b: &Bundle| {
            b.manifest
                .certificates
                .iter()
                .find(|r| r.role == "root" && r.algorithm == algo)
                .cloned()
                .unwrap()
        };
        let (before, after) = (find(&old), find(&new));
        assert!(before.subject_dn.ends_with(" G1"), "{}", before.subject_dn);
        assert!(after.subject_dn.ends_with(" G2"), "{}", after.subject_dn);
        assert_eq!(after.partition, before.partition);
        assert_ne!(
            fleet_cert::dns::spki_der(&cert_der(&new, &after.cert_path)).unwrap(),
            fleet_cert::dns::spki_der(&cert_der(&old, &before.cert_path)).unwrap(),
            "{}: rotation must replace the root key",
            algo.name()
        );
    }
    let checks = engine::validate_root_bundle(&rotated_dir).unwrap();
    assert!(checks.iter().all(|c| c.ok), "{checks:?}");

    // The old issuer set does not chain to the new roots.
    let err = engine::renew_issuer_set(
        &renew_request(&issuer_dir, &rotated_dir, true),
        &tmp.path().join("web-r2"),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("not the root set"), "{err}");

    // A new issuer set under the rotated roots issues valid leaves.
    let new_issuers = tmp.path().join("web-g2");
    make_issuers(&rotated_dir, &new_issuers);
    let leaf_dir = tmp.path().join("leaf");
    engine::issue_leaf(
        &LeafIssueRequest {
            issuer_bundle: new_issuers.clone(),
            issuer_signer: SignerSource {
                key_dir: new_issuers.join("private/keys"),
            },
            profile: "server".into(),
            name: "svc".into(),
            common_name: None,
            dns_names: vec!["www.example.test".into()],
            ip_addresses: vec![],
            csr: None,
            key_algorithm: Some(AlgorithmId::MlDsa44),
            issuer_algorithm: Some(AlgorithmId::MlDsa44),
            issuer_partition: None,
            not_before: ts("2027-02-01T00:00:00Z"),
            not_after: ts("2027-05-01T00:00:00Z"),
            private_store: None,
            key_usage_override: Vec::new(),
            extended_key_usage_override: Vec::new(),
        },
        &leaf_dir,
    )
    .unwrap();
    let leaf = load_bundle(&leaf_dir).unwrap();
    let report = engine::validate_leaf(
        &leaf,
        &[&load_bundle(&new_issuers).unwrap(), &new],
        TrustSelection::Pq,
        ts("2027-03-01T00:00:00Z"),
    )
    .unwrap();
    assert!(report.valid, "{:?}", report.checks);
    // Only the new roots anchor it: the old ones do not.
    let report = engine::validate_leaf(
        &leaf,
        &[&load_bundle(&new_issuers).unwrap(), &old],
        TrustSelection::All,
        ts("2027-03-01T00:00:00Z"),
    )
    .unwrap();
    assert!(!report.valid);
}

fn leaf_2027(issuer: &Path, out: &Path, algo: AlgorithmId) -> Bundle {
    engine::issue_leaf(
        &LeafIssueRequest {
            issuer_bundle: issuer.to_path_buf(),
            issuer_signer: SignerSource {
                key_dir: issuer.join("private/keys"),
            },
            profile: "server".into(),
            name: "svc".into(),
            common_name: None,
            dns_names: vec!["www.example.test".into()],
            ip_addresses: vec![],
            csr: None,
            key_algorithm: Some(algo),
            issuer_algorithm: Some(algo),
            issuer_partition: None,
            not_before: ts("2027-02-01T00:00:00Z"),
            not_after: ts("2027-05-01T00:00:00Z"),
            private_store: None,
            key_usage_override: Vec::new(),
            extended_key_usage_override: Vec::new(),
        },
        out,
    )
    .unwrap();
    load_bundle(out).unwrap()
}

fn valid_at_2027(leaf: &Bundle, pool: &[&Bundle], trust: TrustSelection) -> bool {
    engine::validate_leaf(leaf, pool, trust, ts("2027-03-01T00:00:00Z"))
        .unwrap()
        .valid
}

#[test]
fn a_full_rotation_validates_across_the_overlap() {
    let tmp = TempDir::new("overlap");
    let old_roots_dir = tmp.path().join("roots-g1");
    let new_roots_dir = tmp.path().join("roots-g2");
    let old_web_dir = tmp.path().join("web-g1");
    let new_web_dir = tmp.path().join("web-g2");
    make_roots(&old_roots_dir);
    make_issuers(&old_roots_dir, &old_web_dir);
    engine::rotate_root_set(&root_rotate_request(&old_roots_dir), &new_roots_dir).unwrap();

    // Overlap misuse is refused before anything is written.
    let mut req = rotate_request(&old_web_dir, &old_roots_dir);
    req.overlap_root_bundle = Some(old_roots_dir.clone());
    req.overlap_root_signer = Some(SignerSource {
        key_dir: old_roots_dir.join("private/keys"),
    });
    let err = engine::rotate_issuer_set(&req, &tmp.path().join("bad-1"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("rotation of its root set"), "{err}");
    let mut req = rotate_request(&old_web_dir, &new_roots_dir);
    req.overlap_root_bundle = Some(old_roots_dir.clone());
    let err = engine::rotate_issuer_set(&req, &tmp.path().join("bad-2"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("signer source"), "{err}");
    req.overlap_root_bundle = Some(new_roots_dir.clone());
    req.overlap_root_signer = Some(SignerSource {
        key_dir: new_roots_dir.join("private/keys"),
    });
    let err = engine::rotate_issuer_set(&req, &tmp.path().join("bad-3"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("not the root set"), "{err}");
    for bad in ["bad-1", "bad-2", "bad-3"] {
        assert!(!tmp.path().join(bad).exists());
    }

    // Move the issuer set onto the new roots, with the overlap.
    req.overlap_root_bundle = Some(old_roots_dir.clone());
    req.overlap_root_signer = Some(SignerSource {
        key_dir: old_roots_dir.join("private/keys"),
    });
    let manifest = engine::rotate_issuer_set(&req, &new_web_dir).unwrap();
    let old_roots = load_bundle(&old_roots_dir).unwrap();
    let new_roots = load_bundle(&new_roots_dir).unwrap();
    let old_web = load_bundle(&old_web_dir).unwrap();
    let new_web = load_bundle(&new_web_dir).unwrap();
    assert_eq!(
        manifest.parent.as_ref().unwrap().bundle_id,
        new_roots.manifest.bundle_id
    );
    assert_eq!(
        manifest.predecessor.as_deref(),
        Some(old_web.manifest.bundle_id.as_str())
    );
    let overlaps: Vec<_> = new_web
        .manifest
        .certificates
        .iter()
        .filter(|r| r.role == "issuer-overlap")
        .collect();
    assert_eq!(overlaps.len(), 2 * ALGOS.len(), "one per slot");
    for rec in &overlaps {
        let primary = new_web
            .manifest
            .certificates
            .iter()
            .find(|r| {
                r.role == "issuer"
                    && r.primary
                    && r.algorithm == rec.algorithm
                    && r.partition == rec.partition
            })
            .unwrap();
        assert!(!rec.primary);
        assert_eq!(rec.subject_dn, primary.subject_dn);
        assert_eq!(rec.ski_hex, primary.ski_hex, "the same issuer key");
        let old_root = old_roots
            .manifest
            .certificates
            .iter()
            .find(|r| r.role == "root" && r.algorithm == rec.algorithm)
            .unwrap();
        assert_eq!(rec.aki_hex, old_root.ski_hex, "certified by the old root");
    }

    for algo in ALGOS {
        let old_leaf = leaf_2027(
            &old_web_dir,
            &tmp.path().join(format!("old-{}", algo.name())),
            algo,
        );
        let new_leaf = leaf_2027(
            &new_web_dir,
            &tmp.path().join(format!("new-{}", algo.name())),
            algo,
        );
        // Relying parties on the old roots: both leaves validate.
        assert!(valid_at_2027(
            &old_leaf,
            &[&old_web, &old_roots],
            TrustSelection::All
        ));
        assert!(
            valid_at_2027(&new_leaf, &[&new_web, &old_roots], TrustSelection::All),
            "{}: the new leaf must validate on the old roots through the overlap",
            algo.name()
        );
        // Relying parties already on the new roots.
        assert!(valid_at_2027(
            &new_leaf,
            &[&new_web, &new_roots],
            TrustSelection::All
        ));
        // The old hierarchy does not reach the new roots.
        assert!(!valid_at_2027(
            &old_leaf,
            &[&old_web, &new_roots],
            TrustSelection::All
        ));
    }
    // The PQ-only verifier on the old ML-DSA root accepts the new
    // ML-DSA leaf: the overlap path is all ML-DSA.
    let pq_leaf = load_bundle(&tmp.path().join("new-ml-dsa-44")).unwrap();
    assert!(valid_at_2027(
        &pq_leaf,
        &[&new_web, &old_roots],
        TrustSelection::Pq
    ));

    // Without the overlap, the old roots do not anchor new leaves.
    let plain_dir = tmp.path().join("web-g2-plain");
    let plain =
        engine::rotate_issuer_set(&rotate_request(&old_web_dir, &new_roots_dir), &plain_dir)
            .unwrap();
    assert!(plain.certificates.iter().all(|r| r.role == "issuer"));
    let plain_leaf = leaf_2027(
        &plain_dir,
        &tmp.path().join("plain-leaf"),
        AlgorithmId::P256,
    );
    assert!(!valid_at_2027(
        &plain_leaf,
        &[&load_bundle(&plain_dir).unwrap(), &old_roots],
        TrustSelection::All
    ));

    // Renewing the overlap issuer set from the new roots keeps the
    // overlap certificates as they are.
    let renewed = engine::renew_issuer_set(
        &renew_request(&new_web_dir, &new_roots_dir, true),
        &tmp.path().join("web-g2-r2"),
    )
    .unwrap();
    let mut before: Vec<_> = overlaps
        .iter()
        .map(|r| r.fingerprint_sha256.clone())
        .collect();
    let mut after: Vec<_> = renewed
        .certificates
        .iter()
        .filter(|r| r.role == "issuer-overlap")
        .map(|r| r.fingerprint_sha256.clone())
        .collect();
    before.sort();
    after.sort();
    assert_eq!(before, after);
}
