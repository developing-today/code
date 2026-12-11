use fleet_queue::work::journal::{
    CheckpointError, CommitRef, JournalVisibility, CHECKPOINT_SCHEMA_VERSION,
    HANDOFF_SCHEMA_VERSION,
};

#[test]
fn journal_schema_versions_and_visibilities_are_stable() {
    assert_eq!(CHECKPOINT_SCHEMA_VERSION, "fleet.journal-checkpoint/v1");
    assert_eq!(HANDOFF_SCHEMA_VERSION, "fleet.journal-handoff/v1");
    assert_eq!(JournalVisibility::Private.as_str(), "private");
    assert_eq!(JournalVisibility::Internal.as_str(), "internal");
    assert_eq!(
        JournalVisibility::PublicProjection.as_str(),
        "public_projection"
    );
}

#[test]
fn commit_ref_validate_accepts_valid_and_rejects_empty_fields() {
    let valid = CommitRef {
        branch: "main".to_string(),
        head_sha: "af281908a2404bc6843cdb0e49bf6e9c7c4c8ba4".to_string(),
    };
    assert!(valid.validate().is_ok());

    let missing_branch = CommitRef {
        branch: String::new(),
        head_sha: "af281908a2404bc6843cdb0e49bf6e9c7c4c8ba4".to_string(),
    };
    assert!(missing_branch.validate().is_err());

    let missing_sha = CommitRef {
        branch: "main".to_string(),
        head_sha: String::new(),
    };
    assert!(missing_sha.validate().is_err());
}

#[test]
fn checkpoint_error_codes_are_non_empty() {
    let errors = [
        CheckpointError::MissingCommitIdentity,
        CheckpointError::InvalidSchema {
            detail: "bad".to_string(),
        },
        CheckpointError::UnsupportedVersion {
            schema_version: "v99".to_string(),
        },
        CheckpointError::NonPrivateVisibility {
            visibility: "public".to_string(),
        },
        CheckpointError::SecretPath {
            path: ".env".to_string(),
        },
        CheckpointError::ConflictingTestState {
            name: "unit".to_string(),
        },
    ];
    for err in errors {
        assert!(!err.code().is_empty());
    }
}
