//! Integration contract tests for `id_pg::registration` (#13758).
//!
//! Exercises `EndpointConfig::validate`, `register` against `EndpointProbe`,
//! HTTPS vs. loopback HTTP rules, schema isolation, read-only `SELECT`/`USAGE`
//! privilege enforcement, and unlisted-relation refusal.

use id_pg::allowlist::{CollectionAllowlist, ColumnDecl};
use id_pg::registration::{
    EndpointConfig, EndpointProbe, ObjectKind, Privilege, RegistrationError, RoleGrant, register,
};

fn sample_collection(schema: &str, relation: &str) -> CollectionAllowlist {
    CollectionAllowlist {
        schema: String::from(schema),
        relation: String::from(relation),
        columns: vec![ColumnDecl {
            name: String::from("id"),
            filterable: true,
            orderable: true,
        }],
        unique_key: vec![String::from("id")],
        max_limit: Some(100),
    }
}

fn valid_config(base_url: &str) -> EndpointConfig {
    EndpointConfig {
        alias: String::from("prod_pg"),
        base_url: String::from(base_url),
        schema: String::from("api"),
        credential_ref: String::from("vault://pg/read-role"),
        collections: vec![sample_collection("api", "items")],
    }
}

fn valid_probe() -> EndpointProbe {
    EndpointProbe {
        db_schemas: vec![String::from("api")],
        role_grants: vec![
            RoleGrant {
                kind: ObjectKind::Schema,
                object: String::from("api"),
                privilege: Privilege::Usage,
            },
            RoleGrant {
                kind: ObjectKind::Relation,
                object: String::from("items"),
                privilege: Privilege::Select,
            },
        ],
    }
}

#[test]
fn register_accepts_https_and_loopback_http_with_read_only_listed_grants() {
    for url in [
        "https://pg.example.com/rest",
        "http://127.0.0.1:3000",
        "http://localhost:3000",
        "http://[::1]:3000",
    ] {
        let reg = register(valid_config(url), &valid_probe());
        assert!(reg.is_ok());
        if let Ok(endpoint) = reg {
            assert_eq!(endpoint.alias(), "prod_pg");
            assert_eq!(endpoint.base_url(), url);
            assert_eq!(endpoint.schema(), "api");
            assert_eq!(endpoint.collection_count(), 1);
            assert!(endpoint.collection("items").is_some());
            assert!(endpoint.collection("other").is_none());
        }
    }

    assert!(Privilege::Select.is_read_only());
    assert!(Privilege::Usage.is_read_only());
    assert!(!Privilege::Insert.is_read_only());
    assert!(!Privilege::Execute.is_read_only());
    assert_eq!(ObjectKind::Relation.as_str(), "relation");
    assert_eq!(Privilege::Select.name(), "SELECT");
}

#[test]
fn config_validation_refuses_insecure_urls_userinfo_query_and_zero_limit() {
    assert_eq!(
        valid_config("http://db.example.com:3000").validate(),
        Err(RegistrationError::InsecureBaseUrl)
    );
    assert_eq!(
        valid_config("https://user:pass@db.example.com").validate(),
        Err(RegistrationError::BaseUrlUserinfo)
    );
    assert_eq!(
        valid_config("https://db.example.com?token=1").validate(),
        Err(RegistrationError::BaseUrlQueryOrFragment)
    );

    let mut zero_cap = valid_config("https://db.example.com");
    zero_cap.collections[0].max_limit = Some(0);
    assert_eq!(
        zero_cap.validate(),
        Err(RegistrationError::ZeroLimit {
            relation: String::from("items"),
        })
    );

    let mut dup = valid_config("https://db.example.com");
    dup.collections.push(sample_collection("api", "items"));
    assert_eq!(
        dup.validate(),
        Err(RegistrationError::DuplicateCollection {
            relation: String::from("items"),
        })
    );
}

#[test]
fn probe_validation_refuses_extra_schemas_write_privileges_and_unlisted_select() {
    let cfg = valid_config("https://pg.example.com");

    let missing_schema = EndpointProbe {
        db_schemas: vec![String::from("other")],
        role_grants: Vec::new(),
    };
    assert_eq!(
        register(cfg.clone(), &missing_schema).err(),
        Some(RegistrationError::ExposedSchemaNotServed)
    );

    let extra_schemas = EndpointProbe {
        db_schemas: vec![
            String::from("api"),
            String::from("public"),
            String::from("internal"),
        ],
        role_grants: Vec::new(),
    };
    assert_eq!(
        register(cfg.clone(), &extra_schemas).err(),
        Some(RegistrationError::ExtraSchemas {
            schemas: vec![String::from("internal"), String::from("public")],
        })
    );

    let mut write_probe = valid_probe();
    write_probe.role_grants.push(RoleGrant {
        kind: ObjectKind::Relation,
        object: String::from("items"),
        privilege: Privilege::Insert,
    });
    assert_eq!(
        register(cfg.clone(), &write_probe).err(),
        Some(RegistrationError::ForbiddenPrivilege {
            object: String::from("items"),
            privilege: Privilege::Insert,
        })
    );

    let mut unlisted_probe = valid_probe();
    unlisted_probe.role_grants.push(RoleGrant {
        kind: ObjectKind::Relation,
        object: String::from("secrets"),
        privilege: Privilege::Select,
    });
    assert_eq!(
        register(cfg, &unlisted_probe).err(),
        Some(RegistrationError::UnlistedRelationSelect {
            relation: String::from("secrets"),
        })
    );
}
