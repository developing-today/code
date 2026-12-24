#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_import_notion::export::ExportArchive;
use id_import_notion::export_only::{
    EXPORT_PATH_REASON, IdentityGuarantee, PATH_KEY_PREFIX, carry_degraded_identities,
    degradation_headline, export_only_manifest, identity_guarantee,
};

#[test]
fn export_only_manifest_marks_degraded_and_carries_identities() {
    assert_eq!(EXPORT_PATH_REASON, "export-path");
    assert_eq!(PATH_KEY_PREFIX, "export-path-");
    assert!(IdentityGuarantee::Full.is_full());
    assert!(!IdentityGuarantee::DegradedExportUuid.is_full());
    assert!(!IdentityGuarantee::DegradedContentHashPath.is_full());

    let mut files = BTreeMap::new();
    files.insert(
        "Notes.md".to_owned(),
        b"# Notes

Body
"
        .to_vec(),
    );
    let archive = ExportArchive::from_files(files).unwrap();

    let mut first = export_only_manifest("ws-exp".to_owned(), &archive).unwrap();
    assert!(first.acquisition.degraded_mode);
    assert!(degradation_headline(&first).is_some());

    let page_id = first.inventory.objects.keys().next().unwrap().clone();
    assert_eq!(
        identity_guarantee(&first, &page_id),
        Some(IdentityGuarantee::DegradedContentHashPath)
    );
    first
        .page_id_to_note_id
        .insert(page_id.clone(), "note-stable-1".to_owned());

    let mut second = export_only_manifest("ws-exp".to_owned(), &archive).unwrap();
    let carried = carry_degraded_identities(&first, &mut second);
    assert_eq!(
        carried.by_path_and_hash.get(&page_id).map(String::as_str),
        Some("note-stable-1")
    );
    assert!(carried.unrecognised.is_empty());
}
