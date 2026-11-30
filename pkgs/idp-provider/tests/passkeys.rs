//! Passkey store + ceremony core tests (#16731, slice 1 of
//! #13973).
//!
//! Oracles: the WebAuthn ceremony itself, run end to end against
//! the maintained software authenticator (`SoftPasskey` from
//! webauthn-authenticator-rs) — registration and assertion are
//! real attestation/assertion verifications by webauthn-rs, not
//! fixtures; sign-count monotonicity is WebAuthn §21's clone
//! detection rule; the store's append-only history is checked the
//! same way the identity store's is (events in order, triggers
//! refuse rewrites).

use idp_provider::passkeys::{
    BINDING_PATH, BINDING_STANDALONE, PasskeyService, PasskeyStore, STATUS_ACTIVE, STATUS_REVOKED,
};
use url::Url;
use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};

const RP_ID: &str = "localhost";
const ORIGIN: &str = "http://localhost:8911";
const ACCOUNT: &str = "acct-owner";
const ACTOR: &str = "established-session";

fn service() -> PasskeyService {
    PasskeyService::new(
        RP_ID,
        ORIGIN,
        "Fleet IdP",
        PasskeyStore::open(None).expect("in-memory passkey store"),
    )
    .expect("passkey service")
}

fn authenticator() -> WebauthnAuthenticator<SoftPasskey> {
    // falsify_uv: the provider's ceremonies require user verification,
    // which the software token cannot perform; the flag lets it assert
    // UV without a real check, exactly what a test token is for.
    WebauthnAuthenticator::new(SoftPasskey::new(true))
}

fn origin() -> Url {
    Url::parse(ORIGIN).expect("origin url")
}

/// Register one passkey for the account through the full ceremony
/// and return its credential id.
fn register(
    svc: &PasskeyService,
    auth: &mut WebauthnAuthenticator<SoftPasskey>,
    name: &str,
    binding: &str,
) -> String {
    let (ccr, state) = svc
        .begin_registration(ACCOUNT, "owner@example.com", "Owner")
        .expect("begin registration");
    let response = auth
        .do_registration(origin(), ccr)
        .expect("authenticator registration");
    let (provider, subject) = if binding == BINDING_PATH {
        (Some("google"), Some("google-subject-1"))
    } else {
        (None, None)
    };
    svc.finish_registration(
        ACCOUNT, &state, &response, name, binding, provider, subject, ACTOR,
    )
    .expect("finish registration")
    .credential_id
}

#[test]
fn registration_round_trip_then_authentication_succeeds() {
    let svc = service();
    let mut auth = authenticator();
    let cred_id = register(&svc, &mut auth, "laptop key", BINDING_PATH);

    // The stored row carries the binding model of #13973 §4:
    // path-bound to the creating sign-in path, attached to that
    // provider, active, never used yet.
    let rows = svc.store().list_for_account(ACCOUNT).expect("list");
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.credential_id, cred_id);
    assert_eq!(row.binding, BINDING_PATH);
    assert_eq!(row.bound_provider.as_deref(), Some("google"));
    assert_eq!(row.bound_subject.as_deref(), Some("google-subject-1"));
    assert_eq!(row.providers, vec!["google".to_string()]);
    assert_eq!(row.status, STATUS_ACTIVE);
    assert_eq!(row.sign_count, 0);
    assert!(row.last_used_at.is_none());

    // A real assertion against the stored credential verifies,
    // advances the sign counter, and stamps last-used.
    let (rcr, state) = svc.begin_authentication(ACCOUNT).expect("begin auth");
    let assertion = auth
        .do_authentication(origin(), rcr)
        .expect("authenticator assertion");
    let after = svc
        .finish_authentication(&state, &assertion, ACTOR)
        .expect("finish auth");
    assert_eq!(after.credential_id, cred_id);
    assert_eq!(after.sign_count, 1);
    assert!(after.last_used_at.is_some());

    // The history shows the full ceremony trail, in order.
    let history = svc.store().events().expect("events");
    let events: Vec<&str> = history.iter().map(|e| e.event.as_str()).collect();
    assert_eq!(events, vec!["passkey_register", "passkey_auth"]);
}

