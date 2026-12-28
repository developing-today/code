#![allow(missing_docs)]

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_worlds::world::{EmptyWorldProgram, WorldProgram};
use id_worlds::world_native::graph_reads::{Fragment, Grant, Limits, Pull, read};
use proptest::prelude::*;
use serde_json::json;

struct StaticWantsProgram {
    wants_json: String,
}

impl WorldProgram for StaticWantsProgram {
    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        Ok(Some(self.wants_json.clone()))
    }
}

fn valid_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 1 << 20,
        bandwidth: 1 << 20,
        output: 1 << 20,
        input: 1 << 16,
        effects: 16,
    }
}

fn valid_hex_64() -> String {
    "0123456789abcdef".repeat(4)
}

fn valid_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}"
}

fn invalid_token() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("".to_owned()),
        Just("a".repeat(129)),
        "[a-z]{1,8} [a-z]{1,8}".prop_map(|s| s),
        "[a-z]{1,8}/[a-z]{1,8}".prop_map(|s| s),
    ]
}

proptest! {
    #[test]
    fn empty_program_is_rejected_without_touching_source(
        object_ref in valid_token(),
        publisher in valid_token(),
        app in valid_token(),
        policy in valid_token(),
    ) {
        let mut program = EmptyWorldProgram;
        let file = json!({
            "kind": "file",
            "format": "bytes",
            "label": "id.chunked/v1",
            "size": 1024,
            "hash": "id:blake3/00",
            "sources": ["id:chunks/v1/root"]
        });
        let build_sha = valid_hex_64();
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: &object_ref,
            file: &file,
            publisher: &publisher,
            app: &app,
            build_sha256: &build_sha,
            policy: &policy,
            active: &active,
            observe: &observe,
            limits: valid_limits(),
        };
        let pulls = AtomicUsize::new(0);
        let mut source = |_pull: Pull<'_>| -> io::Result<Fragment> {
            pulls.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("source should not be called"))
        };

        prop_assert!(read(&mut program, &grant, &mut source).is_err());
        prop_assert_eq!(pulls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn revoked_or_invalid_grant_tokens_are_rejected_without_source_pull(
        bad_tok in invalid_token(),
        field_idx in 0_u8..5_u8,
    ) {
        let wants_json = json!({
            "requests": [{
                "cap": "graph.get",
                "id": "req-1",
                "args": {
                    "ref": "obj-1",
                    "start": 0,
                    "end": 16
                }
            }]
        })
        .to_string();
        let mut program = StaticWantsProgram { wants_json };
        let file = json!({
            "kind": "file",
            "format": "bytes",
            "label": "id.chunked/v1",
            "size": 1024,
            "hash": "id:blake3/00",
            "sources": ["id:chunks/v1/root"]
        });
        let valid_sha = valid_hex_64();
        let bad_sha = "Z".repeat(64);
        let is_active = field_idx != 0;
        let active = || is_active;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: "obj-1",
            file: &file,
            publisher: if field_idx == 1 { &bad_tok } else { "pub-1" },
            app: if field_idx == 2 { &bad_tok } else { "app-1" },
            build_sha256: if field_idx == 3 { &bad_sha } else { &valid_sha },
            policy: if field_idx == 4 { &bad_tok } else { "pol-1" },
            active: &active,
            observe: &observe,
            limits: valid_limits(),
        };
        let pulls = AtomicUsize::new(0);
        let mut source = |_pull: Pull<'_>| -> io::Result<Fragment> {
            pulls.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("source should not be called"))
        };

        prop_assert!(read(&mut program, &grant, &mut source).is_err());
        prop_assert_eq!(pulls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn non_graph_get_or_extra_fields_are_rejected_without_source_pull(
        bad_cap in "[a-z]{1,12}\\.[a-z]{1,12}".prop_filter("not graph.get", |s| s != "graph.get"),
        req_id in valid_token(),
        mode in 0_u8..3_u8,
    ) {
        let wants_json = match mode {
            0 => json!({
                "requests": [{
                    "cap": bad_cap,
                    "id": req_id,
                    "args": { "ref": "obj-1", "start": 0, "end": 8 }
                }]
            }),
            1 => json!({
                "requests": [{
                    "cap": "graph.get",
                    "id": req_id,
                    "args": { "ref": "obj-1", "start": 0, "end": 8 },
                    "extra": true
                }]
            }),
            _ => json!({
                "requests": [{
                    "cap": "graph.get",
                    "id": req_id,
                    "args": { "ref": "obj-1", "start": 0, "end": 8, "extra": 1 }
                }]
            }),
        }
        .to_string();
        let mut program = StaticWantsProgram { wants_json };
        let file = json!({
            "kind": "file",
            "format": "bytes",
            "label": "id.chunked/v1",
            "size": 1024,
            "hash": "id:blake3/00",
            "sources": ["id:chunks/v1/root"]
        });
        let build_sha = valid_hex_64();
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: "obj-1",
            file: &file,
            publisher: "pub-1",
            app: "app-1",
            build_sha256: &build_sha,
            policy: "pol-1",
            active: &active,
            observe: &observe,
            limits: valid_limits(),
        };
        let pulls = AtomicUsize::new(0);
        let mut source = |_pull: Pull<'_>| -> io::Result<Fragment> {
            pulls.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("source should not be called"))
        };

        prop_assert!(read(&mut program, &grant, &mut source).is_err());
        prop_assert_eq!(pulls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn out_of_bounds_ranges_and_limits_are_rejected_without_source_pull(
        start in 1_u64..=2048,
        delta in 1_u64..=2048,
        case_idx in 0_u8..7_u8,
    ) {
        let (req_start, req_end, mut limits) = match case_idx {
            0 => (start.saturating_add(delta), start, valid_limits()),
            1 => (0_u64, 1025_u64, valid_limits()),
            2 => {
                let mut l = valid_limits();
                l.object = 512;
                (0_u64, 16_u64, l)
            }
            3 => {
                let mut l = valid_limits();
                l.in_flight = 0;
                (0_u64, 16_u64, l)
            }
            4 => {
                let mut l = valid_limits();
                l.effects = 0;
                (0_u64, 16_u64, l)
            }
            5 => {
                let mut l = valid_limits();
                l.bandwidth = (4 << 20) + 1;
                (0_u64, 16_u64, l)
            }
            _ => {
                let mut l = valid_limits();
                l.output = 8;
                (0_u64, 16_u64, l)
            }
        };
        if case_idx == 4 {
            limits.effects = 257;
        }
        let wants_json = json!({
            "requests": [{
                "cap": "graph.get",
                "id": "req-limit",
                "args": {
                    "ref": "obj-1",
                    "start": req_start,
                    "end": req_end
                }
            }]
        })
        .to_string();
        let mut program = StaticWantsProgram { wants_json };
        let file = json!({
            "kind": "file",
            "format": "bytes",
            "label": "id.chunked/v1",
            "size": 1024,
            "hash": "id:blake3/00",
            "sources": ["id:chunks/v1/root"]
        });
        let build_sha = valid_hex_64();
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: "obj-1",
            file: &file,
            publisher: "pub-1",
            app: "app-1",
            build_sha256: &build_sha,
            policy: "pol-1",
            active: &active,
            observe: &observe,
            limits,
        };
        let pulls = AtomicUsize::new(0);
        let mut source = |_pull: Pull<'_>| -> io::Result<Fragment> {
            pulls.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("source should not be called"))
        };

        prop_assert!(read(&mut program, &grant, &mut source).is_err());
        prop_assert_eq!(pulls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn limits_pull_and_fragment_preserve_fields_and_format_debug(
        object in any::<u64>(),
        in_flight in any::<usize>(),
        bandwidth in any::<usize>(),
        output in any::<usize>(),
        input in any::<usize>(),
        effects in any::<usize>(),
        bytes in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let limits = Limits {
            object,
            in_flight,
            bandwidth,
            output,
            input,
            effects,
        };
        let copied = limits;
        prop_assert_eq!(copied.object, object);
        prop_assert_eq!(copied.in_flight, in_flight);
        prop_assert_eq!(copied.bandwidth, bandwidth);
        prop_assert_eq!(copied.output, output);
        prop_assert_eq!(copied.input, input);
        prop_assert_eq!(copied.effects, effects);
        let copied_dbg = format!("{copied:?}");
        prop_assert!(!copied_dbg.is_empty(), "empty limits debug");

        let pull = Pull {
            object: "obj-1",
            kind: "manifest",
            index: 0,
            offset: 0,
            count: bytes.len(),
        };
        prop_assert_eq!(pull.count, bytes.len());
        let pull_dbg = format!("{pull:?}");
        prop_assert!(!pull_dbg.is_empty(), "empty pull debug");

        let frag = Fragment {
            index: 0,
            offset: 0,
            length: bytes.len(),
            hash: valid_hex_64(),
            bytes,
        };
        prop_assert_eq!(frag.length, frag.bytes.len());
        let frag_dbg = format!("{frag:?}");
        prop_assert!(!frag_dbg.is_empty(), "empty fragment debug");
    }
}
