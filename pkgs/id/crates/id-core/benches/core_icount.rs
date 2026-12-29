//! Deterministic CPU hot-path workloads for instruction-count regression
//! checks (#23063).
//!
//! Each workload runs a fixed amount of work with fixed inputs, so the
//! instruction count Valgrind's cachegrind reports for one run of the same
//! binary moves by well under 1% between runs and machines. Wall time on
//! shared CI runners is too noisy for a 2% gate; instruction counts are not.
//!
//! Usage: `core_icount <workload>`, where `<workload>` is one of the
//! names in [`WORKLOADS`] or `noop`. `noop` builds every input and runs
//! no workload, so subtracting its count leaves the workload alone.
//! `scripts/core_icount.py` builds this binary, runs each workload under
//! `valgrind --tool=cachegrind`, and compares the counts with
//! `crates/id-core/benches/core-icount-baseline.json`.
//!
//! The workloads cover parsing, framing and lookup:
//!
//! - `cbor_decode`: strict canonical CBOR decode of a nested map.
//! - `cbor_encode`: canonical CBOR encode of the same value.
//! - `envelope_decode_verify`: decode a signed envelope from its
//!   canonical bytes, then verify the Ed25519 signature and payload
//!   digest.
//! - `content_id`: BLAKE3 content ids over a 4 KiB payload.
//! - `graph_query`: one page of a subject-bound pattern over a
//!   1,024-assertion in-memory graph snapshot.
//!
//! ABI.md drift audit (Run 85): pure Rust instruction-count benchmark binary;
//! exposes no FFI/ABI symbols or host shims and introduces no drift against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! or `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::hint::black_box;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, run,
};
use id_core::graph::term::{Term, Triple};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};

/// Workload names, in report order.
const WORKLOADS: [&str; 5] = [
    "cbor_decode",
    "cbor_encode",
    "envelope_decode_verify",
    "content_id",
    "graph_query",
];

const RAW: HashProfile = HashProfile::RawBlake3_256;
/// Iterations per workload, sized so each one runs several million
/// instructions: run-to-run noise (allocator and hash seeding) is a
/// near-fixed count, so a larger workload keeps it well under the 2% gate.
fn iterations(name: &str) -> usize {
    match name {
        "content_id" | "graph_query" => 640,
        "cbor_encode" => 128,
        _ => 64,
    }
}
const GRAPH_ASSERTIONS: usize = 1_024;

struct Inputs {
    value: Value,
    cbor: Vec<u8>,
    envelope_bytes: Vec<u8>,
    payload: Vec<u8>,
    snapshot: Snapshot,
    query: Query,
}

struct ReadAll;

impl GraphReadPolicy for ReadAll {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        true
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::LowDisclosure
    }
}

fn term(text: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: text.as_bytes().to_vec(),
    }
}

fn sample_value() -> Value {
    let rows = (0..32_u64)
        .map(|index| {
            Value::Map(vec![
                (Value::Text("id".to_owned()), Value::UInt(index)),
                (
                    Value::Text("name".to_owned()),
                    Value::Text(format!("row-{index:04}")),
                ),
                (
                    Value::Text("tags".to_owned()),
                    Value::Array(vec![Value::Bool(index % 2 == 0), Value::Null]),
                ),
                (
                    Value::Text("blob".to_owned()),
                    Value::Bytes(vec![u8::try_from(index).unwrap(); 16]),
                ),
            ])
        })
        .collect();
    Value::Map(vec![
        (Value::Text("rows".to_owned()), Value::Array(rows)),
        (Value::Text("version".to_owned()), Value::UInt(1)),
    ])
}

fn sample_envelope(payload: &[u8]) -> Envelope {
    let key = SigningKey::from_bytes(&[11; 32]);
    let body = Body {
        domain: "id/bench".to_owned(),
        context: "tenant-bench".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "bench".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), &key).unwrap()
}

fn sample_snapshot() -> Snapshot {
    let graph = LogicalGraphId::new([7; 32]);
    let assertions = (0..GRAPH_ASSERTIONS)
        .map(|index| StoredAssertion {
            record: EnvelopeId::from_content_id(
                ContentId::of_bytes(RAW, &index.to_le_bytes()).unwrap(),
            ),
            index: 0,
            graph,
            triple: Triple {
                subject: term(&format!("s{}", index % 64)),
                predicate: term(&format!("p{}", index % 8)),
                object: term(&format!("o{index}")),
            },
            source_record: None,
        })
        .collect();
    Snapshot::new(assertions)
}

fn inputs() -> Inputs {
    let value = sample_value();
    let cbor = encode_canonical(&value).unwrap();
    let payload: Vec<u8> = (0..4_096_u32)
        .map(|index| u8::try_from(index % 251).unwrap())
        .collect();
    let envelope_bytes = sample_envelope(&payload).canonical_bytes().unwrap();
    let query = Query {
        patterns: vec![TriplePattern {
            subject: Some(TermPattern::Exact(term("s17"))),
            ..TriplePattern::default()
        }],
        projection: Vec::new(),
        limit: Some(16),
        cursor: None,
    };
    Inputs {
        value,
        cbor,
        envelope_bytes,
        payload,
        snapshot: sample_snapshot(),
        query,
    }
}

fn run_workload(name: &str, inputs: &Inputs) {
    let dispatch = ProfileDispatch::default();
    for _ in 0..iterations(name) {
        match name {
            "cbor_decode" => {
                black_box(decode_canonical(black_box(&inputs.cbor)).unwrap());
            }
            "cbor_encode" => {
                black_box(encode_canonical(black_box(&inputs.value)).unwrap());
            }
            "envelope_decode_verify" => {
                let envelope = Envelope::decode(black_box(&inputs.envelope_bytes)).unwrap();
                envelope.verify(&dispatch).unwrap();
                black_box(envelope);
            }
            "content_id" => {
                black_box(ContentId::of_bytes(RAW, black_box(&inputs.payload)).unwrap());
            }
            "graph_query" => {
                let page =
                    run(&inputs.query, &inputs.snapshot, &ReadAll, &Profile::INITIAL).unwrap();
                black_box(page.rows.first().expect("graph_query matched no rows"));
                black_box(page);
            }
            other => panic!("unknown workload {other}"),
        }
    }
}

fn main() {
    // `cargo bench` appends `--bench` to a harness-less binary; ignore it.
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| arg != "--bench")
        .collect();
    let [name] = args.as_slice() else {
        eprintln!("usage: core_icount <noop|{}>", WORKLOADS.join("|"));
        std::process::exit(2);
    };
    if name == "--list" {
        for workload in WORKLOADS {
            println!("{workload}");
        }
        return;
    }
    if name != "noop" && !WORKLOADS.contains(&name.as_str()) {
        eprintln!(
            "unknown workload {name}; expected noop or one of {}",
            WORKLOADS.join(", ")
        );
        std::process::exit(2);
    }
    let inputs = black_box(inputs());
    if name != "noop" {
        run_workload(name, &inputs);
    }
    black_box(&inputs);
}
