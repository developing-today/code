//! `id world announce` and `id world lookup`: publish a world
//! announcement to pkarr relays and read one back (#10706, addendum
//! doc/2026-11-25T03-10-00Z_design_id10706_announcement_pkarr).
//!
//! `announce` signs with the world key held in `--key-file` (an
//! owner-only file, created on first use like the node key) and
//! publishes through [`id_sync::announcement_relay::RelaySinks`]. With
//! `--watch` it stays up and republishes on the heartbeat the
//! [`id_sync::announcement_pkarr::Publisher`] keeps. `lookup` runs the
//! resolver's pkarr step against the relays and prints what it found.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use ed25519_dalek::SigningKey;
use serde_json::{Value, json};

use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PlatformDeclaration, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration,
};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_core::hex::hex_encode;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{Publisher, z32_encode};
use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::ReqwestHttp;
use id_sync::discovery_join::{FactsState, facts_state};

use crate::cli::{WorldAnnounceArgs, WorldLookupArgs};
use crate::load_or_create_keypair;

#[derive(Clone, Debug, PartialEq, Eq)]
struct WorldFactsOptions {
    ruleset: String,
    capabilities: Vec<String>,
    persistence_policy: PersistencePolicy,
    platform: String,
    epoch: u64,
}

fn parse_world_facts_options(
    ruleset: Option<String>,
    capabilities: Vec<String>,
    persistence_policy: Option<String>,
    platform: Option<String>,
    epoch: Option<u64>,
) -> Result<Option<WorldFactsOptions>> {
    let requested = ruleset.is_some()
        || !capabilities.is_empty()
        || persistence_policy.is_some()
        || platform.is_some()
        || epoch.is_some();
    if !requested {
        return Ok(None);
    }

    let ruleset = ruleset
        .filter(|value| !value.trim().is_empty())
        .context("--ruleset must be non-empty when publishing pre-join facts")?;
    if capabilities.is_empty() {
        bail!("--capability is required when publishing pre-join facts");
    }
    let persistence_policy = persistence_policy
        .as_deref()
        .and_then(PersistencePolicy::from_name)
        .context("--persistence-policy must be ephemeral, local-durable, or replicated-durable")?;
    let platform = platform.context("--platform is required when publishing pre-join facts")?;
    if !matches!(platform.as_str(), "roc-world" | "gemini") {
        bail!("--platform must be roc-world or gemini");
    }

    Ok(Some(WorldFactsOptions {
        ruleset,
        capabilities,
        persistence_policy,
        platform,
        epoch: epoch.unwrap_or(1),
    }))
}

fn platform_declaration(
    platform: &str,
    operator_key: &SigningKey,
    issued_at: u64,
) -> Result<PlatformDeclaration> {
    let identity = ProviderIdentity::from_verifying_key(&operator_key.verifying_key());
    let declaration = match platform {
        "roc-world" => roc_world_platform_declaration(identity, 1, issued_at),
        "gemini" => gemini_platform_declaration(identity, 1, issued_at),
        other => bail!("unsupported platform declaration {other}"),
    };
    let signed = SignedPlatformDeclaration::sign(declaration, operator_key);
    signed.verify_and_validate(None).map_err(|err| {
        anyhow::anyhow!("selected platform declaration failed validation: {err:?}")
    })?;
    Ok(signed.declaration)
}

fn signed_world_facts(
    options: &WorldFactsOptions,
    world: &str,
    operator_key: &SigningKey,
    issued_at: u64,
) -> Result<SignedWorldFacts> {
    let declaration = platform_declaration(&options.platform, operator_key, issued_at)?;
    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
        world: world.to_owned(),
        operator: ProviderIdentity::from_verifying_key(&operator_key.verifying_key()),
        epoch: options.epoch,
        ruleset: options.ruleset.clone(),
        exercised_capabilities: options.capabilities.clone(),
        persistence_policy: options.persistence_policy,
        platform_digest: declaration.digest(),
        issued_at,
        expires_at: None,
    };
    let signed = SignedWorldFacts::sign(facts, operator_key);
    signed
        .verify_and_validate(&declaration, None)
        .map_err(|err| {
            anyhow::anyhow!("pre-join facts do not validate against the selected platform: {err:?}")
        })?;
    Ok(signed)
}

fn parse_key(text: &str, what: &str) -> Result<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("{what} must be 64 hex characters");
    }
    let mut out = [0_u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
            .with_context(|| format!("{what} is not hex"))?;
    }
    Ok(out)
}

fn sinks(relays: Vec<String>) -> Result<RelaySinks> {
    if relays.is_empty() {
        RelaySinks::new([DEVELOPING_TODAY_RELAY])
    } else {
        RelaySinks::new(relays)
    }
}

