//! Property-based tests for [`id_worlds::kitty_still`] and
//! [`id_worlds::host_opener`] (Wave 60 audit, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_worlds::host::HostLifecycle;
use id_worlds::host_opener::HostedOpener;
use id_worlds::kitty_graphics::{GraphicsGate, MAX_STILL_PIXELS, PayloadClass, StillPayload};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, MAX_ASSET_BYTES, StillLookupError,
    StillPrepError, StillSource, lookup_still, prepare_still,
};
use id_worlds::world_hub::{OpenFuture, WorldOpener};
use proptest::prelude::*;

fn gate_for(png: bool, rgba: bool, zlib: bool) -> GraphicsGate {
    let mut gate = GraphicsGate::new(true);
    gate.record_answer(PayloadClass::Png, png);
    gate.record_answer(PayloadClass::Rgba, rgba);
    gate.record_answer(PayloadClass::RgbaZlib, zlib);
    gate
}

fn build_binary_ppm(width: u32, height: u32, fill: [u8; 3]) -> Vec<u8> {
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    let count = usize::try_from(width)
        .unwrap()
        .saturating_mul(usize::try_from(height).unwrap());
    out.reserve(count.saturating_mul(3));
    for _ in 0..count {
        out.extend_from_slice(&fill);
    }
    out
}

struct MapStillSource {
    entries: BTreeMap<[u8; 32], Vec<u8>>,
}

impl StillSource for MapStillSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.entries
            .get(content.as_bytes())
            .map(|bytes| Cow::Borrowed(bytes.as_slice()))
    }
}

struct MockStorageOpener {
    existing: Vec<String>,
    pinned_worlds: Vec<String>,
    bytes_per_world: u64,
    durable: bool,
    open_calls: Arc<AtomicUsize>,
}

