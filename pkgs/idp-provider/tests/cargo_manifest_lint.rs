//! Cargo workspace manifest lint vectors (code#24967): virtual
//! roots must set `resolver = "2"`/`"3"` explicitly; member
//! manifests must not define ignored `[profile.*]` / `[patch]`
//! tables.

use idp_provider::cargo_manifest_lint::{ManifestClass, ManifestRule, classify, lint_manifest};

fn rules(manifest: &str) -> Vec<ManifestRule> {
    lint_manifest(manifest)
        .into_iter()
        .map(|f| f.rule)
        .collect()
}

#[test]
fn virtual_root_without_resolver_is_flagged() {
    let m = "[workspace]\nmembers = [\"a\"]\n";
    assert_eq!(classify(m), ManifestClass::VirtualRoot);
    assert_eq!(rules(m), vec![ManifestRule::MissingResolver]);
}

#[test]
fn virtual_root_with_resolver_2_or_3_passes() {
    for v in ["2", "3"] {
        let m = format!("[workspace]\nresolver = \"{v}\"\nmembers = [\"a\"]\n");
        assert!(lint_manifest(&m).is_empty(), "resolver {v} passes");
    }
}

#[test]
fn resolver_1_is_unsupported_and_resolver_in_subtable_does_not_count() {
    let m = "[workspace]\nresolver = \"1\"\n";
    assert_eq!(rules(m), vec![ManifestRule::UnsupportedResolver]);
    // A resolver key under [workspace.metadata] is not the
    // workspace resolver.
    let m2 = "[workspace]\nmembers = []\n[workspace.metadata]\nresolver = \"2\"\n";
    assert_eq!(rules(m2), vec![ManifestRule::MissingResolver]);
}

#[test]
fn member_profile_and_patch_tables_are_flagged() {
    let m = "[package]\nname = \"a\"\n\n[profile.release]\nlto = true\n\n[patch.crates-io]\nfoo = { path = \"../foo\" }\n";
    assert_eq!(classify(m), ManifestClass::Member);
    assert_eq!(
        rules(m),
        vec![
            ManifestRule::IgnoredProfileTable,
            ManifestRule::IgnoredPatchTable
        ]
    );
}

#[test]
fn root_package_may_define_profile_and_patch_but_needs_resolver() {
    let m = "[workspace]\nmembers = [\".\"]\n\n[package]\nname = \"root\"\n\n[profile.release]\nlto = true\n";
    assert_eq!(classify(m), ManifestClass::RootPackage);
    assert_eq!(rules(m), vec![ManifestRule::MissingResolver]);
    let ok = "[workspace]\nresolver = \"2\"\n\n[package]\nname = \"root\"\n\n[profile.release]\nlto = true\n";
    assert!(lint_manifest(ok).is_empty());
}

#[test]
fn comments_and_member_without_ignored_tables_pass() {
    // The word resolver in a comment is not a setting.
    let m = "[workspace]\n# resolver = \"2\" would go here\nmembers = []\n";
    assert_eq!(rules(m), vec![ManifestRule::MissingResolver]);
    let member = "[package]\nname = \"a\"\n\n[dependencies]\nserde = \"1\"\n";
    assert!(lint_manifest(member).is_empty());
    assert_eq!(classify("not toml at all"), ManifestClass::Unknown);
    assert!(lint_manifest("not toml at all").is_empty());
}
