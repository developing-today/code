use idp_provider::buildhasher_dos_lint::{
    HashDosRule, HashUseSnapshot, is_default_hasher, is_unkeyed_deterministic, lint,
};

fn u(path: &str, hasher: &str, untrusted: bool, persists: bool, asserts: bool) -> HashUseSnapshot {
    HashUseSnapshot {
        path: path.into(),
        hasher: hasher.into(),
        untrusted_input_keys: untrusted,
        persists_hasher_output: persists,
        asserts_on_hasher_output: asserts,
    }
}

fn rules(fs: &[idp_provider::buildhasher_dos_lint::HashDosFinding]) -> Vec<HashDosRule> {
    fs.iter().map(|f| f.rule).collect()
}

#[test]
fn fxhash_on_untrusted_keys_fires() {
    let us = vec![u("src/api.rs", "FxHasher", true, false, false)];
    assert_eq!(
        rules(&lint(&us)),
        vec![HashDosRule::UnkeyedHasherOnUntrustedInput]
    );
}

#[test]
fn fnv_and_buildhasher_default_on_untrusted_fire() {
    let us = vec![
        u("src/a.rs", "FnvHashMap", true, false, false),
        u(
            "src/b.rs",
            "BuildHasherDefault<FxHasher>",
            true,
            false,
            false,
        ),
    ];
    assert_eq!(lint(&us).len(), 2);
}

#[test]
fn fxhash_on_trusted_keys_is_quiet() {
    let us = vec![u("src/internal.rs", "FxHasher", false, false, false)];
    assert!(lint(&us).is_empty());
}

#[test]
fn random_state_on_untrusted_keys_is_quiet() {
    let us = vec![u("src/api.rs", "RandomState", true, false, false)];
    assert!(lint(&us).is_empty());
}

#[test]
fn default_hasher_output_persisted_fires() {
    let us = vec![u("src/store.rs", "DefaultHasher", false, true, false)];
    assert_eq!(
        rules(&lint(&us)),
        vec![HashDosRule::DefaultHasherOutputDependedOn]
    );
}

#[test]
fn default_hasher_output_asserted_fires_but_transient_use_is_quiet() {
    let us = vec![
        u("src/a.rs", "DefaultHasher", false, false, true),
        u("src/b.rs", "DefaultHasher", true, false, false),
    ];
    let fs = lint(&us);
    assert_eq!(fs.len(), 1);
    assert_eq!(fs[0].subject, "src/a.rs");
}

#[test]
fn hasher_classification_helpers() {
    assert!(is_unkeyed_deterministic("FxHasher"));
    assert!(is_unkeyed_deterministic("FnvHashMap"));
    assert!(!is_unkeyed_deterministic("RandomState"));
    assert!(is_default_hasher(
        "std::collections::hash_map::DefaultHasher"
    ));
    assert!(!is_default_hasher("BuildHasherDefault<FxHasher>"));
}
