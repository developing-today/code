//! One local graph projection per process. No downloads or corpus access.
//! Validate arguments and the bounded stdin object before loading either library.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use atlas_core::{AtlasEmbedder, DocEmbedder, QueryEmbedder};
use atlas_embed::{EMBED_DIM, Embedder};
use serde::de::{Error, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

const USAGE: &str = "Usage: atlas-graph-embed MODEL_DIR ORT_LIB";
const MODEL: &str =
    "Snowflake/snowflake-arctic-embed-m-v2.0@95c2741480856aa9666782eb4afe11959938017f";
// Same two files as atlas-search/src/fetch_model.rs. The CLI depends on
// atlas-core, so importing its private provisioning code would form a cycle.
const FILES: [(&str, &str); 2] = [
    (
        "tokenizer.json",
        "f1cc44ad7faaeec47241864835473fd5403f2da94673f3f764a77ebcb0a803ec",
    ),
    (
        "onnx/model.onnx",
        "c0c53d7f49a2db60761b92b7bbf5be87a7b3cf5d92dbbd7f1b5028bd5a40aa39",
    ),
];
const MAX_WIRE: u64 = 50 << 20; // Includes worst-case JSON escaping.
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    query: String,
    #[serde(deserialize_with = "documents")]
    documents: Vec<String>,
}

// Bound the number of allocations during parsing, even for tiny strings.
fn documents<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    struct Documents;
    impl<'de> Visitor<'de> for Documents {
        type Value = Vec<String>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an array of up to 1024 documents")
        }

        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut texts = Vec::new();
            let mut bytes = 0;
            while let Some(text) = seq.next_element::<String>()? {
                bytes += text.len();
                if texts.len() == 1024 || text.len() > 1 << 20 || bytes > 8 << 20 {
                    return Err(A::Error::custom("document limit exceeded"));
                }
                texts.push(text);
            }
            Ok(texts)
        }
    }
    d.deserialize_seq(Documents)
}

fn read_request(input: impl Read) -> Result<Request> {
    let mut raw = Vec::new();
    input
        .take(MAX_WIRE + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "could not read request")?;
    // The derived struct also accepts a tuple. Only a JSON object is valid.
    if raw.len() as u64 > MAX_WIRE || raw.trim_ascii_start().first() != Some(&b'{') {
        return Err("expected one bounded JSON object");
    }
    let req: Request =
        serde_json::from_slice(&raw).map_err(|_| "invalid request or document limit")?;
    if req.query.trim().is_empty() || req.query.len() > 4096 {
        return Err("expected a nonempty query of at most 4096 UTF-8 bytes");
    }
    Ok(req)
}

