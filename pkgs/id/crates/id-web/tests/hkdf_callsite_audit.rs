//! Guard every first-party HKDF derivation site in `pkgs/id` with an explicit
//! info-label record or a reason the existing derivation needs compatibility
//! review before its output can change.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

fn site_count(line: &str) -> usize {
    [
        concat!("Hkdf", "::<"),
        concat!("Hkdf", " ::"),
        concat!("Hkdf", "::new"),
        concat!("Hkdf", "::extract"),
        concat!("Hkdf", " ::new"),
        concat!("Hkdf", " ::extract"),
        concat!("hkdf", "::<"),
        concat!("hkdf", "("),
        concat!("hkdf", " ("),
        concat!("hk", ".expand("),
        concat!("hkdf", ".expand("),
    ]
    .iter()
    .map(|needle| line.match_indices(needle).count())
    .sum()
}

fn rust_files(path: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            if !matches!(entry.file_name().to_str(), Some("target" | ".git")) {
                rust_files(&path, files)?;
            }
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    Ok(())
}

fn repo_root() -> std::io::Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|path| path.join(".github/test-suite-registry.json").is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "id-web test must run from a code repository",
            )
        })
}

fn legacy_allowlist() -> HashMap<(&'static str, &'static str), usize> {
    HashMap::from([
        (
            (
                "pkgs/id/crates/id-core/src/recovery_codes.rs",
                "// hkdf-audit: legacy=constructor paired with the slot-specific structured info below",
            ),
            1,
        ),
        (
            (
                "pkgs/id/crates/id-core/src/recovery_codes.rs",
                "// hkdf-audit: legacy=RFC 5869 extract-only test oracle pins salt and IKM ordering",
            ),
            1,
        ),
        (
            (
                "pkgs/id/crates/id-web/src/identity.rs",
                "// hkdf-audit: legacy=constructor paired with the two purpose-specific structured info labels below",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/two_party/x3dh.rs",
                "// hkdf-audit: legacy=X3DH nonce output compatibility requires protocol review before relabeling",
            ),
            2,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/message_scheme/ratchet.rs",
                "// hkdf-audit: legacy=nonce purpose is encoded in the salt; changing output needs protocol migration review",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/message_scheme/ratchet.rs",
                "// hkdf-audit: legacy=message-key purpose is encoded in the salt; changing output needs protocol migration review",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/message_scheme/ratchet.rs",
                "// hkdf-audit: legacy=chain purpose is encoded in the salt; changing output needs protocol migration review",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/message_scheme/dcgka.rs",
                "// hkdf-audit: legacy=recipient member-secret purpose is encoded in the salt; changing output needs protocol migration review",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/message_scheme/dcgka.rs",
                "// hkdf-audit: legacy=sender member-secret purpose is encoded in the salt; changing output needs protocol migration review",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/message_scheme/dcgka.rs",
                "// hkdf-audit: legacy=update-secret purpose is encoded in the salt; changing output needs protocol migration review",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/message_scheme/dcgka.rs",
                "// hkdf-audit: legacy=outer-chain purpose is encoded in the salt; changing output needs protocol migration review",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/crypto/hkdf.rs",
                "// hkdf-audit: legacy=public wrapper accepts caller-supplied protocol info; changing its API needs migration review",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/crypto/hkdf.rs",
                "// hkdf-audit: legacy=wrapper preserves its existing optional-info API pending protocol migration",
            ),
            1,
        ),
        (
            (
                "pkgs/id/vendor/p2panda-encryption/src/crypto/hkdf.rs",
                "// hkdf-audit: legacy=baseline test for the wrapper's existing empty-info behavior",
            ),
            1,
        ),
    ])
}

#[test]
fn every_hkdf_derivation_site_has_a_review_record() -> Result<(), Box<dyn std::error::Error>> {
    let root = repo_root()?;
    let id_root = root.join("pkgs/id");
    let mut files = Vec::new();
    rust_files(&id_root, &mut files)?;

    let mut missing = Vec::new();
    let mut legacy_sites = HashMap::new();
    for path in files {
        let source = fs::read_to_string(&path)?;
        let lines: Vec<_> = source.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let count = site_count(line);
            if count == 0 {
                continue;
            }
            let preceding = index
                .checked_sub(1)
                .and_then(|previous| lines.get(previous));
            if count != 1
                || !preceding.is_some_and(|record| {
                    let record = record.trim();
                    record.starts_with("// hkdf-audit: info=")
                        || record.starts_with("// hkdf-audit: legacy=")
                })
            {
                let relative = path.strip_prefix(&root).unwrap_or(&path);
                missing.push(format!("{}:{}: {line}", relative.display(), index + 1));
            } else if let Some(record) = preceding.map(|record| record.trim()) {
                if record.starts_with("// hkdf-audit: legacy=") {
                    let relative = path
                        .strip_prefix(&root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .into_owned();
                    *legacy_sites
                        .entry((relative, record.to_owned()))
                        .or_insert(0usize) += 1;
                }
            }
        }
    }

    assert!(
        missing.is_empty(),
        "each HKDF constructor, extract, expand, or wrapper call must have its own immediately preceding `// hkdf-audit: info=<label>` or `// hkdf-audit: legacy=<compatibility rationale>` record; unreviewed sites:\n{}",
        missing.join("\n")
    );

    let actual_legacy: HashMap<_, _> = legacy_sites
        .into_iter()
        .map(|((path, record), count)| ((path, record), count))
        .collect();
    let expected_legacy: HashMap<_, _> = legacy_allowlist()
        .into_iter()
        .map(|((path, record), count)| ((path.to_owned(), record.to_owned()), count))
        .collect();
    assert_eq!(
        actual_legacy, expected_legacy,
        "legacy HKDF sites are an explicit exception list; adding, removing, or changing one requires updating this allowlist with compatibility evidence"
    );

    Ok(())
}
