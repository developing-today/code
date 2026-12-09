#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_proxy::copy::{COPY_USAGE, CopyArgs, Endpoint, Plan, REMOTES, Side, parse_side, plan, resolve};
use std::path::PathBuf;

#[test]
fn copy_side_resolution_planning_and_args() {
    assert!(!COPY_USAGE.is_empty());
    assert!(REMOTES.contains(&"laptop"));

    assert!(matches!(parse_side("/tmp/a.txt"), Side::Local(_)));
    let remote_side = parse_side("laptop:/tmp/b.txt");
    assert!(matches!(remote_side, Side::Named { .. }));

    let ep_local = resolve(parse_side("/tmp/a.txt"), None).unwrap();
    let ep_remote = resolve(remote_side, None).unwrap();
    assert!(matches!(ep_local, Endpoint::Local(_)));
    assert!(matches!(ep_remote, Endpoint::Remote { .. }));

    let put_plan = plan(
        Endpoint::Local(PathBuf::from("/tmp/a.txt")),
        Endpoint::Remote {
            remote: "laptop".to_owned(),
            path: "/tmp/b.txt".to_owned(),
        },
    )
    .unwrap();
    assert!(matches!(put_plan, Plan::Put { .. }));

    let get_plan = plan(
        Endpoint::Remote {
            remote: "laptop".to_owned(),
            path: "/tmp/b.txt".to_owned(),
        },
        Endpoint::Local(PathBuf::from("/tmp/a.txt")),
    )
    .unwrap();
    assert!(matches!(get_plan, Plan::Get { .. }));

    let argv = vec!["--no-resume".to_owned(), "/tmp/a".to_owned(), "laptop:/tmp/b".to_owned()];
    let args = CopyArgs::parse(&argv).unwrap();
    assert!(args.no_resume);
    assert_eq!(args.source, "/tmp/a");
    assert_eq!(args.destination, "laptop:/tmp/b");
}
