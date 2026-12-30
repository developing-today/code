//! Integration tests for `id_caps::pinned_deps` (#23058).
//!
//! Covers `[dependencies.pinned]` TOML parsing and rejection of non-digest pins,
//! name and count bounds (`MAX_DEP_NAME_BYTES`, `MAX_PINNED_DEPS`), pre-entry
//! closure verification (`Missing` / `Mismatch`), `DepRead` isolation,
//! early-cutoff `closure_key` determinism, and `UrlImport` status transitions.

use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, MAX_PINNED_DEPS, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn digest_of(bytes: &[u8]) -> Result<ContentId, Box<dyn std::error::Error>> {
    Ok(ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)?)
}

#[test]
fn from_toml_parses_empty_and_valid_pins_and_rejects_malformed_inputs() -> TestResult {
    // Manifest without [dependencies.pinned] yields an empty pin set.
    let empty = PinnedDeps::from_toml("[package]\nname = \"demo\"\n")?;
    assert!(empty.pins().is_empty());

    let json_id = digest_of(b"roc-json-v1")?;
    let math_id = digest_of(b"roc-math-v1")?;
    let toml_text = format!(
        "[dependencies.pinned]\njson = \"{json_id}\"\nmath = \"{math_id}\"\n"
    );
    let parsed = PinnedDeps::from_toml(&toml_text)?;
    assert_eq!(parsed.pins().len(), 2);
    assert_eq!(parsed.pins().get("json"), Some(&json_id));
    assert_eq!(parsed.pins().get("math"), Some(&math_id));

    // Non-digest string (branch/short hash/URL) is refused.
    let bad_pin = "[dependencies.pinned]\njson = \"main\"\n";
    assert_eq!(
        PinnedDeps::from_toml(bad_pin),
        Err(PinnedDepError::NotADigest {
            name: "json".to_owned(),
        })
    );

    // Non-string pin value is refused as NotADigest.
    let int_pin = "[dependencies.pinned]\njson = 123\n";
    assert_eq!(
        PinnedDeps::from_toml(int_pin),
        Err(PinnedDepError::NotADigest {
            name: "json".to_owned(),
        })
    );

    // Non-table pinned value is refused as Manifest error.
    let bad_table = "[dependencies]\npinned = \"oops\"\n";
    assert!(matches!(
        PinnedDeps::from_toml(bad_table),
        Err(PinnedDepError::Manifest(_))
    ));
    Ok(())
}

#[test]
fn new_enforces_name_validation_and_max_pinned_deps_bound() -> TestResult {
    let pin = digest_of(b"payload")?;

    assert_eq!(
        PinnedDeps::new([(String::new(), pin)]),
        Err(PinnedDepError::BadName)
    );
    assert_eq!(
        PinnedDeps::new([("bad\nname".to_owned(), pin)]),
        Err(PinnedDepError::BadName)
    );
    let too_long: String = std::iter::repeat_n('x', MAX_DEP_NAME_BYTES + 1).collect();
    assert_eq!(
        PinnedDeps::new([(too_long, pin)]),
        Err(PinnedDepError::BadName)
    );

    let too_many = (0..=MAX_PINNED_DEPS).map(|i| (format!("dep-{i}"), pin));
    assert_eq!(PinnedDeps::new(too_many), Err(PinnedDepError::TooMany));
    Ok(())
}

#[test]
fn verify_checks_missing_and_mismatched_bytes_and_isolates_dep_read() -> TestResult {
    let json_bytes = b"roc-json-bytes";
    let math_bytes = b"roc-math-bytes";
    let other_bytes = b"ambient-unpinned-bytes";

    let json_id = digest_of(json_bytes)?;
    let math_id = digest_of(math_bytes)?;
    let other_id = digest_of(other_bytes)?;
    let prog_id = digest_of(b"app-program-v1")?;

    let deps = PinnedDeps::new([
        ("json".to_owned(), json_id),
        ("math".to_owned(), math_id),
    ])?;
    let dispatch = ProfileDispatch::default();

    // Missing dependency refuses whole closure.
    let missing_res = deps.verify(&prog_id, &dispatch, |id| {
        if *id == json_id {
            Some(json_bytes.to_vec())
        } else {
            None
        }
    });
    assert_eq!(
        missing_res,
        Err(PinnedDepError::Missing {
            name: "math".to_owned(),
        })
    );

    // Tampered bytes refuse whole closure with Mismatch.
    let mismatch_res = deps.verify(&prog_id, &dispatch, |id| {
        if *id == json_id {
            Some(b"tampered".to_vec())
        } else {
            Some(math_bytes.to_vec())
        }
    });
    assert_eq!(
        mismatch_res,
        Err(PinnedDepError::Mismatch {
            name: "json".to_owned(),
        })
    );

    // Valid closure serves only pinned bytes by name or digest.
    let closure = deps.verify(&prog_id, &dispatch, |id| {
        if *id == json_id {
            Some(json_bytes.to_vec())
        } else if *id == math_id {
            Some(math_bytes.to_vec())
        } else {
            Some(other_bytes.to_vec())
        }
    })?;
    let reader = closure.dep_read();
    assert_eq!(reader.by_name("json"), Some(json_bytes.as_slice()));
    assert_eq!(reader.by_digest(&math_id), Some(math_bytes.as_slice()));
    assert_eq!(reader.by_name("other"), None);
    assert_eq!(reader.by_digest(&other_id), None);

    // Early-cutoff key is deterministic for identical inputs and shifts when program changes.
    let closure_again = deps.verify(&prog_id, &dispatch, |id| {
        if *id == json_id {
            Some(json_bytes.to_vec())
        } else {
            Some(math_bytes.to_vec())
        }
    })?;
    assert_eq!(closure.closure_key(), closure_again.closure_key());

    let prog_v2 = digest_of(b"app-program-v2")?;
    let closure_v2 = deps.verify(&prog_v2, &dispatch, |id| {
        if *id == json_id {
            Some(json_bytes.to_vec())
        } else {
            Some(math_bytes.to_vec())
        }
    })?;
    assert_ne!(closure.closure_key(), closure_v2.closure_key());
    Ok(())
}

#[test]
fn url_import_stays_declared_not_checked_on_mismatch_and_verifies_on_match() -> TestResult {
    let payload = b"roc-url-lib-v1";
    let pin = digest_of(payload)?;
    let url = "https://example.invalid/lib.tar.br";

    assert_eq!(
        UrlImport::new(url, "not-a-digest"),
        Err(PinnedDepError::NotADigest {
            name: url.to_owned(),
        })
    );

    let mut import = UrlImport::new(url, &pin.to_string())?;
    assert_eq!(import.url(), url);
    assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

    let dispatch = ProfileDispatch::default();
    assert_eq!(
        import.verify(&dispatch, b"wrong bytes"),
        Err(PinnedDepError::Mismatch {
            name: url.to_owned(),
        })
    );
    assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

    import.verify(&dispatch, payload)?;
    assert_eq!(import.status(), RequirementStatus::Verified);
    Ok(())
}
