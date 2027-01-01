#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_caps::platform_context` per-version capability
//! ceilings, library admissibility checks, and monotonic context narrowing
//! (Refs #23139).

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};

const fn ver(major: u32, minor: u32) -> ContractVersion {
    ContractVersion { major, minor }
}

fn sample_table() -> CeilingTable {
    let mut table = CeilingTable::new();
    table.set(
        PlatformTarget::new("roc-core", ver(1, 0)),
        ["kv.get", "time.now"],
    );
    table.set(
        PlatformTarget::new("roc-core", ver(1, 1)),
        ["kv.get", "kv.set", "time.now", "http.fetch"],
    );
    table
}

#[test]
fn platform_target_display_and_ordering_are_deterministic() {
    let t1 = PlatformTarget::new("android", ver(1, 0));
    let t2 = PlatformTarget::new("android", ver(1, 2));
    let t3 = PlatformTarget::new("android", ver(2, 0));
    let t4 = PlatformTarget::new("web", ver(0, 9));

    assert_eq!(t1.to_string(), "android@1.0");
    assert_eq!(t2.to_string(), "android@1.2");
    assert_eq!(t3.to_string(), "android@2.0");
    assert_eq!(t4.to_string(), "web@0.9");

    assert!(t1 < t2);
    assert!(t2 < t3);
    assert!(t3 < t4);
}

#[test]
fn ceiling_table_replaces_existing_entry_and_imports_from_declaration() {
    let mut table = CeilingTable::new();
    let target = PlatformTarget::new("roc-desktop", ver(1, 0));
    assert!(table.ceiling(&target).is_none());

    table.set(target.clone(), ["kv.get", "kv.set"]);
    assert_eq!(
        table.ceiling(&target),
        Some(&BTreeSet::from(["kv.get".to_owned(), "kv.set".to_owned()]))
    );

    // Setting the same target again replaces rather than unions.
    table.set(target.clone(), ["kv.get"]);
    assert_eq!(
        table.ceiling(&target),
        Some(&BTreeSet::from(["kv.get".to_owned()]))
    );

    let declaration = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-web".to_owned(),
        identity: ProviderIdentity([7; 32]),
        epoch: 4,
        version: ver(2, 1),
        issued_at: 1_700_000_000,
        expires_at: None,
        components: vec!["browser-host".to_owned()],
        offered_capabilities: vec!["kv.get".to_owned(), "loc.position".to_owned()],
        reserved_extensions: Vec::new(),
    };
    table.from_declaration(&declaration);

    let web_v21 = PlatformTarget::new("roc-web", ver(2, 1));
    let web_v20 = PlatformTarget::new("roc-web", ver(2, 0));
    assert_eq!(
        table.ceiling(&web_v21),
        Some(&BTreeSet::from([
            "kv.get".to_owned(),
            "loc.position".to_owned(),
        ]))
    );
    assert!(table.ceiling(&web_v20).is_none());
}

#[test]
fn check_library_reports_admissible_and_multi_target_violations_in_order() {
    let table = sample_table();

    let clean_manifest = LibraryManifest {
        name: "pure-router".to_owned(),
        requires: BTreeSet::from(["kv.get".to_owned(), "time.now".to_owned()]),
        targets: vec![
            PlatformTarget::new("roc-core", ver(1, 0)),
            PlatformTarget::new("roc-core", ver(1, 1)),
        ],
    };
    assert!(check_library(&clean_manifest, &table).is_empty());

    let failing_manifest = LibraryManifest {
        name: "sync-helper".to_owned(),
        requires: BTreeSet::from([
            "kv.get".to_owned(),
            "kv.set".to_owned(),
            "http.fetch".to_owned(),
            "gpu.compute".to_owned(),
        ]),
        targets: vec![
            PlatformTarget::new("roc-core", ver(1, 0)),
            PlatformTarget::new("roc-core", ver(1, 1)),
            PlatformTarget::new("roc-core", ver(2, 0)),
        ],
    };
    let violations = check_library(&failing_manifest, &table);
    assert_eq!(
        violations,
        vec![
            CeilingViolation::AboveCeiling {
                target: PlatformTarget::new("roc-core", ver(1, 0)),
                capability: "gpu.compute".to_owned(),
            },
            CeilingViolation::AboveCeiling {
                target: PlatformTarget::new("roc-core", ver(1, 0)),
                capability: "http.fetch".to_owned(),
            },
            CeilingViolation::AboveCeiling {
                target: PlatformTarget::new("roc-core", ver(1, 0)),
                capability: "kv.set".to_owned(),
            },
            CeilingViolation::AboveCeiling {
                target: PlatformTarget::new("roc-core", ver(1, 1)),
                capability: "gpu.compute".to_owned(),
            },
            CeilingViolation::UnknownTarget(PlatformTarget::new("roc-core", ver(2, 0))),
        ]
    );

    let messages: Vec<String> = violations.iter().map(ToString::to_string).collect();
    assert_eq!(
        messages,
        vec![
            "roc-core@1.0 does not offer gpu.compute",
            "roc-core@1.0 does not offer http.fetch",
            "roc-core@1.0 does not offer kv.set",
            "roc-core@1.1 does not offer gpu.compute",
            "no capability ceiling for roc-core@2.0",
        ]
    );
}