fn sha256(mut reader: impl Read) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = reader.read(&mut buf).map_err(|_| "SHA-256 read failed")?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn verify_model(dir: &Path) -> Result<()> {
    for (name, expected) in FILES {
        let path = dir.join(name);
        if !path.is_file()
            || sha256(File::open(path).map_err(|_| "model file unavailable")?)? != expected
        {
            return Err("model files do not match the pinned Atlas revision");
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct Reply {
    model: &'static str,
    query_sha256: String,
    query: Vec<f32>,
    documents: BTreeMap<String, Vec<f32>>,
}

fn checked(vector: atlas_core::Result<Vec<f32>>) -> Result<Vec<f32>> {
    let vector =
        vector.map_err(|_| "Atlas embedding failed; check the 8192-token context limit")?;
    if vector.len() != EMBED_DIM
        || vector.iter().any(|x| !x.is_finite())
        || vector.iter().all(|&x| x == 0.0)
    {
        return Err("invalid model output");
    }
    Ok(vector)
}

fn embed(req: Request, encoder: &(impl QueryEmbedder + DocEmbedder)) -> Result<Reply> {
    // Atlas applies the query prompt itself. Hash the original unprompted bytes.
    let query = checked(encoder.embed_query(&req.query, 0))?;
    let mut documents = BTreeMap::new();
    for text in req.documents {
        if let Entry::Vacant(slot) = documents.entry(sha256(text.as_bytes())?) {
            slot.insert(checked(encoder.embed_doc(&text))?);
        }
    }
    Ok(Reply {
        model: MODEL,
        query_sha256: sha256(req.query.as_bytes())?,
        query,
        documents,
    })
}

fn run(args: &[OsString]) -> Result<()> {
    let positional = |s: &OsString| !s.is_empty() && !s.as_encoded_bytes().starts_with(b"-");
    let (dir, lib) = match args {
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{USAGE}\nRead one JSON object with query and documents from stdin.");
            return Ok(());
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!("atlas-graph-embed {} {MODEL}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        [dir, lib] if args.iter().all(positional) => (Path::new(dir), Path::new(lib)),
        _ => return Err(USAGE),
    };
    let req = read_request(io::stdin().lock())?;
    verify_model(dir)?;
    let encoder = Embedder::load(dir, lib).map_err(|_| "could not load Atlas model or runtime")?;
    let reply = embed(req, &AtlasEmbedder::new(encoder))?;
    let mut output = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut output, &reply).map_err(|_| "could not write embeddings")?;
    output.flush().map_err(|_| "could not flush embeddings")
}

fn main() {
    if let Err(error) = run(&std::env::args_os().skip(1).collect::<Vec<_>>()) {
        eprintln!("atlas-graph-embed: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Roles;

    impl QueryEmbedder for Roles {
        fn embed_query(&self, text: &str, trunc: usize) -> atlas_core::Result<Vec<f32>> {
            assert_eq!((text, trunc), ("abc", 0));
            Ok(vec![1.0; 768])
        }
    }

    impl DocEmbedder for Roles {
        fn embed_doc(&self, text: &str) -> atlas_core::Result<Vec<f32>> {
            assert_eq!(text, "é");
            Ok(vec![-1.0; 768])
        }
    }

    #[test]
    fn role_and_exact_utf8_sha256_oracle() {
        let raw = r#"{"query":"abc","documents":["é","\u00e9"]}"#;
        let reply = embed(read_request(raw.as_bytes()).unwrap(), &Roles).unwrap();
        assert_eq!(reply.query, vec![1.0; 768]);
        assert_eq!(
            reply.query_sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(reply.documents.len(), 1);
        let key = "4a99557e4033c3539de2eb65472017cad5f9557f7a0625a09f1c3f6e2ba69c4c";
        assert_eq!(reply.documents[key], vec![-1.0; 768]);
    }

    #[test]
    fn wire_shape_and_byte_limit_oracle() {
        for raw in [
            r#"["abc",[]]"#,
            r#"{"query":"abc","documents":[],"extra":0}"#,
            r#"{"query":"a","query":"b","documents":[]}"#,
            r#"{"query":" ","documents":[]}"#,
            r#"{"query":"abc","documents":[1]}"#,
            r#"{"query":"abc","documents":[]}{}"#,
        ] {
            assert!(read_request(raw.as_bytes()).is_err());
        }
        for (count, ok) in [(1024, true), (1025, false)] {
            let raw = serde_json::json!({"query":"q", "documents":vec![""; count]}).to_string();
            assert_eq!(read_request(raw.as_bytes()).is_ok(), ok);
        }
        for (count, ok) in [(2048, true), (2049, false)] {
            let raw = serde_json::json!({"query":"é".repeat(count), "documents":[]}).to_string();
            assert_eq!(read_request(raw.as_bytes()).is_ok(), ok);
        }
    }

    #[test]
    fn failures_before_load_or_output() {
        assert!(run(&[]).is_err());
        assert!(run(&["--extra".into(), "lib".into()]).is_err());
        assert!(verify_model(Path::new(file!())).is_err());
        assert!(checked(Ok(vec![1.0; 767])).is_err());
        assert!(checked(Ok(vec![0.0; 768])).is_err());
        assert!(checked(Ok(vec![f32::NAN; 768])).is_err());
        assert_eq!(
            checked(Err(atlas_core::Error::fatal("private snippet"))).unwrap_err(),
            "Atlas embedding failed; check the 8192-token context limit"
        );
    }
}
