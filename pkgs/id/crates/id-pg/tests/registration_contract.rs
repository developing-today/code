#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_pg::{CollectionAllowlist, ColumnDecl, EndpointConfig, ObjectKind, Privilege, RoleGrant};

#[test]
fn endpoint_config_and_role_grant_roundtrip_via_json() {
    assert!(!Privilege::Select.name().is_empty());

    let grant = RoleGrant {
        kind: ObjectKind::Relation,
        object: "items".to_owned(),
        privilege: Privilege::Select,
    };
    let grant_rt: RoleGrant =
        serde_json::from_str(&serde_json::to_string(&grant).unwrap()).unwrap();
    assert_eq!(grant_rt, grant);

    let cfg = EndpointConfig {
        alias: "primary".to_owned(),
        base_url: "https://db.example.com".to_owned(),
        schema: "public".to_owned(),
        credential_ref: "cred/primary".to_owned(),
        collections: vec![CollectionAllowlist {
            schema: "public".to_owned(),
            relation: "items".to_owned(),
            columns: vec![ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            }],
            unique_key: vec!["id".to_owned()],
            max_limit: Some(100),
        }],
    };
    let cfg_rt: EndpointConfig =
        serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
    assert_eq!(cfg_rt, cfg);
}
