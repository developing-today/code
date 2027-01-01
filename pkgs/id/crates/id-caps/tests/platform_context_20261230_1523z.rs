//! Integration tests for `id_caps::platform_context` (#23139).

use std::collections::BTreeSet;

use id_caps::declaration::ContractVersion;
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};

fn cap_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn platform_target_display_and_ceiling_table_lookup() {
    let target = PlatformTarget::new("roc-web", ContractVersion { major: 1, minor: 2 });
    assert_eq!(target.to_string(), "roc-web@1.2");

    let mut table = CeilingTable::new();
    assert_eq!(table.ceiling(&target), None);

    table.set(target.clone(), ["time.now", "kv.read"]);
    assert_eq!(
        table.ceiling(&target),
        Some(&cap_set(&["time.now", "kv.read"]))
    );

    // Replacing a ceiling overwrites the prior entry cleanly.
    table.set(target.clone(), ["time.now"]);
    assert_eq!(table.ceiling(&target), Some(&cap_set(&["time.now"])));
}

#[test]
fn check_library_reports_unknown_target_and_above_ceiling_in_order() {
    let known = PlatformTarget::new("roc-android", ContractVersion { major: 1, minor: 0 });
    let unknown = PlatformTarget::new("roc-future", ContractVersion { major: 2, minor: 0 });

    let mut table = CeilingTable::new();
    table.set(known.clone(), ["time.now", "random.u64"]);

    let admissible = LibraryManifest {
        name: "pure-math".to_owned(),
        requires: cap_set(&["time.now"]),
        targets: vec![known.clone()],
    };
    assert!(check_library(&admissible, &table).is_empty());

    let failing = LibraryManifest {
        name: "net-helper".to_owned(),
        requires: cap_set(&["http.fetch", "time.now"]),
        targets: vec![known.clone(), unknown.clone()],
    };
    let violations = check_library(&failing, &table);
    assert_eq!(
        violations,
        vec![
            CeilingViolation::AboveCeiling {
                target: known,
                capability: "http.fetch".to_owned(),
            },
            CeilingViolation::UnknownTarget(unknown),
        ]
    );
}

#[test]
fn platform_context_grant_require_and_narrow_enforce_least_privilege() {
    let target = PlatformTarget::new("roc-cli", ContractVersion { major: 1, minor: 0 });
    let mut table = CeilingTable::new();
    table.set(target.clone(), ["time.now", "random.u64", "kv.read"]);

    // Granting above ceiling fails closed.
    let over = PlatformContext::grant(&table, target.clone(), ["time.now", "http.fetch"]);
    assert_eq!(
        over,
        Err(ContextError::Ceiling(vec![
            CeilingViolation::AboveCeiling {
                target: target.clone(),
                capability: "http.fetch".to_owned(),
            }
        ]))
    );

    let granted = PlatformContext::grant(&table, target.clone(), ["time.now", "kv.read"]);
    assert!(granted.is_ok());
    if let Ok(ctx) = granted {
        assert_eq!(ctx.target(), &target);
        assert_eq!(ctx.granted(), &cap_set(&["time.now", "kv.read"]));
        assert_eq!(ctx.require("time.now"), Ok(()));
        assert_eq!(
            ctx.require("random.u64"),
            Err(ContextError::NotGranted("random.u64".to_owned()))
        );

        // Narrowing to a subset succeeds and drops omitted capabilities.
        let narrowed = ctx.narrow(["time.now"]);
        assert!(narrowed.is_ok());
        if let Ok(sub) = narrowed {
            assert_eq!(sub.target(), &target);
            assert_eq!(sub.require("time.now"), Ok(()));
            assert_eq!(
                sub.require("kv.read"),
                Err(ContextError::NotGranted("kv.read".to_owned()))
            );
        }

        // Narrowing cannot widen back to a ceiling capability not held by parent.
        assert_eq!(
            ctx.narrow(["time.now", "random.u64"]),
            Err(ContextError::Widening("random.u64".to_owned()))
        );
    }
}
