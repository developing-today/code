//! Contract tests for `id_caps::pinned_deps` against `WANTS_PROTOCOL.md` (§1 & L2 purity).
//!
//! `pkgs/id/crates/id-caps/src/pinned_deps.rs` (IDEA-0620 / IDEA-0297, Refs #23058)
//! implements Level 2 pinned content-addressed dependency closures (`dep.read`)
//! and hash-pinned URL imports (`UrlImport`), and currently has 0 mentions in
//! `WANTS_PROTOCOL.md`. This file-disjoint integration test locks down:
//! - Bounds (`MAX_PINNED_DEPS == 512`, `MAX_DEP_NAME_BYTES == 128`) and name validation.
//! - `PinnedDeps::from_toml` manifest parsing and digest-only enforcement.
//! - `PinnedDeps::verify` fail-closed closure verification and `DepRead` isolation.
//! - `VerifiedClosure::closure_key` early-cutoff determinism and sensitivity.
//! - `UrlImport` lifecycle (`DeclaredNotChecked` -> `Verified` only on digest match).
//! - `PinnedDepError` `Display` formatting and empty `{}` `parse_wants` compatibility.

#![forbid(unsafe_code)]

use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, MAX_PINNED_DEPS, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_caps::world_caps::parse_wants;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};

fn make_content_id(bytes: &[u8]) -> Result<ContentId, String> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)
        .map_err(|err| format!("ContentId::of_bytes failed: {err}"))
}

#[test]
fn constants_and_name_count_boundaries() -> Result<(), String> {
    if MAX_PINNED_DEPS != 512 || MAX_DEP_NAME_BYTES != 128 {
        return Err(format!(
            "pinned_deps constants drifted: MAX_PINNED_DEPS={MAX_PINNED_DEPS}, MAX_DEP_NAME_BYTES={MAX_DEP_NAME_BYTES}"
        ));
    }

    let sample_id = make_content_id(b"boundary payload")?;

    let exact_max_name = "a".repeat(MAX_DEP_NAME_BYTES);
    let ok_max_name = PinnedDeps::new([(exact_max_name.clone(), sample_id)])
        .map_err(|err| format!("exact MAX_DEP_NAME_BYTES name rejected: {err}"))?;
    if ok_max_name.pins().get(&exact_max_name) != Some(&sample_id) {
        return Err("exact max-length dependency name missing from pins()".to_owned());
    }

    for bad_name in [
        String::new(),
        "b".repeat(MAX_DEP_NAME_BYTES + 1),
        "bad\nname".to_owned(),
        "bad\0name".to_owned(),
        "bad\tname".to_owned(),
    ] {
        let res = PinnedDeps::new([(bad_name.clone(), sample_id)]);
        if res != Err(PinnedDepError::BadName) {
            return Err(format!("expected BadName for {bad_name:?}, got {res:?}"));
        }
    }

    let at_limit: Vec<(String, ContentId)> = (0..MAX_PINNED_DEPS)
        .map(|i| (format!("dep-{i:04}"), sample_id))
        .collect();
    let ok_limit =
        PinnedDeps::new(at_limit).map_err(|err| format!("MAX_PINNED_DEPS pins rejected: {err}"))?;
    if ok_limit.pins().len() != MAX_PINNED_DEPS {
        return Err(format!(
            "expected {MAX_PINNED_DEPS} pins, got {}",
            ok_limit.pins().len()
        ));
    }

    let over_limit: Vec<(String, ContentId)> = (0..=MAX_PINNED_DEPS)
        .map(|i| (format!("dep-{i:04}"), sample_id))
        .collect();
    if PinnedDeps::new(over_limit) != Err(PinnedDepError::TooMany) {
        return Err("MAX_PINNED_DEPS + 1 pins must fail with TooMany".to_owned());
    }
    Ok(())
}

