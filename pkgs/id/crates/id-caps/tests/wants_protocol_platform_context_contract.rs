//! Contract tests for `id_caps::platform_context` against `WANTS_PROTOCOL.md` (§4).
//!
//! `pkgs/id/crates/id-caps/src/platform_context.rs` (IDEA-0405, Refs #23139)
//! defines explicit capability contexts (`PlatformContext`), per-version
//! ceilings (`CeilingTable`), and library admissibility checks (`check_library`)
//! for pure libraries, and currently has 0 mentions in `WANTS_PROTOCOL.md`.
//! This file-disjoint integration test locks down:
//! - `PlatformTarget` formatting (`platform@major.minor`), ordering, and `CeilingTable::set` replacement.
//! - `CeilingTable::from_declaration` binding `PlatformDeclaration::offered_capabilities`.
//! - `check_library` target-order violation reporting (`UnknownTarget` and `AboveCeiling`).
//! - `PlatformContext::grant` ceiling enforcement and explicit `require` checks.
//! - `PlatformContext::narrow` monotonic attenuation and `ContextError::Widening` refusal.
//! - `CeilingViolation` and `ContextError` `Display` formatting contracts.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};

fn ver(major: u32, minor: u32) -> ContractVersion {
    ContractVersion { major, minor }
}

fn sample_table() -> CeilingTable {
    let mut table = CeilingTable::new();
    table.set(
        PlatformTarget::new("id-world", ver(1, 0)),
        ["time.now", "kv.get"],
    );
    table.set(
        PlatformTarget::new("id-world", ver(1, 1)),
        ["time.now", "kv.get", "kv.set", "blob.get"],
    );
    table
}

#[test]
fn platform_target_display_ordering_and_ceiling_replacement() -> Result<(), String> {
    let t10 = PlatformTarget::new("id-world", ver(1, 0));
    let t11 = PlatformTarget::new("id-world", ver(1, 1));
    let t20 = PlatformTarget::new("id-world", ver(2, 0));

    if t10.to_string() != "id-world@1.0" || t20.to_string() != "id-world@2.0" {
        return Err(format!("unexpected PlatformTarget Display: {t10}, {t20}"));
    }
    if !(t10 < t11 && t11 < t20) {
        return Err("PlatformTarget Ord must order by (platform, major, minor)".to_owned());
    }

    let mut table = CeilingTable::new();
    if table.ceiling(&t10).is_some() {
        return Err("empty CeilingTable must return None".to_owned());
    }
    table.set(t10.clone(), ["time.now", "kv.get"]);
    table.set(t10.clone(), ["time.now"]);

    let Some(ceiling) = table.ceiling(&t10) else {
        return Err("expected ceiling after set".to_owned());
    };
    if ceiling != &BTreeSet::from(["time.now".to_owned()]) {
        return Err(format!(
            "CeilingTable::set must replace prior ceiling, got {ceiling:?}"
        ));
    }
    Ok(())
}

#[test]
fn ceiling_table_from_declaration_matches_offered_capabilities() -> Result<(), String> {
    let declaration = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-world".to_owned(),
        identity: ProviderIdentity([7u8; 32]),
        epoch: 3,
        version: ver(2, 4),
        issued_at: 1_700_000_000,
        expires_at: None,
        components: vec!["host".to_owned()],
        offered_capabilities: vec!["time.now".to_owned(), "random.u64".to_owned()],
        reserved_extensions: Vec::new(),
    };

    let mut table = CeilingTable::new();
    table.from_declaration(&declaration);

    let exact = PlatformTarget::new("roc-world", ver(2, 4));
    let older = PlatformTarget::new("roc-world", ver(2, 3));
    let Some(caps) = table.ceiling(&exact) else {
        return Err("from_declaration did not populate exact target".to_owned());
    };
    if caps != &BTreeSet::from(["time.now".to_owned(), "random.u64".to_owned()]) {
        return Err(format!("unexpected declaration ceiling: {caps:?}"));
    }
    if table.ceiling(&older).is_some() {
        return Err("from_declaration must not populate other versions".to_owned());
    }
    Ok(())
}

#[test]
fn check_library_target_order_and_violation_completeness() -> Result<(), String> {
    let table = sample_table();
    let t10 = PlatformTarget::new("id-world", ver(1, 0));
    let t11 = PlatformTarget::new("id-world", ver(1, 1));
    let t20 = PlatformTarget::new("id-world", ver(2, 0));

    let clean_manifest = LibraryManifest {
        name: "clock-helper".to_owned(),
        requires: BTreeSet::from(["time.now".to_owned()]),
        targets: vec![t10.clone(), t11.clone()],
    };
    let clean = check_library(&clean_manifest, &table);
    if !clean.is_empty() {
        return Err(format!("expected 0 violations, got {clean:?}"));
    }

    let mixed_manifest = LibraryManifest {
        name: "storage-helper".to_owned(),
        requires: BTreeSet::from([
            "kv.set".to_owned(),
            "http.fetch".to_owned(),
            "time.now".to_owned(),
        ]),
        targets: vec![t10.clone(), t20.clone(), t11.clone()],
    };
    let violations = check_library(&mixed_manifest, &table);
    let expected = vec![
        CeilingViolation::AboveCeiling {
            target: t10.clone(),
            capability: "http.fetch".to_owned(),
        },
        CeilingViolation::AboveCeiling {
            target: t10,
            capability: "kv.set".to_owned(),
        },
        CeilingViolation::UnknownTarget(t20),
        CeilingViolation::AboveCeiling {
            target: t11,
            capability: "http.fetch".to_owned(),
        },
    ];
    if violations != expected {
        return Err(format!(
            "violation ordering/contents mismatch:\n  got:      {violations:?}\n  expected: {expected:?}"
        ));
    }
    Ok(())
}

