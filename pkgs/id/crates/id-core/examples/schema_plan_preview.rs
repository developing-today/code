//! Preview a portable plan without modifying any source or target.
//! cargo run -p id-core --example schema_plan_preview -- forward PLAN_JSON < DOCUMENT_JSON

use std::{
    env,
    error::Error,
    fs::File,
    io::{self, Read},
    path::Path,
};

use id_core::schema_lens::SchemaPlan;
use serde_json::{Value, json};

const MAX_PLAN_BYTES: u64 = 32 * 1024;
const MAX_DOCUMENT_BYTES: u64 = 1024 * 1024;
const USAGE: &str = "usage: schema_plan_preview (forward | reverse) PLAN_JSON < DOCUMENT_JSON";

#[derive(Clone, Copy)]
enum Direction {
    Forward,
    Reverse,
}

fn read_bounded(reader: impl Read, maximum: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(maximum + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > maximum {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "preview input exceeds its byte limit",
        ));
    }
    Ok(bytes)
}

fn preview(
    plan_bytes: &[u8],
    doc_bytes: &[u8],
    direction: Direction,
) -> Result<Value, Box<dyn Error>> {
    let plan = SchemaPlan::from_json(plan_bytes)
        .map_err(|error| format!("invalid schema plan: {error:?}"))?;
    let input: Value = serde_json::from_slice(doc_bytes)?;
    let (name, result) = match direction {
        Direction::Forward => ("forward", plan.project(&input)),
        Direction::Reverse => ("reverse", plan.reverse(&input)),
    };
    let document = result.map_err(|error| format!("schema preview refused: {error:?}"))?;
    let plan_hash: String = plan
        .plan_hash()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(json!({"direction": name, "plan_hash": plan_hash, "document": document}))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).take(3).collect();
    let [direction, path] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let direction = match direction.to_str() {
        Some("forward") => Direction::Forward,
        Some("reverse") => Direction::Reverse,
        _ => return Err(USAGE.into()),
    };
    let plan_path = Path::new(path);
    if !plan_path.symlink_metadata()?.is_file() {
        return Err("the plan must be a named regular file".into());
    }
    let plan = read_bounded(File::open(plan_path)?, MAX_PLAN_BYTES)?;
    let input = read_bounded(io::stdin().lock(), MAX_DOCUMENT_BYTES)?;
    let result = preview(&plan, &input, direction)?;
    println!("{result}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &[u8] = br#"{"format":"id.schema-lens.plan.v1","steps":[{"op":"rename","from":"message","to":"body"},{"op":"wrap","field":"body","wrapper":"card"}]}"#;

    #[test]
    fn forward_and_reverse_preserve_unrelated_data_and_match_plan_hash()
    -> Result<(), Box<dyn Error>> {
        let forward = preview(
            PLAN,
            br#"{"message":"hello","other":true}"#,
            Direction::Forward,
        )?;
        let reversed = preview(
            PLAN,
            br#"{"card":{"body":"edited"},"other":true}"#,
            Direction::Reverse,
        )?;
        assert_eq!(forward["direction"], "forward");
        assert_eq!(
            forward["document"],
            json!({"card":{"body":"hello"},"other":true})
        );
        assert_eq!(reversed["direction"], "reverse");
        assert_eq!(
            reversed["document"],
            json!({"message":"edited","other":true})
        );
        assert_eq!(forward["plan_hash"].as_str().map(str::len), Some(64));
        assert_eq!(forward["plan_hash"], reversed["plan_hash"]);
        Ok(())
    }

    #[test]
    fn preview_refuses_collisions_and_invalid_declarations() {
        assert!(
            preview(
                PLAN,
                br#"{"message":"left","body":"right"}"#,
                Direction::Forward
            )
            .is_err()
        );
        assert!(preview(b"{}", b"{}", Direction::Forward).is_err());
        assert!(preview(PLAN, b"", Direction::Reverse).is_err());
    }

    #[test]
    fn byte_bound_is_exact() -> io::Result<()> {
        assert_eq!(read_bounded(&b"abc"[..], 3)?, b"abc");
        assert!(read_bounded(&b"abcd"[..], 3).is_err());
        Ok(())
    }
}
