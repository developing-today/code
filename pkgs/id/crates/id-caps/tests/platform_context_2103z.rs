//! Integration tests for `id_caps::platform_context` (#23139): explicit
//! platform capability ceilings, per-version declaration ingestion,
//! multi-target library checks, and monotonic context narrowing.

use std::collections::BTreeSet;

use anyhow::Result;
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
        PlatformTarget::new("roc-web", ver(1, 0)),
        ["clock.read", "kv.read"],
    );
    table.set(
        PlatformTarget::new("roc-web", ver(1, 1)),
        ["clock.read", "kv.read", "kv.write"],
    );
    table
}

#[test]
fn ceiling_table_from_declaration_isolates_exact_contract_version() -> Result<()> {
    let decl = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-android".to_owned(),
        identity: ProviderIdentity([0x21; 32]),
        epoch: 3,
        version: ver(2, 4),
        issued_at: 100,
        expires_at: None,
        components: vec!["host".to_owned(), "canvas".to_owned()],
        offered_capabilities: vec!["clock.read".to_owned(), "canvas.draw".to_owned()],
        reserved_extensions: Vec::new(),
    };

    let mut table = CeilingTable::new();
    table.from_declaration(&decl);

    let exact = PlatformTarget::new("roc-android", ver(2, 4));
    let older = PlatformTarget::new("roc-android", ver(2, 3));
    assert_eq!(exact.to_string(), "roc-android@2.4");

    let ceiling = table
        .ceiling(&exact)
        .ok_or_else(|| anyhow::anyhow!("expected ceiling for {exact}"))?;
    assert!(ceiling.contains("clock.read"));
    assert!(ceiling.contains("canvas.draw"));
    assert!(!ceiling.contains("net.fetch"));
    assert!(table.ceiling(&older).is_none());

    // Replacing a target ceiling overwrites prior entries cleanly.
    table.set(exact.clone(), ["clock.read"]);
    let replaced = table
        .ceiling(&exact)
        .ok_or_else(|| anyhow::anyhow!("expected replaced ceiling for {exact}"))?;
    assert_eq!(replaced.len(), 1);
    assert!(replaced.contains("clock.read"));
    Ok(())
}

#[test]
fn check_library_reports_above_ceiling_and_unknown_targets_in_target_order() {
    let table = sample_table();
    let manifest = LibraryManifest {
        name: "roc-core-lib".to_owned(),
        requires: ["kv.write", "kv.read", "gpu.compute"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect::<BTreeSet<_>>(),
        targets: vec![
            PlatformTarget::new("roc-web", ver(1, 0)),
            PlatformTarget::new("roc-web", ver(1, 1)),
            PlatformTarget::new("roc-cli", ver(1, 0)),
        ],
    };

    let violations = check_library(&manifest, &table);
    assert_eq!(
        violations,
        vec![
            CeilingViolation::AboveCeiling {
                target: PlatformTarget::new("roc-web", ver(1, 0)),
                capability: "gpu.compute".to_owned(),
            },
            CeilingViolation::AboveCeiling {
                target: PlatformTarget::new("roc-web", ver(1, 0)),
                capability: "kv.write".to_owned(),
            },
            CeilingViolation::AboveCeiling {
                target: PlatformTarget::new("roc-web", ver(1, 1)),
                capability: "gpu.compute".to_owned(),
            },
            CeilingViolation::UnknownTarget(PlatformTarget::new("roc-cli", ver(1, 0))),
        ]
    );
    assert_eq!(
        violations[0].to_string(),
        "roc-web@1.0 does not offer gpu.compute"
    );
    assert_eq!(
        violations[3].to_string(),
        "no capability ceiling for roc-cli@1.0"
    );
}

#[test]
fn grant_require_and_narrow_enforce_explicit_capability_passing() -> Result<()> {
    let table = sample_table();
    let target_v11 = PlatformTarget::new("roc-web", ver(1, 1));
    let target_v10 = PlatformTarget::new("roc-web", ver(1, 0));

    // Granting above ceiling fails closed with all violations listed.
    let err = PlatformContext::grant(&table, target_v10, ["kv.write", "gpu.compute"]);
    match err {
        Err(ContextError::Ceiling(list)) => {
            assert_eq!(list.len(), 2);
            let msg = ContextError::Ceiling(list).to_string();
            assert!(msg.contains("capability ceiling:"));
            assert!(msg.contains("gpu.compute"));
            assert!(msg.contains("kv.write"));
        }
        other => anyhow::bail!("expected ceiling error, got {other:?}"),
    }

    // Granting a subset succeeds; unpassed capabilities are still denied even if within ceiling.
    let parent = PlatformContext::grant(&table, target_v11.clone(), ["clock.read", "kv.write"])?;
    assert_eq!(parent.target(), &target_v11);
    assert_eq!(parent.require("clock.read"), Ok(()));
    assert_eq!(parent.require("kv.write"), Ok(()));
    assert_eq!(
        parent.require("kv.read"),
        Err(ContextError::NotGranted("kv.read".to_owned()))
    );

    // Narrowing produces a strict subset and refuses any widening attempt.
    let child = parent.narrow(["clock.read"])?;
    assert_eq!(child.target(), &target_v11);
    assert_eq!(child.granted().len(), 1);
    assert_eq!(child.require("clock.read"), Ok(()));
    assert_eq!(
        child.require("kv.write"),
        Err(ContextError::NotGranted("kv.write".to_owned()))
    );
    assert_eq!(
        child.narrow(["clock.read", "kv.write"]),
        Err(ContextError::Widening("kv.write".to_owned()))
    );

    // Narrowing to empty yields a pure context with zero capabilities.
    let empty = child.narrow(std::iter::empty::<&str>())?;
    assert!(empty.granted().is_empty());
    assert_eq!(
        empty.require("clock.read"),
        Err(ContextError::NotGranted("clock.read".to_owned()))
    );
    Ok(())
}
