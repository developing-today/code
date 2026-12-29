#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::layout::{LayoutNode, Rect, SplitDir, partition_span, solve};

#[test]
fn partition_span_conserves_total_across_edge_cases() {
    assert_eq!(partition_span(100, &[1, 2], 0), [] as [u32; 0]);
    assert_eq!(partition_span(0, &[1, 2], 2), vec![0, 0]);

    // All-zero weights fall back to equal distribution.
    let equal = partition_span(10, &[0, 0, 0], 3);
    assert_eq!(equal.iter().sum::<u32>(), 10);
    assert_eq!(equal, vec![4, 3, 3]);

    // Weighted remainder distribution conserves total.
    let weighted = partition_span(100, &[1, 1, 1], 3);
    assert_eq!(weighted.iter().sum::<u32>(), 100);
    assert_eq!(weighted, vec![34, 33, 33]);
}

#[test]
fn solve_tiles_split_and_grid_without_gaps() {
    let vp = Rect::new(0, 0, 100, 60);

    let split_h = LayoutNode::Split {
        dir: SplitDir::Horizontal,
        weights: vec![1, 3],
        children: vec![
            LayoutNode::leaf("left", "a", "s1", "Left"),
            LayoutNode::leaf("right", "b", "s2", "Right"),
        ],
    };
    let solved_h = solve(&split_h, vp);
    assert_eq!(solved_h.len(), 2);
    assert_eq!(solved_h[0].rect, Rect::new(0, 0, 25, 60));
    assert_eq!(solved_h[1].rect, Rect::new(25, 0, 75, 60));

    let grid = LayoutNode::Grid {
        cols: vec![1, 1],
        rows: vec![1, 2],
        cells: vec![
            LayoutNode::leaf("c00", "a", "s1", "00"),
            LayoutNode::leaf("c01", "a", "s2", "01"),
            LayoutNode::leaf("c10", "a", "s3", "10"),
            LayoutNode::leaf("c11", "a", "s4", "11"),
        ],
    };
    let solved_g = solve(&grid, vp);
    assert_eq!(solved_g.len(), 4);
    assert_eq!(solved_g[0].rect, Rect::new(0, 0, 50, 20));
    assert_eq!(solved_g[1].rect, Rect::new(50, 0, 50, 20));
    assert_eq!(solved_g[2].rect, Rect::new(0, 20, 50, 40));
    assert_eq!(solved_g[3].rect, Rect::new(50, 20, 50, 40));
}
