#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::note_blocks::{
    BLOCK_CONTENT_MEDIA_TYPE, Block, BlockError, BlockId, BlockKind, BlockTree, MAX_BLOCK_DEPTH,
    MAX_BLOCK_ID_BYTES, TombstoneSet,
};

fn para(id: &str, text: &str, children: Vec<Block>) -> Block {
    Block {
        id: BlockId(id.to_owned()),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
        children,
    }
}

#[test]
fn block_tree_validates_and_roundtrips_postcard() {
    assert_eq!(
        BLOCK_CONTENT_MEDIA_TYPE,
        "application/vnd.id.note-blocks+postcard"
    );
    assert_eq!(MAX_BLOCK_DEPTH, 64);

    let tree = BlockTree {
        blocks: vec![para("b1", "root", vec![para("b2", "child", Vec::new())])],
    };
    assert!(tree.check().is_ok());
    assert_eq!(
        tree.all_ids(),
        vec![BlockId("b1".to_owned()), BlockId("b2".to_owned())]
    );
    assert_eq!(
        tree.find_block(&BlockId("b2".to_owned())).unwrap().text,
        "child"
    );

    let encoded = tree.to_bytes().unwrap();
    let decoded = BlockTree::from_bytes(&encoded).unwrap();
    assert_eq!(decoded, tree);
}

#[test]
fn block_id_duplicates_and_tombstones_are_rejected() {
    assert!(matches!(
        BlockId(String::new()).check(),
        Err(BlockError::BlockId(_))
    ));
    assert!(matches!(
        BlockId("x".repeat(MAX_BLOCK_ID_BYTES + 1)).check(),
        Err(BlockError::BlockId(_))
    ));

    let dup_tree = BlockTree {
        blocks: vec![
            para("dup", "first", Vec::new()),
            para("dup", "second", Vec::new()),
        ],
    };
    assert!(matches!(dup_tree.check(), Err(BlockError::DuplicateId(_))));

    let mut tombs = TombstoneSet::default();
    tombs.retire(BlockId("b1".to_owned()));
    assert!(tombs.contains(&BlockId("b1".to_owned())));
    let reused = BlockTree {
        blocks: vec![para("b1", "reused", Vec::new())],
    };
    assert!(matches!(
        tombs.check_tree(&reused),
        Err(BlockError::TombstonedId(_))
    ));
}