#[test]
fn platform_context_grant_enforces_ceiling_and_explicit_require() -> Result<(), String> {
    let table = sample_table();
    let t10 = PlatformTarget::new("id-world", ver(1, 0));
    let t11 = PlatformTarget::new("id-world", ver(1, 1));
    let unknown = PlatformTarget::new("id-world", ver(9, 9));

    let ctx = PlatformContext::grant(&table, t11.clone(), ["kv.get", "kv.set"])
        .map_err(|err| format!("valid PlatformContext::grant failed: {err}"))?;
    if ctx.target() != &t11
        || ctx.granted() != &BTreeSet::from(["kv.get".to_owned(), "kv.set".to_owned()])
    {
        return Err(format!("unexpected PlatformContext state: {ctx:?}"));
    }
    ctx.require("kv.get")
        .map_err(|err| format!("granted cap refused by require: {err}"))?;
    if ctx.require("time.now") != Err(ContextError::NotGranted("time.now".to_owned())) {
        return Err(
            "capability in ceiling but not granted to context must fail require with NotGranted"
                .to_owned(),
        );
    }

    let empty_ctx = PlatformContext::grant(&table, t10.clone(), Vec::<String>::new())
        .map_err(|err| format!("empty grant on known target failed: {err}"))?;
    if !empty_ctx.granted().is_empty() {
        return Err("empty grant must have empty granted() set".to_owned());
    }

    let above = PlatformContext::grant(&table, t10.clone(), ["kv.set", "http.fetch"]);
    if above
        != Err(ContextError::Ceiling(vec![
            CeilingViolation::AboveCeiling {
                target: t10.clone(),
                capability: "http.fetch".to_owned(),
            },
            CeilingViolation::AboveCeiling {
                target: t10,
                capability: "kv.set".to_owned(),
            },
        ]))
    {
        return Err(format!("unexpected above-ceiling error: {above:?}"));
    }

    let unknown_err = PlatformContext::grant(&table, unknown.clone(), ["time.now"]);
    if unknown_err
        != Err(ContextError::Ceiling(vec![
            CeilingViolation::UnknownTarget(unknown),
        ]))
    {
        return Err(format!("unexpected unknown-target error: {unknown_err:?}"));
    }
    Ok(())
}

#[test]
fn platform_context_narrow_monotonicity_and_no_widening() -> Result<(), String> {
    let table = sample_table();
    let t11 = PlatformTarget::new("id-world", ver(1, 1));

    let parent = PlatformContext::grant(&table, t11.clone(), ["time.now", "kv.get", "kv.set"])
        .map_err(|err| format!("parent grant failed: {err}"))?;

    let child = parent
        .narrow(["kv.get"])
        .map_err(|err| format!("valid narrow failed: {err}"))?;
    if child.target() != &t11 || child.granted() != &BTreeSet::from(["kv.get".to_owned()]) {
        return Err(format!("unexpected narrowed child: {child:?}"));
    }
    child
        .require("kv.get")
        .map_err(|err| format!("narrowed cap refused: {err}"))?;
    if child.require("kv.set") != Err(ContextError::NotGranted("kv.set".to_owned())) {
        return Err("dropped parent cap must fail require on child".to_owned());
    }

    if child.narrow(["kv.set"]) != Err(ContextError::Widening("kv.set".to_owned())) {
        return Err("re-adding dropped parent cap must fail with Widening".to_owned());
    }
    if parent.narrow(["blob.get"]) != Err(ContextError::Widening("blob.get".to_owned())) {
        return Err("adding ungranted ceiling cap via narrow must fail with Widening".to_owned());
    }

    let empty = child
        .narrow(Vec::<String>::new())
        .map_err(|err| format!("narrow to empty failed: {err}"))?;
    if !empty.granted().is_empty()
        || empty.require("kv.get") != Err(ContextError::NotGranted("kv.get".to_owned()))
    {
        return Err("empty narrowed context must grant nothing".to_owned());
    }
    Ok(())
}

#[test]
fn error_and_violation_display_formatting() -> Result<(), String> {
    let t10 = PlatformTarget::new("id-world", ver(1, 0));
    let v_unknown = CeilingViolation::UnknownTarget(t10.clone());
    let v_above = CeilingViolation::AboveCeiling {
        target: t10,
        capability: "http.fetch".to_owned(),
    };

    if v_unknown.to_string() != "no capability ceiling for id-world@1.0" {
        return Err(format!("unexpected UnknownTarget Display: {v_unknown}"));
    }
    if v_above.to_string() != "id-world@1.0 does not offer http.fetch" {
        return Err(format!("unexpected AboveCeiling Display: {v_above}"));
    }

    let multi = ContextError::Ceiling(vec![v_unknown, v_above]);
    let multi_str = multi.to_string();
    if multi_str
        != "capability ceiling: no capability ceiling for id-world@1.0; id-world@1.0 does not offer http.fetch"
    {
        return Err(format!("unexpected multi-violation Display: {multi_str:?}"));
    }

    let widening = ContextError::Widening("kv.set".to_owned());
    if widening.to_string() != "a narrowed context cannot add kv.set" {
        return Err(format!("unexpected Widening Display: {widening}"));
    }

    let not_granted = ContextError::NotGranted("time.now".to_owned());
    if not_granted.to_string() != "time.now was not passed in this context" {
        return Err(format!("unexpected NotGranted Display: {not_granted}"));
    }
    Ok(())
}
