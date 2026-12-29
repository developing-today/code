//! Diagnostic view formatting, accessor, and bulk serde regression tests for `id-directory`.

use id_directory::directory_view::{FrozenView, Viewer, VoidedView, WaitingView};

#[test]
fn diagnostic_views_format_reasons_and_roundtrip_under_bulk_load()
-> Result<(), Box<dyn std::error::Error>> {
    for idx in 0..128u64 {
        let id = format!("evt-{idx:04}");
        let dep = format!("hash-{idx:04}");

        let waiting = WaitingView::new(&id, &dep);
        assert_eq!(waiting.reason, format!("waiting: missing {dep}"));
        let w_json = serde_json::to_string(&waiting)?;
        let w_back: WaitingView = serde_json::from_str(&w_json)?;
        assert_eq!(w_back, waiting);

        let voided = VoidedView::new(&id, &dep);
        assert_eq!(voided.reason, format!("voided: concurrent with {dep}"));
        assert_eq!(voided.voided_by(), dep);
        assert_eq!(voided.authority(), dep);
        let v_json = serde_json::to_string(&voided)?;
        let v_back: VoidedView = serde_json::from_str(&v_json)?;
        assert_eq!(v_back, voided);

        let frozen = FrozenView::new(&id, idx, &dep);
        assert_eq!(frozen.reason, format!("frozen: fork at seq {idx}"));
        assert_eq!(frozen.author(), id);
        let f_json = serde_json::to_string(&frozen)?;
        let f_back: FrozenView = serde_json::from_str(&f_json)?;
        assert_eq!(f_back, frozen);
    }

    assert_ne!(Viewer::Anonymous, Viewer::Admin);
    assert_eq!(
        Viewer::Account("acct-0507z".to_owned()),
        Viewer::Account("acct-0507z".to_owned())
    );
    Ok(())
}