#[test]
fn replayed_assertion_is_rejected_as_clone() {
    // Oracle: WebAuthn §21 — an assertion whose sign counter does
    // not advance past the stored counter may be a cloned
    // credential and must be rejected.
    let svc = service();
    let mut auth = authenticator();
    register(&svc, &mut auth, "key", BINDING_STANDALONE);

    let (rcr, state) = svc.begin_authentication(ACCOUNT).expect("begin auth");
    let assertion = auth
        .do_authentication(origin(), rcr)
        .expect("authenticator assertion");
    svc.finish_authentication(&state, &assertion, ACTOR)
        .expect("first authentication");

    // Replaying the very same assertion response (same challenge
    // state is gone with a real RP; here the counter is the
    // oracle): begin a fresh ceremony and present the recorded
    // response — its counter no longer advances.
    let (_rcr2, state2) = svc.begin_authentication(ACCOUNT).expect("begin auth 2");
    let err = svc
        .finish_authentication(&state2, &assertion, ACTOR)
        .expect_err("replayed assertion must be rejected");
    assert!(
        err.contains("sign-count regression") || err.contains("verification failed"),
        "unexpected replay error: {err}"
    );

    // The denial is audited, and the stored counter did not move
    // backwards or forwards on the replay.
    let events = svc.store().events().expect("events");
    assert_eq!(events.last().unwrap().event, "passkey_auth_denied");
    let rows = svc.store().list_for_account(ACCOUNT).expect("list");
    assert_eq!(rows[0].sign_count, 1);
}

#[test]
fn revoked_credential_assertion_is_denied_and_audited() {
    let svc = service();
    let mut auth = authenticator();
    let cred_id = register(&svc, &mut auth, "key", BINDING_STANDALONE);

    assert!(svc.store().revoke(&cred_id, ACTOR).expect("revoke"));
    // A second revoke is a no-op: the credential was not active.
    assert!(!svc.store().revoke(&cred_id, ACTOR).expect("re-revoke"));
    let rows = svc.store().list_for_account(ACCOUNT).expect("list");
    assert_eq!(rows[0].status, STATUS_REVOKED);

    // With no active passkey left, the account cannot even begin
    // an authentication ceremony.
    let err = svc
        .begin_authentication(ACCOUNT)
        .expect_err("revoked-only account cannot begin authentication");
    assert!(err.contains("no active passkey"), "unexpected error: {err}");

    // The revocation itself is in the history.
    let events = svc.store().events().expect("events");
    assert_eq!(events.last().unwrap().event, "passkey_revoke");
}

#[test]
fn revoked_credential_denied_at_finish_even_if_begun_while_active() {
    // The race the store guards: revocation lands between begin
    // and finish. Begin while active, revoke, then finish — the
    // finish must refuse and audit the denial.
    let svc = service();
    let mut auth = authenticator();
    let cred_id = register(&svc, &mut auth, "key", BINDING_STANDALONE);

    let (rcr, state) = svc.begin_authentication(ACCOUNT).expect("begin auth");
    let assertion = auth
        .do_authentication(origin(), rcr)
        .expect("authenticator assertion");
    assert!(svc.store().revoke(&cred_id, ACTOR).expect("revoke"));

    let err = svc
        .finish_authentication(&state, &assertion, ACTOR)
        .expect_err("revoked credential must be denied at finish");
    assert!(err.contains("revoked"), "unexpected error: {err}");
    let events = svc.store().events().expect("events");
    assert_eq!(events.last().unwrap().event, "passkey_auth_denied");
}

#[test]
fn multiple_passkeys_per_account_coexist() {
    // Oracle: #13973 §4's merge constraint — passkeys are
    // unlimited per account; three registrations on one account
    // (the §5 slice-2 shape) must all store and list.
    let svc = service();
    let mut auth = authenticator();
    let a = register(&svc, &mut auth, "one", BINDING_PATH);
    let b = register(&svc, &mut auth, "two", BINDING_STANDALONE);
    let c = register(&svc, &mut auth, "three", BINDING_STANDALONE);
    assert_ne!(a, b);
    assert_ne!(b, c);

    let rows = svc.store().list_for_account(ACCOUNT).expect("list");
    assert_eq!(rows.len(), 3);
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["one", "two", "three"]);

    // Attaching one passkey to a second provider grows only its
    // attachment set, with an audit event.
    assert!(
        svc.store()
            .attach_provider(&a, "github", ACTOR)
            .expect("attach")
    );
    assert!(
        !svc.store()
            .attach_provider(&a, "github", ACTOR)
            .expect("re-attach is a no-op")
    );
    let rows = svc.store().list_for_account(ACCOUNT).expect("list");
    assert_eq!(
        rows[0].providers,
        vec!["github".to_string(), "google".to_string()]
    );
    let events = svc.store().events().expect("events");
    assert_eq!(events.last().unwrap().event, "passkey_attach");
}

