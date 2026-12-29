#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::fusion::{fts_match_expr, fuse, fuse_with_parameters};
use atlas_core::types::BranchHit;

#[test]
fn fts_match_expr_and_rrf_fusion_ranking() {
    assert!(fts_match_expr("   ").is_none());
    let expr = fts_match_expr("atlas search 10192").unwrap();
    assert!(expr.contains("atlas"));
    assert!(expr.contains("10192"));

    let fts = vec![
        BranchHit {
            chunk_id: 10,
            dist: None,
        },
        BranchHit {
            chunk_id: 20,
            dist: None,
        },
    ];
    let vec_hits = vec![
        BranchHit {
            chunk_id: 20,
            dist: Some(0.12),
        },
        BranchHit {
            chunk_id: 30,
            dist: Some(0.25),
        },
    ];

    let (fused, dists) = fuse(&fts, &vec_hits);
    assert_eq!(fused.len(), 3);
    // chunk 20 appears in both branches, so it ranks first.
    assert_eq!(fused[0].chunk_id, 20);
    assert_eq!(fused[0].min_rank(), 1);
    assert!(fused[0].rank_sources_json().is_object());
    assert_eq!(dists.get(&20).copied().flatten(), Some(0.12));

    let (custom, _) = fuse_with_parameters(&fts, &vec_hits, 60, 1.0, 1.0, 1.0, 1.0);
    assert_eq!(custom[0].chunk_id, 20);
}
