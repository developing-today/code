#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{HeadView, SucceedsEdge, Version, VersionDag};
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(byte: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

#[test]
fn head_view_transitions_from_empty_to_single_to_branches_and_selected() {
    let mut dag = VersionDag::new();
    let obj = Term::typed(1, b"forked-doc".to_vec());

    assert_eq!(dag.head_view(&obj, None), HeadView::Empty);

    for b in [1u8, 2, 3] {
        dag.add_version(Version {
            id: cref(b),
            logical_object: obj.clone(),
            schema: 1,
        })
        .unwrap();
    }
    dag.admit(SucceedsEdge::new(cref(1), cref(2))).unwrap();
    dag.admit(SucceedsEdge::new(cref(1), cref(3))).unwrap();

    // Two concurrent heads: cref(2) and cref(3)
    assert_eq!(dag.heads(&obj), vec![cref(2), cref(3)]);
    assert_eq!(
        dag.head_view(&obj, None),
        HeadView::Branches(vec![cref(2), cref(3)])
    );

    // Owner selects cref(3); cref(2) stays observable in alternatives
    assert_eq!(
        dag.head_view(&obj, Some(&cref(3))),
        HeadView::Selected {
            head: cref(3),
            alternatives: vec![cref(2)],
        }
    );

    // Selecting a superseded non-head (cref(1)) is ignored
    assert_eq!(
        dag.head_view(&obj, Some(&cref(1))),
        HeadView::Branches(vec![cref(2), cref(3)])
    );

    // Converging cref(2) -> cref(3) collapses to Single(cref(3))
    dag.admit(SucceedsEdge::new(cref(2), cref(3))).unwrap();
    assert_eq!(dag.head_view(&obj, None), HeadView::Single(cref(3)));
}