#[test]
fn binding_shapes_are_validated() {
    let svc = service();
    let mut auth = authenticator();
    let (ccr, state) = svc
        .begin_registration(ACCOUNT, "owner@example.com", "Owner")
        .expect("begin registration");
    let response = auth
        .do_registration(origin(), ccr)
        .expect("authenticator registration");
    // A path binding without its path is refused before anything
    // is stored.
    let err = svc
        .finish_registration(
            ACCOUNT,
            &state,
            &response,
            "bad",
            BINDING_PATH,
            None,
            None,
            ACTOR,
        )
        .expect_err("path binding without a path must be refused");
    assert!(err.contains("must name its bound provider"), "{err}");
    assert!(
        svc.store()
            .list_for_account(ACCOUNT)
            .expect("list")
            .is_empty()
    );
}

#[test]
fn attach_detach_and_rename_are_audited() {
    // Oracle: #17188 acceptance — one passkey attached to two
    // providers; detach and rename are surface acts in the
    // append-only history, in order.
    let svc = service();
    let mut auth = authenticator();
    let cred_id = register(&svc, &mut auth, "laptop key", BINDING_PATH);
    let store = svc.store();

    let row = store
        .credential(&cred_id)
        .expect("read")
        .expect("exists")
        .0;
    assert_eq!(row.providers, vec!["google".to_string()]);

    assert!(
        store
            .attach_provider(&cred_id, "microsoft", ACTOR)
            .expect("attach")
    );
    // Attaching the same provider again is a no-op, not an event.
    assert!(
        !store
            .attach_provider(&cred_id, "microsoft", ACTOR)
            .expect("re-attach")
    );
    let row = store
        .credential(&cred_id)
        .expect("read")
        .expect("exists")
        .0;
    assert_eq!(
        row.providers,
        vec!["google".to_string(), "microsoft".to_string()]
    );

    assert!(
        store
            .detach_provider(&cred_id, "microsoft", ACTOR)
            .expect("detach")
    );
    assert!(
        !store
            .detach_provider(&cred_id, "microsoft", ACTOR)
            .expect("re-detach")
    );
    let row = store
        .credential(&cred_id)
        .expect("read")
        .expect("exists")
        .0;
    assert_eq!(row.providers, vec!["google".to_string()]);

    assert!(store.rename(&cred_id, "work laptop key", ACTOR).expect("rename"));
    assert!(store.rename(&cred_id, "  ", ACTOR).is_err());
    let row = store
        .credential(&cred_id)
        .expect("read")
        .expect("exists")
        .0;
    assert_eq!(row.name, "work laptop key");

    let events: Vec<&str> = store
        .events()
        .expect("events")
        .iter()
        .map(|e| e.event.as_str())
        .collect();
    assert_eq!(
        events,
        vec!["passkey_register", "passkey_attach", "passkey_detach", "passkey_rename"]
    );
}

#[test]
fn slice2_policy_shapes() {
    // Oracle: #13973 §5 slice 2 — the policy's shapes: a
    // path-bound passkey, a standalone passkey (empty attachment
    // set), and three passkeys coexisting on one account.
    let svc = service();
    let mut auth = authenticator();
    let path_bound = register(&svc, &mut auth, "path key", BINDING_PATH);
    let standalone = register(&svc, &mut auth, "distinct key", BINDING_STANDALONE);
    let third = register(&svc, &mut auth, "spare key", BINDING_PATH);

    let rows = svc.store().list_for_account(ACCOUNT).expect("list");
    assert_eq!(rows.len(), 3);
    let by_id = |id: &str| rows.iter().find(|r| r.credential_id == id).expect("row");

    let row = by_id(&path_bound);
    assert_eq!(row.binding, BINDING_PATH);
    assert_eq!(row.bound_provider.as_deref(), Some("google"));
    assert_eq!(row.providers, vec!["google".to_string()]);

    let row = by_id(&standalone);
    assert_eq!(row.binding, BINDING_STANDALONE);
    assert_eq!(row.bound_provider, None);
    assert!(row.providers.is_empty());

    assert_eq!(by_id(&third).binding, BINDING_PATH);
}
