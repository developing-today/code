#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::DashboardBuilder;
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, OptOutList, serve,
    serve_world, served_world_ids,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;

fn author_hex(seed: u8) -> String {
    encode_hex(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn minimal_journal(world_id: &str) -> Vec<u8> {
    let entry = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: MAX_JOURNAL_VERSION,
    };
    let mut buf = serde_json::to_vec(&entry).unwrap();
    buf.push(b'\n');
    buf
}

#[test]
fn endpoint_enforces_author_role_and_opt_out() {
    let author = author_hex(3);
    let other = author_hex(4);

    let mut builder = DashboardBuilder::new(&author, 10_000).unwrap();
    let j1 = minimal_journal("w1");
    let j2 = minimal_journal("w2");
    builder
        .add_world("w1", j1.as_slice(), &Records::new())
        .unwrap();
    builder
        .add_world("w2", j2.as_slice(), &Records::new())
        .unwrap();
    let dash = builder.finish(None);

    let mut opt_out = OptOutList::new(&author).unwrap();
    opt_out.opt_out("w2");
    assert!(opt_out.is_opted_out("w2"));
    assert_eq!(served_world_ids(&dash, &opt_out), vec!["w1".to_owned()]);

    // Unauthenticated rejected
    assert!(matches!(
        serve(&dash, None, &opt_out),
        Err(EndpointError::Unauthenticated)
    ));

    // Wrong author rejected
    let wrong_caller = CallerAuth {
        author: other,
        role: EndpointRole::Author,
    };
    assert!(matches!(
        serve(&dash, Some(&wrong_caller), &opt_out),
        Err(EndpointError::NotAuthor)
    ));

    // Non-author role rejected
    let mod_caller = CallerAuth {
        author: author.clone(),
        role: EndpointRole::Moderator,
    };
    assert!(serve(&dash, Some(&mod_caller), &opt_out).is_err());

    // Author receives only non-opted-out worlds
    let ok_caller = CallerAuth {
        author,
        role: EndpointRole::Author,
    };
    let view = serve(&dash, Some(&ok_caller), &opt_out).unwrap();
    assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
    assert!(view.world("w1").is_some());
    assert!(view.world("w2").is_none());
    assert!(serve_world(&dash, Some(&ok_caller), &opt_out, "w1").is_ok());
    assert!(serve_world(&dash, Some(&ok_caller), &opt_out, "w2").is_err());
}