impl WorldOpener for MockStorageOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(None) })
    }

    fn exists(&self, name: &str) -> bool {
        self.existing.iter().any(|item| item == name)
    }

    fn list(&self) -> Vec<String> {
        self.existing.clone()
    }

    fn durable(&self) -> bool {
        self.durable
    }

    fn stored_bytes(&self, name: &str) -> Option<u64> {
        self.exists(name).then_some(self.bytes_per_world)
    }

    fn pinned(&self, name: &str) -> bool {
        self.pinned_worlds.iter().any(|item| item == name)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn cell_budget_size_and_pixel_box_fallback_and_saturation(
        columns in any::<u16>(),
        rows in any::<u16>(),
        cell_px in prop::option::of((any::<u16>(), any::<u16>())),
    ) {
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let expected_cell = match cell_px {
            Some((w, h)) if w > 0 && h > 0 => (u32::from(w), u32::from(h)),
            _ => (
                u32::from(FALLBACK_CELL_WIDTH_PX),
                u32::from(FALLBACK_CELL_HEIGHT_PX),
            ),
        };
        prop_assert_eq!(budget.cell_size(), expected_cell);
        prop_assert_eq!(
            budget.pixel_box(),
            (
                u32::from(columns).saturating_mul(expected_cell.0),
                u32::from(rows).saturating_mul(expected_cell.1),
            )
        );
    }

    #[test]
    fn prepare_still_returns_none_when_gate_rejects_all_classes(
        asset in prop::collection::vec(any::<u8>(), 0..128),
        columns in any::<u16>(),
        rows in any::<u16>(),
        cell_px in prop::option::of((any::<u16>(), any::<u16>())),
        probe_saw_kitty in any::<bool>(),
    ) {
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let gate = if probe_saw_kitty {
            gate_for(false, false, false)
        } else {
            GraphicsGate::new(false)
        };
        prop_assert_eq!(prepare_still(&asset, budget, &gate), Ok(None));
    }

    #[test]
    fn prepare_still_rejects_empty_budget_before_header_decode(
        asset in prop::collection::vec(any::<u8>(), 0..64),
        zero_cols in any::<bool>(),
        other_dim in 0u16..=100,
    ) {
        let (columns, rows) = if zero_cols { (0, other_dim) } else { (other_dim, 0) };
        let budget = CellBudget {
            columns,
            rows,
            cell_px: None,
        };
        let gate = gate_for(true, true, true);
        prop_assert_eq!(
            prepare_still(&asset, budget, &gate),
            Err(StillPrepError::EmptyBudget)
        );
    }

    #[test]
    fn prepare_still_rejects_non_supported_headers(
        tail in prop::collection::vec(any::<u8>(), 0..64),
        columns in 1u16..=40,
        rows in 1u16..=20,
    ) {
        let mut bad = Vec::with_capacity(1 + tail.len());
        bad.push(0x00);
        bad.extend_from_slice(&tail);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: Some((8, 16)),
        };
        let gate = gate_for(true, true, true);
        prop_assert_eq!(
            prepare_still(&bad, budget, &gate),
            Err(StillPrepError::NotPng)
        );
        prop_assert_eq!(
            prepare_still(&[], budget, &gate),
            Err(StillPrepError::EmptyAsset)
        );
    }

    #[test]
    fn prepare_still_ppm_fits_budget_and_selects_preferred_payload_class(
        width in 1u32..=12,
        height in 1u32..=12,
        fill in [any::<u8>(), any::<u8>(), any::<u8>()],
        columns in 1u16..=8,
        rows in 1u16..=8,
        cell_w in 1u16..=12,
        cell_h in 1u16..=12,
        class_mask in 1u8..=7,
    ) {
        let accepts_png = (class_mask & 1) != 0;
        let accepts_rgba = (class_mask & 2) != 0;
        let accepts_zlib = (class_mask & 4) != 0;
        let ppm = build_binary_ppm(width, height, fill);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: Some((cell_w, cell_h)),
        };
        let gate = gate_for(accepts_png, accepts_rgba, accepts_zlib);
        let prepared = prepare_still(&ppm, budget, &gate)
            .expect("valid PPM must prepare")
            .expect("non-empty gate must produce a still");

        let (box_w, box_h) = budget.pixel_box();
        prop_assert!(!prepared.is_passthrough());
        prop_assert!(prepared.width() >= 1 && prepared.width() <= width);
        prop_assert!(prepared.height() >= 1 && prepared.height() <= height);
        prop_assert!(prepared.width() <= box_w);
        prop_assert!(prepared.height() <= box_h);
        prop_assert!(
            u64::from(prepared.width()) * u64::from(prepared.height()) <= MAX_STILL_PIXELS
        );
        prop_assert!(prepared.columns() >= 1 && prepared.columns() <= columns);
        prop_assert!(prepared.rows() >= 1 && prepared.rows() <= rows);

        let placement = prepared.placement();
        prop_assert_eq!(placement.columns, Some(prepared.columns()));
        prop_assert_eq!(placement.rows, Some(prepared.rows()));

        match prepared.payload() {
            StillPayload::Rgba {
                data,
                width: pw,
                height: ph,
                compress,
            } => {
                prop_assert!(accepts_zlib || accepts_rgba);
                prop_assert_eq!(compress, accepts_zlib);
                prop_assert_eq!(pw, prepared.width());
                prop_assert_eq!(ph, prepared.height());
                let expected_len = usize::try_from(pw).unwrap()
                    * usize::try_from(ph).unwrap()
                    * 4;
                prop_assert_eq!(data.len(), expected_len);
            }
            StillPayload::Png(bytes) => {
                prop_assert!(accepts_png && !accepts_rgba && !accepts_zlib);
                prop_assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            }
        }
    }

    #[test]
    fn lookup_still_enforces_missing_and_blake3_integrity(
        payload in prop::collection::vec(any::<u8>(), 0..256),
        tamper_byte in any::<u8>(),
    ) {
        let expected_hash = blake3::hash(&payload);
        let missing_hash = blake3::hash(b"definitely-not-stored-key");

        let mut entries = BTreeMap::new();
        entries.insert(*expected_hash.as_bytes(), payload.clone());
        let source = MapStillSource { entries };

        let found = lookup_still(&source, &expected_hash).expect("exact hash must succeed");
        prop_assert_eq!(found.as_ref(), payload.as_slice());

        if missing_hash != expected_hash {
            prop_assert_eq!(
                lookup_still(&source, &missing_hash),
                Err(StillLookupError::Missing(missing_hash))
            );
        }

        let mut corrupted = payload.clone();
        corrupted.push(tamper_byte);
        let actual_hash = blake3::hash(&corrupted);
        let mut bad_entries = BTreeMap::new();
        bad_entries.insert(*expected_hash.as_bytes(), corrupted);
        let bad_source = MapStillSource {
            entries: bad_entries,
        };
        prop_assert_eq!(
            lookup_still(&bad_source, &expected_hash),
            Err(StillLookupError::HashMismatch {
                expected: expected_hash,
                actual: actual_hash,
            })
        );
    }

    #[test]
    fn hosted_opener_gates_metadata_queries_by_host_catalog(
        cataloged in "[a-z][a-z0-9]{2,8}",
        uncataloged in "[a-z][a-z0-9]{2,8}",
        storage_has_cataloged in any::<bool>(),
        storage_pins_cataloged in any::<bool>(),
        durable in any::<bool>(),
        bytes_per_world in 0u64..=100_000,
    ) {
        prop_assume!(cataloged != uncataloged);
        let root = tempfile::tempdir().unwrap();
        let host = Arc::new(HostLifecycle::open(root.path()).unwrap());
        host.admit_create(&cataloged).unwrap();

        let mut existing = vec![uncataloged.clone()];
        if storage_has_cataloged {
            existing.push(cataloged.clone());
        }
        let mut pinned_worlds = vec![uncataloged.clone()];
        if storage_pins_cataloged {
            pinned_worlds.push(cataloged.clone());
        }
        let open_calls = Arc::new(AtomicUsize::new(0));
        let opener = HostedOpener::new(
            MockStorageOpener {
                existing,
                pinned_worlds,
                bytes_per_world,
                durable,
                open_calls: Arc::clone(&open_calls),
            },
            Arc::clone(&host),
        );

        prop_assert_eq!(opener.durable(), durable);
        prop_assert_eq!(opener.partition(), None);
        prop_assert_eq!(opener.exists(&cataloged), storage_has_cataloged);
        prop_assert!(!opener.exists(&uncataloged));
        prop_assert_eq!(
            opener.stored_bytes(&cataloged),
            storage_has_cataloged.then_some(bytes_per_world)
        );
        prop_assert_eq!(opener.stored_bytes(&uncataloged), None);
        prop_assert_eq!(
            opener.pinned(&cataloged),
            host.pinned(&cataloged) || storage_pins_cataloged
        );
        prop_assert!(!opener.pinned(&uncataloged));

        let listed = opener.list();
        prop_assert!(!listed.contains(&uncataloged));
        prop_assert_eq!(listed.contains(&cataloged), storage_has_cataloged);

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let opened = rt.block_on(opener.open(&uncataloged, false)).unwrap();
        prop_assert!(opened.is_none());
        prop_assert_eq!(open_calls.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn lookup_still_rejects_oversized_asset_before_hashing() {
    struct OversizedSource;
    impl StillSource for OversizedSource {
        fn still_asset(&self, _content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
            Some(Cow::Owned(vec![0u8; MAX_ASSET_BYTES + 1]))
        }
    }
    let key = blake3::hash(b"oversized-key");
    assert_eq!(
        lookup_still(&OversizedSource, &key),
        Err(StillLookupError::TooLarge {
            content: key,
            len: MAX_ASSET_BYTES + 1,
        })
    );
}
