#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::DashboardBuilder;
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;

fn hex_key(seed: u8) -> String {
    let key = SigningKey::from_bytes(&[seed; 32]);
    encode_hex(&key.verifying_key().to_bytes())
}

fn header(world_id: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({"entry": "created", "world_id": world_id, "version": MAX_JOURNAL_VERSION})
    )
}

#[test]
fn serves_only_non_opted_out_worlds_to_authenticated_author() {
    let author = hex_key(12);
    let mut builder = DashboardBuilder::new(&author, 5_000).unwrap();
    let records = Records::default();
    builder
        .add_world("w1", Cursor::new(header("w1").as_bytes()), &records)
        .unwrap();
    builder
        .add_world("w2", Cursor::new(header("w2").as_bytes()), &records)
        .unwrap();
    let dash = builder.finish(None);

    let mut opt_out = OptOutList::new(&author).unwrap();
    assert_eq!(opt_out.schema_version, OPT_OUT_SCHEMA_VERSION);
    opt_out.opt_out("w2");
    assert!(opt_out.is_opted_out("w2"));
    assert_eq!(served_world_ids(&dash, &opt_out), vec!["w1".to_owned()]);

    let caller = CallerAuth {
        author: author.clone(),
        role: EndpointRole::Author,
    };
    let view = serve(&dash, Some(&caller), &opt_out).unwrap();
    assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
    assert!(view.world("w1").is_some());
    assert!(view.world("w2").is_none());

    let encoded = view.to_json().unwrap();
    let decoded = EndpointView::from_json(&encoded).unwrap();
    assert_eq!(decoded.worlds.len(), 1);

    let opt_json = opt_out.to_json().unwrap();
    assert!(OptOutList::from_json(&opt_json).unwrap().is_opted_out("w2"));
    assert!(serve_world(&dash, Some(&caller), &opt_out, "w1").is_ok());
    assert!(matches!(
        serve_world(&dash, Some(&caller), &opt_out, "w2"),
        Err(EndpointError::WorldNotServed)
    ));
}

#[test]
fn refuses_unauthenticated_wrong_role_and_wrong_author() {
    let author = hex_key(13);
    let other = hex_key(14);
    let dash = DashboardBuilder::new(&author, 5_000).unwrap().finish(None);
    let opt_out = OptOutList::new(&author).unwrap();

    assert!(matches!(
        serve(&dash, None, &opt_out),
        Err(EndpointError::Unauthenticated)
    ));
    assert!(matches!(
        serve(
            &dash,
            Some(&CallerAuth {
                author: author.clone(),
                role: EndpointRole::Visitor,
            }),
            &opt_out,
        ),
        Err(EndpointError::WrongRole {
            role: EndpointRole::Visitor
        })
    ));
    assert!(matches!(
        serve(
            &dash,
            Some(&CallerAuth {
                author: other,
                role: EndpointRole::Author,
            }),
            &opt_out,
        ),
        Err(EndpointError::NotAuthor)
    ));
}
