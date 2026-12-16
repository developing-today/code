#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::location_ref::{LocationError, LocationRef, LocatorKind, TypedLocator};
use id_core::namespace_definition::NamespaceId;

#[test]
fn location_ref_binds_namespace_and_enforces_tenant_scope() {
    let locator = TypedLocator::parse_tagged("laptop/host1/var/log/app.log").unwrap();
    let ns = NamespaceId::new("logs").unwrap();

    let loc_ref = LocationRef::new(locator.clone(), ns.clone(), "tenant:prod").unwrap();
    assert_eq!(loc_ref.locator(), &locator);
    assert_eq!(loc_ref.kind(), LocatorKind::Laptop);
    assert_eq!(loc_ref.namespace(), &ns);
    assert_eq!(loc_ref.tenant_scope(), "tenant:prod");

    for blank in ["", "   ", "\t\n"] {
        assert_eq!(
            LocationRef::new(locator.clone(), ns.clone(), blank).unwrap_err(),
            LocationError::MissingTenantScope
        );
    }

    assert_eq!(
        LocationRef::new(locator, ns, "tenant:\x07bell").unwrap_err(),
        LocationError::InvalidField {
            field: "tenant_scope",
            problem: "must not contain control characters",
        }
    );
}
