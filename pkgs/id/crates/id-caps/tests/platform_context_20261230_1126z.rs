//! Integration tests for `id_caps::platform_context` explicit capability
//! contexts, `CeilingTable::from_declaration` parity, `check_library`
//! violations, and monotonic narrowing (Refs #23139).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::platform_declaration::{gemini_platform_declaration, roc_world_platform_declaration};

fn signing_identity(seed: u8) -> ProviderIdentity {
    let key = SigningKey::from_bytes(&[seed; 32]);
    ProviderIdentity::from_verifying_key(&key.verifying_key())
}

#[test]
fn ceiling_table_from_declarations_enforces_cross_platform_boundaries() {
    let id = signing_identity(5);
    let gemini = gemini_platform_declaration(id.clone(), 1, 1_700_000_000);
    let roc_world = roc_world_platform_declaration(id, 1, 1_700_000_000);

    let mut table = CeilingTable::new();
    table.from_declaration(&gemini);
    table.from_declaration(&roc_world);

    let gemini_target = PlatformTarget::new("gemini", ContractVersion { major: 1, minor: 0 });
    let roc_target = PlatformTarget::new("roc-world", ContractVersion { major: 1, minor: 0 });
    let unknown_target = PlatformTarget::new("mobile", ContractVersion { major: 2, minor: 1 });

    assert_eq!(gemini_target.to_string(), "gemini@1.0");
    assert_eq!(roc_target.to_string(), "roc-world@1.0");
    assert!(table.ceiling(&gemini_target).is_some());
    assert!(table.ceiling(&roc_target).is_some());
    assert!(table.ceiling(&unknown_target).is_none());

    let manifest = LibraryManifest {
        name: String::from("clock-widget"),
        requires: BTreeSet::from([String::from("time.now"), String::from("random.u64")]),
        targets: vec![
            roc_target.clone(),
            gemini_target.clone(),
            unknown_target.clone(),
        ],
    };

    let violations = check_library(&manifest, &table);
    assert_eq!(
        violations,
        vec![
            CeilingViolation::AboveCeiling {
                target: gemini_target.clone(),
                capability: String::from("random.u64"),
            },
            CeilingViolation::AboveCeiling {
                target: gemini_target,
                capability: String::from("time.now"),
            },
            CeilingViolation::UnknownTarget(unknown_target),
        ]
    );
}

#[test]
fn grant_require_and_narrow_preserve_monotonic_attenuation()
-> Result<(), Box<dyn std::error::Error>> {
    let roc_world = roc_world_platform_declaration(signing_identity(9), 1, 1_700_000_000);
    let mut table = CeilingTable::new();
    table.from_declaration(&roc_world);
    let target = PlatformTarget::new("roc-world", ContractVersion { major: 1, minor: 0 });

    let ctx = PlatformContext::grant(&table, target.clone(), ["time.now", "random.u64"])?;
    assert_eq!(ctx.target(), &target);
    assert_eq!(
        ctx.granted(),
        &BTreeSet::from([String::from("random.u64"), String::from("time.now")])
    );
    assert_eq!(ctx.require("time.now"), Ok(()));
    assert_eq!(
        ctx.require("chat.say"),
        Err(ContextError::NotGranted(String::from("chat.say")))
    );
    assert_eq!(
        ContextError::NotGranted(String::from("chat.say")).to_string(),
        "chat.say was not passed in this context"
    );

    // Narrowing to a strict subset succeeds.
    let child = ctx.narrow(["time.now"])?;
    assert_eq!(child.target(), &target);
    assert_eq!(child.require("time.now"), Ok(()));
    assert_eq!(
        child.require("random.u64"),
        Err(ContextError::NotGranted(String::from("random.u64")))
    );

    // Narrowing may never widen back to a capability the child lacks.
    let widened = child.narrow(["time.now", "random.u64"]);
    assert_eq!(
        widened,
        Err(ContextError::Widening(String::from("random.u64")))
    );
    assert_eq!(
        ContextError::Widening(String::from("random.u64")).to_string(),
        "a narrowed context cannot add random.u64"
    );
    Ok(())
}

#[test]
fn grant_refuses_capabilities_above_platform_ceiling() {
    let gemini = gemini_platform_declaration(signing_identity(13), 1, 1_700_000_000);
    let mut table = CeilingTable::new();
    table.from_declaration(&gemini);
    let target = PlatformTarget::new("gemini", ContractVersion { major: 1, minor: 0 });

    let denied = PlatformContext::grant(&table, target.clone(), ["layout.self", "time.now"]);
    assert_eq!(
        denied,
        Err(ContextError::Ceiling(vec![
            CeilingViolation::AboveCeiling {
                target,
                capability: String::from("time.now"),
            }
        ]))
    );
}
