use fleet_secrets::SecretValue;
use fleet_secrets::reconcile::planner::{
    ConflictKind, FieldDecision, FieldInput, FieldSpec, FieldValue, HoldReason, MappingVersion,
    Observation, plan_fields,
};

fn secret(s: &str) -> Observation<FieldValue> {
    Observation::Known(FieldValue::Present(SecretValue::from_resolved(
        s.to_string(),
    )))
}

#[test]
fn three_way_truth_table_decisions_and_conflict_kinds() {
    let specs = vec![
        FieldSpec {
            field_id: "same".to_string(),
            protected: false,
        },
        FieldSpec {
            field_id: "local_only".to_string(),
            protected: false,
        },
        FieldSpec {
            field_id: "remote_only".to_string(),
            protected: false,
        },
        FieldSpec {
            field_id: "secret_diverge".to_string(),
            protected: true,
        },
        FieldSpec {
            field_id: "unseen".to_string(),
            protected: true,
        },
    ];
    let inputs = vec![
        FieldInput {
            base: secret("v1"),
            local: secret("v1"),
            remote: secret("v1"),
        },
        FieldInput {
            base: secret("v1"),
            local: secret("v2"),
            remote: secret("v1"),
        },
        FieldInput {
            base: secret("v1"),
            local: secret("v1"),
            remote: secret("v3"),
        },
        FieldInput {
            base: secret("v1"),
            local: secret("v2"),
            remote: secret("v3"),
        },
        FieldInput {
            base: secret("v1"),
            local: Observation::Inaccessible,
            remote: secret("v2"),
        },
    ];

    let out = plan_fields(&specs, &inputs, MappingVersion(1), MappingVersion(1));
    assert_eq!(out.fields[0].decision, FieldDecision::Agree);
    assert_eq!(out.fields[1].decision, FieldDecision::TakeLocal);
    assert_eq!(out.fields[2].decision, FieldDecision::TakeRemote);
    assert_eq!(
        out.fields[3].decision,
        FieldDecision::Conflict {
            kind: ConflictKind::ProtectedDivergence
        }
    );
    assert_eq!(
        out.fields[4].decision,
        FieldDecision::Hold {
            reason: HoldReason::UnresolvedObservation
        }
    );
    assert!(!out.is_clean());
}

#[test]
fn mapping_version_mismatch_holds_every_field() {
    let specs = vec![FieldSpec {
        field_id: "a".to_string(),
        protected: false,
    }];
    let inputs = vec![FieldInput {
        base: Observation::Absent,
        local: Observation::Absent,
        remote: Observation::Absent,
    }];
    let out = plan_fields(&specs, &inputs, MappingVersion(1), MappingVersion(2));
    assert_eq!(
        out.fields[0].decision,
        FieldDecision::Hold {
            reason: HoldReason::MappingMismatch
        }
    );
}
