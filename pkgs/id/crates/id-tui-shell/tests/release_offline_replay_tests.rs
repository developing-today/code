//! Defensive offline-replay verification tests for `id_tui_shell::release`
//! (Refs #19253, #20452).
//!
//! Exercises frame type-confusion rejection, ANSI/BiDi control sanitization on
//! host `error` frames, `active_module_hash` / `active_module_provenance`
//! mismatch and malformed provenance rejection, untrusted/incomplete bundle
//! fail-closed handling, exact `VerifiedRelease::matches_ticket` semantics,
//! `verify_ticket` refusal of blank fields / world mismatch / moduleless hosts,
//! and `ReleaseError` display and predicate exclusivity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id::commands::world::TicketRelease;
use id_tui_shell::frames::ModuleIdentity;
use id_tui_shell::present::is_escape_free;
use id_tui_shell::release::{ReleaseError, VerifiedRelease, verify_module_info, verify_ticket};
use serde_json::{Value, json};

const SAMPLE_HASH: &str = "deadbeef";

fn sample_bundle_build() -> Value {
    json!({
        "schema_version": 1,
        "program": {"author": "aa", "name": "demo", "version": 1, "content_hash": SAMPLE_HASH},
        "abi": {"family": "plaza", "version": 1},
        "lineage": [],
        "bundle_signature": "00",
        "release_manifest": "{}",
        "release_proof_signature": "00",
        "publisher_trust": {"basis": "signature_verified", "publisher": "aa"},
    })
}

fn sample_module_info(build: Value) -> Value {
    json!({
        "type": "module_info",
        "world_id": "lobby",
        "current_sequence": 5,
        "active_module_hash": SAMPLE_HASH,
        "active_module_provenance": {"origin": "bundle", "build": build},
    })
}

#[test]
fn offline_replay_non_object_and_unknown_type_frames_fail_with_reply_error() {
    for frame in [
        Value::Null,
        json!(true),
        json!(42),
        json!("module_info"),
        json!(["module_info"]),
        json!({"type": 123}),
        json!({"type": "join_ok"}),
        json!({}),
    ] {
        let err = verify_module_info(&frame).unwrap_err();
        assert!(err.is_reply_error(), "expected Reply for {frame}: {err}");
        assert!(!err.is_unverified());
        assert!(
            format!("{err}").contains("did not answer with module_info"),
            "{err}"
        );
    }
}

#[test]
fn offline_replay_error_frame_sanitizes_ansi_and_bidi_controls_and_handles_non_string_message() {
    let hostile = json!({
        "type": "error",
        "message": "denied \x1b[31mRED\x1b[0m \u{202E}spoof\u{2066} ok",
    });
    let err = verify_module_info(&hostile).unwrap_err();
    match &err {
        ReleaseError::Reply(msg) => {
            assert!(is_escape_free(msg), "unsanitized error message: {msg:?}");
            assert!(!msg.contains('\x1b'));
            assert!(!msg.contains('\u{202E}'));
            assert!(!msg.contains('\u{2066}'));
            assert!(msg.contains("denied"));
            assert!(msg.contains("ok"));
        }
        ReleaseError::Unverified(other) => panic!("expected Reply, got Unverified({other})"),
    }

    for non_string in [Value::Null, json!(123), json!(["a"]), json!({"k": "v"})] {
        let frame = json!({"type": "error", "message": non_string});
        let err = verify_module_info(&frame).unwrap_err();
        assert!(err.is_reply_error());
        assert!(format!("{err}").contains("no message"), "{err}");
    }
}

#[test]
fn offline_replay_active_module_hash_type_confusion_and_orphan_provenance_rejected() {
    for bad_hash in [json!(true), json!(0), json!([]), json!({})] {
        let frame = json!({
            "type": "module_info",
            "world_id": "lobby",
            "active_module_hash": bad_hash,
        });
        let err = verify_module_info(&frame).unwrap_err();
        assert!(err.is_reply_error());
        assert!(format!("{err}").contains("not a string"), "{err}");
    }

    for orphan_prov in [json!({}), json!("raw"), json!(1), json!([])] {
        let frame = json!({
            "type": "module_info",
            "world_id": "lobby",
            "active_module_hash": null,
            "active_module_provenance": orphan_prov,
        });
        let err = verify_module_info(&frame).unwrap_err();
        assert!(err.is_reply_error());
        assert!(
            format!("{err}")
                .contains("active_module_provenance present without active_module_hash"),
            "{err}"
        );
    }

    // Absent or null hash with absent or null provenance cleanly yields Ok(None).
    assert_eq!(
        verify_module_info(&json!({"type": "module_info"})),
        Ok(None)
    );
    assert_eq!(
        verify_module_info(&json!({
            "type": "module_info",
            "active_module_hash": null,
            "active_module_provenance": null,
        })),
        Ok(None)
    );
}

#[test]
fn offline_replay_missing_malformed_and_non_bundle_provenance_rejected_as_unverified() {
    let missing_prov = json!({
        "type": "module_info",
        "world_id": "lobby",
        "active_module_hash": SAMPLE_HASH,
    });
    let err = verify_module_info(&missing_prov).unwrap_err();
    assert!(err.is_unverified());
    assert!(format!("{err}").contains("no recorded provenance"), "{err}");

    for malformed in [json!("str"), json!(42), json!({})] {
        let frame = json!({
            "type": "module_info",
            "world_id": "lobby",
            "active_module_hash": SAMPLE_HASH,
            "active_module_provenance": malformed,
        });
        let err = verify_module_info(&frame).unwrap_err();
        assert!(err.is_unverified());
        assert!(format!("{err}").contains("malformed"), "{err}");
    }

    let artifact = json!({
        "type": "module_info",
        "world_id": "lobby",
        "active_module_hash": SAMPLE_HASH,
        "active_module_provenance": {"origin": "artifact"},
    });
    let err = verify_module_info(&artifact).unwrap_err();
    assert!(err.is_unverified());
    assert!(
        format!("{err}").contains("not a signed program bundle"),
        "{err}"
    );
}

