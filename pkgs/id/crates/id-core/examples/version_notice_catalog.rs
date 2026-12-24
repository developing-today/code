//! Read-only review of one local catalog at an explicit Unix UTC second.
//! cargo run -p id-core --example version_notice_catalog -- CATALOG_JSON SECOND RESOURCE...

use std::{env, error::Error, fs::File, io::Read, path::Path};

use id_core::deprecation_notice::{NoticeIndex, NoticePhase, NoticeReviewError, VersionNotice};
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_BYTES: u64 = 512 * 1024;
const MAX_REQUESTS: usize = 64;
const USAGE: &str = "usage: version_notice_catalog CATALOG_JSON SECOND RESOURCE...";
const HELP: &str = "\
Usage: version_notice_catalog CATALOG_JSON SECOND RESOURCE...\n\
\n\
Review scheduled deprecation and announced sunset for 1 to 64 resource IDs.\n\
SECOND is a Unix UTC second. CATALOG_JSON is a local JSON array of notices\n\
with subject, deprecates_at, and optional sunsets_at fields.\n\
\n\
Prints JSON. It does not check whether a resource is available.\n\
Options: -h, --help  Show this help.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    subject: String,
    deprecates_at: i64,
    sunsets_at: Option<i64>,
}

fn review_catalog(source: &[u8], at: i64, subjects: &[&str]) -> Result<Value, Box<dyn Error>> {
    if source.len() as u64 > MAX_BYTES {
        return Err("notice catalog exceeds 512 KiB".into());
    }
    if subjects.is_empty()
        || subjects.len() > MAX_REQUESTS
        || subjects.iter().any(|id| id.is_empty())
    {
        return Err("request 1 to 64 nonempty subject identifiers".into());
    }
    let rows: Vec<Row> = serde_json::from_slice(source)?;
    let notices: Vec<_> = rows
        .iter()
        .map(|row| VersionNotice {
            subject: &row.subject,
            deprecates_at: row.deprecates_at,
            sunsets_at: row.sunsets_at,
        })
        .collect();
    let index = NoticeIndex::new(&notices, 4096).map_err(|_| "too many notices")?;
    let results: Vec<_> = subjects
        .iter()
        .map(|subject| match index.review(subject, at) {
            Ok(Some(review)) => {
                let phase = match review.phase {
                    NoticePhase::Scheduled => "scheduled",
                    NoticePhase::Deprecated => "deprecated",
                    NoticePhase::AnnouncedSunsetReached => "announced_sunset_reached",
                };
                json!({"subject": subject, "status": "matched", "phase": phase,
                "deprecation": review.headers.deprecation, "sunset": review.headers.sunset})
            }
            Ok(None) => json!({"subject": subject, "status": "missing"}),
            Err(NoticeReviewError::AmbiguousSubject) => {
                json!({"subject": subject, "status": "ambiguous"})
            }
            Err(NoticeReviewError::InvalidSchedule(_)) => {
                json!({"subject": subject, "status": "invalid_schedule"})
            }
        })
        .collect();
    Ok(json!({"at": at, "availability_evaluated": false, "results": results}))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).take(MAX_REQUESTS + 3).collect();
    if let [argument] = args.as_slice() {
        if argument == "--help" || argument == "-h" {
            println!("{HELP}");
            return Ok(());
        }
    }
    let [path, second, subjects @ ..] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let at = second.to_str().ok_or(USAGE)?.parse()?;
    let subjects = subjects
        .iter()
        .map(|subject| subject.to_str().ok_or(USAGE))
        .collect::<Result<Vec<_>, _>>()?;
    let path = Path::new(path);
    if !path.symlink_metadata()?.is_file() {
        return Err("the notice catalog must be a named regular file".into());
    }
    let mut source = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut source)?;
    let report = review_catalog(&source, at, &subjects)?;
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_preserves_request_order_and_distinct_review_statuses() -> Result<(), Box<dyn Error>>
    {
        let input = br#"[
            {"subject":"app:v1","deprecates_at":10,"sunsets_at":20},
            {"subject":"app:v2","deprecates_at":-1},
            {"subject":"app:v3","deprecates_at":10},
            {"subject":"app:v3","deprecates_at":20}
        ]"#;
        let output = review_catalog(input, 20, &["app:v3", "missing", "app:v1", "app:v2"])?;
        assert_eq!(output["availability_evaluated"], false);
        assert_eq!(output["results"][0]["status"], "ambiguous");
        assert_eq!(output["results"][1]["status"], "missing");
        assert_eq!(output["results"][2]["subject"], "app:v1");
        assert_eq!(output["results"][2]["phase"], "announced_sunset_reached");
        assert_eq!(output["results"][2]["deprecation"], "@10");
        assert_eq!(output["results"][3]["status"], "invalid_schedule");
        Ok(())
    }

    #[test]
    fn catalog_reports_phase_boundaries_without_claiming_availability() -> Result<(), Box<dyn Error>>
    {
        let input = br#"[
            {"subject":"app:v1","deprecates_at":10,"sunsets_at":20},
            {"subject":"app:v2","deprecates_at":10}
        ]"#;
        for (at, with_sunset, without_sunset) in [
            (9, "scheduled", "scheduled"),
            (10, "deprecated", "deprecated"),
            (19, "deprecated", "deprecated"),
            (20, "announced_sunset_reached", "deprecated"),
            (21, "announced_sunset_reached", "deprecated"),
        ] {
            let actual = review_catalog(input, at, &["app:v1", "app:v2"])?;
            assert_eq!(actual["at"], at);
            assert_eq!(actual["availability_evaluated"], false);
            assert_eq!(actual["results"][0]["phase"], with_sunset, "at {at}");
            assert_eq!(actual["results"][1]["phase"], without_sunset, "at {at}");
            assert!(actual["results"][0]["sunset"].is_string());
            assert!(actual["results"][1]["sunset"].is_null());
        }
        Ok(())
    }

    #[test]
    fn refuses_excess_and_unknown_catalog_fields() {
        assert!(review_catalog(b"[]", 0, &["id"; MAX_REQUESTS + 1]).is_err());
        assert!(review_catalog(&vec![b' '; MAX_BYTES as usize + 1], 0, &["id"]).is_err());
        assert!(
            review_catalog(
                br#"[{"subject":"id","deprecates_at":0,"unknown":1}]"#,
                0,
                &["id"]
            )
            .is_err()
        );
    }
}
