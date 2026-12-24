//! Inspect a caller-selected version notice at one explicit UTC Unix second.
//! This reports informational metadata only. No request, routing, publisher
//! verification, clock lookup, or availability policy is performed.

use std::error::Error;

use id_core::deprecation_notice::{NoticePhase, VersionNotice};
use serde_json::{Value, json};

fn inspect(notice: VersionNotice<'_>, resource: &str, at: i64) -> Result<Value, Box<dyn Error>> {
    let phase = match notice
        .phase_at(resource, at)
        .map_err(|err| format!("invalid notice instant: {err:?}"))?
    {
        None => return Ok(json!({"matched": false, "availability_evaluated": false})),
        Some(NoticePhase::Scheduled) => "scheduled",
        Some(NoticePhase::Deprecated) => "deprecated",
        Some(NoticePhase::AnnouncedSunsetReached) => "announced_sunset_reached",
    };
    let headers = notice
        .project_http(resource)
        .map_err(|err| format!("invalid notice schedule: {err:?}"))?
        .ok_or("matched notice has no header projection")?;
    Ok(json!({
        "matched": true,
        "phase": phase,
        "deprecation": headers.deprecation,
        "sunset": headers.sunset,
        "availability_evaluated": false,
    }))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).take(6).collect();
    if !(4..=5).contains(&args.len()) || args[0].is_empty() || args[1].is_empty() {
        return Err(
            "Usage: version_notice SUBJECT RESOURCE DEPRECATES_AT OBSERVED_AT [SUNSETS_AT]".into(),
        );
    }
    let notice = VersionNotice {
        subject: &args[0],
        deprecates_at: args[2].parse()?,
        sunsets_at: args.get(4).map(|value| value.parse()).transpose()?,
    };
    println!("{}", inspect(notice, &args[1], args[3].parse()?)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_subject_only_and_sunset_does_not_imply_shutdown() -> Result<(), Box<dyn Error>> {
        let notice = VersionNotice {
            subject: "shell:v1",
            deprecates_at: 10,
            sunsets_at: Some(20),
        };
        assert_eq!(
            inspect(notice, "shell:v1/neighbor", 20)?,
            json!({
                "matched": false, "availability_evaluated": false,
            })
        );
        let reached = inspect(notice, "shell:v1", 20)?;
        assert_eq!(reached["phase"], "announced_sunset_reached");
        assert_eq!(reached["deprecation"], "@10");
        assert_eq!(reached["availability_evaluated"], false);
        let no_sunset = inspect(
            VersionNotice {
                sunsets_at: None,
                ..notice
            },
            "shell:v1",
            20,
        )?;
        assert_eq!(no_sunset["phase"], "deprecated");
        assert!(no_sunset["sunset"].is_null());
        assert!(inspect(notice, "shell:v1", -1).is_err());
        Ok(())
    }
}
