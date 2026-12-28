#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::access`.
//!
//! Covers fail-closed `AccessPolicy` authorization, shared-clone mutation
//! semantics, `parse_allowed_nodes` comment/BOM/deduplication rules, and
//! `load_allowed_nodes` fail-closed filesystem handling.

use id_core::access::{ALLOWED_NODES_FILE, AccessPolicy, load_allowed_nodes, parse_allowed_nodes};
use iroh_base::{EndpointId, SecretKey};
use tempfile::TempDir;

fn node_id(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn allowed_nodes_filename_constant_matches_spec() {
    assert_eq!(ALLOWED_NODES_FILE, ".iroh-allowed");
}

#[test]
fn access_policy_mode_and_default_matrix() {
    let a = node_id(1);
    let b = node_id(2);
    let outsider = node_id(3);

    struct Case {
        label: &'static str,
        policy: AccessPolicy,
        expect_open: bool,
        expect_a: bool,
        expect_b: bool,
        expect_outsider: bool,
        expect_writer_count: usize,
    }

    let cases = [
        Case {
            label: "default is restricted and empty",
            policy: AccessPolicy::default(),
            expect_open: false,
            expect_a: false,
            expect_b: false,
            expect_outsider: false,
            expect_writer_count: 0,
        },
        Case {
            label: "restricted empty denies all",
            policy: AccessPolicy::restricted([]),
            expect_open: false,
            expect_a: false,
            expect_b: false,
            expect_outsider: false,
            expect_writer_count: 0,
        },
        Case {
            label: "restricted set allows only listed nodes",
            policy: AccessPolicy::restricted([a, b]),
            expect_open: false,
            expect_a: true,
            expect_b: true,
            expect_outsider: false,
            expect_writer_count: 2,
        },
        Case {
            label: "open allows any peer with empty explicit writers",
            policy: AccessPolicy::open(),
            expect_open: true,
            expect_a: true,
            expect_b: true,
            expect_outsider: true,
            expect_writer_count: 0,
        },
    ];

    for case in cases {
        assert_eq!(case.policy.is_open(), case.expect_open, "{}", case.label);
        assert_eq!(case.policy.can_write(&a), case.expect_a, "{}", case.label);
        assert_eq!(case.policy.can_write(&b), case.expect_b, "{}", case.label);
        assert_eq!(
            case.policy.can_write(&outsider),
            case.expect_outsider,
            "{}",
            case.label
        );
        assert_eq!(
            case.policy.writers().len(),
            case.expect_writer_count,
            "{}",
            case.label
        );
    }
}

#[test]
fn access_policy_allow_revoke_and_clone_sharing() {
    let a = node_id(10);
    let b = node_id(11);
    let c = node_id(12);

    let policy = AccessPolicy::restricted([a]);
    let sibling = policy.clone();

    assert!(sibling.can_write(&a));
    assert!(!sibling.can_write(&b));

    policy.allow(b);
    policy.allow(b);
    assert!(sibling.can_write(&b));
    assert_eq!(sibling.writers().len(), 2);

    assert!(policy.revoke(&a));
    assert!(!policy.revoke(&a));
    assert!(!policy.revoke(&c));
    assert!(!sibling.can_write(&a));
    assert!(sibling.can_write(&b));
    assert_eq!(sibling.writers(), vec![b]);

    let open = AccessPolicy::open();
    open.allow(c);
    assert!(open.is_open());
    assert!(open.can_write(&a));
    assert!(!open.revoke(&c));
    assert!(open.writers().is_empty());
}

#[test]
fn parse_allowed_nodes_table_handles_bom_comments_invalid_and_dedup() {
    let a = node_id(21);
    let b = node_id(22);
    let c = node_id(23);

    let bom_and_inline = format!("\u{FEFF}{a} # primary\n  # full line comment\n\n{b}\t# second\n");
    let duplicate_and_garbage = format!("{b}\nnot-a-valid-key\n{a}\n{b}\n  {c}  \n{a}\n");
    let comments_only = "# header\n   \n# footer\n";

    let cases: [(&str, &str, Vec<EndpointId>); 4] = [
        ("empty text", "", vec![]),
        ("comments and blanks only", comments_only, vec![]),
        ("leading utf8 bom and inline comments", &bom_and_inline, vec![a, b]),
        (
            "deduplicates preserving first-seen order and skips garbage",
            &duplicate_and_garbage,
            vec![b, a, c],
        ),
    ];

    for (label, input, expected) in cases {
        assert_eq!(parse_allowed_nodes(input), expected, "{label}");
    }
}

#[test]
fn load_allowed_nodes_filesystem_matrix() {
    let a = node_id(31);
    let b = node_id(32);

    let missing_dir = TempDir::new().unwrap();
    assert!(load_allowed_nodes(missing_dir.path()).is_empty());

    let valid_dir = TempDir::new().unwrap();
    let content = format!("# allowed writers\n{a}\n{b} # backup\n{a}\n");
    std::fs::write(valid_dir.path().join(ALLOWED_NODES_FILE), content).unwrap();
    assert_eq!(load_allowed_nodes(valid_dir.path()), vec![a, b]);

    let dir_collision = TempDir::new().unwrap();
    std::fs::create_dir(dir_collision.path().join(ALLOWED_NODES_FILE)).unwrap();
    assert!(load_allowed_nodes(dir_collision.path()).is_empty());
}