fn now_us() -> Result<u64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is before the Unix epoch")?;
    u64::try_from(elapsed.as_micros()).context("system clock is out of range")
}

fn occupancy(text: &str) -> Result<Occupancy> {
    Ok(match text {
        "has_room" => Occupancy::HasRoom,
        "near_full" => Occupancy::NearFull,
        "full" => Occupancy::Full,
        other => bail!("unknown occupancy {other}"),
    })
}

fn outcome_json(outcome: &SinkOutcome) -> Value {
    match outcome {
        SinkOutcome::Accepted => json!({ "outcome": "accepted" }),
        SinkOutcome::Stale => json!({ "outcome": "stale" }),
        SinkOutcome::Refused { status, message } => {
            json!({ "outcome": "refused", "status": status, "message": message })
        }
        SinkOutcome::Unreachable { error } => json!({ "outcome": "unreachable", "error": error }),
    }
}

/// The JSON line one publish prints.
fn report_json(
    world_key: &[u8; 32],
    seq: u64,
    expires_at: u64,
    report: &PublishReport,
    facts: Option<&SignedWorldFacts>,
) -> Value {
    json!({
        "world_id": hex_encode(world_key),
        "world_z32": z32_encode(world_key),
        "seq": seq,
        "expires_at": expires_at,
        "facts_digest": facts.map(|facts| facts.facts.digest()),
        "published": report.succeeded(),
        "contested": report.contested(),
        "relays": report
            .outcomes
            .iter()
            .map(|(base, outcome)| {
                let mut entry = outcome_json(outcome);
                entry["relay"] = json!(base);
                entry
            })
            .collect::<Vec<_>>(),
    })
}

/// The JSON `lookup` prints for a resolved announcement and the
/// facts record fetched with it, if any.
fn announcement_json(signed: &SignedAnnouncement, facts: Option<&SignedWorldFacts>) -> Value {
    let a = &signed.announcement;
    let subject = match &a.subject {
        Subject::Endpoint { node_id, relay } => {
            json!({ "endpoint": { "node_id": hex_encode(node_id), "relay": relay } })
        }
        Subject::Program { content_hash } => {
            json!({ "program": { "content_hash": hex_encode(content_hash) } })
        }
    };
    json!({
        "world_id": hex_encode(&a.world_id),
        "name": a.name,
        "description": a.description,
        "subject": subject,
        "occupancy": serde_json::to_value(a.occupancy).unwrap_or(Value::Null),
        "tags": a.tags,
        "visibility": serde_json::to_value(a.visibility).unwrap_or(Value::Null),
        "issued_at": a.issued_at,
        "expires_at": a.expires_at,
        "seq": a.seq,
        "facts_hash": a.facts_hash.map(|hash| hex_encode(&hash)),
        "facts": facts_json(signed, facts),
    })
}

/// The JSON `lookup` prints for an announcement's pre-join facts
/// block (#18843 step 3a): the facts outcome against the bound
/// `facts_hash`, the disclosure the client shows, and — when a record
/// is supplied — the record's stated facts. Since step 3b `lookup`
/// fetches the record from the announcement's own pkarr packet
/// ([`id_sync::world_facts_pkarr`]); a world that publishes no record
/// renders the absent state with the no-facts warning, and a fetched
/// record renders verified or mismatched per [`facts_state`].
fn facts_json(signed: &SignedAnnouncement, facts: Option<&SignedWorldFacts>) -> Value {
    let state = facts_state(&signed.announcement, facts);
    let (state_name, record) = match &state {
        FactsState::Verified(record) => ("verified", Some(record)),
        FactsState::Mismatched(record) => ("mismatched", Some(record)),
        FactsState::Absent => ("absent", None),
    };
    let record = record.map(|record| {
        let facts = &record.facts;
        json!({
            "world": facts.world,
            "operator": hex_encode(&facts.operator.0),
            "ruleset": facts.ruleset,
            "exercised_capabilities": facts.exercised_capabilities,
            "persistence_policy": facts.persistence_policy.name(),
            "epoch": facts.epoch,
            "platform_digest": facts.platform_digest,
            "digest": facts.digest(),
        })
    });
    json!({
        "state": state_name,
        "disclosure": state.disclosure(),
        "record": record,
    })
}