#[test]
fn from_toml_schema_and_rejection_contracts() -> Result<(), String> {
    let empty = PinnedDeps::from_toml("").map_err(|err| format!("empty manifest failed: {err}"))?;
    if !empty.pins().is_empty() {
        return Err("empty manifest must yield 0 pins".to_owned());
    }

    let no_pinned = PinnedDeps::from_toml("[dependencies]\nfoo = \"1.0\"\n")
        .map_err(|err| format!("manifest without [dependencies.pinned] failed: {err}"))?;
    if !no_pinned.pins().is_empty() {
        return Err("manifest without [dependencies.pinned] must yield 0 pins".to_owned());
    }

    let json_id = make_content_id(b"json-v1")?;
    let math_id = make_content_id(b"math-v1")?;
    let valid_toml = format!("[dependencies.pinned]\njson = \"{json_id}\"\nmath = \"{math_id}\"\n");
    let parsed =
        PinnedDeps::from_toml(&valid_toml).map_err(|err| format!("valid TOML failed: {err}"))?;
    if parsed.pins().len() != 2
        || parsed.pins().get("json") != Some(&json_id)
        || parsed.pins().get("math") != Some(&math_id)
    {
        return Err(format!("unexpected parsed pins: {:?}", parsed.pins()));
    }

    if !matches!(
        PinnedDeps::from_toml("[dependencies.pinned\nbroken"),
        Err(PinnedDepError::Manifest(_))
    ) {
        return Err("malformed TOML must fail with PinnedDepError::Manifest".to_owned());
    }

    if !matches!(
        PinnedDeps::from_toml("[dependencies]\npinned = \"not-a-table\"\n"),
        Err(PinnedDepError::Manifest(_))
    ) {
        return Err("non-table [dependencies.pinned] must fail with Manifest".to_owned());
    }

    for bad_toml in [
        "[dependencies.pinned]\nlib = \"main\"\n",
        "[dependencies.pinned]\nlib = \"https://example.com/lib.roc\"\n",
        "[dependencies.pinned]\nlib = \"deadbeef\"\n",
        "[dependencies.pinned]\nlib = 42\n",
    ] {
        let res = PinnedDeps::from_toml(bad_toml);
        if res
            != Err(PinnedDepError::NotADigest {
                name: "lib".to_owned(),
            })
        {
            return Err(format!(
                "expected NotADigest(lib) for {bad_toml:?}, got {res:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn verify_and_dep_read_closure_isolation() -> Result<(), String> {
    let alpha_bytes = b"alpha library bytes";
    let beta_bytes = b"beta library bytes";
    let unpinned_bytes = b"host ambient bytes outside closure";

    let alpha_id = make_content_id(alpha_bytes)?;
    let beta_id = make_content_id(beta_bytes)?;
    let unpinned_id = make_content_id(unpinned_bytes)?;
    let program_id = make_content_id(b"guest program v1")?;

    let deps = PinnedDeps::new([("alpha".to_owned(), alpha_id), ("beta".to_owned(), beta_id)])
        .map_err(|err| format!("PinnedDeps::new failed: {err}"))?;

    let dispatch = ProfileDispatch::default();
    let closure = deps
        .verify(&program_id, &dispatch, |pin| {
            if *pin == alpha_id {
                Some(alpha_bytes.to_vec())
            } else if *pin == beta_id {
                Some(beta_bytes.to_vec())
            } else if *pin == unpinned_id {
                Some(unpinned_bytes.to_vec())
            } else {
                None
            }
        })
        .map_err(|err| format!("valid verify failed: {err}"))?;

    let reader = closure.dep_read();
    if reader.by_name("alpha") != Some(&alpha_bytes[..])
        || reader.by_name("beta") != Some(&beta_bytes[..])
        || reader.by_name("gamma").is_some()
    {
        return Err("DepRead::by_name returned unexpected bytes".to_owned());
    }
    if reader.by_digest(&alpha_id) != Some(&alpha_bytes[..])
        || reader.by_digest(&beta_id) != Some(&beta_bytes[..])
        || reader.by_digest(&unpinned_id).is_some()
    {
        return Err("DepRead::by_digest violated closure isolation".to_owned());
    }

    let missing_res = deps.verify(&program_id, &dispatch, |pin| {
        if *pin == alpha_id {
            Some(alpha_bytes.to_vec())
        } else {
            None
        }
    });
    if missing_res
        != Err(PinnedDepError::Missing {
            name: "beta".to_owned(),
        })
    {
        return Err(format!("expected Missing(beta), got {missing_res:?}"));
    }

    let mismatch_res = deps.verify(&program_id, &dispatch, |pin| {
        if *pin == alpha_id {
            Some(b"tampered alpha".to_vec())
        } else {
            Some(beta_bytes.to_vec())
        }
    });
    if mismatch_res
        != Err(PinnedDepError::Mismatch {
            name: "alpha".to_owned(),
        })
    {
        return Err(format!("expected Mismatch(alpha), got {mismatch_res:?}"));
    }
    Ok(())
}

#[test]
fn closure_key_early_cutoff_invariants() -> Result<(), String> {
    let a_bytes = b"dep a";
    let b_bytes = b"dep b";
    let a_id = make_content_id(a_bytes)?;
    let b_id = make_content_id(b_bytes)?;
    let prog_v1 = make_content_id(b"prog v1")?;
    let prog_v2 = make_content_id(b"prog v2")?;
    let dispatch = ProfileDispatch::default();

    let fetch = |pin: &ContentId| {
        if *pin == a_id {
            Some(a_bytes.to_vec())
        } else if *pin == b_id {
            Some(b_bytes.to_vec())
        } else {
            None
        }
    };

    let deps_ab = PinnedDeps::new([("a".to_owned(), a_id), ("b".to_owned(), b_id)])
        .map_err(|err| format!("deps_ab failed: {err}"))?;
    let deps_ba = PinnedDeps::new([("b".to_owned(), b_id), ("a".to_owned(), a_id)])
        .map_err(|err| format!("deps_ba failed: {err}"))?;

    let c1 = deps_ab
        .verify(&prog_v1, &dispatch, fetch)
        .map_err(|err| format!("c1 verify failed: {err}"))?;
    let c2 = deps_ba
        .verify(&prog_v1, &dispatch, fetch)
        .map_err(|err| format!("c2 verify failed: {err}"))?;
    if c1.closure_key() != c2.closure_key() {
        return Err("closure_key must be independent of pin insertion order".to_owned());
    }

    let c_prog2 = deps_ab
        .verify(&prog_v2, &dispatch, fetch)
        .map_err(|err| format!("c_prog2 verify failed: {err}"))?;
    if c1.closure_key() == c_prog2.closure_key() {
        return Err("closure_key must change when program id changes".to_owned());
    }

    let deps_renamed = PinnedDeps::new([("a_renamed".to_owned(), a_id), ("b".to_owned(), b_id)])
        .map_err(|err| format!("deps_renamed failed: {err}"))?;
    let c_renamed = deps_renamed
        .verify(&prog_v1, &dispatch, fetch)
        .map_err(|err| format!("c_renamed verify failed: {err}"))?;
    if c1.closure_key() == c_renamed.closure_key() {
        return Err("closure_key must change when a dependency name changes".to_owned());
    }
    Ok(())
}

#[test]
fn url_import_requirement_status_and_verification() -> Result<(), String> {
    let payload = b"module remote_lib\n";
    let pin = make_content_id(payload)?.to_string();
    let url = "https://example.invalid/remote_lib.roc";

    if UrlImport::new(url, "not-a-content-id")
        != Err(PinnedDepError::NotADigest {
            name: url.to_owned(),
        })
    {
        return Err("UrlImport::new with invalid pin must fail with NotADigest".to_owned());
    }

    let mut import =
        UrlImport::new(url, &pin).map_err(|err| format!("valid UrlImport::new failed: {err}"))?;
    if import.url() != url || import.status() != RequirementStatus::DeclaredNotChecked {
        return Err("fresh UrlImport must preserve url and start DeclaredNotChecked".to_owned());
    }

    let dispatch = ProfileDispatch::default();
    let bad_verify = import.verify(&dispatch, b"corrupted payload");
    if bad_verify
        != Err(PinnedDepError::Mismatch {
            name: url.to_owned(),
        })
    {
        return Err(format!("expected Mismatch({url}), got {bad_verify:?}"));
    }
    if import.status() != RequirementStatus::DeclaredNotChecked {
        return Err("failed UrlImport::verify must keep DeclaredNotChecked".to_owned());
    }

    import
        .verify(&dispatch, payload)
        .map_err(|err| format!("matching UrlImport::verify failed: {err}"))?;
    if import.status() != RequirementStatus::Verified {
        return Err("matching UrlImport::verify must transition to Verified".to_owned());
    }
    Ok(())
}

#[test]
fn error_display_messages_and_empty_wants_compat() -> Result<(), String> {
    let cases = [
        (PinnedDepError::Manifest("syntax".to_owned()), "syntax"),
        (
            PinnedDepError::NotADigest {
                name: "dep".to_owned(),
            },
            "dep",
        ),
        (PinnedDepError::BadName, "bad dependency name"),
        (PinnedDepError::TooMany, "512"),
        (
            PinnedDepError::Missing {
                name: "dep".to_owned(),
            },
            "dep",
        ),
        (
            PinnedDepError::Mismatch {
                name: "dep".to_owned(),
            },
            "dep",
        ),
    ];
    for (err, expected_substr) in cases {
        let rendered = err.to_string();
        if !rendered.contains(expected_substr) {
            return Err(format!(
                "Display for {err:?} ({rendered:?}) missing {expected_substr:?}"
            ));
        }
    }

    let empty_wants =
        parse_wants("{}").map_err(|err| format!("empty wants document {{}} rejected: {err}"))?;
    if !empty_wants.subscribe.is_empty() || !empty_wants.requests.is_empty() {
        return Err(format!(
            "empty wants {{}} produced non-empty Wants: {empty_wants:?}"
        ));
    }
    Ok(())
}
