//! Inspect a local app declaration without connecting, joining, or measuring a network.
//! cargo run -p id-caps --example transport_preflight -- APP_TOML CARRIER [POLL_MS|-] [RTT_MS|-] [TIER|-]
//! Add `--matrix` after APP_TOML to compare all delivery carriers without observations.
//! Use `--matrix --assume-rtt-ms 80` to try one hypothetical RTT for every carrier.
//! For example: cargo run -p id-caps --example transport_preflight -- apps/orbit/app.toml sse

use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, MAX_CARRIER_TIER, TransportPreflight, TransportSuitability,
    transport_preflight,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, error::Error, fs::File, io::Read, path::Path};

const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

#[derive(Deserialize)]
struct Manifest {
    platforms: Option<Platforms>,
}

#[derive(Deserialize)]
struct Platforms {
    transport: Option<TransportSuitability>,
}

fn parse_optional<T: std::str::FromStr>(
    value: Option<&str>,
    label: &str,
) -> Result<Option<T>, String> {
    value
        .filter(|value| *value != "-")
        .map(|value| value.parse().map_err(|_| format!("invalid {label}")))
        .transpose()
}

fn client(args: &[&str]) -> Result<ClientTransport, Box<dyn Error>> {
    if !(1..=4).contains(&args.len()) {
        return Err("provide CARRIER [POLL_MS|-] [RTT_MS|-] [TIER|-]".into());
    }
    let carrier: DeliveryCarrier = serde_json::from_value(json!(args[0]))?;
    let poll_interval_ms = parse_optional(args.get(1).copied(), "poll interval")?;
    let rtt_ms = parse_optional(args.get(2).copied(), "round trip")?;
    let carrier_tier = parse_optional(args.get(3).copied(), "carrier tier")?;
    if poll_interval_ms == Some(0)
        || (poll_interval_ms.is_some() && carrier != DeliveryCarrier::Poll)
    {
        return Err("a positive poll interval is only valid on poll".into());
    }
    if carrier_tier.is_some_and(|tier| tier > MAX_CARRIER_TIER) {
        return Err("carrier tier must be between 0 and 3".into());
    }
    Ok(ClientTransport {
        carrier,
        poll_interval_ms,
        rtt_ms,
        carrier_tier,
    })
}

fn declaration(source: &str) -> Result<Option<TransportSuitability>, Box<dyn Error>> {
    let manifest: Manifest = toml::from_str(source)?;
    let declaration = manifest.platforms.and_then(|platforms| platforms.transport);
    if let Some(declared) = &declaration {
        declared.validate()?;
    }
    Ok(declaration)
}

fn inspect(source: &str, client: &ClientTransport) -> Result<Value, Box<dyn Error>> {
    let declaration = declaration(source)?;
    let result = declaration
        .as_ref()
        .map_or_else(TransportPreflight::default, |declared| {
            transport_preflight(declared, client)
        });
    Ok(json!({
        "declared": declaration.is_some(),
        "carrier": client.carrier,
        "warnings": result.warnings,
        "upgrade_hints": result.upgrade_hints,
        "join_attempted": false,
    }))
}

fn inspect_matrix(source: &str, assumed_rtt_ms: Option<u32>) -> Result<Value, Box<dyn Error>> {
    let declaration = declaration(source)?;
    let carriers = DeliveryCarrier::BEST_FIRST.map(|carrier| {
        let client = ClientTransport {
            carrier,
            poll_interval_ms: None,
            rtt_ms: assumed_rtt_ms,
            carrier_tier: None,
        };
        let report = declaration
            .as_ref()
            .map_or_else(TransportPreflight::default, |declared| transport_preflight(declared, &client));
        json!({ "carrier": carrier, "warnings": report.warnings, "upgrade_hints": report.upgrade_hints })
    });
    let mut report = json!({
        "declared": declaration.is_some(),
        "observations_supplied": false,
        "carriers": carriers,
        "join_attempted": false,
    });
    if let Some(assumed) = assumed_rtt_ms {
        report["assumed_rtt_ms"] = json!(assumed);
    }
    Ok(report)
}

enum Inspection {
    Single(ClientTransport),
    Matrix(Option<u32>),
}

