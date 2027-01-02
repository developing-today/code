//! Contract tests for `id_pg` endpoint registration and read-only privilege
//! enforcement (#5805, #13758, #15044).

use id_pg::{
    CollectionAllowlist, ColumnDecl, EndpointConfig, EndpointProbe, ObjectKind, Privilege,
    RegistrationError, RoleGrant, register,
};

fn sample_collection(schema: &str, relation: &str) -> CollectionAllowlist {
    CollectionAllowlist {
        schema: schema.to_owned(),
        relation: relation.to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "name".to_owned(),
                filterable: true,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: Some(100),
    }
}

fn valid_config() -> EndpointConfig {
    EndpointConfig {
        alias: "prod_pg".to_owned(),
        base_url: "https://pg.example.org/rest".to_owned(),
        schema: "api".to_owned(),
        credential_ref: "env:PG_READONLY_JWT".to_owned(),
        collections: vec![sample_collection("api", "items")],
    }
}

fn valid_probe() -> EndpointProbe {
    EndpointProbe {
        db_schemas: vec!["api".to_owned()],
        role_grants: vec![
            RoleGrant {
                kind: ObjectKind::Schema,
                object: "api".to_owned(),
                privilege: Privilege::Usage,
            },
            RoleGrant {
                kind: ObjectKind::Relation,
                object: "items".to_owned(),
                privilege: Privilege::Select,
            },
        ],
    }
}

#[test]
fn register_accepts_https_and_loopback_http_with_strict_readonly_probe() {
    assert!(register(valid_config(), &valid_probe()).is_ok());

    for loopback in [
        "http://127.0.0.1:3000",
        "http://localhost:3000",
        "http://[::1]:3000",
    ] {
        let mut cfg = valid_config();
        cfg.base_url = loopback.to_owned();
        assert!(register(cfg, &valid_probe()).is_ok());
    }

    assert_eq!(ObjectKind::Schema.as_str(), "schema");
    assert_eq!(ObjectKind::Relation.as_str(), "relation");
    assert_eq!(ObjectKind::Function.as_str(), "function");
    assert_eq!(ObjectKind::Sequence.as_str(), "sequence");
    assert_eq!(ObjectKind::Other.as_str(), "other");

    assert!(Privilege::Select.is_read_only());
    assert!(Privilege::Usage.is_read_only());
    assert!(!Privilege::Insert.is_read_only());
    assert!(!Privilege::Execute.is_read_only());
    assert_eq!(Privilege::Select.name(), "SELECT");
    assert_eq!(Privilege::Maintain.name(), "MAINTAIN");
}

#[test]
fn register_rejects_insecure_url_userinfo_query_missing_cred_and_bad_collections() {
    let mut insecure = valid_config();
    insecure.base_url = "http://pg.example.org".to_owned();
    assert_eq!(
        register(insecure, &valid_probe()).err(),
        Some(RegistrationError::InsecureBaseUrl)
    );

    let mut userinfo = valid_config();
    userinfo.base_url = "https://user:pass@pg.example.org".to_owned();
    assert_eq!(
        register(userinfo, &valid_probe()).err(),
        Some(RegistrationError::BaseUrlUserinfo)
    );

    let mut query = valid_config();
    query.base_url = "https://pg.example.org?token=1".to_owned();
    assert_eq!(
        register(query, &valid_probe()).err(),
        Some(RegistrationError::BaseUrlQueryOrFragment)
    );

    let mut no_cred = valid_config();
    no_cred.credential_ref = "   ".to_owned();
    assert_eq!(
        register(no_cred, &valid_probe()).err(),
        Some(RegistrationError::MissingCredentialRef)
    );

    let mut no_cols = valid_config();
    no_cols.collections.clear();
    assert_eq!(
        register(no_cols, &valid_probe()).err(),
        Some(RegistrationError::NoCollections)
    );

    let mut zero_limit = valid_config();
    zero_limit.collections[0].max_limit = Some(0);
    assert_eq!(
        register(zero_limit, &valid_probe()).err(),
        Some(RegistrationError::ZeroLimit {
            relation: "items".to_owned(),
        })
    );

    let mut mismatch = valid_config();
    mismatch.collections[0].schema = "public".to_owned();
    assert_eq!(
        register(mismatch, &valid_probe()).err(),
        Some(RegistrationError::CollectionSchemaMismatch {
            relation: "items".to_owned(),
        })
    );

    let mut duplicate = valid_config();
    duplicate
        .collections
        .push(sample_collection("api", "items"));
    assert_eq!(
        register(duplicate, &valid_probe()).err(),
        Some(RegistrationError::DuplicateCollection {
            relation: "items".to_owned(),
        })
    );
}

#[test]
fn register_rejects_extra_schemas_write_privileges_and_unlisted_selects() {
    let mut missing_schema = valid_probe();
    missing_schema.db_schemas = vec!["other".to_owned()];
    assert_eq!(
        register(valid_config(), &missing_schema).err(),
        Some(RegistrationError::ExposedSchemaNotServed)
    );

    let mut extra_schema = valid_probe();
    extra_schema.db_schemas = vec!["api".to_owned(), "public".to_owned()];
    assert_eq!(
        register(valid_config(), &extra_schema).err(),
        Some(RegistrationError::ExtraSchemas {
            schemas: vec!["public".to_owned()],
        })
    );

    let mut write_grant = valid_probe();
    write_grant.role_grants.push(RoleGrant {
        kind: ObjectKind::Relation,
        object: "items".to_owned(),
        privilege: Privilege::Insert,
    });
    assert_eq!(
        register(valid_config(), &write_grant).err(),
        Some(RegistrationError::ForbiddenPrivilege {
            object: "items".to_owned(),
            privilege: Privilege::Insert,
        })
    );

    let mut unlisted_select = valid_probe();
    unlisted_select.role_grants.push(RoleGrant {
        kind: ObjectKind::Relation,
        object: "secrets".to_owned(),
        privilege: Privilege::Select,
    });
    assert_eq!(
        register(valid_config(), &unlisted_select).err(),
        Some(RegistrationError::UnlistedRelationSelect {
            relation: "secrets".to_owned(),
        })
    );
}

#[test]
fn registration_types_deny_unknown_fields() {
    let bad_grant = r#"{"kind":"relation","object":"items","privilege":"SELECT","extra":1}"#;
    assert!(serde_json::from_str::<RoleGrant>(bad_grant).is_err());

    let bad_probe = r#"{"db_schemas":["api"],"role_grants":[],"extra":true}"#;
    assert!(serde_json::from_str::<EndpointProbe>(bad_probe).is_err());
}
