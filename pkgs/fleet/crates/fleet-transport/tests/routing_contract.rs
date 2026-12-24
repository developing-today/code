#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_transport::{
    AdapterDeclaration, AdapterRef, CapabilityGating, Direction, Envelope, Level, Levels, Registry,
    ReplyRoute, RouteTarget, supports,
};

#[test]
fn transport_supports_matrix_and_route_resolution() {
    assert!(supports(
        Direction::Send,
        Level::WriteCapable,
        Level::WriteCapable
    ));
    assert!(!supports(Direction::Send, Level::Read, Level::WriteCapable));
    assert!(supports(
        Direction::Receive,
        Level::Bidirectional,
        Level::Read
    ));
    assert!(!supports(Direction::Receive, Level::None, Level::Read));

    let decl = AdapterDeclaration {
        name: "mesh-adapter".to_owned(),
        version: 1,
        levels: Levels {
            send: Level::WriteCapable,
            receive: Level::Bidirectional,
        },
        capability_gating: CapabilityGating {
            send: "explicit-approval".to_owned(),
            receive: "allowlist".to_owned(),
            revocation: "immediate".to_owned(),
        },
    };
    let reg = Registry::new(vec![decl]).unwrap();
    assert_eq!(reg.adapters().count(), 1);

    let send_target = RouteTarget {
        adapter: AdapterRef {
            name: "mesh-adapter".to_owned(),
            version: 1,
        },
        address: "node-a".to_owned(),
    };
    let env = Envelope {
        payload: "ping",
        reply_route: ReplyRoute {
            target: RouteTarget {
                adapter: AdapterRef {
                    name: "mesh-adapter".to_owned(),
                    version: 1,
                },
                address: "node-b".to_owned(),
            },
            required_level: Level::Read,
        },
    };
    let plan = reg.resolve(send_target, Level::WriteCapable, &env).unwrap();
    assert_eq!(plan.send.address, "node-a");
    assert_eq!(plan.receive.address, "node-b");
}
