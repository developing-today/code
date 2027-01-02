#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Bundle sugar (2027-01-02): make-bundle folder+zip, ssh new,
//! intermediate-for naming, cycle/revoke resolution.
//! Oracle: files on disk + exit codes.

use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fleet-cert-bundle-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> i32 {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    fleet_cert::cli::run(&owned)
}

#[test]
fn bundle_sugar_flow() {
    let base = scratch("flow");
    let base_s = base.display().to_string();
    assert_eq!(
        run(&["new-root-bundle", "--name", "Bundle Set", "--base", &base_s]),
        0
    );

    // intermediate-for: canonical secrets name, no fetch.
    assert_eq!(
        run(&[
            "intermediate-for",
            "--set",
            "bundle-set",
            "--name",
            "Base",
            "--algorithm",
            "ml-dsa-44",
            "--base",
            &base_s
        ]),
        0
    );

    // make-bundle http: folder + zip with formats/chains/scripts.
    let out = scratch("out");
    let out_s = out.display().to_string();
    assert_eq!(
        run(&[
            "make-bundle",
            "--kind",
            "http",
            "--issuer",
            "Base",
            "--name",
            "example.com",
            "--dns",
            "example.com",
            "--base",
            &base_s,
            "--out",
            &out_s
        ]),
        0
    );
    let folder = out.join("example-com-http");
    for f in [
        "cert.pem",
        "cert.der",
        "key.pem",
        "key.pk8",
        "chain.pem",
        "fullchain.pem",
        "ca.pem",
        "README.md",
        "install/nginx.conf",
        "install/install.sh",
    ] {
        assert!(folder.join(f).is_file(), "missing {f}");
    }
    assert!(out.join("example-com-http.zip").is_file());

    // ssh new into a dir scope.
    let ssh_dir = scratch("ssh");
    let scope = format!("dir:{}", ssh_dir.display());
    assert_eq!(
        run(&["ssh", "new", "--name", "id_test", "--install", &scope]),
        0
    );
    let public = std::fs::read_to_string(ssh_dir.join("id_test.pub")).unwrap();
    assert!(public.starts_with("ssh-ed25519 "));
    let private = std::fs::read_to_string(ssh_dir.join("id_test")).unwrap();
    assert!(private.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));

    // cycle-intermediate renews Base; revoke-any revokes the leaf.
    assert_eq!(
        run(&[
            "cycle-intermediate",
            "--set",
            "bundle-set",
            "--name",
            "Base",
            "--base",
            &base_s
        ]),
        0
    );
    let leaf = out.join("example-com-leaf");
    assert_eq!(
        run(&[
            "revoke-any",
            "--bundle",
            &leaf.display().to_string(),
            "--reason",
            "superseded"
        ]),
        0
    );
}
