//! Tests for the Fluent Bit config lint (code#25251).
//!
//! Named oracles: the issue's three checks — a critical input
//! must buffer on the filesystem (`storage.type filesystem`),
//! the filesystem buffer must be bounded on both axes
//! (`storage.max_chunks_up`, `storage.total_limit_size`), and
//! `Mem_Buf_Limit` on a filesystem-backed input is a bound that
//! does not exist, so it is flagged wherever it appears.

use idp_provider::fluentbit_lint::{Problem, lint};

const CRITICAL: &[&str] = &["tail"];

#[test]
fn compliant_critical_input_passes() {
    let config = r#"
[INPUT]
    Name tail
    Path /var/log/app.log
    Tag app
    storage.type filesystem
    storage.max_chunks_up 128
    storage.total_limit_size 100M
"#;
    assert_eq!(lint(config, CRITICAL), vec![]);
}

#[test]
fn critical_input_on_memory_storage_is_flagged() {
    // No storage.type at all: the memory default.
    let config = r#"
[INPUT]
    Name tail
    Path /var/log/app.log
    Tag app
"#;
    let findings = lint(config, CRITICAL);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].plugin, "tail");
    assert_eq!(findings[0].input, "app");
    assert_eq!(
        findings[0].problems,
        vec![Problem::StorageNotFilesystem("memory".to_string())]
    );
    // An explicit non-filesystem value is named as-is.
    let config = config.replace("Tag app", "Tag app\n    storage.type memory");
    let findings = lint(&config, CRITICAL);
    assert_eq!(
        findings[0].problems,
        vec![Problem::StorageNotFilesystem("memory".to_string())]
    );
}

#[test]
fn critical_filesystem_input_without_bounds_is_flagged() {
    let config = r#"
[INPUT]
    Name tail
    Tag app
    storage.type filesystem
"#;
    let findings = lint(config, CRITICAL);
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].problems,
        vec![Problem::MissingMaxChunksUp, Problem::MissingTotalLimitSize]
    );
}

#[test]
fn non_positive_bounds_are_flagged_with_their_values() {
    let config = r#"
[INPUT]
    Name tail
    Tag app
    storage.type filesystem
    storage.max_chunks_up 0
    storage.total_limit_size unlimited
"#;
    let findings = lint(config, CRITICAL);
    assert_eq!(
        findings[0].problems,
        vec![
            Problem::MaxChunksUpNotPositiveInt("0".to_string()),
            Problem::TotalLimitSizeNotPositiveSize("unlimited".to_string()),
        ]
    );
}

#[test]
fn size_suffixes_parse_as_bounds() {
    for size in ["1024", "512K", "100M", "1G", "2GB", "10m"] {
        let config = format!(
            "\n[INPUT]\n    Name tail\n    Tag app\n    storage.type filesystem\n    storage.max_chunks_up 8\n    storage.total_limit_size {size}\n"
        );
        assert_eq!(lint(&config, CRITICAL), vec![], "size {size} must pass");
    }
    for size in ["0", "0M", "-5M", "1.5G", ""] {
        let config = format!(
            "\n[INPUT]\n    Name tail\n    Tag app\n    storage.type filesystem\n    storage.max_chunks_up 8\n    storage.total_limit_size {size}\n"
        );
        let findings = lint(&config, CRITICAL);
        assert_eq!(findings.len(), 1, "size {size:?} must be flagged");
        assert!(matches!(
            findings[0].problems[0],
            Problem::TotalLimitSizeNotPositiveSize(_)
        ));
    }
}

#[test]
fn mem_buf_limit_on_filesystem_input_is_flagged() {
    // Even on an otherwise compliant critical input.
    let config = r#"
[INPUT]
    Name tail
    Tag app
    storage.type filesystem
    storage.max_chunks_up 128
    storage.total_limit_size 100M
    Mem_Buf_Limit 10MB
"#;
    let findings = lint(config, CRITICAL);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].problems, vec![Problem::MemBufLimitOnFilesystem]);
    // And on a non-critical filesystem input too: the check is
    // about the setting being inert, not about criticality.
    let config = config.replace("Name tail", "Name dummy");
    let findings = lint(&config, CRITICAL);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].problems, vec![Problem::MemBufLimitOnFilesystem]);
}

#[test]
fn mem_buf_limit_on_memory_input_is_legitimate() {
    // On a memory-backed (non-critical) input the limit is the
    // real bound, so nothing is flagged.
    let config = r#"
[INPUT]
    Name dummy
    Tag probe
    Mem_Buf_Limit 10MB
"#;
    assert_eq!(lint(config, CRITICAL), vec![]);
}

#[test]
fn non_critical_inputs_need_no_filesystem_storage() {
    let config = r#"
[INPUT]
    Name dummy
    Tag probe

[INPUT]
    Name tail
    Tag app
    storage.type filesystem
    storage.max_chunks_up 128
    storage.total_limit_size 100M
"#;
    assert_eq!(lint(config, CRITICAL), vec![]);
}

#[test]
fn keys_and_values_are_case_insensitive() {
    let config = r#"
[input]
    name TAIL
    tag app
    Storage.Type FileSystem
    STORAGE.MAX_CHUNKS_UP 128
    storage.total_limit_size 100M
"#;
    assert_eq!(lint(config, CRITICAL), vec![]);
}

#[test]
fn outputs_and_comments_are_ignored() {
    let config = r#"
# storage.type memory would be a problem on an input
[INPUT]
    Name tail
    Tag app
    storage.type filesystem
    storage.max_chunks_up 128
    storage.total_limit_size 100M

[OUTPUT]
    Name s3
    storage.type memory
    Mem_Buf_Limit 10MB
"#;
    assert_eq!(lint(config, CRITICAL), vec![]);
}

#[test]
fn unnamed_input_is_reported_by_position() {
    let config = "\n[INPUT]\n    storage.type filesystem\n    Mem_Buf_Limit 10MB\n";
    let findings = lint(config, CRITICAL);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].input, "input #1");
    assert_eq!(findings[0].problems, vec![Problem::MemBufLimitOnFilesystem]);
}