/// `id world announce`.
pub async fn announce(args: WorldAnnounceArgs) -> Result<()> {
    let WorldAnnounceArgs {
        key_file,
        node,
        relay_hint,
        name,
        description,
        tags,
        listed,
        occupancy: occupancy_text,
        relays,
        lifetime,
        watch,
        ruleset,
        capabilities,
        persistence_policy,
        platform,
        facts_epoch,
    } = args;
    let facts_options = parse_world_facts_options(
        ruleset,
        capabilities,
        persistence_policy,
        platform,
        facts_epoch,
    )?;
    let secret = load_or_create_keypair(&key_file).await?;
    let key = SigningKey::from_bytes(&secret.to_bytes());
    let world_key = key.verifying_key().to_bytes();
    let facts = facts_options
        .as_ref()
        .map(|options| {
            signed_world_facts(options, &name, &key, now_us().map(|time| time / 1_000_000)?)
        })
        .transpose()?;
    let fields = Announcement {
        world_id: world_key,
        name,
        description,
        subject: Subject::Endpoint {
            node_id: parse_key(&node, "the node id")?,
            relay: relay_hint,
        },
        occupancy: occupancy(&occupancy_text)?,
        tags,
        visibility: if listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        },
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: facts.as_ref().map(|facts| facts.facts.digest_bytes()),
    };
    let sinks = sinks(relays)?;
    let mut publisher = Publisher::new(key, lifetime)?;
    let mut http = ReqwestHttp::new()?;
    loop {
        let now = now_us()?;
        let item = if let Some(facts) = &facts {
            publisher.publish_with_facts(&fields, facts, now)?
        } else {
            publisher.publish(&fields, now)?
        };
        let report = sinks.publish(&mut http, &world_key, &item).await;
        let expires_at = item.timestamp_us / 1_000_000 + lifetime;
        println!(
            "{}",
            report_json(
                &world_key,
                item.timestamp_us,
                expires_at,
                &report,
                facts.as_ref()
            )
        );
        if !watch {
            if report.succeeded() {
                return Ok(());
            }
            bail!("no pkarr relay accepted the announcement");
        }
        let next = publisher
            .next_heartbeat_at()
            .context("a publish always sets the next heartbeat")?;
        let now = now_us()? / 1_000_000;
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(next.saturating_sub(now))) => {}
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

