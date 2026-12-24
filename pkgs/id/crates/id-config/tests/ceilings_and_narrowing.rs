#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    Behavior, CeilingOverride, Ceilings, ConfigDocument, ConfigError, MAX_HOPS_LIMIT, Mode,
    ScopedOverride,
};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-ceilings",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {
                "max_hops": 6,
                "max_bytes": 4096,
                "max_time_ms": 10000,
                "max_fan_out": 8
            }
        }"#,
    )
    .unwrap()
}

#[test]
fn zero_ceilings_and_max_hops_limit_are_rejected() {
    let mut doc = base_doc();
    doc.ceilings.max_hops = 0;
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::ZeroCeiling("max_hops"))
    ));

    let mut doc = base_doc();
    doc.ceilings.max_bytes = 0;
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::ZeroCeiling("max_bytes"))
    ));

    let mut doc = base_doc();
    doc.ceilings.max_time_ms = 0;
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::ZeroCeiling("max_time_ms"))
    ));

    let mut doc = base_doc();
    doc.ceilings.max_fan_out = 0;
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::ZeroCeiling("max_fan_out"))
    ));

    let mut doc = base_doc();
    doc.ceilings.max_hops = MAX_HOPS_LIMIT + 1;
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::OutOfRange {
            field: "ceilings.max_hops",
            ..
        })
    ));
}

#[test]
fn ceiling_narrowing_works_and_widening_rejects_every_field() {
    let base = Ceilings {
        max_hops: 6,
        max_bytes: 4096,
        max_time_ms: 10_000,
        max_fan_out: 8,
    };
    let narrowed = base.narrowed_by(&CeilingOverride {
        max_hops: Some(3),
        max_bytes: Some(2048),
        max_time_ms: None,
        max_fan_out: Some(4),
    });
    assert_eq!(narrowed.max_hops, 3);
    assert_eq!(narrowed.max_bytes, 2048);
    assert_eq!(narrowed.max_time_ms, 10_000);
    assert_eq!(narrowed.max_fan_out, 4);

    let widen_cases: [(&str, CeilingOverride); 4] = [
        (
            "max_hops",
            CeilingOverride {
                max_hops: Some(7),
                ..CeilingOverride::default()
            },
        ),
        (
            "max_bytes",
            CeilingOverride {
                max_bytes: Some(4097),
                ..CeilingOverride::default()
            },
        ),
        (
            "max_time_ms",
            CeilingOverride {
                max_time_ms: Some(10_001),
                ..CeilingOverride::default()
            },
        ),
        (
            "max_fan_out",
            CeilingOverride {
                max_fan_out: Some(9),
                ..CeilingOverride::default()
            },
        ),
    ];
    for (expected_field, ov) in widen_cases {
        let mut doc = base_doc();
        doc.overrides.push(ScopedOverride {
            scope: "tenant:a".to_owned(),
            ceilings: ov,
            behavior: Behavior::default(),
        });
        match doc.validate().unwrap_err() {
            ConfigError::CeilingWidened { field, .. } => assert_eq!(field, expected_field),
            other => panic!("expected CeilingWidened for {expected_field}, got {other:?}"),
        }
    }
}

#[test]
fn behavior_exceeding_document_or_narrowed_ceiling_is_rejected() {
    let mut doc = base_doc();
    doc.behavior.max_hops = Some(7);
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::BehaviorExceedsCeiling {
            field: "max_hops",
            value: 7,
            ceiling: 6,
        })
    ));

    let mut doc = base_doc();
    doc.mode = Mode::FederatedRelay;
    doc.overrides.push(ScopedOverride {
        scope: "tenant:tight".to_owned(),
        ceilings: CeilingOverride {
            max_hops: Some(2),
            ..CeilingOverride::default()
        },
        behavior: Behavior::default(),
    });
    assert!(matches!(
        doc.resolve(),
        Err(ConfigError::BehaviorExceedsCeiling {
            field: "max_hops",
            value: 5,
            ceiling: 2,
        })
    ));
}