#[test]
fn offline_replay_untrusted_and_incomplete_bundle_provenance_fail_closed() {
    // Missing publisher_trust is rejected.
    let mut no_trust = sample_bundle_build();
    no_trust
        .as_object_mut()
        .expect("object")
        .remove("publisher_trust");
    let err = verify_module_info(&sample_module_info(no_trust)).unwrap_err();
    assert!(err.is_unverified());

    // Untrusted bases are rejected.
    for basis in ["no_trust_list", "server_compiled"] {
        let mut untrusted = sample_bundle_build();
        untrusted["publisher_trust"]["basis"] = json!(basis);
        let err = verify_module_info(&sample_module_info(untrusted)).unwrap_err();
        assert!(err.is_unverified(), "{basis}");
    }

    // Missing release declaration fields are rejected.
    for field in ["release_manifest", "release_proof_signature"] {
        let mut incomplete = sample_bundle_build();
        incomplete.as_object_mut().expect("object").remove(field);
        let err = verify_module_info(&sample_module_info(incomplete)).unwrap_err();
        assert!(err.is_unverified(), "{field}");
    }

    // Bogus signatures fail verification closed.
    let err = verify_module_info(&sample_module_info(sample_bundle_build())).unwrap_err();
    assert!(err.is_unverified());
    assert!(!err.is_reply_error());
}

#[test]
fn offline_replay_verified_release_matches_ticket_enforces_exact_triple_and_rejects_missing_identity()
 {
    let ticket = TicketRelease {
        module_hash: "aa11".to_owned(),
        release_identity: "bb22".to_owned(),
        publisher: "cc33".to_owned(),
    };
    let exact = VerifiedRelease {
        identity: ModuleIdentity {
            module_hash: "aa11".to_owned(),
            release_identity: Some("bb22".to_owned()),
        },
        publisher: "cc33".to_owned(),
    };
    assert!(exact.matches_ticket(&ticket));

    // Missing release_identity on VerifiedRelease never matches a ticket.
    let missing_rel_id = VerifiedRelease {
        identity: ModuleIdentity {
            module_hash: "aa11".to_owned(),
            release_identity: None,
        },
        publisher: "cc33".to_owned(),
    };
    assert!(!missing_rel_id.matches_ticket(&ticket));

    // Case differences and trailing whitespace must not match.
    for bad_ticket in [
        TicketRelease {
            module_hash: "AA11".to_owned(),
            ..ticket.clone()
        },
        TicketRelease {
            release_identity: "BB22".to_owned(),
            ..ticket.clone()
        },
        TicketRelease {
            publisher: "CC33".to_owned(),
            ..ticket.clone()
        },
        TicketRelease {
            module_hash: "aa11 ".to_owned(),
            ..ticket
        },
    ] {
        assert!(!exact.matches_ticket(&bad_ticket));
    }
}

#[test]
fn offline_replay_verify_ticket_rejects_blank_fields_world_mismatch_and_moduleless_hosts() {
    let valid_ticket = TicketRelease {
        module_hash: SAMPLE_HASH.to_owned(),
        release_identity: "rel-id-1".to_owned(),
        publisher: "pub-key-1".to_owned(),
    };
    let moduleless = json!({
        "type": "module_info",
        "world_id": "lobby",
        "active_module_hash": null,
        "active_module_provenance": null,
    });

    // Moduleless host cannot satisfy a ticket.
    assert!(verify_ticket(&moduleless, "lobby", &valid_ticket).is_none());

    // Blank world or blank ticket fields are rejected before verification.
    assert!(verify_ticket(&moduleless, "", &valid_ticket).is_none());
    assert!(verify_ticket(&moduleless, "\t ", &valid_ticket).is_none());
    for blank_ticket in [
        TicketRelease {
            module_hash: " ".to_owned(),
            ..valid_ticket.clone()
        },
        TicketRelease {
            release_identity: "\n".to_owned(),
            ..valid_ticket.clone()
        },
        TicketRelease {
            publisher: String::new(),
            ..valid_ticket.clone()
        },
    ] {
        assert!(verify_ticket(&moduleless, "lobby", &blank_ticket).is_none());
    }

    // Missing, non-string, or mismatched world_id is rejected.
    for bad_world_frame in [
        json!({"type": "module_info", "active_module_hash": null}),
        json!({"type": "module_info", "world_id": 99, "active_module_hash": null}),
        json!({"type": "module_info", "world_id": "other", "active_module_hash": null}),
        json!({"type": "error", "world_id": "lobby", "message": "secret-token"}),
        sample_module_info(sample_bundle_build()),
    ] {
        assert!(verify_ticket(&bad_world_frame, "lobby", &valid_ticket).is_none());
    }
}

#[test]
fn offline_replay_release_error_display_and_predicate_exclusivity() {
    let reply = ReleaseError::Reply("bad frame".to_owned());
    let unverified = ReleaseError::Unverified("sig mismatch".to_owned());

    assert!(reply.is_reply_error());
    assert!(!reply.is_unverified());
    assert_eq!(format!("{reply}"), "release preflight failed: bad frame");

    assert!(unverified.is_unverified());
    assert!(!unverified.is_reply_error());
    assert_eq!(format!("{unverified}"), "release unavailable: sig mismatch");

    let err_obj: &dyn Error = &unverified;
    assert!(err_obj.source().is_none());
}
