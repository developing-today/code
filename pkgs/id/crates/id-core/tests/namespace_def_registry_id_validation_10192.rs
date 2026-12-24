#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::namespace_definition::{MAX_REGISTRY_ID_LEN, NamespaceError, RegistryId};

#[test]
fn registry_id_formats_server_and_handle_and_accepts_max_len() {
    assert_eq!(MAX_REGISTRY_ID_LEN, 255);
    let srv = RegistryId::server("node-01.local").unwrap();
    let hdl = RegistryId::handle("reg:alpha/1").unwrap();
    assert_eq!(srv.to_string(), "server:node-01.local");
    assert_eq!(hdl.to_string(), "handle:reg:alpha/1");
    assert_ne!(srv, RegistryId::handle("node-01.local").unwrap());

    assert!(RegistryId::server("x".repeat(MAX_REGISTRY_ID_LEN)).is_ok());
    assert!(RegistryId::handle("y".repeat(MAX_REGISTRY_ID_LEN)).is_ok());
}

#[test]
fn registry_id_rejects_empty_spaces_controls_and_overlong() {
    let overlong = "z".repeat(MAX_REGISTRY_ID_LEN + 1);
    for bad in [
        "",
        "has space",
        "has\ttab",
        "has\nnewline",
        overlong.as_str(),
    ] {
        for err in [
            RegistryId::server(bad).unwrap_err(),
            RegistryId::handle(bad).unwrap_err(),
        ] {
            assert_eq!(
                err,
                NamespaceError::Invalid {
                    field: "registry",
                    problem: "is not 1 to 255 visible ASCII characters",
                }
            );
        }
    }
}