#[test]
fn platform_context_grant_and_require_enforce_explicit_passing() {
    let table = sample_table();
    let v11 = PlatformTarget::new("roc-core", ver(1, 1));

    // Grant only a strict subset of what roc-core@1.1 offers.
    let ctx = PlatformContext::grant(&table, v11.clone(), ["kv.get", "time.now"]).unwrap();
    assert_eq!(ctx.target(), &v11);
    assert_eq!(
        ctx.granted(),
        &BTreeSet::from(["kv.get".to_owned(), "time.now".to_owned()])
    );
    assert!(ctx.require("kv.get").is_ok());
    assert!(ctx.require("time.now").is_ok());

    // http.fetch is in the platform ceiling, but was not granted to this context.
    let not_granted = ctx.require("http.fetch").unwrap_err();
    assert_eq!(
        not_granted,
        ContextError::NotGranted("http.fetch".to_owned())
    );
    assert_eq!(
        not_granted.to_string(),
        "http.fetch was not passed in this context"
    );

    // Granting capabilities outside the ceiling fails with every violation listed.
    let above = PlatformContext::grant(
        &table,
        PlatformTarget::new("roc-core", ver(1, 0)),
        ["kv.get", "kv.set", "gpu.compute"],
    )
    .unwrap_err();
    assert_eq!(
        above.to_string(),
        "capability ceiling: roc-core@1.0 does not offer gpu.compute; roc-core@1.0 does not offer kv.set"
    );

    // Unknown target fails closed as well.
    let unknown = PlatformContext::grant(
        &table,
        PlatformTarget::new("roc-core", ver(9, 9)),
        ["kv.get"],
    )
    .unwrap_err();
    assert_eq!(
        unknown.to_string(),
        "capability ceiling: no capability ceiling for roc-core@9.9"
    );

    let err_obj: &dyn Error = &unknown;
    assert!(err_obj.source().is_none());
}

#[test]
fn platform_context_narrow_is_monotonic_and_never_widens() {
    let table = sample_table();
    let v11 = PlatformTarget::new("roc-core", ver(1, 1));
    let root =
        PlatformContext::grant(&table, v11.clone(), ["kv.get", "kv.set", "time.now"]).unwrap();

    let child = root.narrow(["kv.get", "time.now"]).unwrap();
    assert_eq!(child.target(), &v11);
    assert!(child.require("kv.get").is_ok());
    assert!(child.require("time.now").is_ok());
    assert_eq!(
        child.require("kv.set"),
        Err(ContextError::NotGranted("kv.set".to_owned()))
    );

    // Cannot widen back to a capability held by root or the platform ceiling.
    let widen_parent = child.narrow(["kv.get", "kv.set"]).unwrap_err();
    assert_eq!(widen_parent, ContextError::Widening("kv.set".to_owned()));
    assert_eq!(
        widen_parent.to_string(),
        "a narrowed context cannot add kv.set"
    );

    let widen_ceiling = child.narrow(["http.fetch"]).unwrap_err();
    assert_eq!(
        widen_ceiling,
        ContextError::Widening("http.fetch".to_owned())
    );

    // Chained narrowing down to an empty context preserves target and denies all uses.
    let leaf = child.narrow(["kv.get"]).unwrap();
    let empty = leaf.narrow(Vec::<String>::new()).unwrap();
    assert_eq!(empty.target(), &v11);
    assert!(empty.granted().is_empty());
    assert_eq!(
        empty.require("kv.get"),
        Err(ContextError::NotGranted("kv.get".to_owned()))
    );
    assert_eq!(
        empty.narrow(["kv.get"]),
        Err(ContextError::Widening("kv.get".to_owned()))
    );
}