fn inspection(values: &[&str]) -> Result<Inspection, Box<dyn Error>> {
    match values {
        ["--matrix"] => Ok(Inspection::Matrix(None)),
        ["--matrix", "--assume-rtt-ms", rtt] => {
            let assumed = rtt.parse().map_err(|_| "invalid assumed round trip")?;
            Ok(Inspection::Matrix(Some(assumed)))
        }
        ["--matrix", ..] => Err("provide --matrix [--assume-rtt-ms MS]".into()),
        _ => client(values).map(Inspection::Single),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).take(6).collect();
    if !(2..=5).contains(&args.len()) {
        return Err("usage: transport_preflight APP_TOML (--matrix [--assume-rtt-ms MS] | CARRIER [POLL_MS|-] [RTT_MS|-] [TIER|-])".into());
    }
    let values = args[1..]
        .iter()
        .map(|arg| arg.to_str().ok_or("invalid UTF-8 observation"))
        .collect::<Result<Vec<_>, _>>()?;
    let mode = inspection(&values)?;
    let path = Path::new(&args[0]);
    if !path.symlink_metadata()?.is_file() {
        return Err("manifest must be a named regular file".into());
    }
    let mut source = Vec::new();
    File::open(path)?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut source)?;
    if source.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("manifest must fit in 256 KiB".into());
    }
    let source = std::str::from_utf8(&source)?;
    let report = match mode {
        Inspection::Single(client) => inspect(source, &client)?,
        Inspection::Matrix(assumed_rtt_ms) => inspect_matrix(source, assumed_rtt_ms)?,
    };
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interactive_sse_reports_advice_without_joining() -> Result<(), Box<dyn Error>> {
        let report = inspect(
            "[platforms.transport]\nlatency_class = \"interactive\"\npreferred_carriers = [\"ws\"]",
            &client(&["sse"])?,
        )?;
        assert_eq!(report["declared"], true);
        assert_eq!(report["warnings"][0]["kind"], "asymmetric_carrier");
        assert_eq!(report["warnings"][0]["blocking"], false);
        assert_eq!(report["upgrade_hints"], json!(["ws"]));
        assert_eq!(report["join_attempted"], false);
        Ok(())
    }

    #[test]
    fn missing_declaration_stays_distinct_and_bad_declaration_refuses() -> Result<(), Box<dyn Error>>
    {
        let client = client(&["poll", "25"])?;
        let report = inspect("[app]\nid = \"practice\"", &client)?;
        assert_eq!(report["declared"], false);
        assert_eq!(report["warnings"], json!([]));
        assert!(
            inspect(
                "[platforms.transport]\nlatency_class = \"interactive\"\ntarget_tick_hz = 0",
                &client
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn observation_arguments_reject_mismatched_carriers_and_invalid_tiers()
    -> Result<(), Box<dyn Error>> {
        assert!(client(&["ws", "50"]).is_err());
        assert!(client(&["poll", "0"]).is_err());
        assert!(client(&["quic", "-", "23", "4"]).is_err());
        assert!(client(&["sse", "-", "-", "2", "extra"]).is_err());
        assert_eq!(client(&["poll", "50", "-", "0"])?.carrier_tier, Some(0));
        Ok(())
    }

    #[test]
    fn matrix_compares_carriers_without_inventing_observations() -> Result<(), Box<dyn Error>> {
        let report = inspect_matrix(
            "[platforms.transport]\nlatency_class = \"realtime\"\ntarget_tick_hz = 30\nmin_carrier_tier = 3\nmax_comfortable_rtt_ms = 100",
            None,
        )?;
        assert_eq!(report["observations_supplied"], false);
        assert_eq!(report["join_attempted"], false);
        for (index, carrier) in ["quic", "ws", "sse", "poll"].into_iter().enumerate() {
            assert_eq!(report["carriers"][index]["carrier"], carrier);
        }
        assert_eq!(report["carriers"][0]["warnings"], json!([]));
        assert_eq!(report["carriers"][1]["warnings"], json!([]));
        assert_eq!(
            report["carriers"][2]["warnings"][0]["kind"],
            "asymmetric_carrier"
        );
        assert_eq!(
            report["carriers"][3]["warnings"][0]["kind"],
            "polling_latency"
        );
        assert_eq!(
            report["carriers"][2]["upgrade_hints"],
            json!(["quic", "ws"])
        );
        assert_eq!(
            report["carriers"][3]["upgrade_hints"],
            json!(["quic", "ws"])
        );
        assert_eq!(
            report["carriers"][3]["warnings"].as_array().map(Vec::len),
            Some(1)
        );
        Ok(())
    }

    #[test]
    fn matrix_uses_explicit_hypothetical_rtt_without_claiming_observations()
    -> Result<(), Box<dyn Error>> {
        let source =
            "[platforms.transport]\nlatency_class = \"async\"\nmax_comfortable_rtt_ms = 80";
        let plain = inspect_matrix(source, None)?;
        assert!(plain.get("assumed_rtt_ms").is_none());
        assert!(matches!(
            inspection(&["--matrix", "--assume-rtt-ms", "81"])?,
            Inspection::Matrix(Some(81))
        ));
        assert!(inspection(&["--matrix", "--assume-rtt-ms"]).is_err());
        assert!(inspection(&["--matrix", "--assume-rtt-ms", "-1"]).is_err());

        let at_limit = inspect_matrix(source, Some(80))?;
        let above = inspect_matrix(source, Some(81))?;
        assert_eq!(above["assumed_rtt_ms"], 81);
        assert_eq!(above["observations_supplied"], false);
        assert_eq!(above["join_attempted"], false);
        for index in 0..4 {
            assert_eq!(plain["carriers"][index]["warnings"], json!([]));
            assert_eq!(at_limit["carriers"][index]["warnings"], json!([]));
            assert_eq!(
                above["carriers"][index]["warnings"][0]["kind"],
                "rtt_above_comfort"
            );
        }
        Ok(())
    }

    #[test]
    fn matrix_validates_once_and_preserves_missing_declaration() -> Result<(), Box<dyn Error>> {
        let report = inspect_matrix("[app]\nid = \"practice\"", None)?;
        assert_eq!(report["declared"], false);
        for index in 0..4 {
            assert_eq!(report["carriers"][index]["warnings"], json!([]));
            assert_eq!(report["carriers"][index]["upgrade_hints"], json!([]));
        }
        assert!(
            inspect_matrix(
                "[platforms.transport]\nlatency_class = \"interactive\"\ntarget_tick_hz = 0",
                None,
            )
            .is_err()
        );
        Ok(())
    }
}