/// `id world lookup`.
pub async fn lookup(args: WorldLookupArgs) -> Result<()> {
    let WorldLookupArgs { world_id, relays } = args;
    let world_key = parse_key(&world_id, "the world id")?;
    let sinks = sinks(relays)?;
    let mut http = ReqwestHttp::new()?;
    let now = now_us()? / 1_000_000;
    let (signed, facts) = sinks.fetch_with_facts(&mut http, &world_key, now).await?;
    println!("{}", announcement_json(&signed, facts.as_ref()));
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn keys_parse_only_as_64_hex_characters() {
        assert_eq!(parse_key(&"ab".repeat(32), "k").unwrap(), [0xab; 32]);
        assert!(parse_key("ab", "k").is_err());
        assert!(parse_key(&"zz".repeat(32), "k").is_err());
        assert!(parse_key(&format!("+{}", "a".repeat(63)), "k").is_err());
    }

    #[test]
    fn no_relay_flag_means_our_relay() {
        assert_eq!(sinks(Vec::new()).unwrap().bases(), [DEVELOPING_TODAY_RELAY]);
        assert_eq!(
            sinks(vec!["https://relay.example.net/".to_owned()])
                .unwrap()
                .bases(),
            ["https://relay.example.net"]
        );
    }

    #[test]
    fn occupancy_names_match_the_wire_names() {
        for (text, value) in [
            ("has_room", Occupancy::HasRoom),
            ("near_full", Occupancy::NearFull),
            ("full", Occupancy::Full),
        ] {
            assert_eq!(occupancy(text).unwrap(), value);
            assert_eq!(serde_json::to_value(value).unwrap(), json!(text));
        }
        assert!(occupancy("busy").is_err());
    }

    fn signed_announcement(facts_hash: Option<[u8; 32]>) -> SignedAnnouncement {
        let key = SigningKey::from_bytes(&[7; 32]);
        SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id: key.verifying_key().to_bytes(),
                name: "Harbor".to_owned(),
                description: "a quiet world".to_owned(),
                subject: Subject::Endpoint {
                    node_id: [8; 32],
                    relay: None,
                },
                occupancy: Occupancy::HasRoom,
                tags: Vec::new(),
                visibility: Visibility::Unlisted,
                issued_at: 1,
                expires_at: 2,
                seq: 1,
                facts_hash,
            },
        )
        .unwrap()
    }

    fn facts_record() -> SignedWorldFacts {
        use id_caps::declaration::ProviderIdentity;
        use id_caps::world_facts::{
            FACTS_HASH_ALGORITHM, PersistencePolicy, WORLD_FACTS_FORMAT_VERSION, WorldFacts,
        };

        let key = SigningKey::from_bytes(&[11; 32]);
        SignedWorldFacts::sign(
            WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world: "Harbor".to_owned(),
                operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
                epoch: 1,
                ruleset: "harbor-rules".to_owned(),
                exercised_capabilities: vec!["chat".to_owned()],
                persistence_policy: PersistencePolicy::LocalDurable,
                platform_digest: "00".repeat(32),
                issued_at: 1,
                expires_at: None,
            },
            &key,
        )
    }

    #[test]
    fn lookup_facts_block_warns_when_no_record_is_supplied() {
        let signed = signed_announcement(Some([3; 32]));
        let value = announcement_json(&signed, None);
        assert_eq!(value["facts_hash"], json!(hex_encode(&[3; 32])));
        assert_eq!(value["facts"]["state"], json!("absent"));
        assert!(
            value["facts"]["disclosure"]
                .as_str()
                .unwrap()
                .contains("no verified pre-join facts")
        );
        assert_eq!(value["facts"]["record"], Value::Null);
    }

    #[test]
    fn lookup_facts_block_renders_a_supplied_record() {
        let record = facts_record();
        let signed = signed_announcement(Some(record.facts.digest_bytes()));
        let block = facts_json(&signed, Some(&record));
        assert_eq!(block["state"], json!("verified"));
        assert_eq!(block["record"]["world"], json!("Harbor"));
        assert_eq!(block["record"]["ruleset"], json!("harbor-rules"));
        assert_eq!(
            block["record"]["persistence_policy"],
            json!("local-durable")
        );
        assert_eq!(block["record"]["digest"], json!(record.facts.digest()));

        let mismatched = facts_json(&signed_announcement(Some([9; 32])), Some(&record));
        assert_eq!(mismatched["state"], json!("mismatched"));
    }

    #[test]
    fn a_report_names_every_relay_and_the_verdict() {
        let report = PublishReport {
            outcomes: vec![
                ("https://a.example".to_owned(), SinkOutcome::Accepted),
                (
                    "https://b.example".to_owned(),
                    SinkOutcome::Unreachable {
                        error: "refused".to_owned(),
                    },
                ),
            ],
        };
        let value = report_json(&[7; 32], 5, 9, &report, None);
        assert_eq!(value["published"], json!(true));
        assert_eq!(value["contested"], json!(false));
        assert_eq!(value["facts_digest"], Value::Null);
        assert_eq!(value["relays"][0]["relay"], json!("https://a.example"));
        assert_eq!(value["relays"][1]["outcome"], json!("unreachable"));
        assert_eq!(value["world_z32"].as_str().unwrap().len(), 52);
    }

    #[test]
    fn facts_publication_requires_a_complete_description() {
        // Oracle: no publication options preserve announcement-only behavior,
        // while any facts option requires every field needed to validate it.
        assert_eq!(
            parse_world_facts_options(None, Vec::new(), None, None, None).unwrap(),
            None
        );
        assert!(
            parse_world_facts_options(
                Some("harbor-rules".to_owned()),
                Vec::new(),
                Some("local-durable".to_owned()),
                Some("roc-world".to_owned()),
                None,
            )
            .is_err()
        );
        assert!(
            parse_world_facts_options(
                Some("harbor-rules".to_owned()),
                vec!["chat.say".to_owned()],
                Some("unknown".to_owned()),
                Some("roc-world".to_owned()),
                None,
            )
            .is_err()
        );
        let options = parse_world_facts_options(
            Some("harbor-rules".to_owned()),
            vec!["chat.say".to_owned()],
            Some("local-durable".to_owned()),
            Some("roc-world".to_owned()),
            Some(2),
        )
        .unwrap()
        .unwrap();
        assert_eq!(options.epoch, 2);
    }

    #[test]
    fn facts_signing_binds_the_operator_and_checks_platform_offers() {
        // Oracle: the generated signature verifies under the world key and
        // the cited declaration rejects exercised capabilities it does not offer.
        let options = parse_world_facts_options(
            Some("harbor-rules".to_owned()),
            vec!["chat.say".to_owned(), "players.list".to_owned()],
            Some("local-durable".to_owned()),
            Some("roc-world".to_owned()),
            None,
        )
        .unwrap()
        .unwrap();
        let key = SigningKey::from_bytes(&[11; 32]);
        let signed = signed_world_facts(&options, "Harbor", &key, 1_700_000_000).unwrap();
        assert_eq!(signed.verify_signature(), Ok(()));
        assert_eq!(
            signed.facts.operator,
            ProviderIdentity::from_verifying_key(&key.verifying_key())
        );
        assert_eq!(signed.facts.epoch, 1);
        assert_eq!(signed.facts.world, "Harbor");

        let unsupported = WorldFactsOptions {
            platform: "gemini".to_owned(),
            capabilities: vec!["chat.say".to_owned()],
            ..options
        };
        assert!(signed_world_facts(&unsupported, "Harbor", &key, 1_700_000_000).is_err());
    }
}
