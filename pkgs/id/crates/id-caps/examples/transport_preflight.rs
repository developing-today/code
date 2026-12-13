//! Inspect a local app declaration without connecting, joining, or measuring a network.
//! cargo run -p id-caps --example transport_preflight -- APP_TOML CARRIER [POLL_MS|-] [RTT_MS|-] [TIER|-]
//! For example: cargo run -p id-caps --example transport_preflight -- apps/orbit/app.toml sse

use std::{env, error::Error, fs::File, io::Read, path::Path};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, MAX_CARRIER_TIER, TransportPreflight,
    TransportSuitability, transport_preflight,
};
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

#[derive(Deserialize)]
struct Manifest { platforms: Option<Platforms> }

#[derive(Deserialize)]
struct Platforms { transport: Option<TransportSuitability> }

fn parse_optional<T: std::str::FromStr>(
    value: Option<&str>, label: &str,
) -> Result<Option<T>, String> {
    value.filter(|value| *value != "-")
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
    if poll_interval_ms == Some(0) || (poll_interval_ms.is_some() && carrier != DeliveryCarrier::Poll) {
        return Err("a positive poll interval is only valid on poll".into());
    }
    if carrier_tier.is_some_and(|tier| tier > MAX_CARRIER_TIER) {
        return Err("carrier tier must be between 0 and 3".into());
    }
    Ok(ClientTransport { carrier, poll_interval_ms, rtt_ms, carrier_tier })
}

fn inspect(source: &str, client: &ClientTransport) -> Result<Value, Box<dyn Error>> {
    let manifest: Manifest = toml::from_str(source)?;
    let declaration = manifest.platforms.and_then(|platforms| platforms.transport);
    let result = if let Some(declared) = &declaration {
        declared.validate()?;
        transport_preflight(declared, client)
    } else {
        TransportPreflight::default()
    };
    Ok(json!({
        "declared": declaration.is_some(),
        "carrier": client.carrier,
        "warnings": result.warnings,
        "upgrade_hints": result.upgrade_hints,
        "join_attempted": false,
    }))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).take(6).collect();
    if !(2..=5).contains(&args.len()) {
        return Err("usage: transport_preflight APP_TOML CARRIER [POLL_MS|-] [RTT_MS|-] [TIER|-]".into());
    }
    let values = args[1..].iter().map(|arg| arg.to_str().ok_or("invalid UTF-8 observation"))
        .collect::<Result<Vec<_>, _>>()?;
    let client = client(&values)?;
    let path = Path::new(&args[0]);
    if !path.symlink_metadata()?.is_file() {
        return Err("manifest must be a named regular file".into());
    }
    let mut source = Vec::new();
    File::open(path)?.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut source)?;
    if source.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("manifest must fit in 256 KiB".into());
    }
    println!("{}", inspect(std::str::from_utf8(&source)?, &client)?);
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
    fn missing_declaration_stays_distinct_and_bad_declaration_refuses() -> Result<(), Box<dyn Error>> {
        let client = client(&["poll", "25"])?;
        let report = inspect("[app]\nid = \"practice\"", &client)?;
        assert_eq!(report["declared"], false);
        assert_eq!(report["warnings"], json!([]));
        assert!(inspect("[platforms.transport]\nlatency_class = \"interactive\"\ntarget_tick_hz = 0", &client).is_err());
        Ok(())
    }

    #[test]
    fn observation_arguments_reject_mismatched_carriers_and_invalid_tiers() -> Result<(), Box<dyn Error>> {
        assert!(client(&["ws", "50"]).is_err());
        assert!(client(&["poll", "0"]).is_err());
        assert!(client(&["quic", "-", "23", "4"]).is_err());
        assert!(client(&["sse", "-", "-", "2", "extra"]).is_err());
        assert_eq!(client(&["poll", "50", "-", "0"])?.carrier_tier, Some(0));
        Ok(())
    }
}
